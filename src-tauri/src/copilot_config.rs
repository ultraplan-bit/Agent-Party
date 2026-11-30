//! GitHub Copilot CLI (`copilot`) 的 live 配置。
//!
//! Copilot CLI 的数据目录是 `~/.copilot`（`COPILOT_HOME` 可改）：`settings.json` 管模型等
//! 用户设置，`mcp-config.json` 管 MCP，`skills/` 和 `copilot-instructions.md` 分别是个人
//! Skills 和全局指令，会话在 `session-state/<id>/`。
//!
//! 卡片分两种：
//!
//! - **官方登录卡**（分类为官方，或没有 `provider` 节点）：启动式，只有「打开终端」，
//!   `copilot --model=<模型>`（没设模型就是 `copilot`），用 Copilot CLI 自己的 GitHub 登录；
//!   绑了授权中心的 GitHub 账号时，经 `COPILOT_GITHUB_TOKEN` 只给这一个进程。绝不写任何文件。
//! - **自带模型卡（BYOK）**：累加式。「添加 / 移除」只改写 Copilot 原生的 `providers.json`
//!   里属于这张卡的条目（`name` == 卡片 id 的供应商、`provider` == 卡片 id 的模型），其余条目、
//!   顶层键和顺序原样保留。Copilot 的 `/model` 里出现 `<卡片 id>/<模型 id>`，和官方模型并列。
//!
//! 卡片的 `settingsConfig`：`{ provider: {...不含 name}, models: [{...不含 provider}], reasoningEffort? }`。
//! `reasoningEffort` 只用于「打开终端」的 `--reasoning-effort`，不写进 `providers.json`。
//!
//! Copilot 对 `providers.json` 校验很严（未知键、名字含 `/`、重名、模型引用不存在的供应商、
//! websockets 配 completions 都会让它整个起不来，官方模型也用不了），所以每次写之前都按同样的
//! 规则校验整份结果文档，不过就不写。

use crate::config::get_home_dir;
use crate::error::AppError;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;

mod card_validation;
mod document_validation;
mod entries;
mod file_transaction;
mod launch;
mod provider_edit;
mod providers;
mod settings;

use card_validation::invalid;
pub(crate) use card_validation::validate_provider;
pub(crate) use document_validation::validate_document;
pub(crate) use file_transaction::{add_and_commit, save_and_commit};
pub(crate) use launch::prepare_launch;
pub(crate) use providers::{
    current_provider, get_providers, provider_key_exists, read_providers, selected_provider_name,
};
pub use settings::read_live_settings;
use settings::{env_string, reasoning_effort_of};
pub(crate) use settings::{
    has_managed_content, is_byok_settings, read_json_document, read_settings_document,
};

/// 自带模型环境变量。「打开终端」时全部清掉：进程环境里只要有
/// `COPILOT_PROVIDER_BASE_URL`，Copilot 就完全不读 `providers.json`。
pub(crate) const BYOK_ENV_KEYS: &[&str] = &[
    "COPILOT_PROVIDER_BASE_URL",
    "COPILOT_PROVIDER_TYPE",
    "COPILOT_PROVIDER_API_KEY",
    "COPILOT_PROVIDER_BEARER_TOKEN",
    "COPILOT_PROVIDER_WIRE_API",
    "COPILOT_PROVIDER_TRANSPORT",
    "COPILOT_PROVIDER_AZURE_API_VERSION",
    "COPILOT_PROVIDER_MODEL_ID",
    "COPILOT_PROVIDER_WIRE_MODEL",
    "COPILOT_PROVIDER_MAX_PROMPT_TOKENS",
    "COPILOT_PROVIDER_MAX_OUTPUT_TOKENS",
    "COPILOT_PROVIDER_HEADERS",
];

pub(crate) const MODEL_ENV: &str = "COPILOT_MODEL";

/// 非空时 Copilot 改读这个路径的供应商文件。
pub(crate) const PROVIDERS_CONFIG_ENV: &str = "COPILOT_PROVIDERS_CONFIG";

/// 卡片里的推理强度（`settingsConfig.reasoningEffort`），启动时作为 `--reasoning-effort`
/// 传给 copilot：Copilot CLI 没有对应的环境变量或设置项。`none` 时 Copilot 不再在
/// Responses 请求里带 `reasoning.summary`，不认这个字段的中转靠它才能用 Responses。
pub(crate) const REASONING_EFFORT_KEY: &str = "reasoningEffort";
pub(crate) const REASONING_EFFORTS: &[&str] =
    &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// Copilot 认的供应商条目键（additionalProperties: false）。
const PROVIDER_KEYS: &[&str] = &[
    "name",
    "type",
    "wireApi",
    "transport",
    "baseUrl",
    "apiKey",
    "bearerToken",
    "azure",
    "headers",
    "modelProvider",
    "hasBearerTokenProvider",
];

/// Copilot 认的模型条目键（additionalProperties: false）。
const MODEL_KEYS: &[&str] = &[
    "id",
    "provider",
    "wireModel",
    "modelId",
    "name",
    "maxPromptTokens",
    "maxContextWindowTokens",
    "maxOutputTokens",
    "capabilities",
    "systemMessage",
    "metadata",
];

/// 卡片 id 的长度上限（也是 `providers.json` 里的供应商名）。
const MAX_CARD_ID_CHARS: usize = 64;

/// 进程内串行化 `providers.json` 的读改写。
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// 卡片 id 就是 `providers.json` 里的供应商名，也是 `/model` 里 `<id>/<模型>` 的前缀：
/// 非空、不含 `/`、空白和控制字符，不超过 64 个字符。
pub(crate) fn validate_card_id(id: &str) -> Result<(), AppError> {
    if id.is_empty()
        || id.contains('/')
        || id.chars().any(|c| c.is_whitespace() || c.is_control())
        || id.chars().count() > MAX_CARD_ID_CHARS
    {
        return Err(invalid(
            "copilot.validation.invalid_provider_id",
            format!("供应商 ID「{id}」不可用：不能为空，不能含 / 、空白或控制字符，最多 {MAX_CARD_ID_CHARS} 个字符"),
            format!("Provider ID \"{id}\" is invalid: it must be non-empty, without /, whitespace or control characters, and at most {MAX_CARD_ID_CHARS} characters"),
        ));
    }
    Ok(())
}

/// `~/.copilot`；设置了 `COPILOT_HOME` 时跟随它（Agent Party 进程需要继承这个环境变量）。
pub fn copilot_dir() -> PathBuf {
    std::env::var_os("COPILOT_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| get_home_dir().join(".copilot"))
}

pub fn settings_path() -> PathBuf {
    copilot_dir().join("settings.json")
}

pub fn mcp_config_path() -> PathBuf {
    copilot_dir().join("mcp-config.json")
}

pub fn skills_dir() -> PathBuf {
    copilot_dir().join("skills")
}

pub fn session_state_dir() -> PathBuf {
    copilot_dir().join("session-state")
}

/// Copilot 读的供应商文件：`COPILOT_PROVIDERS_CONFIG` 非空时用它，否则 `<copilot_dir>/providers.json`。
pub fn providers_path() -> PathBuf {
    std::env::var_os(PROVIDERS_CONFIG_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| copilot_dir().join("providers.json"))
}

/// 官方卡里 Copilot CLI 认的字段。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct CopilotProjection {
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
}

impl CopilotProjection {
    pub(crate) fn of(settings: &Value) -> Self {
        let env = settings.get("env");
        Self {
            model: env_string(env, MODEL_ENV),
            reasoning_effort: reasoning_effort_of(settings),
        }
    }
}

/// 在终端里启动这张卡要用的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopilotLaunch {
    /// `--model`：官方卡是卡上设的模型；自带模型卡是 `<卡片 id>/<第一个模型 id>`。
    pub model: Option<String>,
    /// 只给这一个 copilot 进程的环境变量；`None` 表示要清掉（用户 rc 里可能 export 过）。
    pub env: Vec<(&'static str, Option<String>)>,
    pub byok: bool,
    /// `--reasoning-effort`；没设时用 Copilot 自己的默认值。
    pub reasoning_effort: Option<String>,
}

/// 会话页的恢复命令。
pub fn resume_command(session_id: &str) -> String {
    format!("copilot --resume={session_id}")
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::ffi::OsString;
    use std::path::Path;

    /// 把 `COPILOT_HOME` 指到临时目录、清掉 `COPILOT_PROVIDERS_CONFIG`，析构时还原。
    /// 和其它改环境变量的测试一样要配合 `#[serial]`。
    pub(crate) struct CopilotHomeGuard {
        home: Option<OsString>,
        providers: Option<OsString>,
    }

    impl CopilotHomeGuard {
        pub(crate) fn new(dir: &Path) -> Self {
            let guard = Self {
                home: std::env::var_os("COPILOT_HOME"),
                providers: std::env::var_os(super::PROVIDERS_CONFIG_ENV),
            };
            std::env::set_var("COPILOT_HOME", dir);
            std::env::remove_var(super::PROVIDERS_CONFIG_ENV);
            guard
        }
    }

    impl Drop for CopilotHomeGuard {
        fn drop(&mut self) {
            match self.home.take() {
                Some(value) => std::env::set_var("COPILOT_HOME", value),
                None => std::env::remove_var("COPILOT_HOME"),
            }
            match self.providers.take() {
                Some(value) => std::env::set_var(super::PROVIDERS_CONFIG_ENV, value),
                None => std::env::remove_var(super::PROVIDERS_CONFIG_ENV),
            }
        }
    }
}

#[cfg(test)]
mod tests;
