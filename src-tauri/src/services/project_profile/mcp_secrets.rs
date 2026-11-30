//! 写入项目文件前的 MCP 凭据检查与 Agent 协议适配。

use crate::app_config::AppType;
use serde_json::{Map, Value};

pub(super) fn project_safe_mcp_spec(spec: &Value, app: &AppType) -> Result<Value, String> {
    let mut spec = spec
        .get("server")
        .filter(|value| value.is_object())
        .unwrap_or(spec)
        .clone();
    let Some(object) = spec.as_object_mut() else {
        return Err("服务器配置不是对象".to_string());
    };

    for key in [
        "enabled",
        "source",
        "id",
        "name",
        "description",
        "tags",
        "homepage",
        "docs",
    ] {
        object.remove(key);
    }

    if app == &AppType::Codex
        && object
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| url.contains("${"))
    {
        return Err("Codex 不会在 URL 中展开 ${变量}；请提供固定 URL 并用 bearer_token_env_var 或 env_http_headers 引用凭据".to_string());
    }
    if let Some(env) = object.get("env") {
        let Some(env) = env.as_object() else {
            return Err("env 必须是对象；为避免凭据泄露，已跳过".to_string());
        };
        let has_private_values = env.iter().any(|(name, value)| match value.as_str() {
            Some(value) if is_secret_name(name) => {
                !(value.is_empty() || app == &AppType::Claude && is_env_reference(value))
            }
            Some(_) => contains_inline_secret(value),
            None => true,
        });
        if has_private_values {
            return Err("环境变量含明文凭据或无效值；Claude 请改用 ${变量名}，Codex 请用 env_vars 转发用户环境变量".to_string());
        }
    }

    for key in ["headers", "http_headers"] {
        if let Some(headers) = object.get(key) {
            let Some(headers) = headers.as_object() else {
                return Err(format!(
                    "{key} 必须是对象；为避免把凭据写入项目文件，已跳过"
                ));
            };
            if headers.iter().any(|(name, value)| match value.as_str() {
                Some(value) if is_secret_name(name) => {
                    !(value.is_empty() || app == &AppType::Claude && is_credential_reference(value))
                }
                Some(_) => contains_inline_secret(value),
                None => true,
            }) {
                return Err("HTTP 请求头含明文凭据或无效值；Claude 可用 Bearer ${TOKEN}，Codex 请用 bearer_token_env_var 或 env_http_headers".to_string());
            }
        }
    }

    if contains_inline_secret(&spec) {
        return Err("包含疑似凭据；为避免写入项目文件，已跳过".to_string());
    }
    if app == &AppType::Codex {
        // The shared library uses Claude's header key; Codex's native key is
        // http_headers. Explicit Codex headers take precedence on duplicate keys.
        if let Some(Value::Object(headers)) = spec
            .as_object_mut()
            .and_then(|object| object.remove("headers"))
        {
            let object = spec.as_object_mut().expect("validated MCP object");
            let native = object
                .entry("http_headers")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(native) = native.as_object_mut() {
                for (key, value) in headers {
                    native.entry(key).or_insert(value);
                }
            }
        }
    }
    Ok(spec)
}

pub(super) fn is_env_reference(value: &str) -> bool {
    let Some(inner) = value
        .strip_prefix("${")
        .and_then(|value| value.strip_suffix('}'))
    else {
        return false;
    };
    is_env_name(inner)
}

fn is_credential_reference(value: &str) -> bool {
    is_env_reference(value)
        || ["Bearer ", "Basic "]
            .iter()
            .any(|prefix| value.strip_prefix(prefix).is_some_and(is_env_reference))
}

fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace('-', "_");
    if name.ends_with("_key") {
        return true;
    }
    [
        "api_key",
        "apikey",
        "access_key",
        "access_token",
        "auth_token",
        "token",
        "password",
        "secret",
        "credential",
        "authorization",
        "auth",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

fn has_sensitive_env_default(text: &str) -> bool {
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find('}') else {
            break;
        };
        if rest[..end]
            .split_once(":-")
            .is_some_and(|(name, fallback)| {
                !fallback.is_empty() && (is_secret_name(name) || url_contains_credentials(fallback))
            })
        {
            return true;
        }
        rest = &rest[end + 1..];
    }
    false
}

fn argument_has_inline_secret(text: &str) -> bool {
    text.split_whitespace().any(|argument| {
        let Some((flag, value)) = argument.split_once('=') else {
            return false;
        };
        // A whole URL is checked as a URL, not as a key=value flag.
        if flag.contains("://") {
            return false;
        }
        if value.contains("://") && url_contains_credentials(value) {
            return true;
        }
        let flag = flag
            .trim_start_matches('-')
            .to_ascii_lowercase()
            .replace('-', "_");
        [
            "api_key",
            "apikey",
            "access_token",
            "auth_token",
            "token",
            "password",
            "secret",
            "auth",
        ]
        .iter()
        .any(|marker| flag.contains(marker))
            && !value.is_empty()
            && !is_env_reference(value)
    })
}

fn contains_inline_secret(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            let key_lower = key.to_ascii_lowercase().replace('-', "_");
            if key_lower == "bearer_token_env_var" {
                return !value.as_str().is_some_and(is_env_name);
            }
            if key_lower == "env_http_headers" {
                return !value.as_object().is_some_and(|headers| {
                    headers
                        .values()
                        .all(|value| value.as_str().is_some_and(is_env_name))
                });
            }
            if key_lower == "url" && url_contains_credentials(value.as_str().unwrap_or_default()) {
                return true;
            }
            let secret_key = is_secret_name(&key_lower);
            if secret_key {
                return match value {
                    Value::String(value) => !value.is_empty() && !is_credential_reference(value),
                    Value::Object(value) => !value.is_empty(),
                    Value::Array(value) => !value.is_empty(),
                    Value::Null => false,
                    _ => true,
                };
            }
            contains_inline_secret(value)
        }),
        Value::Array(items) => {
            items.iter().any(contains_inline_secret)
                || items.windows(2).any(|pair| {
                    let flag = pair[0].as_str().unwrap_or_default().to_ascii_lowercase();
                    let value = pair[1].as_str().unwrap_or_default();
                    ["--api-key", "--token", "--password", "--secret", "--auth"]
                        .iter()
                        .any(|marker| flag.contains(marker))
                        && !value.is_empty()
                        && !is_env_reference(value)
                })
        }
        Value::String(text) => {
            if is_credential_reference(text) {
                return false;
            }
            if url::Url::parse(text).is_ok() && text.contains("://") {
                return url_contains_credentials(text) || has_sensitive_env_default(text);
            }
            let lower = text.to_ascii_lowercase();
            (text.contains("://") && url_contains_credentials(text))
                || has_sensitive_env_default(text)
                || argument_has_inline_secret(text)
                || [
                    "sk-",
                    "ghp_",
                    "gho_",
                    "bearer ",
                    "access_token=",
                    "api_key=",
                ]
                .iter()
                .any(|marker| lower.contains(marker))
        }
        _ => false,
    }
}

fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn url_contains_credentials(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if (!url.username().is_empty() && !is_env_reference(url.username()))
        || url
            .password()
            .is_some_and(|password| !is_env_reference(password))
    {
        return true;
    }
    url.query_pairs().any(|(key, value)| {
        let key = key.to_ascii_lowercase();
        ["token", "key", "secret", "password", "auth", "credential"]
            .iter()
            .any(|marker| key.contains(marker))
            && !value.is_empty()
            && !is_env_reference(&value)
    })
}
