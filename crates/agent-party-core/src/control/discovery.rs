//! Discovery file (`<app_config_dir>/host.json`) for locating the running Agent Party host.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::config::get_app_config_dir;

const HOST_INFO_FILE: &str = "host.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostRole {
    Desktop,
    Daemon,
}

impl std::fmt::Display for HostRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostRole::Desktop => f.write_str("desktop"),
            HostRole::Daemon => f.write_str("daemon"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub pid: u32,
    pub addr: String,
    pub port: u16,
    pub token: String,
    pub role: HostRole,
    pub version: String,
    pub started_at: String,
}

impl HostInfo {
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

pub fn host_info_path() -> PathBuf {
    get_app_config_dir().join(HOST_INFO_FILE)
}

/// Atomically persist `host.json` with restrictive permissions (`0600` on Unix).
pub fn write_host_info(info: &HostInfo) -> Result<PathBuf, String> {
    let path = host_info_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 host.json 目录失败: {e}"))?;
    }
    let bytes =
        serde_json::to_vec_pretty(info).map_err(|e| format!("序列化 host.json 失败: {e}"))?;

    let tmp_path = path.with_extension(format!("json.tmp.{}", info.pid));
    std::fs::write(&tmp_path, &bytes).map_err(|e| format!("写入临时 host.json 失败: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
    }

    if let Err(err) = std::fs::rename(&tmp_path, &path) {
        // On Windows rename over existing file can occasionally fail; fall back to direct write.
        let _ = std::fs::remove_file(&tmp_path);
        std::fs::write(&path, &bytes)
            .map_err(|e| format!("写入 host.json 失败 ({err}; fallback: {e})"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }

    Ok(path)
}

pub fn read_host_info() -> Option<HostInfo> {
    let path = host_info_path();
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<HostInfo>(&content).ok()
}

/// Remove `host.json` only if it still belongs to the given `pid` and `token`.
pub fn remove_host_info_if_owned(pid: u32, token: &str) {
    if let Some(existing) = read_host_info() {
        if existing.pid == pid && existing.token == token {
            let _ = std::fs::remove_file(host_info_path());
        }
    }
}
