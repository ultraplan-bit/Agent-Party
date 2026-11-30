//! 账号状态文件的读取、校验和原子写入。

use super::{CodexOAuthError, CodexOAuthManager, CodexOAuthStore, GitHubAccount};
use std::collections::HashMap;
use std::fs;
#[cfg(any(unix, windows))]
use std::io::Write;

impl CodexOAuthManager {
    pub(super) fn ensure_storage_ready(&self) -> Result<(), CodexOAuthError> {
        if let Some(error) = &self.storage_error {
            return Err(CodexOAuthError::ParseError(format!(
                "Codex 账号存储未成功加载，原文件保持不变；请修复后重启应用: {error}"
            )));
        }
        Ok(())
    }

    // A failed load also leaves the manager empty. Only a valid persisted store
    // can distinguish deletion from unreadable credentials. The caller holds lifecycle_lock.
    pub(super) async fn ensure_account_absent_from_store(
        &self,
        account_id: &str,
    ) -> Result<(), CodexOAuthError> {
        let _persist = self.storage_lock.lock().await;
        if !self.storage_path.try_exists()? {
            if self.accounts.read().await.is_empty() {
                return Ok(());
            }
            return Err(CodexOAuthError::TokenFetchFailed(
                "Codex 账号存储缺失但内存中仍有账号，请重启应用后重试".to_string(),
            ));
        }
        let raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(&self.storage_path)?)
            .map_err(|error| CodexOAuthError::ParseError(error.to_string()))?;
        if !raw
            .get("accounts")
            .is_some_and(serde_json::Value::is_object)
        {
            return Err(CodexOAuthError::ParseError(
                "Codex 账号存储缺少有效 accounts 字段".to_string(),
            ));
        }
        let store: CodexOAuthStore = serde_json::from_value(raw)
            .map_err(|error| CodexOAuthError::ParseError(error.to_string()))?;
        if store.version != 2
            || store
                .accounts
                .iter()
                .any(|(key, account)| key.trim().is_empty() || key != &account.account_id)
        {
            return Err(CodexOAuthError::ParseError(
                "Codex 账号存储版本或账号索引无效".to_string(),
            ));
        }
        if store.accounts.contains_key(account_id) {
            return Err(CodexOAuthError::TokenFetchFailed(
                "Codex 账号仍在磁盘存储中，请重启应用后重试".to_string(),
            ));
        }
        Ok(())
    }

    pub(super) fn write_store_atomic(&self, content: &str) -> Result<(), CodexOAuthError> {
        self.ensure_storage_ready()?;
        if let Some(parent) = self.storage_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let parent = self
            .storage_path
            .parent()
            .ok_or_else(|| CodexOAuthError::IoError("无效的存储路径".to_string()))?;
        let file_name = self
            .storage_path
            .file_name()
            .ok_or_else(|| CodexOAuthError::IoError("无效的存储文件名".to_string()))?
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

    pub(super) fn load_from_disk_sync(&self) -> Result<(), CodexOAuthError> {
        if !self.storage_path.exists() {
            return Ok(());
        }

        let content = std::fs::read_to_string(&self.storage_path)?;
        let store: CodexOAuthStore = serde_json::from_str(&content)
            .map_err(|e| CodexOAuthError::ParseError(e.to_string()))?;
        if store.version != 2 {
            return Err(CodexOAuthError::ParseError(
                "不支持的 Codex 账号存储版本".into(),
            ));
        }

        if let Ok(mut accounts) = self.accounts.try_write() {
            *accounts = store.accounts;
            log::info!("[CodexOAuth] 从磁盘加载 {} 个账号", accounts.len());
        }
        if let Ok(mut default) = self.default_account_id.try_write() {
            *default = store.default_account_id;
            if default.is_none() {
                if let Ok(accounts) = self.accounts.try_read() {
                    *default = Self::fallback_default_account_id(&accounts);
                }
            }
        }

        Ok(())
    }

    pub(super) async fn save_to_disk(&self) -> Result<(), CodexOAuthError> {
        // 串行化「快照 + 写盘」：在持久化锁内取快照，确保并发保存/清除不会用
        // 陈旧快照覆盖，避免已删账号被复活。
        let _persist = self.storage_lock.lock().await;
        let accounts = self.accounts.read().await.clone();
        let default = self.resolve_default_account_id().await;

        let store = CodexOAuthStore {
            version: 2,
            accounts,
            default_account_id: default,
        };

        let content = serde_json::to_string_pretty(&store)
            .map_err(|e| CodexOAuthError::ParseError(e.to_string()))?;

        self.write_store_atomic(&content)?;

        log::info!(
            "[CodexOAuth] 保存到磁盘成功（{} 个账号）",
            store.accounts.len()
        );

        Ok(())
    }
}

/// 按磁盘上的账号表给出 `(account_id -> 显示名, 默认账号 id)`（同 [`GitHubAccount::from`]）：托盘同步读状态用。
pub fn labels_on_disk(data_dir: &std::path::Path) -> (HashMap<String, String>, Option<String>) {
    let Ok(content) = fs::read_to_string(data_dir.join("codex_oauth_auth.json")) else {
        return (HashMap::new(), None);
    };
    let Ok(store) = serde_json::from_str::<CodexOAuthStore>(&content) else {
        return (HashMap::new(), None);
    };
    if store.version != 2 {
        return (HashMap::new(), None);
    }
    let default_id = store
        .default_account_id
        .filter(|id| store.accounts.contains_key(id))
        .or_else(|| CodexOAuthManager::fallback_default_account_id(&store.accounts));
    let labels = store
        .accounts
        .iter()
        .map(|(id, data)| (id.clone(), GitHubAccount::from(data).login))
        .collect();
    (labels, default_id)
}
