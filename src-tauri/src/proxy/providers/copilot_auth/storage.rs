//! 当前账号状态文件的校验、读取与原子保存。

use super::{CopilotAuthError, CopilotAuthManager, CopilotAuthStore, GitHubAccount};
use std::collections::HashMap;
use std::fs;
#[cfg(any(unix, windows))]
use std::io::Write;

impl CopilotAuthManager {
    pub(super) fn write_store_atomic(&self, content: &str) -> Result<(), CopilotAuthError> {
        if let Some(parent) = self.storage_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let parent = self
            .storage_path
            .parent()
            .ok_or_else(|| CopilotAuthError::IoError("无效的存储路径".to_string()))?;
        let file_name = self
            .storage_path
            .file_name()
            .ok_or_else(|| CopilotAuthError::IoError("无效的存储文件名".to_string()))?
            .to_string_lossy()
            .to_string();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp_path = parent.join(format!("{file_name}.tmp.{ts}"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&tmp_path)?;
            file.write_all(content.as_bytes())?;
            file.flush()?;

            fs::rename(&tmp_path, &self.storage_path)?;
            fs::set_permissions(&self.storage_path, fs::Permissions::from_mode(0o600))?;
        }

        #[cfg(windows)]
        {
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp_path)?;
            file.write_all(content.as_bytes())?;
            file.flush()?;

            if self.storage_path.exists() {
                let _ = fs::remove_file(&self.storage_path);
            }
            fs::rename(&tmp_path, &self.storage_path)?;
        }

        Ok(())
    }

    pub(super) fn read_store(&self) -> Result<Option<CopilotAuthStore>, CopilotAuthError> {
        let content = match fs::read_to_string(&self.storage_path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let store: CopilotAuthStore = serde_json::from_str(&content)
            .map_err(|error| CopilotAuthError::ParseError(error.to_string()))?;
        if store.version != 3 {
            return Err(CopilotAuthError::ParseError(format!(
                "Unsupported Copilot account format: {} (expected 3)",
                store.version
            )));
        }
        Ok(Some(store))
    }

    /// Caller holds auth_write_lock. Restore a failed initial read before any
    /// mutation can replace accounts that were never loaded into memory.
    pub(super) async fn recover_storage_if_needed(&self) -> Result<(), CopilotAuthError> {
        if self.storage_error.read().await.is_none() {
            return Ok(());
        }
        let store = match self.read_store() {
            Ok(store) => store.unwrap_or_else(|| CopilotAuthStore {
                version: 3,
                ..Default::default()
            }),
            Err(error) => {
                *self.storage_error.write().await = Some(error.to_string());
                return Err(error);
            }
        };
        let default_id = store
            .default_account_id
            .filter(|id| store.accounts.contains_key(id))
            .or_else(|| Self::fallback_default_account_id(&store.accounts));
        *self.accounts.write().await = store.accounts;
        *self.default_account_id.write().await = default_id;
        *self.storage_error.write().await = None;
        Ok(())
    }

    /// 从磁盘加载（仅加载 token，不发起网络请求）
    pub(super) fn load_from_disk_sync(&self) -> Result<(), CopilotAuthError> {
        let Some(store) = self.read_store()? else {
            return Ok(());
        };
        {
            if let Ok(mut accounts) = self.accounts.try_write() {
                *accounts = store.accounts;
                log::info!("[CopilotAuth] 从磁盘加载 {} 个账号", accounts.len());
            }
            if let Ok(mut default_account_id) = self.default_account_id.try_write() {
                *default_account_id = store.default_account_id;
                if default_account_id.is_none() {
                    if let Ok(accounts) = self.accounts.try_read() {
                        *default_account_id = Self::fallback_default_account_id(&accounts);
                    }
                }
            }
        }

        Ok(())
    }

    /// 保存到磁盘
    pub(super) async fn save_to_disk(&self) -> Result<(), CopilotAuthError> {
        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;

        let store = CopilotAuthStore {
            version: 3,
            accounts,
            default_account_id,
        };

        self.write_store(&store)
    }

    pub(super) fn write_store(&self, store: &CopilotAuthStore) -> Result<(), CopilotAuthError> {
        self.read_store()?;
        let content = serde_json::to_string_pretty(store)
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        self.write_store_atomic(&content)?;

        log::info!(
            "[CopilotAuth] 保存到磁盘成功（{} 个账号）",
            store.accounts.len()
        );

        Ok(())
    }
}

/// 按磁盘上的账号表给出 `(account_id -> GitHub 用户名, 默认账号 id)`（同 [`GitHubAccount::from`]）：托盘同步读状态用。
pub fn labels_on_disk(data_dir: &std::path::Path) -> (HashMap<String, String>, Option<String>) {
    let Ok(content) = fs::read_to_string(data_dir.join("copilot_auth.json")) else {
        return (HashMap::new(), None);
    };
    let Ok(store) = serde_json::from_str::<CopilotAuthStore>(&content) else {
        return (HashMap::new(), None);
    };
    if store.version != 3 {
        return (HashMap::new(), None);
    }
    let default_id = store
        .default_account_id
        .filter(|id| store.accounts.contains_key(id))
        .or_else(|| CopilotAuthManager::fallback_default_account_id(&store.accounts));
    let labels = store
        .accounts
        .iter()
        .map(|(id, data)| (id.clone(), GitHubAccount::from(data).login))
        .collect();
    (labels, default_id)
}
