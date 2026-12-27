//! 供应商与模型节点的原生字段校验。

use crate::error::AppError;
use serde_json::Value;

/// `api` on a provider node, as omp v18.12's models.yml schema enumerates it.
/// omp rejects the whole file — every custom provider — when one node is invalid,
/// so an unknown value is refused here rather than written.
const APIS: &[&str] = &[
    "openai-completions",
    "openai-responses",
    "openai-codex-responses",
    "azure-openai-responses",
    "anthropic-messages",
    "bedrock-converse-stream",
    "google-generative-ai",
    "google-gemini-cli",
    "google-vertex",
    "openrouter-decisions",
    "openai-decisions",
    "workers-ai-systemone",
    "typesafe",
];

/// Runner APIs a single model may also name (omp's `RUNNER_API_KINDS`, minus web search).
const MODEL_ONLY_APIS: &[&str] = &[
    "openai-images",
    "openrouter-images",
    "xai-tts",
    "openai-speech",
    "openai-embeddings",
    "openrouter-rerank",
    "openrouter-video",
    "openai-transcriptions",
];

/// Enumerated `compat` fields, as omp v18.12's models.yml schema lists them. A Pi value
/// such as `thinkingFormat: deepseek` would make omp drop every custom provider.
const COMPAT_ENUMS: &[(&str, &[&str])] = &[
    ("maxTokensField", &["max_completion_tokens", "max_tokens"]),
    (
        "reasoningContentField",
        &["reasoning_content", "reasoning", "reasoning_text"],
    ),
    (
        "thinkingFormat",
        &["openai", "openrouter", "zai", "qwen", "qwen-chat-template"],
    ),
    ("cacheControlFormat", &["anthropic"]),
    ("toolStrictMode", &["all_strict", "none"]),
    (
        "streamMarkupHealingPattern",
        &["kimi", "dsml", "qwen", "thinking"],
    ),
    ("promptCacheMode", &["none", "automatic", "explicit"]),
];

/// `discovery.type` values omp v18.12 accepts.
const DISCOVERY_TYPES: &[&str] = &[
    "ollama",
    "llama.cpp",
    "lm-studio",
    "openai-models-list",
    "proxy",
    "litellm",
    "apple-foundation-models",
];

pub(super) fn invalid_provider() -> AppError {
    AppError::Config("omp.errors.invalidProvider".into())
}

pub(super) fn check_type(
    node: &Value,
    keys: &[&str],
    check: impl Fn(&Value) -> bool,
) -> Result<(), AppError> {
    for key in keys {
        if node.get(key).is_some_and(|v| !check(v)) {
            return Err(invalid_provider());
        }
    }
    Ok(())
}

pub(super) fn string_map(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|m| m.values().all(Value::is_string))
}

pub(super) fn check_common(node: &Value, apis: &[&[&str]]) -> Result<(), AppError> {
    if !node.is_object() {
        return Err(invalid_provider());
    }
    check_type(node, &["baseUrl", "apiKey"], |v| {
        v.as_str().is_some_and(|s| !s.is_empty())
    })?;
    check_type(node, &["api"], |v| {
        v.as_str()
            .is_some_and(|s| apis.iter().any(|list| list.contains(&s)))
    })?;
    check_type(node, &["headers"], string_map)?;
    if let Some(remote_compaction) = node.get("remoteCompaction") {
        check_remote_compaction(remote_compaction)?;
    }
    if let Some(compat) = node.get("compat") {
        check_compat(compat)?;
        if let Some(when_thinking) = compat.get("whenThinking") {
            check_compat(when_thinking)?;
        }
    }
    Ok(())
}

fn check_remote_compaction(value: &Value) -> Result<(), AppError> {
    let Some(object) = value.as_object() else {
        return Err(invalid_provider());
    };
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "enabled"
                | "api"
                | "endpoint"
                | "model"
                | "v2StreamingEnabled"
                | "v2Endpoint"
                | "streamingEndpoint"
        )
    }) {
        return Err(invalid_provider());
    }
    check_type(value, &["enabled", "v2StreamingEnabled"], Value::is_boolean)?;
    check_type(value, &["api"], |v| {
        v.as_str().is_some_and(|api| APIS.contains(&api))
    })?;
    check_type(
        value,
        &["endpoint", "model", "v2Endpoint", "streamingEndpoint"],
        |v| v.as_str().is_some_and(|s| !s.is_empty()),
    )
}

pub(super) fn check_compat(compat: &Value) -> Result<(), AppError> {
    if !compat.is_object() {
        return Err(invalid_provider());
    }
    check_type(
        compat,
        &[
            "supportsStore",
            "supportsDeveloperRole",
            "supportsReasoningEffort",
            "supportsUsageInStreaming",
            "requiresToolResultName",
            "requiresMistralToolIds",
            "requiresAssistantAfterToolResult",
            "requiresThinkingAsText",
            "supportsStrictMode",
        ],
        Value::is_boolean,
    )?;
    for (key, allowed) in COMPAT_ENUMS {
        check_type(compat, &[key], |v| {
            v.as_str().is_some_and(|s| allowed.contains(&s))
        })?;
    }
    if let Some(map) = compat.get("reasoningEffortMap") {
        if !map.is_object() {
            return Err(invalid_provider());
        }
        // omp declares these six levels and keeps any other key as is.
        check_type(
            map,
            &["minimal", "low", "medium", "high", "xhigh", "max"],
            Value::is_string,
        )?;
    }
    Ok(())
}

/// Validate the one node Agent Party writes. Other providers in the file are never judged.
pub fn validate_provider(id: &str, node: &Value) -> Result<(), AppError> {
    if id.trim().is_empty() {
        return Err(invalid_provider());
    }
    check_common(node, &[APIS])?;
    check_type(node, &["auth"], |v| {
        matches!(v.as_str(), Some("apiKey" | "none" | "oauth"))
    })?;
    check_type(
        node,
        &["authHeader", "disableStrictTools"],
        Value::is_boolean,
    )?;
    check_type(node, &["requestMetadata"], string_map)?;
    let models = match node.get("models") {
        None => &[][..],
        Some(v) => v.as_array().ok_or_else(invalid_provider)?.as_slice(),
    };
    if models.is_empty() {
        // An override-only node must still override something (omp's own rule).
        let overrides = [
            "baseUrl",
            "headers",
            "apiKey",
            "compat",
            "disableStrictTools",
            "guardrailIdentifier",
            "requestMetadata",
            "remoteCompaction",
            "discovery",
        ];
        if !overrides.iter().any(|k| {
            node.get(k).is_some_and(|value| match value {
                Value::Bool(b) => *b,
                Value::String(s) => !s.is_empty(),
                _ => !value.is_null(),
            })
        }) && node.get("auth").and_then(Value::as_str) != Some("none")
            && node
                .get("modelOverrides")
                .and_then(Value::as_object)
                .is_none_or(|m| m.is_empty())
        {
            return Err(invalid_provider());
        }
    } else if node.get("baseUrl").is_none()
        || (node.get("apiKey").is_none()
            && !matches!(
                node.get("auth").and_then(Value::as_str),
                Some("none" | "oauth")
            ))
    {
        return Err(invalid_provider());
    }
    for model in models {
        check_common(model, &[APIS, MODEL_ONLY_APIS])?;
        if model
            .get("id")
            .and_then(Value::as_str)
            .is_none_or(|id| id.is_empty())
            || (model.get("api").is_none() && node.get("api").is_none())
        {
            return Err(invalid_provider());
        }
        check_type(model, &["input"], |v| {
            v.as_array().is_some_and(|a| {
                a.iter()
                    .all(|v| matches!(v.as_str(), Some("text" | "image")))
            })
        })?;
        check_type(model, &["contextWindow", "maxTokens"], |v| {
            v.as_f64().is_some_and(|n| n > 0.0)
        })?;
        if let Some(cost) = model.get("cost") {
            if !cost.is_object()
                || ["input", "output", "cacheRead", "cacheWrite"]
                    .iter()
                    .any(|k| cost.get(k).is_none_or(|v| !v.is_number()))
            {
                return Err(invalid_provider());
            }
        }
    }
    // Proxy discovery supplies its API at runtime, as in omp's native validator.
    if let Some(discovery) = node.get("discovery") {
        let kind = discovery.get("type").and_then(Value::as_str);
        if !kind.is_some_and(|kind| DISCOVERY_TYPES.contains(&kind))
            || (kind != Some("proxy") && node.get("api").is_none())
            || (discovery.get("injectV1").is_some() && kind != Some("openai-models-list"))
        {
            return Err(invalid_provider());
        }
        check_type(discovery, &["injectV1"], Value::is_boolean)?;
        check_type(discovery, &["timeoutMs"], |v| {
            v.as_f64().is_some_and(|n| n > 0.0 && n.is_finite())
        })?;
    }
    Ok(())
}
