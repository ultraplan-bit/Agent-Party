use crate::config::get_home_dir;
use crate::error::AppError;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// 获取 Gemini 配置目录路径（支持设置覆盖）
pub fn get_gemini_dir() -> PathBuf {
    if let Some(custom) = crate::settings::get_override_dir(&crate::app_config::AppType::Gemini) {
        return custom;
    }

    get_home_dir().join(".gemini")
}

/// 获取 Gemini .env 文件路径
pub fn get_gemini_env_path() -> PathBuf {
    get_gemini_dir().join(".env")
}

/// 解析 .env 文件内容为键值对
///
/// 此函数宽松地解析 .env 文件，跳过无效行。
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();

    for line in content.lines() {
        let line = line.trim();

        // 跳过空行和注释
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // Gemini CLI loads .env with dotenv, which reads `export KEY=VALUE` as `KEY=VALUE`
        let line = line.strip_prefix("export ").unwrap_or(line);

        // 解析 KEY=VALUE
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_string();
            let value = env_value(value).to_string();

            // 验证 key 是否有效（不为空，只包含字母、数字和下划线）
            if !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_') {
                map.insert(key, value);
            }
        }
    }

    map
}

/// The value dotenv reads from the text after `=`: an unquoted value ends at `#`, and a value in
/// `"`, `'` or `` ` `` loses the quotes (a comment may follow it).
///
/// Agent Party writes values back as `KEY=value`, so a quoted value that dotenv would read
/// differently without its quotes stays as written.
fn env_value(raw: &str) -> &str {
    let raw = raw.trim();
    let Some(quote) = raw.chars().next().filter(|c| matches!(c, '"' | '\'' | '`')) else {
        return raw.split('#').next().unwrap_or_default().trim_end();
    };
    let Some((inner, rest)) = raw[1..].split_once(quote) else {
        return raw;
    };
    let rest = rest.trim_start();
    let closed = rest.is_empty() || rest.starts_with('#');
    let needs_quotes = inner.contains('#')
        || inner != inner.trim()
        || inner.starts_with(['"', '\'', '`'])
        // `\"` may be an escaped quote, and dotenv expands `\n` and `\r` in double quotes
        || inner.ends_with('\\')
        || (quote == '"' && (inner.contains("\\n") || inner.contains("\\r")));
    if closed && !needs_quotes {
        inner
    } else {
        raw
    }
}

/// 读取 Gemini .env 文件
pub fn read_gemini_env() -> Result<HashMap<String, String>, AppError> {
    let path = get_gemini_env_path();

    if !path.exists() {
        return Ok(HashMap::new());
    }

    let content = fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;

    Ok(parse_env_file(&content))
}

/// 从 .env 格式转换为 Provider.settings_config (JSON Value)
pub fn env_to_json(env_map: &HashMap<String, String>) -> Value {
    let mut json_map = serde_json::Map::new();

    for (key, value) in env_map {
        json_map.insert(key.clone(), Value::String(value.clone()));
    }

    serde_json::json!({ "env": json_map })
}

/// 从 Provider.settings_config (JSON Value) 提取 .env 格式
pub fn json_to_env(settings: &Value) -> Result<HashMap<String, String>, AppError> {
    let mut env_map = HashMap::new();

    if let Some(env_obj) = settings.get("env").and_then(|v| v.as_object()) {
        for (key, value) in env_obj {
            if let Some(val_str) = value.as_str() {
                env_map.insert(key.clone(), val_str.to_string());
            }
        }
    }

    Ok(env_map)
}

/// 验证 Gemini 配置的基本结构
///
/// 此函数只验证配置的基本格式，不强制要求 GEMINI_API_KEY。
/// 这允许用户先创建供应商配置，稍后再填写 API Key。
///
/// API Key 的验证会在切换供应商时进行（通过 `validate_gemini_settings_strict`）。
pub fn validate_gemini_settings(settings: &Value) -> Result<(), AppError> {
    // 只验证基本结构，不强制要求 GEMINI_API_KEY
    // 如果有 env 字段，验证它是一个对象
    if let Some(env) = settings.get("env") {
        if !env.is_object() {
            return Err(AppError::localized(
                "gemini.validation.invalid_env",
                "Gemini 配置格式错误: env 必须是对象",
                "Gemini config invalid: env must be an object",
            ));
        }
    }

    // 如果有 config 字段，验证它是对象或 null
    if let Some(config) = settings.get("config") {
        if !(config.is_object() || config.is_null()) {
            return Err(AppError::localized(
                "gemini.validation.invalid_config",
                "Gemini 配置格式错误: config 必须是对象",
                "Gemini config invalid: config must be an object",
            ));
        }
    }

    Ok(())
}

/// Validate Gemini CLI native auth and model-alias fields. Kept separate from
/// `validate_gemini_settings` so AGY's private launch configuration follows its
/// existing validation path unchanged.
pub fn validate_gemini_cli_settings(settings: &Value) -> Result<(), AppError> {
    validate_gemini_settings(settings)?;

    if let Some(env) = settings.get("env").and_then(Value::as_object) {
        if env.values().any(|value| !value.is_string()) {
            return Err(AppError::localized(
                "gemini.validation.invalid_env_value",
                "Gemini 环境变量值必须是字符串",
                "Gemini environment variable values must be strings",
            ));
        }
    }

    let Some(config) = settings.get("config").and_then(Value::as_object) else {
        return Ok(());
    };

    if let Some(selected_type) = config
        .get("security")
        .and_then(|security| security.get("auth"))
        .and_then(|auth| auth.get("selectedType"))
    {
        const AUTH_TYPES: &[&str] = &[
            "oauth-personal",
            "gemini-api-key",
            "vertex-ai",
            "cloud-shell",
            "compute-default-credentials",
            "gateway",
        ];
        if !selected_type
            .as_str()
            .is_some_and(|value| AUTH_TYPES.contains(&value))
        {
            return Err(AppError::localized(
                "gemini.validation.invalid_auth_type",
                "Gemini security.auth.selectedType 不受支持",
                "Gemini security.auth.selectedType is unsupported",
            ));
        }
    }

    if let Some(model_configs) = config.get("modelConfigs") {
        let Some(model_configs) = model_configs.as_object() else {
            return Err(AppError::localized(
                "gemini.validation.invalid_model_configs",
                "Gemini modelConfigs 必须是对象",
                "Gemini modelConfigs must be an object",
            ));
        };
        if let Some(aliases) = model_configs.get("customAliases") {
            let Some(aliases) = aliases.as_object() else {
                return Err(AppError::localized(
                    "gemini.validation.invalid_model_aliases",
                    "Gemini modelConfigs.customAliases 必须是对象",
                    "Gemini modelConfigs.customAliases must be an object",
                ));
            };
            for (alias_id, value) in aliases {
                let Some(alias) = value.as_object() else {
                    return Err(AppError::localized(
                        "gemini.validation.invalid_model_alias",
                        format!("Gemini 模型别名 {alias_id} 必须是对象"),
                        format!("Gemini model alias {alias_id} must be an object"),
                    ));
                };
                if alias.get("extends").is_some_and(|value| !value.is_string()) {
                    return Err(AppError::localized(
                        "gemini.validation.invalid_model_alias_extends",
                        format!("Gemini 模型别名 {alias_id} 的 extends 必须是字符串"),
                        format!("Gemini model alias {alias_id} extends must be a string"),
                    ));
                }
                if let Some(model_config) = alias.get("modelConfig") {
                    let Some(model_config) = model_config.as_object() else {
                        return Err(AppError::localized(
                            "gemini.validation.invalid_model_alias_config",
                            format!("Gemini 模型别名 {alias_id} 的 modelConfig 必须是对象"),
                            format!("Gemini model alias {alias_id} modelConfig must be an object"),
                        ));
                    };
                    if model_config
                        .get("model")
                        .is_some_and(|value| !value.is_string())
                    {
                        return Err(AppError::localized(
                            "gemini.validation.invalid_model_alias_model",
                            format!("Gemini 模型别名 {alias_id} 的 modelConfig.model 必须是字符串"),
                            format!(
                                "Gemini model alias {alias_id} modelConfig.model must be a string"
                            ),
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

/// 严格验证 Gemini 配置（要求必需字段）
///
/// 此函数在切换供应商时使用，确保配置包含所有必需的字段。
/// 对于需要 API Key 的供应商（如 PackyCode），会验证 GEMINI_API_KEY 字段。
pub fn validate_gemini_settings_strict(settings: &Value) -> Result<(), AppError> {
    validate_gemini_cli_settings(settings)?;

    let env_map = json_to_env(settings)?;

    // 如果 env 为空，表示使用 OAuth（如 Google 官方），跳过验证
    if env_map.is_empty() {
        return Ok(());
    }

    // 如果 env 不为空，要有凭据：GEMINI_API_KEY，或者 Vertex 的 GOOGLE_API_KEY /
    // GOOGLE_GENAI_USE_VERTEXAI（服务账号凭据走 GOOGLE_APPLICATION_CREDENTIALS 或 ADC）。
    let auth_type = settings
        .pointer("/config/security/auth/selectedType")
        .and_then(Value::as_str);
    if [
        "oauth-personal",
        "vertex-ai",
        "cloud-shell",
        "compute-default-credentials",
        "gateway",
    ]
    .contains(&auth_type.unwrap_or_default())
    {
        return Ok(());
    }

    if ![
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "GOOGLE_GENAI_USE_VERTEXAI",
        "GOOGLE_APPLICATION_CREDENTIALS",
    ]
    .iter()
    .any(|key| env_map.contains_key(*key))
    {
        return Err(AppError::localized(
            "gemini.validation.missing_api_key",
            "Gemini 配置缺少必需字段: GEMINI_API_KEY",
            "Gemini config missing required field: GEMINI_API_KEY",
        ));
    }

    Ok(())
}

/// 获取 Gemini settings.json 文件路径
///
/// 返回路径：`~/.gemini/settings.json`（与 `.env` 文件同级）
pub fn get_gemini_settings_path() -> PathBuf {
    get_gemini_dir().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_current_gemini_cli_auth_vertex_and_model_alias_shapes() {
        let settings = serde_json::json!({
            "env": {
                "GOOGLE_GENAI_USE_VERTEXAI": "true",
                "GOOGLE_CLOUD_PROJECT": "example-project",
                "GOOGLE_CLOUD_LOCATION": "us-central1",
                "GOOGLE_APPLICATION_CREDENTIALS": "/credentials/service-account.json",
            },
            "config": {
                "security": { "auth": { "selectedType": "vertex-ai" } },
                "modelConfigs": {
                    "customAliases": {
                        "gemini-balanced": {
                            "extends": "chat-base",
                            "modelConfig": { "model": "gemini-2.5-pro" }
                        }
                    }
                }
            }
        });
        validate_gemini_cli_settings(&settings).expect("Vertex and alias schema should validate");
        validate_gemini_settings_strict(&settings)
            .expect("Vertex auth may use application default credentials");
    }

    #[test]
    fn gemini_cli_validator_rejects_invalid_auth_and_alias_shapes() {
        let invalid_auth = serde_json::json!({
            "config": { "security": { "auth": { "selectedType": 7 } } }
        });
        assert!(validate_gemini_cli_settings(&invalid_auth).is_err());

        let invalid_alias = serde_json::json!({
            "config": {
                "modelConfigs": { "customAliases": { "bad": { "extends": 4 } } }
            }
        });
        assert!(validate_gemini_cli_settings(&invalid_alias).is_err());
    }

    #[test]
    fn agy_generic_validator_keeps_its_existing_settings_boundary() {
        // AGY continues to use the generic validator, so Gemini CLI-only native
        // controls are not imposed on its private launch config format.
        let agy_private_config = serde_json::json!({
            "config": { "model": { "name": "Gemini 3.8 Flash" } }
        });
        validate_gemini_settings(&agy_private_config).expect("AGY config remains valid");
    }

    #[test]
    fn test_parse_env_file() {
        let content = r#"
# Comment line
GOOGLE_GEMINI_BASE_URL=https://example.com
GEMINI_API_KEY=sk-test123
GEMINI_MODEL=gemini-3.5-flash

# Another comment
"#;

        let map = parse_env_file(content);

        assert_eq!(map.len(), 3);
        assert_eq!(
            map.get("GOOGLE_GEMINI_BASE_URL"),
            Some(&"https://example.com".to_string())
        );
        assert_eq!(map.get("GEMINI_API_KEY"), Some(&"sk-test123".to_string()));
        assert_eq!(
            map.get("GEMINI_MODEL"),
            Some(&"gemini-3.5-flash".to_string())
        );
    }

    #[test]
    fn test_parse_env_file_reads_export_lines() {
        let content = r#"# Gemini CLI
export GEMINI_API_KEY=AIza-user-key
export GEMINI_MODEL=gemini-2.5-pro
"#;

        let map = parse_env_file(content);

        assert_eq!(
            map.get("GEMINI_API_KEY"),
            Some(&"AIza-user-key".to_string())
        );
        assert_eq!(map.get("GEMINI_MODEL"), Some(&"gemini-2.5-pro".to_string()));
    }

    #[test]
    fn test_parse_env_file_strips_quotes_and_inline_comments() {
        let content = r#"GOOGLE_CLOUD_PROJECT="your-project-id"
export GEMINI_API_KEY='AIza-user-key'
GOOGLE_GEMINI_BASE_URL=`https://relay.example`
GEMINI_MODEL=gemini-2.5-pro # default model
GOOGLE_CLOUD_LOCATION="us-central1" # region
GEMINI_SANDBOX=""
"#;

        let map = parse_env_file(content);

        for (key, value) in [
            ("GOOGLE_CLOUD_PROJECT", "your-project-id"),
            ("GEMINI_API_KEY", "AIza-user-key"),
            ("GOOGLE_GEMINI_BASE_URL", "https://relay.example"),
            ("GEMINI_MODEL", "gemini-2.5-pro"),
            ("GOOGLE_CLOUD_LOCATION", "us-central1"),
            ("GEMINI_SANDBOX", ""),
        ] {
            assert_eq!(map.get(key).map(String::as_str), Some(value), "{key}");
        }
    }

    #[test]
    fn test_parse_env_file_keeps_values_that_need_their_quotes() {
        // Values are written back as `KEY=value`, so one that dotenv would read
        // differently without its quotes stays as written.
        for value in [
            r#""a#b""#,
            r#"" padded ""#,
            r#""line\nbreak""#,
            r#""'x'""#,
            r#""a\" # x""#,
            r#""a" b"#,
            r#""unterminated"#,
            "'it''s'",
        ] {
            let map = parse_env_file(&format!("GEMINI_CLI_CUSTOM_HEADERS={value}\n"));
            assert_eq!(
                map.get("GEMINI_CLI_CUSTOM_HEADERS").map(String::as_str),
                Some(value)
            );
        }
    }

    #[test]
    fn test_env_json_conversion() {
        let mut env_map = HashMap::new();
        env_map.insert("GEMINI_API_KEY".to_string(), "test-key".to_string());

        let json = env_to_json(&env_map);
        let converted = json_to_env(&json).unwrap();

        assert_eq!(
            converted.get("GEMINI_API_KEY"),
            Some(&"test-key".to_string())
        );
    }

    #[test]
    fn test_parse_env_file_skips_invalid_lines() {
        let content = "VALID_KEY=value
INVALID LINE
KEY_WITH-DASH=value";

        // 宽松模式：跳过无效行，继续解析
        let lax_result = parse_env_file(content);
        assert_eq!(lax_result.len(), 1); // 只有 VALID_KEY
        assert_eq!(lax_result.get("VALID_KEY"), Some(&"value".to_string()));
    }

    #[test]
    fn test_packycode_settings_structure() {
        // 验证 Packycode settings.json 的结构正确
        let settings_content = serde_json::json!({
            "security": {
                "auth": {
                    "selectedType": "gemini-api-key"
                }
            }
        });

        assert_eq!(
            settings_content["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
    }

    #[test]
    fn test_packycode_settings_merge() {
        // 测试合并逻辑：应该保留其他字段
        let mut existing_settings = serde_json::json!({
            "otherField": "should-be-kept",
            "security": {
                "otherSetting": "also-kept",
                "auth": {
                    "otherAuth": "preserved"
                }
            }
        });

        // 模拟更新 selectedType
        if let Some(obj) = existing_settings.as_object_mut() {
            let security = obj
                .entry("security")
                .or_insert_with(|| serde_json::json!({}));

            if let Some(security_obj) = security.as_object_mut() {
                let auth = security_obj
                    .entry("auth")
                    .or_insert_with(|| serde_json::json!({}));

                if let Some(auth_obj) = auth.as_object_mut() {
                    auth_obj.insert(
                        "selectedType".to_string(),
                        Value::String("gemini-api-key".to_string()),
                    );
                }
            }
        }

        // 验证所有字段都被保留
        assert_eq!(existing_settings["otherField"], "should-be-kept");
        assert_eq!(existing_settings["security"]["otherSetting"], "also-kept");
        assert_eq!(
            existing_settings["security"]["auth"]["otherAuth"],
            "preserved"
        );
        assert_eq!(
            existing_settings["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
    }

    #[test]
    fn test_google_oauth_settings_structure() {
        // 验证 Google OAuth settings.json 的结构正确
        let settings_content = serde_json::json!({
            "security": {
                "auth": {
                    "selectedType": "oauth-personal"
                }
            }
        });

        assert_eq!(
            settings_content["security"]["auth"]["selectedType"],
            "oauth-personal"
        );
    }

    #[test]
    fn test_validate_empty_env_for_oauth() {
        // 测试空 env（Google 官方 OAuth）可以通过基本验证
        let settings = serde_json::json!({
            "env": {}
        });

        assert!(validate_gemini_settings(&settings).is_ok());
        // 严格验证也应该通过（空 env 表示 OAuth）
        assert!(validate_gemini_settings_strict(&settings).is_ok());
    }

    #[test]
    fn test_validate_env_with_api_key() {
        // 测试有 API Key 的配置可以通过验证
        let settings = serde_json::json!({
            "env": {
                "GEMINI_API_KEY": "sk-test123",
                "GEMINI_MODEL": "gemini-3.5-flash"
            }
        });

        assert!(validate_gemini_settings(&settings).is_ok());
        assert!(validate_gemini_settings_strict(&settings).is_ok());
    }

    #[test]
    fn test_validate_env_without_api_key_relaxed() {
        // 测试缺少 API Key 的非空配置在基本验证中可以通过（用户稍后填写）
        let settings = serde_json::json!({
            "env": {
                "GEMINI_MODEL": "gemini-3.5-flash"
            }
        });

        // 基本验证应该通过（允许稍后填写 API Key）
        assert!(validate_gemini_settings(&settings).is_ok());
        // 严格验证应该失败（切换时要求完整配置）
        assert!(validate_gemini_settings_strict(&settings).is_err());
    }

    #[test]
    fn test_validate_invalid_env_type() {
        // 测试 env 不是对象时会失败
        let settings = serde_json::json!({
            "env": "invalid_string"
        });

        assert!(validate_gemini_settings(&settings).is_err());
    }
}
