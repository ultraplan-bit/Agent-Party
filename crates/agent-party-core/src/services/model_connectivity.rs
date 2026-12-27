//! 模型连通性测试服务（真实请求）
//!
//! 显式手动触发的真实模型请求探测，用于验证：
//! - API Key 鉴权是否有效
//! - 目标模型名是否可用
//! - 协议格式与请求头/请求体预设是否被上游网关放行
//!
//! ## 设计原则
//! - 绝不触碰故障转移熔断器：熔断器仅由真实代理流量驱动。
//! - 所有响应错误体在返回前端前都经过密钥脱敏（`redact_known_secrets_strict`）。
//! - 通过预设（`standard` / `claude_code` / `codex_cli` / `gemini_cli`）提供贴近真实客户端的
//!   请求头与最小请求体模板，降低用户心智负担，同时允许自由修改测试模型与测试内容。

use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_ENCODING, AUTHORIZATION, CONTENT_ENCODING,
    CONTENT_TYPE, USER_AGENT,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::time::{Duration, Instant};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::providers::{
    codex_provider_uses_anthropic, get_claude_api_format, is_codex_official_provider,
    ClaudeAdapter, CodexAdapter, GeminiAdapter, ProviderAdapter,
};

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MIN_TIMEOUT_SECS: u64 = 5;
const MAX_TIMEOUT_SECS: u64 = 60;
const DEFAULT_PROMPT: &str = "Reply with OK.";
const DEFAULT_TEST_MAX_TOKENS: u32 = 128;
const MAX_REPLY_PREVIEW_CHARS: usize = 160;
const MAX_ERROR_BODY_CHARS: usize = 512;
const MAX_STREAM_BYTES: usize = 64 * 1024;
const MAX_DECOMPRESSED_BYTES: usize = 128 * 1024;

const CLAUDE_CODE_UA: &str = "claude-cli/2.1.161 (external, cli)";
const CLAUDE_CODE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const CLAUDE_CODE_BETA: &str = "claude-code-20250219,interleaved-thinking-2025-05-14";

const CODEX_CLI_UA: &str = "codex_cli_rs/0.153.4";
const CODEX_CLI_ORIGINATOR: &str = "codex_cli_rs";
const CODEX_CLI_INSTRUCTIONS: &str = "You are a helpful coding assistant.";

const GEMINI_CLI_UA: &str = "GeminiCLI/0.1.0";
const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";

const BLOCKED_EXTRA_HEADERS: &[&str] = &[
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "upgrade",
    "te",
    "trailer",
    "proxy-authorization",
    "proxy-authenticate",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelConnectivityProtocol {
    Anthropic,
    OpenAiChat,
    OpenAiResponses,
    Gemini,
}

impl ModelConnectivityProtocol {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anthropic" | "anthropic_messages" => Ok(Self::Anthropic),
            "openai_chat" | "openai-chat" | "openai_completions" | "chat" => Ok(Self::OpenAiChat),
            "openai_responses" | "openai-responses" | "responses" => Ok(Self::OpenAiResponses),
            "gemini" | "gemini_native" | "google-generative-ai" => Ok(Self::Gemini),
            other => Err(AppError::InvalidInput(format!(
                "Unsupported model test protocol: '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAiChat => "openai_chat",
            Self::OpenAiResponses => "openai_responses",
            Self::Gemini => "gemini",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelConnectivityPreset {
    Standard,
    ClaudeCode,
    CodexCli,
    GeminiCli,
}

impl ModelConnectivityPreset {
    pub fn parse(raw: Option<&str>) -> Result<Self, AppError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("standard") => Ok(Self::Standard),
            Some("claude_code") => Ok(Self::ClaudeCode),
            Some("codex_cli") => Ok(Self::CodexCli),
            Some("gemini_cli") => Ok(Self::GeminiCli),
            Some(other) => Err(AppError::InvalidInput(format!(
                "Unsupported model test preset: '{other}'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::ClaudeCode => "claude_code",
            Self::CodexCli => "codex_cli",
            Self::GeminiCli => "gemini_cli",
        }
    }
}

/// 真实模型连通性测试请求（支持表单未保存草稿与已保存供应商）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConnectivityTestRequest {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    #[serde(default)]
    pub auth_scheme: Option<String>,
    #[serde(default)]
    pub is_full_url: Option<bool>,
    pub model: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub custom_user_agent: Option<String>,
    #[serde(default)]
    pub extra_headers: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extra_body: Option<Value>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// 真实模型连通性测试结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConnectivityTestResult {
    pub success: bool,
    pub http_status: Option<u16>,
    pub ttfb_ms: Option<u64>,
    pub total_ms: u64,
    pub endpoint_url: String,
    pub protocol: String,
    pub preset: String,
    pub model: String,
    pub reply_preview: Option<String>,
    pub error_message: Option<String>,
    pub tested_at: i64,
}

pub struct ModelConnectivityService;

impl ModelConnectivityService {
    /// 执行一次真实模型连通性测试。
    pub async fn run_test(
        req: ModelConnectivityTestRequest,
    ) -> Result<ModelConnectivityTestResult, AppError> {
        let protocol = ModelConnectivityProtocol::parse(&req.protocol)?;
        let preset = ModelConnectivityPreset::parse(req.preset.as_deref())?;
        let model = req.model.trim().to_string();
        if model.is_empty() {
            return Err(AppError::localized(
                "model_test_model_required",
                "请先填写要测试的模型名称",
                "Please specify a model name to test",
            ));
        }
        let api_key = req.api_key.trim().to_string();
        let has_extra_auth = req.extra_headers.as_ref().is_some_and(|h| {
            h.keys().any(|k| {
                k.eq_ignore_ascii_case("authorization")
                    || k.eq_ignore_ascii_case("x-api-key")
                    || k.eq_ignore_ascii_case("x-goog-api-key")
            })
        });
        if api_key.is_empty() && !has_extra_auth {
            return Err(AppError::localized(
                "model_test_api_key_required",
                "请先填写 API Key 再进行模型测试",
                "Please enter an API Key before running a model test",
            ));
        }

        let prompt = req
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_PROMPT)
            .to_string();

        let endpoint_url = build_endpoint_url(
            protocol,
            &req.base_url,
            &model,
            req.is_full_url.unwrap_or(false),
        )?;

        let headers = build_request_headers(
            protocol,
            preset,
            &api_key,
            req.auth_scheme.as_deref(),
            req.custom_user_agent.as_deref(),
            req.extra_headers.as_ref(),
        )?;

        let mut body = build_request_body(protocol, preset, &model, &prompt);
        if let Some(extra_body) = req.extra_body.as_ref() {
            merge_json_value(&mut body, extra_body);
        }

        let mut known_secrets = Vec::new();
        if !api_key.is_empty() {
            known_secrets.push(api_key.clone());
        }
        if let Some(extra) = req.extra_headers.as_ref() {
            known_secrets.extend(extra.values().filter(|v| !v.trim().is_empty()).cloned());
        }

        let timeout_secs = req
            .timeout_secs
            .unwrap_or(DEFAULT_TIMEOUT_SECS)
            .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);
        let deadline = Duration::from_secs(timeout_secs);
        let has_extra_body = req
            .extra_body
            .as_ref()
            .and_then(Value::as_object)
            .is_some_and(|obj| !obj.is_empty());

        let first = Self::execute_once(
            &endpoint_url,
            &headers,
            &body,
            protocol,
            preset,
            &model,
            deadline,
            &known_secrets,
        )
        .await;

        // 部分上游对默认探测参数有兼容性差异（如 OpenAI 推理模型拒收 max_tokens 要求
        // max_completion_tokens、Codex Responses 拒收 max_output_tokens/store 或网关禁用 stream）。
        // 仅在 HTTP 400 且未显式提供 extra_body 时自动调整一次参数重试。
        if !first.success && first.http_status == Some(400) && !has_extra_body {
            if let Some((retry_url, retry_body)) = build_compatibility_retry(
                protocol,
                &endpoint_url,
                &body,
                first.error_message.as_deref().unwrap_or(""),
            ) {
                let retry_result = Self::execute_once(
                    &retry_url,
                    &headers,
                    &retry_body,
                    protocol,
                    preset,
                    &model,
                    deadline,
                    &known_secrets,
                )
                .await;
                if retry_result.success || retry_result.http_status != Some(400) {
                    return Ok(retry_result);
                }
            }
        }

        Ok(first)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_once(
        endpoint_url: &str,
        headers: &HeaderMap,
        body: &Value,
        protocol: ModelConnectivityProtocol,
        preset: ModelConnectivityPreset,
        model: &str,
        deadline: Duration,
        known_secrets: &[String],
    ) -> ModelConnectivityTestResult {
        let client = crate::proxy::http_client::get_for_url(endpoint_url);
        let started = Instant::now();
        let tested_at = chrono::Utc::now().timestamp();
        let display_url = crate::url_for_log_with_secrets(endpoint_url, known_secrets).to_string();

        let response = match client
            .post(endpoint_url)
            .headers(headers.clone())
            .json(body)
            .timeout(deadline)
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(err) => {
                let total_ms = started.elapsed().as_millis() as u64;
                let msg = map_request_error(err, known_secrets);
                return ModelConnectivityTestResult {
                    success: false,
                    http_status: None,
                    ttfb_ms: None,
                    total_ms,
                    endpoint_url: display_url,
                    protocol: protocol.as_str().to_string(),
                    preset: preset.as_str().to_string(),
                    model: model.to_string(),
                    reply_preview: None,
                    error_message: Some(msg),
                    tested_at,
                };
            }
        };

        let ttfb_ms = started.elapsed().as_millis() as u64;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let content_encoding = response
            .headers()
            .get(CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        if !response.status().is_success() {
            let remaining = deadline.saturating_sub(started.elapsed());
            let raw_bytes = read_bounded_bytes(response, remaining, 16 * 1024).await;
            let raw_body = decode_response_text(&raw_bytes, &content_encoding);
            let error_message = extract_error_summary(&raw_body, status, known_secrets);
            return ModelConnectivityTestResult {
                success: false,
                http_status: Some(status),
                ttfb_ms: Some(ttfb_ms),
                total_ms: started.elapsed().as_millis() as u64,
                endpoint_url: display_url,
                protocol: protocol.as_str().to_string(),
                preset: preset.as_str().to_string(),
                model: model.to_string(),
                reply_preview: None,
                error_message: Some(error_message),
                tested_at,
            };
        }

        let outcome = read_success_response(
            response,
            protocol,
            &content_type,
            &content_encoding,
            started,
            deadline,
            known_secrets,
        )
        .await;
        let total_ms = started.elapsed().as_millis() as u64;

        match outcome {
            Ok(reply_preview) => ModelConnectivityTestResult {
                success: true,
                http_status: Some(status),
                ttfb_ms: Some(ttfb_ms),
                total_ms,
                endpoint_url: display_url,
                protocol: protocol.as_str().to_string(),
                preset: preset.as_str().to_string(),
                model: model.to_string(),
                reply_preview: reply_preview.filter(|s| !s.trim().is_empty()),
                error_message: None,
                tested_at,
            },
            Err(err_msg) => ModelConnectivityTestResult {
                success: false,
                http_status: Some(status),
                ttfb_ms: Some(ttfb_ms),
                total_ms,
                endpoint_url: display_url,
                protocol: protocol.as_str().to_string(),
                preset: preset.as_str().to_string(),
                model: model.to_string(),
                reply_preview: None,
                error_message: Some(err_msg),
                tested_at,
            },
        }
    }

    /// 从已保存的供应商解析默认连接、协议与模型，构建模型连通性测试请求。
    pub fn resolve_provider_request(
        app_type: &AppType,
        provider: &Provider,
        model_override: Option<String>,
        preset: Option<String>,
        prompt: Option<String>,
    ) -> Result<ModelConnectivityTestRequest, AppError> {
        if is_official_provider_for_test(app_type, provider) {
            return Err(AppError::localized(
                "model_test_official_unsupported",
                "官方登录供应商不提供静态 API Key 模型测试",
                "Official login providers do not support static API Key model testing",
            ));
        }

        let (protocol, base_url, api_key, auth_scheme, default_model) =
            extract_provider_connection(app_type, provider)?;

        let model = model_override
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .or(default_model)
            .unwrap_or_default();

        let meta = provider.meta.as_ref();
        let is_full_url = meta.and_then(|m| m.is_full_url);
        let custom_user_agent = meta.and_then(|m| m.custom_user_agent.clone());
        let mut merged_headers = extract_native_provider_headers(app_type, provider);
        let extra_body = match meta.and_then(|m| m.local_proxy_request_overrides.as_ref()) {
            Some(overrides) if !overrides.is_empty() => {
                for (k, v) in &overrides.headers {
                    merged_headers.insert(k.clone(), v.clone());
                }
                overrides.body.clone()
            }
            _ => None,
        };
        let extra_headers = (!merged_headers.is_empty()).then_some(merged_headers);

        Ok(ModelConnectivityTestRequest {
            protocol: protocol.as_str().to_string(),
            base_url,
            api_key,
            auth_scheme,
            is_full_url,
            model,
            preset,
            prompt,
            custom_user_agent,
            extra_headers,
            extra_body,
            timeout_secs: None,
        })
    }
}

fn is_official_provider_for_test(app_type: &AppType, provider: &Provider) -> bool {
    if provider.has_official_category() {
        return true;
    }
    match app_type {
        AppType::Codex => is_codex_official_provider(provider),
        AppType::GrokBuild => crate::services::provider::grok_direct::is_official(provider),
        AppType::Agy => crate::services::provider::agy_direct::is_official(provider),
        AppType::Copilot => crate::services::provider::copilot_direct::is_official(provider),
        AppType::Kimi => crate::kimi_config::is_official_provider(&provider.settings_config),
        AppType::WorkBuddy => crate::workbuddy_config::is_official_provider(provider),
        _ => false,
    }
}

fn extract_string_header_map(value: Option<&Value>) -> HashMap<String, String> {
    let Some(obj) = value.and_then(Value::as_object) else {
        return HashMap::new();
    };
    obj.iter()
        .filter_map(|(k, v)| {
            let key = k.trim();
            let val = v.as_str()?.trim();
            (!key.is_empty() && !val.is_empty()).then(|| (key.to_string(), val.to_string()))
        })
        .collect()
}

fn extract_native_provider_headers(
    app_type: &AppType,
    provider: &Provider,
) -> HashMap<String, String> {
    let settings = &provider.settings_config;
    match app_type {
        AppType::OpenCode => {
            let mut out = extract_string_header_map(settings.pointer("/options/headers"));
            for (k, v) in extract_string_header_map(settings.pointer("/settings/headers")) {
                out.insert(k, v);
            }
            out
        }
        AppType::Mcode | AppType::Dsh => {
            extract_string_header_map(settings.pointer("/options/headers"))
        }
        AppType::Pi | AppType::Omp => extract_string_header_map(settings.get("headers")),
        AppType::Kimi => extract_string_header_map(settings.pointer("/provider/custom_headers")),
        AppType::Copilot => extract_string_header_map(settings.pointer("/provider/headers")),
        _ => HashMap::new(),
    }
}

type ExtractedProviderConnection = (
    ModelConnectivityProtocol,
    String,
    String,
    Option<String>,
    Option<String>,
);

fn extract_provider_connection(
    app_type: &AppType,
    provider: &Provider,
) -> Result<ExtractedProviderConnection, AppError> {
    let settings = &provider.settings_config;
    match app_type {
        AppType::Claude | AppType::ClaudeDesktop => {
            let adapter = ClaudeAdapter::new();
            let base_url = adapter
                .extract_base_url(provider)
                .map_err(|e| AppError::Message(format!("Failed to extract base_url: {e}")))?;
            let (_, api_key) = provider.resolve_usage_credentials(app_type);
            let format = get_claude_api_format(provider);
            let protocol = ModelConnectivityProtocol::parse(format)?;
            let auth_scheme = if protocol == ModelConnectivityProtocol::Anthropic {
                if provider.claude_uses_api_key_field() {
                    Some("api_key".to_string())
                } else {
                    let env = settings.get("env");
                    let has_auth_token = env
                        .and_then(|e| e.get("ANTHROPIC_AUTH_TOKEN"))
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    let has_api_key = env
                        .and_then(|e| e.get("ANTHROPIC_API_KEY"))
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    if has_api_key && !has_auth_token {
                        Some("api_key".to_string())
                    } else {
                        Some("bearer".to_string())
                    }
                }
            } else if protocol == ModelConnectivityProtocol::Gemini {
                Some("google_api_key".to_string())
            } else {
                Some("bearer".to_string())
            };
            let env = settings.get("env");
            let model = [
                "ANTHROPIC_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "ANTHROPIC_DEFAULT_FABLE_MODEL",
            ]
            .into_iter()
            .find_map(|key| {
                env.and_then(|e| e.get(key))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .or_else(|| {
                provider
                    .meta
                    .as_ref()
                    .and_then(|m| m.stack_models.as_ref())
                    .and_then(|rows| rows.first())
                    .map(|row| row.model.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Codex => {
            let adapter = CodexAdapter::new();
            let base_url = adapter
                .extract_base_url(provider)
                .map_err(|e| AppError::Message(format!("Failed to extract base_url: {e}")))?;
            let (_, api_key) = provider.resolve_usage_credentials(app_type);
            let config_text = settings.get("config").and_then(Value::as_str).unwrap_or("");
            let protocol = if codex_provider_uses_anthropic(provider) {
                ModelConnectivityProtocol::Anthropic
            } else if provider
                .meta
                .as_ref()
                .and_then(|m| m.api_format.as_deref())
                .is_some_and(crate::codex_config::is_chat_wire_api)
                || extract_toml_wire_api(config_text)
                    .as_deref()
                    .is_some_and(crate::codex_config::is_chat_wire_api)
            {
                ModelConnectivityProtocol::OpenAiChat
            } else {
                ModelConnectivityProtocol::OpenAiResponses
            };
            let auth_scheme = if protocol == ModelConnectivityProtocol::Anthropic
                && provider.claude_uses_api_key_field()
            {
                Some("api_key".to_string())
            } else {
                Some("bearer".to_string())
            };
            let model = extract_toml_model(config_text);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Gemini | AppType::Agy => {
            let base_url = GeminiAdapter::new()
                .extract_base_url(provider)
                .ok()
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_GEMINI_BASE_URL.to_string());
            let (_, api_key) = provider.resolve_usage_credentials(app_type);
            let auth_scheme = if api_key.starts_with("ya29.") {
                Some("bearer".to_string())
            } else {
                Some("google_api_key".to_string())
            };
            let model = settings
                .pointer("/env/GEMINI_MODEL")
                .or_else(|| settings.pointer("/config/model/name"))
                .or_else(|| settings.pointer("/config/model"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Ok((
                ModelConnectivityProtocol::Gemini,
                base_url,
                api_key,
                auth_scheme,
                model,
            ))
        }
        AppType::OpenCode => {
            let (mut base_url, mut api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                base_url = settings
                    .pointer("/settings/baseURL")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
            if api_key.is_empty() {
                api_key = settings
                    .pointer("/settings/apiKey")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
            let pkg = settings
                .get("package")
                .or_else(|| settings.get("npm"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let (protocol, fallback_url) = if pkg.contains("anthropic") {
                (
                    ModelConnectivityProtocol::Anthropic,
                    "https://api.anthropic.com",
                )
            } else if pkg.contains("google") {
                (ModelConnectivityProtocol::Gemini, DEFAULT_GEMINI_BASE_URL)
            } else if pkg.contains("responses") {
                (
                    ModelConnectivityProtocol::OpenAiResponses,
                    "https://api.openai.com/v1",
                )
            } else {
                (
                    ModelConnectivityProtocol::OpenAiChat,
                    "https://api.openai.com/v1",
                )
            };
            if base_url.is_empty() && !pkg.contains("compatible") {
                base_url = fallback_url.to_string();
            }
            let model = settings
                .get("models")
                .and_then(Value::as_object)
                .and_then(|models| {
                    models.iter().next().map(|(k, v)| {
                        v.get("modelID")
                            .and_then(Value::as_str)
                            .unwrap_or(k)
                            .to_string()
                    })
                });
            let auth_scheme = match protocol {
                ModelConnectivityProtocol::Anthropic => Some("api_key".to_string()),
                ModelConnectivityProtocol::Gemini => Some("google_api_key".to_string()),
                _ => Some("bearer".to_string()),
            };
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::OpenClaw => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            let api = settings.get("api").and_then(Value::as_str).unwrap_or("");
            let protocol = infer_protocol_from_api_hint(api);
            let model = settings
                .get("models")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|m| m.get("id").and_then(Value::as_str))
                .map(str::to_string);
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Hermes => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            let api_mode = settings
                .get("api_mode")
                .and_then(Value::as_str)
                .unwrap_or("");
            let protocol = infer_protocol_from_api_hint(api_mode);
            let model = settings
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    settings
                        .get("models")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|m| m.get("id").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                });
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Pi | AppType::Omp => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            let api = settings.get("api").and_then(Value::as_str).unwrap_or("");
            let protocol = infer_protocol_from_api_hint(api);
            let model = settings
                .get("models")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|m| m.get("id").and_then(Value::as_str))
                .map(str::to_string);
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::GrokBuild => {
            let config_text = settings.get("config").and_then(Value::as_str).unwrap_or("");
            let parsed = crate::grok_config::extract_model_config(config_text);
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            let base_url = if !base_url.is_empty() {
                base_url
            } else {
                parsed
                    .as_ref()
                    .map(|c| c.base_url.clone())
                    .unwrap_or_default()
            };
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该 Grok Build 供应商配置中提取请求地址",
                    "Could not extract base URL from Grok Build provider settings",
                ));
            }
            let api_format = parsed
                .as_ref()
                .map(|config| config.api_backend.as_str())
                .or_else(|| provider.meta.as_ref().and_then(|m| m.api_format.as_deref()))
                .unwrap_or(crate::grok_config::DEFAULT_API_BACKEND);
            let protocol = if api_format.eq_ignore_ascii_case("messages")
                || api_format.eq_ignore_ascii_case("anthropic")
            {
                ModelConnectivityProtocol::Anthropic
            } else if api_format.eq_ignore_ascii_case("chat_completions")
                || crate::codex_config::is_chat_wire_api(api_format)
            {
                ModelConnectivityProtocol::OpenAiChat
            } else {
                ModelConnectivityProtocol::OpenAiResponses
            };
            let auth_scheme = if protocol == ModelConnectivityProtocol::Anthropic
                && provider.claude_uses_api_key_field()
            {
                Some("api_key".to_string())
            } else {
                Some("bearer".to_string())
            };
            let model = parsed.map(|c| c.model).filter(|m| !m.trim().is_empty());
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Kimi => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该供应商配置中提取请求地址",
                    "Could not extract base URL from provider settings",
                ));
            }
            let provider_type = settings
                .pointer("/provider/type")
                .and_then(Value::as_str)
                .unwrap_or("");
            let protocol = infer_protocol_from_api_hint(provider_type);
            let model = settings
                .get("models")
                .and_then(Value::as_object)
                .and_then(|models| {
                    models.iter().next().map(|(k, v)| {
                        v.get("model")
                            .and_then(Value::as_str)
                            .unwrap_or(k)
                            .trim()
                            .to_string()
                    })
                })
                .filter(|s| !s.is_empty());
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Mcode | AppType::Dsh => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该供应商配置中提取请求地址",
                    "Could not extract base URL from provider settings",
                ));
            }
            let api = settings.get("api").and_then(Value::as_str).unwrap_or("");
            let protocol = infer_protocol_from_api_hint(api);
            let model = settings
                .get("models")
                .and_then(Value::as_object)
                .and_then(|models| {
                    models.iter().next().map(|(k, v)| {
                        v.get("id")
                            .and_then(Value::as_str)
                            .unwrap_or(k)
                            .trim()
                            .to_string()
                    })
                })
                .filter(|s| !s.is_empty());
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::Copilot => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该供应商配置中提取请求地址",
                    "Could not extract base URL from provider settings",
                ));
            }
            let wire_api = settings
                .pointer("/provider/wireApi")
                .and_then(Value::as_str)
                .unwrap_or("");
            let kind = settings
                .pointer("/provider/type")
                .and_then(Value::as_str)
                .unwrap_or("");
            let protocol = if kind.eq_ignore_ascii_case("anthropic") {
                ModelConnectivityProtocol::Anthropic
            } else if wire_api.eq_ignore_ascii_case("responses") {
                ModelConnectivityProtocol::OpenAiResponses
            } else {
                infer_protocol_from_api_hint(kind)
            };
            let model = settings
                .pointer("/models/0/id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let auth_scheme = default_auth_scheme(protocol);
            Ok((protocol, base_url, api_key, auth_scheme, model))
        }
        AppType::WorkBuddy => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该供应商配置中提取请求地址",
                    "Could not extract base URL from provider settings",
                ));
            }
            let model = settings
                .pointer("/models/0/id")
                .or_else(|| settings.get("model"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Ok((
                ModelConnectivityProtocol::OpenAiChat,
                base_url,
                api_key,
                Some("bearer".to_string()),
                model,
            ))
        }
        AppType::CodeBuddy => {
            let (base_url, api_key) = provider.resolve_usage_credentials(app_type);
            if base_url.is_empty() {
                return Err(AppError::localized(
                    "model_test_base_url_missing",
                    "无法从该供应商配置中提取请求地址",
                    "Could not extract base URL from provider settings",
                ));
            }
            let model = settings
                .pointer("/models/0/id")
                .or_else(|| settings.get("model"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Ok((
                ModelConnectivityProtocol::OpenAiChat,
                base_url,
                api_key,
                Some("bearer".to_string()),
                model,
            ))
        }
    }
}

fn infer_protocol_from_api_hint(hint: &str) -> ModelConnectivityProtocol {
    let lower = hint.to_ascii_lowercase();
    if lower.contains("anthropic") {
        ModelConnectivityProtocol::Anthropic
    } else if lower.contains("gemini") || lower.contains("google") {
        ModelConnectivityProtocol::Gemini
    } else if lower.contains("responses") {
        ModelConnectivityProtocol::OpenAiResponses
    } else {
        ModelConnectivityProtocol::OpenAiChat
    }
}

fn default_auth_scheme(protocol: ModelConnectivityProtocol) -> Option<String> {
    match protocol {
        ModelConnectivityProtocol::Anthropic => Some("api_key".to_string()),
        ModelConnectivityProtocol::Gemini => Some("google_api_key".to_string()),
        _ => Some("bearer".to_string()),
    }
}

fn extract_toml_model(config_text: &str) -> Option<String> {
    let doc: toml::Value = toml::from_str(config_text).ok()?;
    doc.get("model")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_toml_wire_api(config_text: &str) -> Option<String> {
    let doc: toml::Value = toml::from_str(config_text).ok()?;
    let active_provider = doc
        .get("model_provider")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(provider_id) = active_provider {
        if let Some(wire) = doc
            .get("model_providers")
            .and_then(toml::Value::as_table)
            .and_then(|table| table.get(provider_id))
            .and_then(toml::Value::as_table)
            .and_then(|entry| entry.get("wire_api"))
            .and_then(toml::Value::as_str)
        {
            return Some(wire.trim().to_string());
        }
    }
    doc.get("wire_api")
        .and_then(toml::Value::as_str)
        .map(|s| s.trim().to_string())
}

/// 构造目标请求端点 URL。
pub(crate) fn build_endpoint_url(
    protocol: ModelConnectivityProtocol,
    raw_base_url: &str,
    model: &str,
    is_full_url: bool,
) -> Result<String, AppError> {
    let trimmed = raw_base_url.trim();
    if trimmed.is_empty() {
        return Err(AppError::localized(
            "model_test_base_url_missing",
            "请先填写请求地址",
            "Base URL is required",
        ));
    }

    let endpoint = if is_full_url {
        trimmed.to_string()
    } else {
        let base = trimmed.trim_end_matches('/');
        match protocol {
            ModelConnectivityProtocol::Anthropic => {
                if base.ends_with("/v1/messages") || base.ends_with("/messages") {
                    base.to_string()
                } else if ends_with_version_segment(base) {
                    format!("{base}/messages")
                } else {
                    format!("{base}/v1/messages")
                }
            }
            ModelConnectivityProtocol::OpenAiChat => {
                if base.ends_with("/chat/completions") {
                    base.to_string()
                } else if ends_with_openai_ready_segment(base) {
                    format!("{base}/chat/completions")
                } else {
                    format!("{base}/v1/chat/completions")
                }
            }
            ModelConnectivityProtocol::OpenAiResponses => {
                if base.ends_with("/responses") {
                    base.to_string()
                } else if ends_with_openai_ready_segment(base) || base.ends_with("/codex") {
                    format!("{base}/responses")
                } else {
                    format!("{base}/v1/responses")
                }
            }
            ModelConnectivityProtocol::Gemini => {
                if base.contains(":streamGenerateContent") || base.contains(":generateContent") {
                    base.to_string()
                } else {
                    let root = base
                        .strip_suffix("/v1beta")
                        .or_else(|| base.strip_suffix("/v1"))
                        .unwrap_or(base);
                    let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
                    let encoded_model = encode_path_segment(clean_model);
                    format!("{root}/v1beta/models/{encoded_model}:streamGenerateContent?alt=sse")
                }
            }
        }
    };

    let parsed = Url::parse(&endpoint).map_err(|err| {
        AppError::InvalidInput(format!("Invalid endpoint URL '{endpoint}': {err}"))
    })?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed.to_string()),
        scheme => Err(AppError::InvalidInput(format!(
            "Unsupported URL scheme '{scheme}'; only http and https are allowed"
        ))),
    }
}

fn ends_with_version_segment(url: &str) -> bool {
    let last = url.rsplit('/').next().unwrap_or("");
    last.strip_prefix('v')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn ends_with_openai_ready_segment(url: &str) -> bool {
    if ends_with_version_segment(url) {
        return true;
    }
    let last = url.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    matches!(last.as_str(), "openai" | "beta" | "v1beta")
}

fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b':');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 根据协议与预设构造请求头（含鉴权、客户端预设头、自定义 UA 与供应商额外请求头覆盖）。
pub(crate) fn build_request_headers(
    protocol: ModelConnectivityProtocol,
    preset: ModelConnectivityPreset,
    api_key: &str,
    auth_scheme: Option<&str>,
    custom_user_agent: Option<&str>,
    extra_headers: Option<&HashMap<String, String>>,
) -> Result<HeaderMap, AppError> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("text/event-stream, application/json"),
    );
    // 全局 HTTP 客户端默认关闭自动解压；优先要求明文响应，同时对仍返回压缩体的网关做手动解压。
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));

    if protocol == ModelConnectivityProtocol::Anthropic {
        headers.insert(
            HeaderName::from_static("anthropic-version"),
            HeaderValue::from_static(ANTHROPIC_VERSION),
        );
    }

    // 鉴权头
    if !api_key.is_empty() {
        let scheme = auth_scheme.map(|s| s.trim().to_ascii_lowercase());
        match protocol {
            ModelConnectivityProtocol::Anthropic => {
                if matches!(scheme.as_deref(), Some("api_key") | Some("x-api-key")) {
                    let hv = HeaderValue::from_str(api_key).map_err(|_| {
                        AppError::InvalidInput(
                            "API Key contains invalid HTTP header characters".into(),
                        )
                    })?;
                    headers.insert(HeaderName::from_static("x-api-key"), hv);
                } else {
                    let hv = HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| {
                        AppError::InvalidInput(
                            "API Key contains invalid HTTP header characters".into(),
                        )
                    })?;
                    headers.insert(AUTHORIZATION, hv);
                }
            }
            ModelConnectivityProtocol::OpenAiChat | ModelConnectivityProtocol::OpenAiResponses => {
                let hv = HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| {
                    AppError::InvalidInput("API Key contains invalid HTTP header characters".into())
                })?;
                headers.insert(AUTHORIZATION, hv);
            }
            ModelConnectivityProtocol::Gemini => {
                if matches!(scheme.as_deref(), Some("bearer")) || api_key.starts_with("ya29.") {
                    let hv = HeaderValue::from_str(&format!("Bearer {api_key}")).map_err(|_| {
                        AppError::InvalidInput(
                            "API Key contains invalid HTTP header characters".into(),
                        )
                    })?;
                    headers.insert(AUTHORIZATION, hv);
                } else {
                    let hv = HeaderValue::from_str(api_key).map_err(|_| {
                        AppError::InvalidInput(
                            "API Key contains invalid HTTP header characters".into(),
                        )
                    })?;
                    headers.insert(HeaderName::from_static("x-goog-api-key"), hv);
                }
            }
        }
    }

    // 预设请求头
    match preset {
        ModelConnectivityPreset::Standard => {
            if let Ok(Some(ua)) = crate::provider::parse_custom_user_agent(custom_user_agent) {
                headers.insert(USER_AGENT, ua);
            } else {
                headers.insert(USER_AGENT, HeaderValue::from_static("agent-party"));
            }
        }
        ModelConnectivityPreset::ClaudeCode => {
            headers.insert(USER_AGENT, HeaderValue::from_static(CLAUDE_CODE_UA));
            headers.insert(
                HeaderName::from_static("x-app"),
                HeaderValue::from_static("cli"),
            );
            if protocol == ModelConnectivityProtocol::Anthropic {
                headers.insert(
                    HeaderName::from_static("anthropic-beta"),
                    HeaderValue::from_static(CLAUDE_CODE_BETA),
                );
            }
        }
        ModelConnectivityPreset::CodexCli => {
            headers.insert(USER_AGENT, HeaderValue::from_static(CODEX_CLI_UA));
            headers.insert(
                HeaderName::from_static("originator"),
                HeaderValue::from_static(CODEX_CLI_ORIGINATOR),
            );
        }
        ModelConnectivityPreset::GeminiCli => {
            headers.insert(USER_AGENT, HeaderValue::from_static(GEMINI_CLI_UA));
        }
    }

    // 合并供应商级额外请求头覆盖（忽略 hop-by-hop 头及非法条目）
    if let Some(extra) = extra_headers {
        for (raw_name, raw_value) in extra {
            let trimmed_name = raw_name.trim();
            if trimmed_name.is_empty()
                || BLOCKED_EXTRA_HEADERS
                    .iter()
                    .any(|blocked| blocked.eq_ignore_ascii_case(trimmed_name))
            {
                continue;
            }
            if let (Ok(name), Ok(value)) = (
                HeaderName::from_bytes(trimmed_name.as_bytes()),
                HeaderValue::from_str(raw_value.trim()),
            ) {
                headers.insert(name, value);
            }
        }
    }

    Ok(headers)
}

/// 根据协议与预设构造最小流式请求体。
pub(crate) fn build_request_body(
    protocol: ModelConnectivityProtocol,
    preset: ModelConnectivityPreset,
    model: &str,
    prompt: &str,
) -> Value {
    match protocol {
        ModelConnectivityProtocol::Anthropic => {
            let mut obj = json!({
                "model": model,
                "max_tokens": DEFAULT_TEST_MAX_TOKENS,
                "stream": true,
                "messages": [
                    { "role": "user", "content": prompt }
                ]
            });
            if preset == ModelConnectivityPreset::ClaudeCode {
                obj["system"] = json!([
                    { "type": "text", "text": CLAUDE_CODE_SYSTEM_PROMPT }
                ]);
            }
            obj
        }
        ModelConnectivityProtocol::OpenAiChat => {
            let mut messages = Vec::new();
            match preset {
                ModelConnectivityPreset::ClaudeCode => {
                    messages
                        .push(json!({ "role": "system", "content": CLAUDE_CODE_SYSTEM_PROMPT }));
                }
                ModelConnectivityPreset::CodexCli => {
                    messages.push(json!({ "role": "system", "content": CODEX_CLI_INSTRUCTIONS }));
                }
                _ => {}
            }
            messages.push(json!({ "role": "user", "content": prompt }));
            json!({
                "model": model,
                "max_tokens": DEFAULT_TEST_MAX_TOKENS,
                "stream": true,
                "messages": messages
            })
        }
        ModelConnectivityProtocol::OpenAiResponses => {
            let mut obj = json!({
                "model": model,
                "stream": true,
                "store": false,
                "instructions": CODEX_CLI_INSTRUCTIONS,
                "input": [
                    {
                        "type": "message",
                        "role": "user",
                        "content": [
                            { "type": "input_text", "text": prompt }
                        ]
                    }
                ]
            });
            match preset {
                ModelConnectivityPreset::CodexCli => {
                    obj["instructions"] = json!(CODEX_CLI_INSTRUCTIONS);
                }
                ModelConnectivityPreset::ClaudeCode => {
                    obj["instructions"] = json!(CLAUDE_CODE_SYSTEM_PROMPT);
                    obj["max_output_tokens"] = json!(DEFAULT_TEST_MAX_TOKENS);
                }
                _ => {
                    obj["max_output_tokens"] = json!(DEFAULT_TEST_MAX_TOKENS);
                }
            }
            obj
        }
        ModelConnectivityProtocol::Gemini => {
            json!({
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": prompt }]
                    }
                ],
                "generationConfig": {
                    "maxOutputTokens": DEFAULT_TEST_MAX_TOKENS
                }
            })
        }
    }
}

/// 针对常见 HTTP 400 参数兼容性差异构造一次降级重试请求（仅替换被上游拒收的默认探测参数）。
fn build_compatibility_retry(
    protocol: ModelConnectivityProtocol,
    endpoint_url: &str,
    original_body: &Value,
    error_message: &str,
) -> Option<(String, Value)> {
    let lower = error_message.to_ascii_lowercase();
    let mut next_body = original_body.clone();
    let mut next_url = endpoint_url.to_string();
    let mut changed = false;

    if let Some(obj) = next_body.as_object_mut() {
        match protocol {
            ModelConnectivityProtocol::OpenAiChat
                if obj.contains_key("max_tokens")
                    && (lower.contains("max_completion_tokens")
                        || (lower.contains("max_tokens")
                            && (lower.contains("unsupported")
                                || lower.contains("not supported")
                                || lower.contains("invalid")
                                || lower.contains("unknown")))) =>
            {
                if let Some(val) = obj.remove("max_tokens") {
                    if lower.contains("max_completion_tokens") {
                        obj.insert("max_completion_tokens".to_string(), val);
                    }
                    changed = true;
                }
            }
            ModelConnectivityProtocol::OpenAiResponses => {
                if obj.contains_key("max_output_tokens") && lower.contains("max_output_tokens") {
                    obj.remove("max_output_tokens");
                    changed = true;
                }
                if obj.contains_key("store") && lower.contains("store") {
                    obj.remove("store");
                    changed = true;
                }
                if !obj.contains_key("instructions") && lower.contains("instructions") {
                    obj.insert("instructions".to_string(), json!(CODEX_CLI_INSTRUCTIONS));
                    changed = true;
                }
            }
            _ => {}
        }

        if lower.contains("stream")
            && (lower.contains("not support")
                || lower.contains("unsupported")
                || lower.contains("disabled")
                || lower.contains("false"))
        {
            match protocol {
                ModelConnectivityProtocol::Gemini => {
                    if next_url.contains(":streamGenerateContent") {
                        next_url = next_url
                            .replace(":streamGenerateContent?alt=sse", ":generateContent")
                            .replace(":streamGenerateContent", ":generateContent");
                        changed = true;
                    }
                }
                _ => {
                    if obj.get("stream").and_then(Value::as_bool) == Some(true) {
                        obj.insert("stream".to_string(), json!(false));
                        changed = true;
                    }
                }
            }
        }
    }

    changed.then_some((next_url, next_body))
}

fn merge_json_value(target: &mut Value, overlay: &Value) {
    if let (Value::Object(dst), Value::Object(src)) = (target, overlay) {
        for (k, v) in src {
            match dst.get_mut(k) {
                Some(existing) if existing.is_object() && v.is_object() => {
                    merge_json_value(existing, v);
                }
                _ => {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

async fn read_bounded_bytes(
    mut response: reqwest::Response,
    budget: Duration,
    max_bytes: usize,
) -> Vec<u8> {
    let mut buf = Vec::new();
    let started = Instant::now();
    while buf.len() < max_bytes {
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, response.chunk()).await {
            Ok(Ok(Some(chunk))) => {
                let take = (max_bytes - buf.len()).min(chunk.len());
                buf.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            _ => break,
        }
    }
    buf
}

fn has_compressed_encoding(content_encoding: &str) -> bool {
    content_encoding
        .split(',')
        .map(str::trim)
        .any(|enc| !enc.is_empty() && !enc.eq_ignore_ascii_case("identity"))
}

fn read_limited<R: Read>(reader: R, max_bytes: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut limited = reader.take(max_bytes as u64);
    match limited.read_to_end(&mut out) {
        Ok(_) if !out.is_empty() => Some(out),
        _ => None,
    }
}

fn decode_response_text(raw: &[u8], content_encoding: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let encoding = content_encoding
        .split(',')
        .next()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    let decoded = match encoding.as_str() {
        "gzip" | "x-gzip" => {
            read_limited(flate2::read::GzDecoder::new(raw), MAX_DECOMPRESSED_BYTES)
        }
        "deflate" => read_limited(flate2::read::ZlibDecoder::new(raw), MAX_DECOMPRESSED_BYTES)
            .or_else(|| {
                read_limited(
                    flate2::read::DeflateDecoder::new(raw),
                    MAX_DECOMPRESSED_BYTES,
                )
            }),
        "br" => read_limited(brotli::Decompressor::new(raw, 4096), MAX_DECOMPRESSED_BYTES),
        "zstd" => zstd::stream::read::Decoder::new(raw)
            .ok()
            .and_then(|d| read_limited(d, MAX_DECOMPRESSED_BYTES)),
        _ => None,
    };
    match decoded {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => String::from_utf8_lossy(raw).into_owned(),
    }
}

async fn read_success_response(
    mut response: reqwest::Response,
    protocol: ModelConnectivityProtocol,
    content_type: &str,
    content_encoding: &str,
    started: Instant,
    deadline: Duration,
    known_secrets: &[String],
) -> Result<Option<String>, String> {
    let is_json_direct =
        content_type.contains("application/json") && !content_type.contains("text/event-stream");
    if is_json_direct || has_compressed_encoding(content_encoding) {
        let remaining = deadline.saturating_sub(started.elapsed());
        let raw_bytes = read_bounded_bytes(response, remaining, MAX_STREAM_BYTES).await;
        let raw_text = decode_response_text(&raw_bytes, content_encoding);
        if is_json_direct {
            return parse_non_stream_json(&raw_text, protocol, known_secrets);
        }
        return parse_sse_or_json_text(&raw_text, protocol, known_secrets);
    }

    let mut line_buf: Vec<u8> = Vec::new();
    let mut raw_fallback: Vec<u8> = Vec::new();
    let mut total_bytes: usize = 0;
    let mut text_preview = String::new();
    let mut reasoning_preview = String::new();
    let mut saw_sse_data = false;
    let mut current_event = String::new();

    loop {
        let remaining = deadline.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            if saw_sse_data {
                break;
            }
            return Err("Stream read timeout".to_string());
        }

        let next_chunk = match tokio::time::timeout(remaining, response.chunk()).await {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => break,
            Ok(Err(err)) => {
                if !text_preview.is_empty() || saw_sse_data {
                    break;
                }
                return Err(map_request_error(err, known_secrets));
            }
            Err(_) => {
                if !text_preview.is_empty() || saw_sse_data {
                    break;
                }
                return Err("Stream read timeout".to_string());
            }
        };

        total_bytes += next_chunk.len();
        if raw_fallback.len() < 8 * 1024 {
            let take = (8 * 1024 - raw_fallback.len()).min(next_chunk.len());
            raw_fallback.extend_from_slice(&next_chunk[..take]);
        }
        line_buf.extend_from_slice(&next_chunk);

        let mut done = false;
        while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = line_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw_line);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                current_event.clear();
                continue;
            }
            if let Some(ev) = trimmed.strip_prefix("event:") {
                current_event = ev.trim().to_ascii_lowercase();
                continue;
            }
            if let Some(payload) = trimmed.strip_prefix("data:") {
                saw_sse_data = true;
                let data = payload.trim();
                if data.is_empty() {
                    continue;
                }
                if data == "[DONE]" {
                    done = true;
                    break;
                }
                if let Some(err_msg) = check_sse_data_line(
                    data,
                    &current_event,
                    protocol,
                    known_secrets,
                    &mut text_preview,
                    &mut reasoning_preview,
                    &mut done,
                ) {
                    return Err(err_msg);
                }
                if done {
                    break;
                }
            }
        }

        if done || total_bytes >= MAX_STREAM_BYTES {
            break;
        }
    }

    // 处理末尾未带换行符的最后一行
    if !line_buf.is_empty() && text_preview.chars().count() < MAX_REPLY_PREVIEW_CHARS {
        let tail = String::from_utf8_lossy(&line_buf);
        let trimmed = tail.trim();
        if let Some(payload) = trimmed.strip_prefix("data:") {
            saw_sse_data = true;
            let data = payload.trim();
            if data != "[DONE]" && !data.is_empty() {
                let mut _done = false;
                if let Some(err_msg) = check_sse_data_line(
                    data,
                    &current_event,
                    protocol,
                    known_secrets,
                    &mut text_preview,
                    &mut reasoning_preview,
                    &mut _done,
                ) {
                    return Err(err_msg);
                }
            }
        }
    }

    if !saw_sse_data {
        let raw_text = String::from_utf8_lossy(&raw_fallback);
        if !raw_text.trim().is_empty() {
            return parse_non_stream_json(&raw_text, protocol, known_secrets);
        }
    }

    let preview = if !text_preview.trim().is_empty() {
        Some(text_preview.trim().to_string())
    } else if !reasoning_preview.trim().is_empty() {
        Some(reasoning_preview.trim().to_string())
    } else {
        None
    };
    Ok(preview)
}

fn check_sse_data_line(
    data: &str,
    current_event: &str,
    protocol: ModelConnectivityProtocol,
    known_secrets: &[String],
    text_preview: &mut String,
    reasoning_preview: &mut String,
    done: &mut bool,
) -> Option<String> {
    match serde_json::from_str::<Value>(data) {
        Ok(val) => {
            if let Some(err_msg) = extract_sse_error(&val, known_secrets) {
                return Some(err_msg);
            }
            if current_event == "error" || current_event == "response.failed" {
                let raw = val
                    .pointer("/error/message")
                    .or_else(|| val.get("message"))
                    .or_else(|| val.get("msg"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| val.to_string());
                return Some(truncate_chars(
                    crate::redact_known_secrets_strict(&raw, known_secrets),
                    MAX_ERROR_BODY_CHARS,
                ));
            }
            let (chunk_text, chunk_reasoning, terminal) = extract_sse_delta(&val, protocol);
            if let Some(t) = chunk_text {
                append_preview(text_preview, &t);
            }
            if let Some(r) = chunk_reasoning {
                append_preview(reasoning_preview, &r);
            }
            if terminal || text_preview.chars().count() >= MAX_REPLY_PREVIEW_CHARS {
                *done = true;
            }
            None
        }
        Err(_) if current_event == "error" => Some(truncate_chars(
            crate::redact_known_secrets_strict(data, known_secrets),
            MAX_ERROR_BODY_CHARS,
        )),
        Err(_) => None,
    }
}

fn parse_sse_or_json_text(
    raw_text: &str,
    protocol: ModelConnectivityProtocol,
    known_secrets: &[String],
) -> Result<Option<String>, String> {
    let mut text_preview = String::new();
    let mut reasoning_preview = String::new();
    let mut saw_sse_data = false;
    let mut current_event = String::new();
    let mut done = false;

    for line in raw_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            current_event.clear();
            continue;
        }
        if let Some(ev) = trimmed.strip_prefix("event:") {
            current_event = ev.trim().to_ascii_lowercase();
            continue;
        }
        if let Some(payload) = trimmed.strip_prefix("data:") {
            saw_sse_data = true;
            let data = payload.trim();
            if data.is_empty() {
                continue;
            }
            if data == "[DONE]" {
                break;
            }
            if let Some(err_msg) = check_sse_data_line(
                data,
                &current_event,
                protocol,
                known_secrets,
                &mut text_preview,
                &mut reasoning_preview,
                &mut done,
            ) {
                return Err(err_msg);
            }
            if done {
                break;
            }
        }
    }

    if !saw_sse_data {
        return parse_non_stream_json(raw_text, protocol, known_secrets);
    }

    let preview = if !text_preview.trim().is_empty() {
        Some(text_preview.trim().to_string())
    } else if !reasoning_preview.trim().is_empty() {
        Some(reasoning_preview.trim().to_string())
    } else {
        None
    };
    Ok(preview)
}

fn parse_non_stream_json(
    raw: &str,
    protocol: ModelConnectivityProtocol,
    known_secrets: &[String],
) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let val: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => {
            // 某些网关返回纯文本错误页但状态码为 200
            let preview = truncate_chars(
                crate::redact_known_secrets_strict(trimmed, known_secrets),
                MAX_ERROR_BODY_CHARS,
            );
            return Err(format!("Unexpected non-JSON response: {preview}"));
        }
    };

    if let Some(err_msg) = extract_sse_error(&val, known_secrets) {
        return Err(err_msg);
    }

    let mut preview = String::new();
    let mut thought_preview = String::new();
    match protocol {
        ModelConnectivityProtocol::Anthropic => {
            if let Some(blocks) = val.get("content").and_then(Value::as_array) {
                for block in blocks {
                    if let Some(t) = block.get("text").and_then(Value::as_str) {
                        append_preview(&mut preview, t);
                    } else if let Some(t) = block.get("thinking").and_then(Value::as_str) {
                        append_preview(&mut thought_preview, t);
                    }
                }
            }
        }
        ModelConnectivityProtocol::OpenAiChat => {
            if let Some(content) = val.pointer("/choices/0/message/content") {
                if let Some(s) = content.as_str() {
                    append_preview(&mut preview, s);
                } else if let Some(arr) = content.as_array() {
                    for part in arr {
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            append_preview(&mut preview, t);
                        }
                    }
                }
            }
            if preview.trim().is_empty() {
                if let Some(reasoning) = val
                    .pointer("/choices/0/message/reasoning_content")
                    .or_else(|| val.pointer("/choices/0/message/reasoning"))
                    .and_then(Value::as_str)
                {
                    append_preview(&mut thought_preview, reasoning);
                }
            }
        }
        ModelConnectivityProtocol::OpenAiResponses => {
            if let Some(text) = val.get("output_text").and_then(Value::as_str) {
                append_preview(&mut preview, text);
            } else if let Some(output) = val.get("output").and_then(Value::as_array) {
                for item in output {
                    if let Some(content) = item.get("content").and_then(Value::as_array) {
                        for part in content {
                            if let Some(t) = part.get("text").and_then(Value::as_str) {
                                append_preview(&mut preview, t);
                            }
                        }
                    }
                }
            }
        }
        ModelConnectivityProtocol::Gemini => {
            let items: Vec<&Value> = match &val {
                Value::Array(arr) => arr.iter().collect(),
                obj => vec![obj],
            };
            for item in items {
                if let Some(parts) = item
                    .pointer("/candidates/0/content/parts")
                    .and_then(Value::as_array)
                {
                    for part in parts {
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                                append_preview(&mut thought_preview, t);
                            } else {
                                append_preview(&mut preview, t);
                            }
                        }
                    }
                }
            }
        }
    }

    let cleaned = if !preview.trim().is_empty() {
        preview.trim().to_string()
    } else {
        thought_preview.trim().to_string()
    };

    if cleaned.is_empty() {
        // 某些中转站用 HTTP 200 返回业务错误 JSON，如 {"success":false,"message":"..."} 或 {"code":401,"msg":"..."}
        if let Some(gateway_err) = extract_gateway_http200_error(&val, known_secrets) {
            return Err(gateway_err);
        }
    }

    Ok((!cleaned.is_empty()).then_some(cleaned))
}

fn extract_gateway_http200_error(val: &Value, known_secrets: &[String]) -> Option<String> {
    let explicit_failure = val.get("success").and_then(Value::as_bool) == Some(false)
        || val
            .get("status")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("error") || s.eq_ignore_ascii_case("failed"))
        || val
            .get("code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0 && code != 200);
    if !explicit_failure {
        return None;
    }
    let raw = val
        .get("message")
        .or_else(|| val.get("msg"))
        .or_else(|| val.get("detail"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| val.to_string());
    Some(truncate_chars(
        crate::redact_known_secrets_strict(&raw, known_secrets),
        MAX_ERROR_BODY_CHARS,
    ))
}

fn extract_sse_error(val: &Value, known_secrets: &[String]) -> Option<String> {
    if val.get("type").and_then(Value::as_str) == Some("error")
        || val.get("type").and_then(Value::as_str) == Some("response.failed")
    {
        let raw = val
            .pointer("/error/message")
            .or_else(|| val.pointer("/response/error/message"))
            .or_else(|| val.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| val.to_string());
        return Some(truncate_chars(
            crate::redact_known_secrets_strict(&raw, known_secrets),
            MAX_ERROR_BODY_CHARS,
        ));
    }

    if let Some(err) = val.get("error").filter(|e| !e.is_null()) {
        let raw = err
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| err.as_str().map(str::to_string))
            .unwrap_or_else(|| err.to_string());
        return Some(truncate_chars(
            crate::redact_known_secrets_strict(&raw, known_secrets),
            MAX_ERROR_BODY_CHARS,
        ));
    }
    None
}

fn extract_sse_delta(
    val: &Value,
    protocol: ModelConnectivityProtocol,
) -> (Option<String>, Option<String>, bool) {
    match protocol {
        ModelConnectivityProtocol::Anthropic => {
            let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
            if event_type == "message_stop" {
                return (None, None, true);
            }
            if event_type == "content_block_delta" {
                let text = val
                    .pointer("/delta/text")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let thinking = val
                    .pointer("/delta/thinking")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                return (text, thinking, false);
            }
            (None, None, false)
        }
        ModelConnectivityProtocol::OpenAiChat => {
            let delta = val.pointer("/choices/0/delta");
            let text = delta
                .and_then(|d| d.get("content"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let reasoning = delta
                .and_then(|d| d.get("reasoning_content").or_else(|| d.get("reasoning")))
                .and_then(Value::as_str)
                .map(str::to_string);
            let finish = val
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            (text, reasoning, finish)
        }
        ModelConnectivityProtocol::OpenAiResponses => {
            let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
            if event_type == "response.output_text.delta" {
                let text = val.get("delta").and_then(Value::as_str).map(str::to_string);
                return (text, None, false);
            }
            if event_type == "response.reasoning_summary_text.delta"
                || event_type == "response.reasoning_text.delta"
            {
                let reasoning = val.get("delta").and_then(Value::as_str).map(str::to_string);
                return (None, reasoning, false);
            }
            if event_type == "response.completed" || event_type == "response.done" {
                return (None, None, true);
            }
            (None, None, false)
        }
        ModelConnectivityProtocol::Gemini => {
            let mut text = String::new();
            let mut thought = String::new();
            if let Some(parts) = val
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
            {
                for part in parts {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if part.get("thought").and_then(Value::as_bool) == Some(true) {
                            thought.push_str(t);
                        } else {
                            text.push_str(t);
                        }
                    }
                }
            }
            let finish = val
                .pointer("/candidates/0/finishReason")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            (
                (!text.is_empty()).then_some(text),
                (!thought.is_empty()).then_some(thought),
                finish,
            )
        }
    }
}

fn append_preview(dst: &mut String, chunk: &str) {
    let remaining = MAX_REPLY_PREVIEW_CHARS.saturating_sub(dst.chars().count());
    if remaining == 0 {
        return;
    }
    dst.extend(chunk.chars().take(remaining));
}

fn truncate_chars(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

fn extract_error_summary(raw_body: &str, status: u16, known_secrets: &[String]) -> String {
    let trimmed = raw_body.trim();
    let extracted = if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        val.pointer("/error/message")
            .or_else(|| val.pointer("/error/detail"))
            .or_else(|| val.get("message"))
            .or_else(|| val.get("detail"))
            .or_else(|| val.get("error").filter(|v| v.is_string()))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| trimmed.to_string())
    } else {
        trimmed.to_string()
    };

    let redacted = crate::redact_known_secrets_strict(&extracted, known_secrets);
    let cleaned = truncate_chars(redacted.trim().to_string(), MAX_ERROR_BODY_CHARS);
    if cleaned.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {cleaned}")
    }
}

fn map_request_error(err: reqwest::Error, known_secrets: &[String]) -> String {
    let msg = if err.is_timeout() {
        "Request timeout".to_string()
    } else if err.is_connect() {
        format!("Connection failed: {err}")
    } else {
        err.to_string()
    };
    truncate_chars(
        crate::redact_known_secrets_strict(&msg, known_secrets),
        MAX_ERROR_BODY_CHARS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn test_build_endpoint_url_protocols() {
        // Anthropic
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::Anthropic,
                "https://api.anthropic.com",
                "claude-sonnet-4-6",
                false
            )
            .unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::Anthropic,
                "https://relay.example/v1/",
                "claude-sonnet-4-6",
                false
            )
            .unwrap(),
            "https://relay.example/v1/messages"
        );
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::Anthropic,
                "https://relay.example/custom/messages",
                "claude-sonnet-4-6",
                true
            )
            .unwrap(),
            "https://relay.example/custom/messages"
        );

        // OpenAI Chat
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiChat,
                "https://open.bigmodel.cn/api/paas/v4",
                "glm-4.5",
                false
            )
            .unwrap(),
            "https://open.bigmodel.cn/api/paas/v4/chat/completions"
        );
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiChat,
                "https://api.openai.com",
                "gpt-4o",
                false
            )
            .unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );

        // OpenAI Responses
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiResponses,
                "https://relay.example/backend-api/codex",
                "gpt-5.4",
                false
            )
            .unwrap(),
            "https://relay.example/backend-api/codex/responses"
        );
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiResponses,
                "https://api.openai.com/v1",
                "gpt-5.4",
                false
            )
            .unwrap(),
            "https://api.openai.com/v1/responses"
        );

        // Gemini
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::Gemini,
                "https://generativelanguage.googleapis.com/v1beta",
                "gemini-2.5-pro",
                false
            )
            .unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
        );
    }

    #[test]
    fn test_build_headers_and_body_presets() {
        let headers = build_request_headers(
            ModelConnectivityProtocol::Anthropic,
            ModelConnectivityPreset::ClaudeCode,
            "sk-ant-secret",
            Some("api_key"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(headers.get("x-api-key").unwrap(), "sk-ant-secret");
        assert!(headers.get(AUTHORIZATION).is_none());
        assert_eq!(headers.get(USER_AGENT).unwrap(), CLAUDE_CODE_UA);
        assert_eq!(headers.get("x-app").unwrap(), "cli");
        assert_eq!(headers.get("anthropic-beta").unwrap(), CLAUDE_CODE_BETA);

        let body = build_request_body(
            ModelConnectivityProtocol::Anthropic,
            ModelConnectivityPreset::ClaudeCode,
            "claude-sonnet-4-6",
            "ping",
        );
        assert_eq!(body["model"], "claude-sonnet-4-6");
        assert_eq!(body["stream"], true);
        assert_eq!(body["system"][0]["text"], CLAUDE_CODE_SYSTEM_PROMPT);
        assert_eq!(body["messages"][0]["content"], "ping");

        let codex_headers = build_request_headers(
            ModelConnectivityProtocol::OpenAiResponses,
            ModelConnectivityPreset::CodexCli,
            "sk-openai",
            Some("bearer"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            codex_headers.get(AUTHORIZATION).unwrap(),
            "Bearer sk-openai"
        );
        assert_eq!(codex_headers.get(USER_AGENT).unwrap(), CODEX_CLI_UA);
        assert_eq!(
            codex_headers.get("originator").unwrap(),
            CODEX_CLI_ORIGINATOR
        );

        let codex_body = build_request_body(
            ModelConnectivityProtocol::OpenAiResponses,
            ModelConnectivityPreset::CodexCli,
            "gpt-5.4",
            "hello",
        );
        assert_eq!(codex_body["instructions"], CODEX_CLI_INSTRUCTIONS);
        assert_eq!(codex_body["store"], false);
        assert_eq!(codex_body["input"][0]["content"][0]["text"], "hello");
    }

    async fn spawn_mock_http(
        response_bytes: &'static [u8],
    ) -> (String, tokio::sync::oneshot::Receiver<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = socket.write_all(response_bytes).await;
                let _ = socket.shutdown().await;
            }
        });
        (format!("http://{addr}"), rx)
    }

    #[tokio::test]
    async fn test_run_test_anthropic_sse_success() {
        let sse = concat!(
            "HTTP/1.1 200 OK\r\n",
            "content-type: text/event-stream\r\n",
            "connection: close\r\n\r\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"OK\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let (base_url, req_rx) = spawn_mock_http(sse.as_bytes()).await;

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "anthropic".into(),
            base_url,
            api_key: "sk-ant-test-key".into(),
            auth_scheme: Some("api_key".into()),
            is_full_url: Some(false),
            model: "claude-sonnet-4-6".into(),
            preset: Some("claude_code".into()),
            prompt: Some("Say OK".into()),
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(result.success, "{:?}", result.error_message);
        assert_eq!(result.http_status, Some(200));
        assert_eq!(result.reply_preview.as_deref(), Some("OK"));
        let raw_req = req_rx.await.unwrap();
        assert!(raw_req.starts_with("POST /v1/messages "));
        assert!(raw_req
            .to_ascii_lowercase()
            .contains("x-api-key: sk-ant-test-key"));
        assert!(raw_req.to_ascii_lowercase().contains("x-app: cli"));
        assert!(raw_req.contains("Say OK"));
    }

    #[tokio::test]
    async fn test_run_test_openai_responses_sse_success() {
        let sse = concat!(
            "HTTP/1.1 200 OK\r\n",
            "content-type: text/event-stream\r\n",
            "connection: close\r\n\r\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello!\"}\n\n",
            "data: {\"type\":\"response.completed\"}\n\n"
        );
        let (base_url, req_rx) = spawn_mock_http(sse.as_bytes()).await;

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "openai_responses".into(),
            base_url: format!("{base_url}/v1"),
            api_key: "sk-codex-key".into(),
            auth_scheme: Some("bearer".into()),
            is_full_url: Some(false),
            model: "gpt-5.4".into(),
            preset: Some("codex_cli".into()),
            prompt: Some("Say Hello".into()),
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(result.success, "{:?}", result.error_message);
        assert_eq!(result.reply_preview.as_deref(), Some("Hello!"));
        let raw_req = req_rx.await.unwrap();
        assert!(raw_req.starts_with("POST /v1/responses "));
        assert!(raw_req
            .to_ascii_lowercase()
            .contains("originator: codex_cli_rs"));
    }

    #[tokio::test]
    async fn test_run_test_redacts_secret_in_error_body() {
        let err_resp = concat!(
            "HTTP/1.1 401 Unauthorized\r\n",
            "content-type: application/json\r\n",
            "connection: close\r\n\r\n",
            "{\"error\":{\"message\":\"Invalid key sk-very-secret-12345\"}}"
        );
        let (base_url, _req_rx) = spawn_mock_http(err_resp.as_bytes()).await;

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "openai_chat".into(),
            base_url,
            api_key: "sk-very-secret-12345".into(),
            auth_scheme: None,
            is_full_url: None,
            model: "gpt-4o".into(),
            preset: Some("standard".into()),
            prompt: None,
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(!result.success);
        assert_eq!(result.http_status, Some(401));
        let msg = result.error_message.unwrap();
        assert!(msg.contains("HTTP 401"));
        assert!(
            !msg.contains("sk-very-secret-12345"),
            "secret leaked: {msg}"
        );
    }

    #[tokio::test]
    async fn test_run_test_detects_in_stream_sse_error() {
        let sse = concat!(
            "HTTP/1.1 200 OK\r\n",
            "content-type: text/event-stream\r\n",
            "connection: close\r\n\r\n",
            "event: error\n",
            "data: {\"type\":\"error\",\"error\":{\"message\":\"model not found\"}}\n\n"
        );
        let (base_url, _req_rx) = spawn_mock_http(sse.as_bytes()).await;

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "anthropic".into(),
            base_url,
            api_key: "sk-test".into(),
            auth_scheme: Some("bearer".into()),
            is_full_url: None,
            model: "nonexistent".into(),
            preset: Some("standard".into()),
            prompt: None,
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(!result.success);
        assert_eq!(result.http_status, Some(200));
        assert!(result.error_message.unwrap().contains("model not found"));
    }

    #[test]
    fn test_extract_provider_connection_for_all_agents() {
        let gemini = Provider::with_id(
            "g1".into(),
            "Gemini".into(),
            json!({
                "env": {
                    "GOOGLE_GEMINI_BASE_URL": "https://gemini.example",
                    "GEMINI_API_KEY": "sk-gem"
                },
                "config": { "model": { "name": "gemini-2.5-pro" } }
            }),
            None,
        );
        let (proto, url, key, scheme, model) =
            extract_provider_connection(&AppType::Gemini, &gemini).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::Gemini);
        assert_eq!(url, "https://gemini.example");
        assert_eq!(key, "sk-gem");
        assert_eq!(scheme.as_deref(), Some("google_api_key"));
        assert_eq!(model.as_deref(), Some("gemini-2.5-pro"));

        let grok = Provider::with_id(
            "gr1".into(),
            "Grok".into(),
            json!({
                "config": "[models]\ndefault = \"grok-4.7\"\n\n[model.\"grok-4.7\"]\nname = \"Grok\"\nmodel = \"grok-4.7\"\nbase_url = \"https://grok.example/v1\"\napi_key = \"sk-grok\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
            }),
            None,
        );
        let (proto, url, key, _, model) =
            extract_provider_connection(&AppType::GrokBuild, &grok).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::OpenAiResponses);
        assert_eq!(url, "https://grok.example/v1");
        assert_eq!(key, "sk-grok");
        assert_eq!(model.as_deref(), Some("grok-4.7"));

        let copilot = Provider::with_id(
            "cp1".into(),
            "Copilot BYOK".into(),
            json!({
                "provider": {
                    "type": "openai",
                    "wireApi": "responses",
                    "baseUrl": "https://byok.example/v1",
                    "apiKey": "sk-cp"
                },
                "models": [{ "id": "gpt-5.4" }]
            }),
            None,
        );
        let (proto, url, key, _, model) =
            extract_provider_connection(&AppType::Copilot, &copilot).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::OpenAiResponses);
        assert_eq!(url, "https://byok.example/v1");
        assert_eq!(key, "sk-cp");
        assert_eq!(model.as_deref(), Some("gpt-5.4"));

        let kimi = Provider::with_id(
            "k1".into(),
            "Kimi".into(),
            json!({
                "provider": {
                    "type": "anthropic",
                    "base_url": "https://kimi.example",
                    "api_key": "sk-kimi"
                },
                "models": { "m1": { "model": "kimi-k2" } }
            }),
            None,
        );
        let (proto, url, key, _, model) =
            extract_provider_connection(&AppType::Kimi, &kimi).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::Anthropic);
        assert_eq!(url, "https://kimi.example");
        assert_eq!(key, "sk-kimi");
        assert_eq!(model.as_deref(), Some("kimi-k2"));

        let mcode = Provider::with_id(
            "mc1".into(),
            "Mcode".into(),
            json!({
                "api": "openai-responses",
                "options": {
                    "baseURL": "https://mcode.example/v1",
                    "apiKey": "sk-mc"
                },
                "models": { "gpt-5": { "id": "gpt-5-codex" } }
            }),
            None,
        );
        let (proto, url, key, _, model) =
            extract_provider_connection(&AppType::Mcode, &mcode).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::OpenAiResponses);
        assert_eq!(url, "https://mcode.example/v1");
        assert_eq!(key, "sk-mc");
        assert_eq!(model.as_deref(), Some("gpt-5-codex"));

        let hermes = Provider::with_id(
            "h1".into(),
            "Hermes CPA".into(),
            json!({
                "base_url": "https://cpa.example/v1",
                "api_key": "sk-hermes",
                "api_mode": "chat_completions",
                "models": [{ "id": "deepseek-flash" }]
            }),
            None,
        );
        let (proto, url, key, _, model) =
            extract_provider_connection(&AppType::Hermes, &hermes).unwrap();
        assert_eq!(proto, ModelConnectivityProtocol::OpenAiChat);
        assert_eq!(url, "https://cpa.example/v1");
        assert_eq!(key, "sk-hermes");
        assert_eq!(model.as_deref(), Some("deepseek-flash"));
    }

    #[test]
    fn test_build_endpoint_url_openai_and_beta_paths() {
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiChat,
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini-2.5-pro",
                false
            )
            .unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
        );
        assert_eq!(
            build_endpoint_url(
                ModelConnectivityProtocol::OpenAiChat,
                "https://api.deepseek.com/beta",
                "deepseek-chat",
                false
            )
            .unwrap(),
            "https://api.deepseek.com/beta/chat/completions"
        );
    }

    #[test]
    fn test_resolve_provider_request_preserves_native_headers() {
        let pi = Provider::with_id(
            "pi1".into(),
            "Pi Custom".into(),
            json!({
                "baseUrl": "https://relay.example/v1",
                "apiKey": "sk-pi",
                "api": "openai-completions",
                "headers": { "X-Custom-Tenant": "team-a" },
                "models": [{ "id": "deepseek-flash" }]
            }),
            None,
        );
        let req =
            ModelConnectivityService::resolve_provider_request(&AppType::Pi, &pi, None, None, None)
                .unwrap();
        assert_eq!(req.model, "deepseek-flash");
        assert_eq!(
            req.extra_headers
                .as_ref()
                .and_then(|h| h.get("X-Custom-Tenant"))
                .map(String::as_str),
            Some("team-a")
        );
    }

    #[tokio::test]
    async fn test_run_test_openai_chat_ignores_empty_finish_reason_and_handles_gzip() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let sse_body = concat!(
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":\"\"}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":null}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(sse_body.as_bytes()).unwrap();
        let gz = encoder.finish().unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    gz.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&gz).await;
                let _ = socket.shutdown().await;
            }
        });

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "openai_chat".into(),
            base_url: format!("http://{addr}/v1"),
            api_key: "sk-test".into(),
            auth_scheme: Some("bearer".into()),
            is_full_url: Some(false),
            model: "deepseek-flash".into(),
            preset: Some("standard".into()),
            prompt: None,
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(result.success, "{:?}", result.error_message);
        assert_eq!(result.reply_preview.as_deref(), Some("OK"));
    }

    #[tokio::test]
    async fn test_run_test_retries_openai_chat_max_completion_tokens_on_400() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for attempt in 0..2 {
                if let Ok((mut socket, _)) = listener.accept().await {
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req_str = String::from_utf8_lossy(&buf[..n]);
                    let resp = if attempt == 0 {
                        assert!(req_str.contains("\"max_tokens\""));
                        concat!(
                            "HTTP/1.1 400 Bad Request\r\n",
                            "content-type: application/json\r\n",
                            "connection: close\r\n\r\n",
                            "{\"error\":{\"message\":\"Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.\"}}"
                        )
                    } else {
                        assert!(req_str.contains("\"max_completion_tokens\""));
                        concat!(
                            "HTTP/1.1 200 OK\r\n",
                            "content-type: application/json\r\n",
                            "connection: close\r\n\r\n",
                            "{\"choices\":[{\"message\":{\"content\":\"OK\"}}]}"
                        )
                    };
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            }
        });

        let result = ModelConnectivityService::run_test(ModelConnectivityTestRequest {
            protocol: "openai_chat".into(),
            base_url: format!("http://{addr}/v1"),
            api_key: "sk-o3".into(),
            auth_scheme: Some("bearer".into()),
            is_full_url: Some(false),
            model: "o3".into(),
            preset: Some("standard".into()),
            prompt: None,
            custom_user_agent: None,
            extra_headers: None,
            extra_body: None,
            timeout_secs: Some(5),
        })
        .await
        .unwrap();

        assert!(result.success, "{:?}", result.error_message);
        assert_eq!(result.reply_preview.as_deref(), Some("OK"));
    }
}
