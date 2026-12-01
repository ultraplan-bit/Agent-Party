//! Kimi device identity, HTTP requests and OAuth/model response decoding.

use std::{fs, path::Path, time::Duration};

use serde_json::{json, Map, Value};

use super::{Endpoints, PROVIDER_ID};
use crate::config::atomic_write_private;

pub(super) fn network_error(context: &str, endpoint: &str, error: reqwest::Error) -> String {
    format!(
        "{context} ({}): {}",
        crate::proxy::http_client::mask_url(endpoint),
        crate::proxy::error::describe_reqwest_error(error)
    )
}

pub(super) fn device_id(home: &Path) -> Result<String, String> {
    let path = home.join("device_id");
    match fs::read_to_string(&path) {
        Ok(id) if !id.trim().is_empty() => Ok(id.trim().to_string()),
        Ok(_) => create_device_id(&path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => create_device_id(&path),
        Err(e) => Err(format!("Cannot read Kimi device identity: {e}")),
    }
}

fn create_device_id(path: &Path) -> Result<String, String> {
    let id = uuid::Uuid::new_v4().to_string();
    atomic_write_private(path, id.as_bytes()).map_err(|e| e.to_string())?;
    Ok(id)
}

pub(super) fn request(
    endpoints: &Endpoints,
    path: &str,
    device_id: &str,
) -> reqwest::RequestBuilder {
    identify(
        crate::proxy::http_client::get().post(format!("{}{path}", endpoints.oauth_host)),
        device_id,
    )
}

pub(super) fn identify(
    request: reqwest::RequestBuilder,
    device_id: &str,
) -> reqwest::RequestBuilder {
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Unknown".into());
    let hostname: String = hostname
        .chars()
        .filter(char::is_ascii)
        .filter(|c| !c.is_ascii_control())
        .take(128)
        .collect();
    request
        .timeout(Duration::from_secs(30))
        .header("Accept", "application/json")
        .header(
            "User-Agent",
            concat!("agent-party/", env!("CARGO_PKG_VERSION")),
        )
        .header("X-Msh-Platform", "kimi_code_cli")
        .header("X-Msh-Version", env!("CARGO_PKG_VERSION"))
        .header("X-Msh-Device-Id", device_id)
        .header(
            "X-Msh-Device-Name",
            if hostname.is_empty() {
                "Unknown"
            } else {
                &hostname
            },
        )
        .header(
            "X-Msh-Device-Model",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        )
        .header("X-Msh-Os-Version", std::env::consts::OS)
}

pub(super) async fn response_json(response: reqwest::Response) -> Result<(u16, Value), String> {
    let status = response.status().as_u16();
    let payload = response
        .json::<Value>()
        .await
        .map_err(|_| format!("Unexpected Kimi response (HTTP {status})"))?;
    Ok((status, payload))
}

pub(super) fn required_string<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Kimi response missing {key}"))
}

pub(super) fn seconds(payload: &Value, key: &str, fallback: Option<u64>) -> Result<u64, String> {
    payload[key]
        .as_u64()
        .or_else(|| payload[key].as_str()?.parse().ok())
        .or(fallback)
        .filter(|n| *n > 0 && *n <= 31_536_000)
        .ok_or_else(|| format!("Kimi response has invalid {key}"))
}

pub(super) fn parse_credential(payload: &Value) -> Result<Value, String> {
    let access = required_string(payload, "access_token")?;
    let refresh = required_string(payload, "refresh_token")?;
    let expires = seconds(payload, "expires_in", None)?;
    Ok(json!({
        "access_token": access, "refresh_token": refresh,
        "expires_at": chrono::Utc::now().timestamp() + expires as i64,
        "expires_in": expires, "token_type": payload["token_type"].as_str().unwrap_or("Bearer"),
        "scope": payload["scope"].as_str().unwrap_or("")
    }))
}

pub(super) fn parse_models(payload: &Value) -> Result<Map<String, Value>, String> {
    let data = payload["data"]
        .as_array()
        .filter(|models| !models.is_empty())
        .ok_or("No models available for Kimi Code")?;
    let mut models = Map::new();
    for model in data {
        let id = required_string(model, "id")?;
        let context = model["limit"]["context"]
            .as_u64()
            .or_else(|| model["limit"]["context"].as_str()?.parse().ok())
            .filter(|n| *n > 0 && *n <= i64::MAX as u64)
            .ok_or_else(|| format!("Kimi model '{id}' has no valid context length"))?;
        let mut capabilities = Vec::new();
        if model["supports_tool_use"] != false {
            capabilities.push("tool_use");
        }
        for (modality, capability) in [
            ("image", "image_in"),
            ("video", "video_in"),
            ("audio", "audio_in"),
        ] {
            if model["modalities"]["input"]
                .as_array()
                .is_some_and(|inputs| inputs.iter().any(|v| v == modality))
            {
                capabilities.push(capability);
            }
        }
        let thinking = model["reasoning"]["type"].as_str();
        if matches!(thinking, Some("only" | "both")) {
            capabilities.push("thinking");
        }
        if thinking == Some("only") {
            capabilities.push("always_thinking");
        }
        if model["tools"]["dynamic_load"] == true {
            capabilities.push("dynamically_loaded_tools");
        }
        let mut alias = json!({"provider": PROVIDER_ID, "model": id, "max_context_size": context, "capabilities": capabilities});
        if let Some(name) = model["display_name"].as_str() {
            alias["display_name"] = json!(name);
        }
        let protocol = match model["protocol"].as_str() {
            Some("response") => Some("openai_responses"),
            Some("anthropic") => Some("anthropic"),
            _ => None,
        };
        if let Some(protocol) = protocol {
            alias["protocol"] = json!(protocol);
            if protocol == "anthropic" {
                alias["beta_api"] = json!(true);
                if matches!(thinking, Some("only" | "both")) {
                    alias["adaptive_thinking"] = json!(true);
                }
            }
        }
        if let Some(efforts) = model["reasoning"]["effort"]["valid"].as_array() {
            let efforts: Vec<&str> = efforts
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .collect();
            if !efforts.is_empty() {
                if let Some(default) = model["reasoning"]["effort"]["default"]
                    .as_str()
                    .filter(|s| efforts.contains(s))
                {
                    alias["default_effort"] = json!(default);
                }
                alias["support_efforts"] = json!(efforts);
            }
        }
        models.insert(format!("kimi-code/{id}"), alias);
    }
    Ok(models)
}
