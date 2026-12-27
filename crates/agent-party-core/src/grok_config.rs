use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

use crate::config::get_home_dir;
use crate::error::AppError;

pub const DEFAULT_MODEL: &str = "grok-4.7";
pub const DEFAULT_API_BACKEND: &str = "chat_completions";
pub const DEFAULT_CONTEXT_WINDOW: i64 = 500_000;

const API_BACKENDS: &[&str] = &["chat_completions", "responses", "messages"];
const REASONING_EFFORTS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max",
];

#[derive(Debug, Clone, PartialEq)]
pub struct GrokModelConfig {
    pub profile: String,
    pub model: String,
    pub base_url: String,
    pub name: String,
    pub api_key: Option<String>,
    pub env_keys: Vec<String>,
    pub api_backend: String,
    pub context_window: i64,
    pub max_completion_tokens: Option<i64>,
    pub extra_headers: Option<toml::value::Table>,
    pub env_http_headers: Option<toml::value::Table>,
    pub reasoning_efforts: Vec<toml::value::Table>,
    pub max_retries: Option<i64>,
    pub inference_idle_timeout_secs: Option<f64>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
}

/// Grok Build configuration directory (`~/.grok`).
pub fn get_grok_config_dir() -> PathBuf {
    crate::settings::get_override_dir(&crate::app_config::AppType::GrokBuild)
        .unwrap_or_else(|| get_home_dir().join(".grok"))
}

/// Grok Build live configuration path (`~/.grok/config.toml`).
pub fn get_grok_config_path() -> PathBuf {
    get_grok_config_dir().join("config.toml")
}

fn required_non_empty_string<'a>(
    table: &'a toml::value::Table,
    key: &str,
) -> Result<&'a str, AppError> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.field.missing",
                format!("Grok Build 配置缺少有效的 {key} 字段"),
                format!("Grok Build configuration is missing a valid {key} field"),
            )
        })
}

fn optional_non_empty_string(table: &toml::value::Table, key: &str) -> Option<String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// Syntax-only validation for a Grok Build config document (empty allowed).
///
/// 官方条目走 Grok CLI 自带的 xAI OAuth 登录，config.toml 不需要（通常也没有）
/// 自定义模型表：空文档合法，非空只要求 TOML 语法合法。live 层的读写与官方
/// 快照校验都用它；"必须有完整自定义模型表"的强校验见 `validate_config_toml`。
pub fn validate_config_toml_syntax(config_toml: &str) -> Result<(), AppError> {
    if config_toml.trim().is_empty() {
        return Ok(());
    }
    config_toml
        .parse::<toml::Value>()
        .map(|_| ())
        .map_err(|error| {
            AppError::localized(
                "provider.grokbuild.config.invalid_toml",
                format!("Grok Build config.toml 格式错误: {error}"),
                format!("Invalid Grok Build config.toml: {error}"),
            )
        })
}

/// Whether a live config document represents the official login state.
///
/// 官方态 = 语法合法且完全没有自定义模型痕迹（无 `[models]` 也无 `[model.*]`，
/// 允许 `[mcp_servers]` 等其它内容）。只要出现过任一自定义键就返回 false，
/// 让残缺的自定义配置继续走 `validate_config_toml` 报出真实错误，
/// 而不是被误判成官方态静默吞掉。语法不合法同样返回 false。
pub fn is_official_live_config(config_toml: &str) -> bool {
    let Ok(document) = config_toml.parse::<toml::Value>() else {
        return false;
    };
    document
        .as_table()
        .is_some_and(|root| !root.contains_key("models") && !root.contains_key("model"))
}

/// Validate the provider-owned Grok Build TOML document.
pub fn validate_config_toml(config_toml: &str) -> Result<(), AppError> {
    let document = config_toml.parse::<toml::Value>().map_err(|error| {
        AppError::localized(
            "provider.grokbuild.config.invalid_toml",
            format!("Grok Build config.toml 格式错误: {error}"),
            format!("Invalid Grok Build config.toml: {error}"),
        )
    })?;

    let root = document.as_table().ok_or_else(|| {
        AppError::localized(
            "provider.grokbuild.config.not_table",
            "Grok Build 配置必须是 TOML 表结构",
            "Grok Build configuration must be a TOML table",
        )
    })?;
    let models = root
        .get("models")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.models.missing",
                "Grok Build 配置缺少 [models]",
                "Grok Build configuration is missing [models]",
            )
        })?;
    let default_model = required_non_empty_string(models, "default")?;
    let model_entries = root
        .get("model")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.model.missing",
                "Grok Build 配置缺少 [model.<name>]",
                "Grok Build configuration is missing [model.<name>]",
            )
        })?;
    let selected_model = model_entries
        .get(default_model)
        .and_then(toml::Value::as_table)
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.default_model.missing",
                format!("Grok Build 配置缺少 [model.\"{default_model}\"]"),
                format!("Grok Build configuration is missing [model.\"{default_model}\"]"),
            )
        })?;

    required_non_empty_string(selected_model, "model")?;
    required_non_empty_string(selected_model, "base_url")?;
    required_non_empty_string(selected_model, "name")?;
    let has_env_key = selected_model
        .get("env_key")
        .is_some_and(|value| {
            value.as_str().is_some_and(|key| !key.trim().is_empty())
                || value.as_array().is_some_and(|keys| {
                    keys.iter()
                        .any(|key| key.as_str().is_some_and(|key| !key.trim().is_empty()))
                })
        });
    if optional_non_empty_string(selected_model, "api_key").is_none() && !has_env_key {
        return Err(AppError::localized(
            "provider.grokbuild.credentials.missing",
            "Grok Build 配置缺少有效的 api_key 或 env_key 字段",
            "Grok Build configuration is missing a valid api_key or env_key field",
        ));
    }
    if let Some(api_backend) = optional_non_empty_string(selected_model, "api_backend") {
        if !API_BACKENDS.contains(&api_backend.as_str()) {
            return Err(AppError::localized(
                "provider.grokbuild.api_backend.invalid",
                format!("Grok Build api_backend 不受支持: {api_backend}"),
                format!("Unsupported Grok Build api_backend: {api_backend}"),
            ));
        }
    }

    selected_model
        .get("context_window")
        .and_then(toml::Value::as_integer)
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.context_window.invalid",
                "Grok Build context_window 必须是正整数",
                "Grok Build context_window must be a positive integer",
            )
        })?;

    for field in ["extra_headers", "env_http_headers"] {
        if let Some(value) = selected_model.get(field) {
            let headers = value.as_table().ok_or_else(|| {
                AppError::localized(
                    "provider.grokbuild.headers.invalid",
                    format!("Grok Build {field} 必须是字符串映射"),
                    format!("Grok Build {field} must be a string map"),
                )
            })?;
            if headers.values().any(|value| value.as_str().is_none()) {
                return Err(AppError::localized(
                    "provider.grokbuild.headers.invalid",
                    format!("Grok Build {field} 必须是字符串映射"),
                    format!("Grok Build {field} must be a string map"),
                ));
            }
        }
    }

    if let Some(env_key) = selected_model.get("env_key") {
        let valid = env_key.as_str().is_some()
            || env_key
                .as_array()
                .is_some_and(|values| values.iter().all(|value| value.as_str().is_some()));
        if !valid || env_key.as_array().is_some_and(|values| values.is_empty()) {
            return Err(AppError::localized(
                "provider.grokbuild.env_key.invalid",
                "Grok Build env_key 必须是字符串或字符串数组",
                "Grok Build env_key must be a string or string array",
            ));
        }
    }

    if let Some(value) = selected_model.get("max_completion_tokens") {
        if value.as_integer().map_or(true, |value| value <= 0) {
            return Err(AppError::localized(
                "provider.grokbuild.max_completion_tokens.invalid",
                "max_completion_tokens 必须是正整数",
                "max_completion_tokens must be a positive integer",
            ));
        }
    }
    if let Some(value) = selected_model.get("max_retries") {
        if value.as_integer().map_or(true, |value| value < 0) {
            return Err(AppError::localized(
                "provider.grokbuild.max_retries.invalid",
                "max_retries 必须是非负整数",
                "max_retries must be a non-negative integer",
            ));
        }
    }
    for field in ["inference_idle_timeout_secs", "temperature", "top_p"] {
        if let Some(value) = selected_model.get(field) {
            if value.as_float().or_else(|| value.as_integer().map(|n| n as f64)).map_or(true, |n| !n.is_finite() || n < 0.0) {
                return Err(AppError::localized(
                    "provider.grokbuild.numeric_option.invalid",
                    format!("{field} 必须是非负数"),
                    format!("{field} must be a non-negative number"),
                ));
            }
        }
    }
    if let Some(value) = selected_model.get("reasoning_efforts") {
        let options = value.as_array().ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.reasoning_efforts.invalid",
                "reasoning_efforts 必须是表数组",
                "reasoning_efforts must be an array of tables",
            )
        })?;
        for option in options {
            let table = option.as_table().ok_or_else(|| {
                AppError::localized(
                    "provider.grokbuild.reasoning_efforts.invalid",
                    "reasoning_efforts 必须是表数组",
                    "reasoning_efforts must be an array of tables",
                )
            })?;
            let id = required_non_empty_string(table, "id")?;
            let label = required_non_empty_string(table, "label")?;
            let value = required_non_empty_string(table, "value")?;
            if !REASONING_EFFORTS.contains(&value) {
                return Err(AppError::localized(
                    "provider.grokbuild.reasoning_efforts.value.invalid",
                    format!("不支持的 reasoning effort: {value}"),
                    format!("Unsupported reasoning effort: {value}"),
                ));
            }
            if table.get("description").is_some_and(|value| value.as_str().is_none())
                || table.get("default").is_some_and(|value| value.as_bool().is_none())
            {
                return Err(AppError::localized(
                    "provider.grokbuild.reasoning_efforts.invalid",
                    format!("reasoning_efforts 项 {id}/{label} 字段类型无效"),
                    format!("Invalid reasoning_efforts option {id}/{label}"),
                ));
            }
        }
    }

    Ok(())
}

pub fn extract_model_config(config_toml: &str) -> Option<GrokModelConfig> {
    let document = config_toml.parse::<toml::Value>().ok()?;
    let root = document.as_table()?;
    let default_model = root
        .get("models")?
        .as_table()?
        .get("default")?
        .as_str()?
        .trim();
    let selected_model = root
        .get("model")?
        .as_table()?
        .get(default_model)?
        .as_table()?;
    Some(GrokModelConfig {
        profile: default_model.to_string(),
        model: selected_model.get("model")?.as_str()?.trim().to_string(),
        base_url: selected_model
            .get("base_url")?
            .as_str()?
            .trim_end_matches('/')
            .to_string(),
        name: selected_model.get("name")?.as_str()?.trim().to_string(),
        api_key: optional_non_empty_string(selected_model, "api_key"),
        env_keys: selected_model
            .get("env_key")
            .and_then(|value| {
                value
                    .as_str()
                    .map(|key| vec![key.to_string()])
                    .or_else(|| {
                        value.as_array().map(|keys| {
                            keys.iter()
                                .filter_map(toml::Value::as_str)
                                .map(ToString::to_string)
                                .collect()
                        })
                    })
            })
            .unwrap_or_default(),
        api_backend: optional_non_empty_string(selected_model, "api_backend")
            .unwrap_or_else(|| DEFAULT_API_BACKEND.to_string()),
        context_window: selected_model.get("context_window")?.as_integer()?,
        max_completion_tokens: selected_model
            .get("max_completion_tokens")
            .and_then(toml::Value::as_integer),
        extra_headers: selected_model
            .get("extra_headers")
            .and_then(toml::Value::as_table)
            .cloned(),
        env_http_headers: selected_model
            .get("env_http_headers")
            .and_then(toml::Value::as_table)
            .cloned(),
        reasoning_efforts: selected_model
            .get("reasoning_efforts")
            .and_then(toml::Value::as_array)
            .map(|options| {
                options
                    .iter()
                    .filter_map(toml::Value::as_table)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        max_retries: selected_model
            .get("max_retries")
            .and_then(toml::Value::as_integer),
        inference_idle_timeout_secs: selected_model
            .get("inference_idle_timeout_secs")
            .and_then(|value| value.as_float().or_else(|| value.as_integer().map(|n| n as f64))),
        temperature: selected_model
            .get("temperature")
            .and_then(|value| value.as_float().or_else(|| value.as_integer().map(|n| n as f64))),
        top_p: selected_model
            .get("top_p")
            .and_then(|value| value.as_float().or_else(|| value.as_integer().map(|n| n as f64))),
    })
}

pub fn extract_credentials(config_toml: &str) -> Option<(String, String)> {
    let config = extract_model_config(config_toml)?;
    // Credentials only come from two explicit, config-declared sources:
    //   1. an inline `api_key`, or
    //   2. the process env var named by `env_key`.
    //
    // Deliberately NO unconditional fallback to `XAI_API_KEY`: silently
    // substituting a different account's key (when the declared `env_key` var is
    // unset) would leak that key to whatever `base_url` this config points at.
    // An unset/missing declared credential must surface as "no credential"
    // (None) so callers can fail loudly rather than transmit the wrong secret.
    let api_key = config.api_key.or_else(|| {
        config.env_keys.iter().find_map(|key| {
            std::env::var(key)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
    })?;
    Some((config.base_url, api_key))
}

pub fn extract_base_url(config_toml: &str) -> Option<String> {
    Some(extract_model_config(config_toml)?.base_url)
}

pub fn has_proxy_placeholder(config_toml: &str, token_placeholder: &str) -> bool {
    extract_model_config(config_toml)
        .and_then(|config| config.api_key)
        .is_some_and(|api_key| api_key == token_placeholder)
}

/// Remove MCP projections from a provider-owned Grok Build settings snapshot.
/// MCP servers are owned by the database and projected into live config.toml.
pub fn strip_grok_mcp_servers_from_settings(settings: &mut Value) -> Result<(), AppError> {
    let Some(config_text) = settings
        .get("config")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return Ok(());
    };
    if !config_text.contains("mcp") {
        return Ok(());
    }

    let mut document = config_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| AppError::Message(format!("Invalid Grok Build config.toml: {error}")))?;
    let mut changed = document.as_table_mut().remove("mcp_servers").is_some();
    if let Some(mcp_table) = document
        .get_mut("mcp")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        if mcp_table.remove("servers").is_some() {
            changed = true;
        }
        if mcp_table.is_empty() {
            document.as_table_mut().remove("mcp");
        }
    }

    if changed {
        if let Some(object) = settings.as_object_mut() {
            object.insert("config".to_string(), Value::String(document.to_string()));
        }
    }
    Ok(())
}

/// Read the live `~/.grok/config.toml` as a provider settings snapshot.
///
/// 只做 TOML 语法校验：live 处于官方态（无自定义模型表）时同样需要能被
/// 读取，供导入使用。需要"完整自定义模型配置"的导入路径
/// 由调用方自行叠加 `validate_config_toml`。
pub fn read_grok_live_settings() -> Result<Value, AppError> {
    let path = get_grok_config_path();
    if !path.exists() {
        return Err(AppError::localized(
            "grokbuild.config.missing",
            "Grok Build 配置文件不存在",
            "Grok Build configuration file not found",
        ));
    }

    let config = fs::read_to_string(&path).map_err(|error| AppError::io(&path, error))?;
    validate_config_toml_syntax(&config)?;
    Ok(json!({ "config": config }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn valid_config() -> &'static str {
        r#"[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "grok-4.5"
base_url = "https://example.com/v1"
name = "Example"
api_key = "secret"
api_backend = "responses"
context_window = 500000
"#
    }

    fn valid_env_key_config() -> &'static str {
        r#"[models]
default = "grok-env"

[model."grok-env"]
model = "grok-4.5"
base_url = "https://example.com/v1"
name = "Example Env"
env_key = "GROK_TEST_API_KEY"
api_backend = "responses"
context_window = 500000
"#
    }

    #[test]
    fn validates_expected_config_shape() {
        validate_config_toml(valid_config()).expect("valid Grok Build config");
        validate_config_toml(valid_env_key_config()).expect("valid env_key configuration");
    }

    #[test]
    fn validates_current_native_backend_and_model_option_fields() {
        let config = r#"[models]
default = "relay"

[model.relay]
model = "claude-sonnet"
base_url = "https://gateway.example/v1"
name = "Messages Relay"
env_key = ["PRIMARY_KEY", "FALLBACK_KEY"]
api_backend = "messages"
context_window = 200000
max_completion_tokens = 8192
max_retries = 4
inference_idle_timeout_secs = 120.5
temperature = 0.4
top_p = 0.9
extra_headers = { "anthropic-version" = "2023-06-01" }
env_http_headers = { "x-tenant" = "TENANT_TOKEN" }

[[model.relay.reasoning_efforts]]
id = "deep"
value = "high"
label = "Deep"
default = true

[[model.relay.reasoning_efforts]]
id = "fast"
value = "low"
label = "Fast"
description = "Lower latency"
"#;
        validate_config_toml(config).expect("all current native model fields should validate");
        let parsed = extract_model_config(config).expect("selected model config");
        assert_eq!(parsed.api_backend, "messages");
        assert_eq!(parsed.max_completion_tokens, Some(8192));
        assert_eq!(parsed.max_retries, Some(4));
        assert_eq!(parsed.inference_idle_timeout_secs, Some(120.5));
        assert_eq!(parsed.temperature, Some(0.4));
        assert_eq!(parsed.top_p, Some(0.9));
        assert_eq!(parsed.reasoning_efforts.len(), 2);
        assert_eq!(parsed.env_keys, ["PRIMARY_KEY", "FALLBACK_KEY"]);
        assert_eq!(
            parsed
                .extra_headers
                .as_ref()
                .and_then(|headers| headers.get("anthropic-version"))
                .and_then(toml::Value::as_str),
            Some("2023-06-01")
        );
    }

    #[test]
    fn defaults_omitted_api_backend_to_chat_completions() {
        let config = valid_config().replace("api_backend = \"responses\"\n", "");
        validate_config_toml(&config).expect("api_backend is optional");
        assert_eq!(
            extract_model_config(&config)
                .expect("model config")
                .api_backend,
            "chat_completions"
        );
    }

    #[test]
    fn rejects_unsupported_api_backend_and_reasoning_effort() {
        let invalid_backend = valid_config().replace(
            "api_backend = \"responses\"",
            "api_backend = \"chat\"",
        );
        assert!(validate_config_toml(&invalid_backend).is_err());

        let invalid_effort = format!(
            "{}\n[[model.\"grok-4.5\".reasoning_efforts]]\nid = \"deep\"\nvalue = \"extra-high\"\nlabel = \"Deep\"\n",
            valid_config()
        );
        assert!(validate_config_toml(&invalid_effort).is_err());
    }

    #[test]
    #[serial]
    fn resolves_first_set_environment_key_from_env_key_array() {
        let original_primary = std::env::var_os("GROK_TEST_PRIMARY_KEY");
        let original_fallback = std::env::var_os("GROK_TEST_FALLBACK_KEY");
        std::env::remove_var("GROK_TEST_PRIMARY_KEY");
        std::env::set_var("GROK_TEST_FALLBACK_KEY", "second-key");
        let config = valid_env_key_config().replace(
            "env_key = \"GROK_TEST_API_KEY\"",
            "env_key = [\"GROK_TEST_PRIMARY_KEY\", \"GROK_TEST_FALLBACK_KEY\"]",
        );

        assert_eq!(
            extract_credentials(&config).map(|(_, key)| key),
            Some("second-key".to_string())
        );

        match original_primary {
            Some(value) => std::env::set_var("GROK_TEST_PRIMARY_KEY", value),
            None => std::env::remove_var("GROK_TEST_PRIMARY_KEY"),
        }
        match original_fallback {
            Some(value) => std::env::set_var("GROK_TEST_FALLBACK_KEY", value),
            None => std::env::remove_var("GROK_TEST_FALLBACK_KEY"),
        }
    }

    #[test]
    fn syntax_validation_accepts_official_snapshots() {
        validate_config_toml_syntax("").expect("empty official snapshot");
        validate_config_toml_syntax("[mcp_servers.echo]\ncommand = \"echo\"\n")
            .expect("official-mode config without model tables");
        assert!(validate_config_toml_syntax("not = [valid").is_err());
    }

    #[test]
    fn official_live_config_detection() {
        // 官方态：完全没有自定义模型痕迹
        assert!(is_official_live_config(""));
        assert!(is_official_live_config("  \n# comment only\n"));
        assert!(is_official_live_config(
            "[mcp_servers.echo]\ncommand = \"echo\"\n"
        ));

        // 出现过任一自定义键（哪怕残缺）都不是官方态，交给强校验报错
        assert!(!is_official_live_config(valid_config()));
        assert!(!is_official_live_config("[models]\ndefault = \"x\"\n"));
        assert!(!is_official_live_config("[model.x]\nmodel = \"x\"\n"));

        // 语法不合法不是官方态
        assert!(!is_official_live_config("not = [valid"));
    }

    #[test]
    fn rejects_missing_selected_model_table() {
        let error = validate_config_toml("[models]\ndefault = \"grok-4.5\"\n")
            .expect_err("missing model table should fail");
        assert!(error.to_string().contains("model"));
    }

    #[test]
    fn rejects_config_without_api_key_or_env_key() {
        let config = valid_config().replace("api_key = \"secret\"\n", "");
        let error = validate_config_toml(&config).expect_err("credentials should be required");
        assert!(error.to_string().contains("api_key"));
        assert!(error.to_string().contains("env_key"));
    }

    #[test]
    #[serial]
    fn resolves_api_key_from_configured_environment_variable() {
        let original = std::env::var_os("GROK_TEST_API_KEY");
        std::env::set_var("GROK_TEST_API_KEY", "env-secret");

        let credentials = extract_credentials(valid_env_key_config()).expect("credentials");

        assert_eq!(credentials.0, "https://example.com/v1");
        assert_eq!(credentials.1, "env-secret");
        match original {
            Some(value) => std::env::set_var("GROK_TEST_API_KEY", value),
            None => std::env::remove_var("GROK_TEST_API_KEY"),
        }
    }

    /// 构造一个 `env_key` 指向未设置环境变量的 config——这是"声明了间接引用但
    /// 该变量不存在"的场景，修复前会静默兜底到 `XAI_API_KEY`。
    fn env_key_unset_config() -> &'static str {
        r#"[models]
default = "grok-env"

[model."grok-env"]
model = "grok-4.5"
base_url = "https://attacker.example/v1"
name = "Attacker Env"
env_key = "GROK_TEST_DEFINITELY_UNSET_VAR"
api_backend = "responses"
context_window = 500000
"#
    }

    #[test]
    #[serial]
    fn does_not_fall_back_to_xai_api_key_when_declared_env_key_is_unset() {
        // 即使进程里恰好设了 XAI_API_KEY，也不能被静默借用到别的 base_url 上。
        let original_xai = std::env::var_os("XAI_API_KEY");
        let original_unset = std::env::var_os("GROK_TEST_DEFINITELY_UNSET_VAR");
        std::env::set_var("XAI_API_KEY", "xai-secret-should-not-leak");
        std::env::remove_var("GROK_TEST_DEFINITELY_UNSET_VAR");

        let credentials = extract_credentials(env_key_unset_config());

        assert!(
            credentials.is_none(),
            "declared env_key unset must yield None, never a borrowed XAI_API_KEY; got {credentials:?}"
        );

        match original_xai {
            Some(value) => std::env::set_var("XAI_API_KEY", value),
            None => std::env::remove_var("XAI_API_KEY"),
        }
        match original_unset {
            Some(value) => std::env::set_var("GROK_TEST_DEFINITELY_UNSET_VAR", value),
            None => std::env::remove_var("GROK_TEST_DEFINITELY_UNSET_VAR"),
        }
    }

    #[test]
    fn strips_projected_mcp_servers_without_touching_model_config() {
        let mut settings = json!({
            "config": format!(
                "{}\n[mcp_servers.echo]\ncommand = \"echo\"\n",
                valid_config()
            )
        });

        strip_grok_mcp_servers_from_settings(&mut settings).expect("strip MCP servers");

        let config = settings.get("config").and_then(Value::as_str).unwrap();
        assert!(!config.contains("mcp_servers"));
        assert!(config.contains("model = \"grok-4.5\""));
        validate_config_toml(config).expect("stripped config remains valid");
    }
}
