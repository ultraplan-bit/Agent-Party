//! WorkBuddy 原生凭据、明文身份、数据路径和进程状态。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

use super::{Bundle, Identity, LiveLogin, WorkBuddyAccountManager};
use crate::error::AppError;

const INFO_FILENAME: &str = "workbuddy-desktop.info";
const LOGOUT_MARKER_FILENAME: &str = "workbuddy-desktop.info.logged-out";
/// WorkBuddy 写凭据时拿的锁（proper-lockfile 建的目录，`log-acl-guard.js` 的
/// `resolveCredentialFileLockPath`：`.${basename}.workbuddy.lock`）。
const LOCK_DIRNAME: &str = ".workbuddy-desktop.info.workbuddy.lock";
const OBSERVATION_PREFIX: &str = "workbuddy-desktop.info.";
const OBSERVATION_SUFFIX: &str = ".observation.json";
/// 锁目录这么久内被碰过就当 WorkBuddy 还在写（proper-lockfile 默认 10 秒内续一次）。
const LOCK_FRESH: Duration = Duration::from_secs(30);

/// WorkBuddy 凭据所在的位置。测试用临时目录覆盖，绝不碰真实文件。
#[derive(Debug, Clone)]
pub struct WorkBuddyPaths {
    /// `CodeBuddyExtension/Data/Public/auth`
    pub auth_dir: PathBuf,
    /// `~/.workbuddy/keyblob`
    pub keyblob: PathBuf,
    /// `~/.workbuddy/storage/skeleton/account-snapshot.json`：WorkBuddy 自己维护的当前登录画像
    /// （明文 uid / 昵称 / 版型）。只读，用来补上 `.info` 里加密读不到的昵称和套餐。
    pub profile_snapshot: PathBuf,
    /// `~/.workbuddy/wbipc/endpoint.json`：WorkBuddy 给本机客户端的 IPC 发现文件（端点 + 握手用的
    /// ticket，0600）。只在查额度时读，ticket 不出 [`super::quota`] 模块。
    pub wbipc_discovery: PathBuf,
}

impl WorkBuddyPaths {
    /// 本机的真实位置。macOS 已确认；Windows / Linux 按 Electron 惯例推断，未实测。
    pub fn system() -> Self {
        let data_dir = crate::workbuddy_config::data_dir();
        Self {
            auth_dir: system_shared_data_dir().join("auth"),
            keyblob: data_dir.join("keyblob"),
            profile_snapshot: data_dir.join("storage/skeleton/account-snapshot.json"),
            wbipc_discovery: data_dir.join("wbipc/endpoint.json"),
        }
    }

    pub(super) fn info(&self) -> PathBuf {
        self.auth_dir.join(INFO_FILENAME)
    }

    pub(super) fn logout_marker(&self) -> PathBuf {
        self.auth_dir.join(LOGOUT_MARKER_FILENAME)
    }

    pub(super) fn lock_dir(&self) -> PathBuf {
        self.auth_dir.join(LOCK_DIRNAME)
    }
}

/// WorkBuddy 的 `filePathService.sharedDataPath`。
fn system_shared_data_dir() -> PathBuf {
    let home = crate::config::get_home_dir();
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/CodeBuddyExtension/Data/Public")
    }
    // 推断：%LOCALAPPDATA%\CodeBuddyExtension\Data\Public（未实测）
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| home.join("AppData").join("Local"))
            .join("CodeBuddyExtension")
            .join("Data")
            .join("Public")
    }
    // 推断：$XDG_DATA_HOME（默认 ~/.local/share）/CodeBuddyExtension/Data/Public（未实测）
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
            .join("CodeBuddyExtension/Data/Public")
    }
}

/// WorkBuddy 自己维护的明文登录画像（`account-snapshot.json` 的 `primary`）。只取展示用的
/// uid / 昵称 / 版型；绝不碰 token、手机号等任何加密或敏感字段。
#[derive(Debug, Clone)]
struct ProfileSnapshot {
    uid: String,
    nickname: Option<String>,
    plan: Option<String>,
}

/// 读 WorkBuddy 的明文画像。读不到、解析失败、没有 uid 都当没有，调用方安全降级到 uid 显示。
fn read_profile_snapshot(path: &Path) -> Option<ProfileSnapshot> {
    let bytes = std::fs::read(path).ok()?;
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    let primary = doc.get("primary")?.as_object()?;
    let uid = plain(primary.get("uid"))?;
    Some(ProfileSnapshot {
        uid,
        nickname: plain(primary.get("nickname")),
        plan: plain(primary.get("editionType")),
    })
}

impl WorkBuddyAccountManager {
    /// WorkBuddy 没在运行、也没在写凭据。
    pub(super) fn ensure_quiet(&self) -> Result<(), AppError> {
        if (self.running)() {
            return Err(AppError::localized(
                "workbuddy.account.running",
                "WorkBuddy 正在运行。请先完全退出 WorkBuddy（含菜单栏/托盘），再切换账号。",
                "WorkBuddy is running. Quit WorkBuddy completely (including the menu bar / tray) before switching accounts.",
            ));
        }
        let fresh_lock = std::fs::metadata(self.paths.lock_dir())
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age < LOCK_FRESH);
        if fresh_lock {
            return Err(AppError::localized(
                "workbuddy.account.locked",
                "WorkBuddy 正在写入登录凭据，请稍后再试。",
                "WorkBuddy is writing its sign-in right now. Try again in a moment.",
            ));
        }
        Ok(())
    }

    pub(super) fn read_live(&self) -> Result<LiveLogin, AppError> {
        if self.paths.logout_marker().exists() {
            return Ok(LiveLogin::None);
        }
        let info_path = self.paths.info();
        let info = match std::fs::read(&info_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LiveLogin::None)
            }
            Err(error) => return Err(AppError::io(&info_path, error)),
        };
        let identity = serde_json::from_slice::<Value>(&info)
            .ok()
            .and_then(|doc| identity(&doc))
            .map(|mut identity| {
                // 用 WorkBuddy 明文画像补上加密读不到的昵称和版型（仅当 uid 对得上当前登录）。
                // 昵称不算敏感，可以缓存进账号表的显示名；画像读不到就保持 uid 显示。
                if let Some(profile) = read_profile_snapshot(&self.paths.profile_snapshot) {
                    if profile.uid == identity.id {
                        if identity.nickname.is_none() {
                            identity.nickname = profile.nickname;
                        }
                        identity.plan = profile.plan;
                    }
                }
                identity
            });

        let mut observations = BTreeMap::new();
        if let Ok(entries) = std::fs::read_dir(&self.paths.auth_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !is_observation_name(&name) {
                    continue;
                }
                match std::fs::read(entry.path()) {
                    Ok(bytes) => {
                        observations.insert(name, STANDARD.encode(bytes));
                    }
                    Err(error) => {
                        log::warn!("[WorkBuddyAccount] 读取观测文件失败，跳过: {error}");
                    }
                }
            }
        }
        let keyblob = match std::fs::read(&self.paths.keyblob) {
            Ok(bytes) => Some(STANDARD.encode(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(AppError::io(&self.paths.keyblob, error)),
        };
        let bundle = Bundle {
            info: STANDARD.encode(info),
            observations,
            keyblob,
        };
        Ok(match identity {
            Some(identity) => LiveLogin::Known { bundle, identity },
            None => LiveLogin::Unrecognized(bundle),
        })
    }

    /// 把一组文件写回去：keyblob → 观测文件 → `.info` → 删登出标记。每个文件都是临时文件 + rename。
    pub(super) fn restore(&self, bundle: &Bundle) -> Result<(), AppError> {
        let info = decode(&bundle.info)?;
        let keyblob = bundle.keyblob.as_deref().map(decode).transpose()?;
        let mut observations = Vec::new();
        for (name, content) in &bundle.observations {
            if !is_observation_name(name) {
                return Err(AppError::Message(format!("观测文件名不合法: {name}")));
            }
            observations.push((name.as_str(), decode(content)?));
        }

        if let Some(keyblob) = keyblob {
            crate::config::atomic_write_private(&self.paths.keyblob, &keyblob)?;
        }
        // 上一个账号的观测文件已经收进它的副本，这里换成目标账号那一份
        if let Ok(entries) = std::fs::read_dir(&self.paths.auth_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if is_observation_name(&name) && !bundle.observations.contains_key(&name) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        for (name, content) in observations {
            crate::config::atomic_write_private(&self.paths.auth_dir.join(name), &content)?;
        }
        crate::config::atomic_write_private(&self.paths.info(), &info)?;
        let marker = self.paths.logout_marker();
        match std::fs::remove_file(&marker) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(AppError::io(&marker, error)),
        }
        Ok(())
    }

    pub(super) fn verify(&self, bundle: &Bundle) -> Result<bool, AppError> {
        if self.paths.logout_marker().exists() {
            return Ok(false);
        }
        let info = std::fs::read(self.paths.info()).ok();
        if info.as_deref() != Some(decode(&bundle.info)?.as_slice()) {
            return Ok(false);
        }
        if let Some(keyblob) = &bundle.keyblob {
            let written = std::fs::read(&self.paths.keyblob).ok();
            if written.as_deref() != Some(decode(keyblob)?.as_slice()) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// 明文字段：字符串（非空）或数字。加密信封（对象）当作读不到。
pub(super) fn plain(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.trim().to_string()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// 明文时间戳统一成秒（毫秒的也认）。
pub(super) fn plain_timestamp(value: Option<&Value>) -> Option<i64> {
    let raw = match value? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))?,
        Value::String(text) => text.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    if raw <= 0 {
        return None;
    }
    Some(if raw > 100_000_000_000 {
        raw / 1000
    } else {
        raw
    })
}

pub(super) fn identity(doc: &Value) -> Option<Identity> {
    let account = doc.get("account")?.as_object()?;
    let id = plain(account.get("uid"))
        .or_else(|| plain(account.get("uin")).map(|uin| format!("uin:{uin}")))?;
    let auth = doc.get("auth");
    Some(Identity {
        id,
        kind: plain(account.get("type")),
        nickname: plain(account.get("nickname")),
        // `.info` 里没有明文版型；交给 read_live 用明文画像补
        plan: None,
        expires_at: plain_timestamp(auth.and_then(|auth| auth.get("expiresAt"))),
        refresh_expires_at: plain_timestamp(auth.and_then(|auth| auth.get("refreshExpiresAt"))),
    })
}

/// WorkBuddy 当前账号的数据目录（WorkBuddy `WorkbuddyPathService.userDir`）：登录后是
/// `<数据目录>/user-<uid>-<enterpriseId，没有就是 personal>`，没登录或认不出账号时就是数据目录
/// 本身（WorkBuddy `resolveUserDataDir` 的回落）。用户级说明 `MEMORY.md` 放在这里，换号即换文件。
pub fn user_data_dir() -> PathBuf {
    user_data_dir_in(
        &WorkBuddyPaths::system(),
        &crate::workbuddy_config::data_dir(),
    )
}

pub(super) fn user_data_dir_in(paths: &WorkBuddyPaths, root: &Path) -> PathBuf {
    let Some(account) = live_account(paths) else {
        return root.to_path_buf();
    };
    let Some(uid) = plain(account.get("uid")).filter(|uid| is_path_segment(uid)) else {
        return root.to_path_buf();
    };
    let scope = plain(account.get("enterpriseId"))
        .filter(|scope| is_path_segment(scope))
        .unwrap_or_else(|| "personal".to_string());
    root.join(format!("user-{uid}-{scope}"))
}

/// `.info` 里明文的 `account`（uid、版型、`enterpriseId` 等，不含 token）；没登录或读不出时为 `None`。
pub(super) fn live_account(paths: &WorkBuddyPaths) -> Option<Value> {
    if paths.logout_marker().exists() {
        return None;
    }
    std::fs::read(paths.info())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|mut doc| doc.get_mut("account").map(Value::take))
}

/// 拼进目录名的明文字段：不能带路径分隔符或 `..`（`.info` 是外部文件）。
fn is_path_segment(value: &str) -> bool {
    !value.contains(['/', '\\']) && !value.contains("..")
}

pub(super) fn is_observation_name(name: &str) -> bool {
    name.len() > OBSERVATION_PREFIX.len() + OBSERVATION_SUFFIX.len()
        && name.starts_with(OBSERVATION_PREFIX)
        && name.ends_with(OBSERVATION_SUFFIX)
        && !name.contains(['/', '\\'])
        && !name.contains("..")
}

pub(super) fn decode(content: &str) -> Result<Vec<u8>, AppError> {
    STANDARD
        .decode(content)
        .map_err(|error| AppError::Message(format!("WorkBuddy 账号副本已损坏: {error}")))
}

/// macOS 上 WorkBuddy 的 bundle id。
#[cfg(target_os = "macos")]
const MAC_BUNDLE_ID: &str = "com.tencent.workbuddy.mac";

/// WorkBuddy 有没有在运行。macOS 查 bundle id 和 `WorkBuddy.app` 里的进程（主进程叫
/// `Electron`，只看进程名认不出来）；其他平台按进程名尽力而为。
pub fn workbuddy_running() -> bool {
    #[cfg(target_os = "macos")]
    {
        let by_bundle = std::process::Command::new("lsappinfo")
            .args(["find", &format!("bundleid={MAC_BUNDLE_ID}")])
            .stdin(std::process::Stdio::null())
            .output()
            .is_ok_and(|output| !String::from_utf8_lossy(&output.stdout).trim().is_empty());
        by_bundle || ps_lines().iter().any(|line| is_workbuddy_process(line))
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Ok(output) = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .output()
        else {
            return false;
        };
        String::from_utf8_lossy(&output.stdout).lines().any(|line| {
            line.trim_start_matches('"')
                .split('"')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("WorkBuddy.exe"))
        })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        ps_lines().iter().any(|line| is_workbuddy_process(line))
    }
}

#[cfg(unix)]
fn ps_lines() -> Vec<String> {
    let Ok(output) = std::process::Command::new("ps")
        .args(["-axo", "comm="])
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().to_string())
        .collect()
}

/// `ps` 的一行是不是 WorkBuddy 的进程：路径里有一段正好叫 `WorkBuddy.app`（别把
/// `Agent Party Dev WorkBuddy.app` 这类名字算进去），或进程名就是 workbuddy。
#[cfg_attr(not(unix), allow(dead_code))]
pub(super) fn is_workbuddy_process(line: &str) -> bool {
    let path = Path::new(line.trim());
    if path
        .components()
        .any(|part| part.as_os_str() == "WorkBuddy.app")
    {
        return true;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("workbuddy"))
}
