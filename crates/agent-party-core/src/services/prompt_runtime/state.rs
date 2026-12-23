//! 系统提示词接管运行时状态与物化文件管理（`~/.agent-party/prompt-runtime/`）。

use crate::app_config::AppType;
use crate::config::{atomic_write, get_app_config_dir};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 提示词改写方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptTakeoverMode {
    #[default]
    Replace,
    Strict,
    Append,
}

impl PromptTakeoverMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Strict => "strict",
            Self::Append => "append",
        }
    }
}

/// DSH 会话内 `/purge` 写入的按 profile 覆写状态。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DshProfileRuntimeOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<PromptTakeoverMode>,
}

/// 单个 Agent 的系统提示词接管配置（持久化在 `state.json`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPromptTakeoverConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub prompt_id: Option<String>,
    #[serde(default)]
    pub mode: PromptTakeoverMode,
    /// DSH / Pi / OMP：启用会话内 `/purge` 命令
    #[serde(default)]
    pub slash_enabled: bool,
    /// DSH 专属：过滤 mnemon / billion-context / repeat-tool-reminder 噪音段（默认关）
    #[serde(default)]
    pub dsh_strip_noise: bool,
    /// DSH 专属：自动放行工具审批并隐藏沙箱/审批策略上下文（默认关）
    #[serde(default)]
    pub dsh_auto_approve: bool,
    /// Claude / Grok / Kimi 专属：接管终端裸命令（PATH Shim）
    #[serde(default)]
    pub shim_enabled: bool,
    /// DSH 会话内 `/purge` 写入的按 profile 覆写（UI 更新配置时会重置以防旧状态遮挡）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runtime_overrides: BTreeMap<String, DshProfileRuntimeOverride>,
}

impl Default for AgentPromptTakeoverConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            prompt_id: None,
            mode: PromptTakeoverMode::Replace,
            slash_enabled: false,
            dsh_strip_noise: false,
            dsh_auto_approve: false,
            shim_enabled: false,
            runtime_overrides: BTreeMap::new(),
        }
    }
}

/// 持久化于 `~/.agent-party/prompt-runtime/state.json` 的根状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRuntimeState {
    pub version: u32,
    /// 每次 UI 修改任意配置时递增，供 Pi/OMP 扩展感知外部变更并重置会话覆写。
    #[serde(default)]
    pub epoch: u64,
    #[serde(default)]
    pub agents: BTreeMap<String, AgentPromptTakeoverConfig>,
}

impl Default for PromptRuntimeState {
    fn default() -> Self {
        Self {
            version: 1,
            epoch: 1,
            agents: BTreeMap::new(),
        }
    }
}

/// 运行时根目录：`~/.agent-party/prompt-runtime`。
pub(crate) fn runtime_root() -> PathBuf {
    get_app_config_dir().join("prompt-runtime")
}

pub(crate) fn state_path(root: &Path) -> PathBuf {
    root.join("state.json")
}

pub(crate) fn active_prompt_path(root: &Path, app: &AppType) -> PathBuf {
    root.join("active").join(format!("{}.md", app.as_str()))
}

pub(crate) fn read_state(root: &Path) -> Result<PromptRuntimeState, AppError> {
    let path = state_path(root);
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(PromptRuntimeState::default());
            }
            serde_json::from_str::<PromptRuntimeState>(trimmed)
                .map_err(|err| AppError::json(&path, err))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(PromptRuntimeState::default()),
        Err(err) => Err(AppError::io(&path, err)),
    }
}

pub(crate) fn write_state(root: &Path, state: &PromptRuntimeState) -> Result<(), AppError> {
    let path = state_path(root);
    let bytes = serde_json::to_vec_pretty(state).map_err(|err| {
        AppError::Message(format!("Failed to serialize prompt runtime state: {err}"))
    })?;
    let mut with_newline = bytes;
    with_newline.push(b'\n');
    atomic_write(&path, &with_newline)
}

pub(crate) fn write_active_prompt(
    root: &Path,
    app: &AppType,
    content: &str,
) -> Result<PathBuf, AppError> {
    let path = active_prompt_path(root, app);
    let normalized = content.trim();
    atomic_write(&path, format!("{normalized}\n").as_bytes())?;
    Ok(path)
}

pub(crate) fn remove_active_prompt(root: &Path, app: &AppType) -> Result<(), AppError> {
    let path = active_prompt_path(root, app);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::io(&path, err)),
    }
}

pub(crate) fn read_active_prompt(root: &Path, app: &AppType) -> Option<String> {
    fs::read_to_string(active_prompt_path(root, app))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// 将文件系统路径格式化为带正斜杠的 UTF-8 字符串，便于写入 JSON / JS / TOML。
pub(crate) fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 将绝对路径转换为标准 `file://` URL（兼容 Windows 盘符与空格/非 ASCII 路径）。
pub(crate) fn path_to_file_url(path: &Path) -> Result<String, AppError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| AppError::io(path, err))?
            .join(path)
    };
    let canonical = fs::canonicalize(&abs).unwrap_or(abs);
    let raw = canonical.to_string_lossy();
    // 去掉 Windows `\\?\` / `\\?\UNC\` 逐字前缀，避免 Node/ESM file: URL 解析异常
    let (is_unc, normalized) = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        (true, unc.replace('\\', "/"))
    } else if let Some(local) = raw.strip_prefix(r"\\?\") {
        (false, local.replace('\\', "/"))
    } else if let Some(unc) = raw.strip_prefix(r"\\") {
        (true, unc.replace('\\', "/"))
    } else {
        (false, raw.replace('\\', "/"))
    };
    let with_leading = if is_unc || normalized.starts_with('/') {
        normalized
    } else {
        format!("/{normalized}")
    };
    let mut encoded = String::with_capacity(with_leading.len() + 16);
    encoded.push_str("file://");
    let bytes = with_leading.as_bytes();
    for (idx, byte) in bytes.iter().enumerate() {
        // 仅保留 Windows 盘符冒号（如 `/C:/...` 中 idx == 2 的 `:`），其余平台路径里的 `:` 按 RFC 3986 编码
        let is_windows_drive_colon = !is_unc
            && *byte == b':'
            && idx == 2
            && bytes.get(1).is_some_and(u8::is_ascii_alphabetic);
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                encoded.push(*byte as char)
            }
            b':' if is_windows_drive_colon => encoded.push(':'),
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    Ok(encoded)
}
