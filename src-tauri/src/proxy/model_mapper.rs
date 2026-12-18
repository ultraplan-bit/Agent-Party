#![cfg_attr(not(test), allow(dead_code))]
//! 模型映射模块
//!
//! 在请求转发前，根据 Provider 配置替换请求中的模型名称

use crate::claude_desktop_config::ONE_M_CONTEXT_MARKER;
use crate::provider::Provider;
use serde_json::Value;

/// 模型映射配置
pub struct ModelMapping {
    pub haiku_model: Option<String>,
    pub sonnet_model: Option<String>,
    pub opus_model: Option<String>,
    pub fable_model: Option<String>,
    pub subagent_model: Option<String>,
    pub default_model: Option<String>,
}

impl ModelMapping {
    /// 从 Provider 配置中提取模型映射
    pub fn from_provider(provider: &Provider) -> Self {
        let env = provider.settings_config.get("env");

        Self {
            haiku_model: env
                .and_then(|e| e.get("ANTHROPIC_DEFAULT_HAIKU_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            sonnet_model: env
                .and_then(|e| e.get("ANTHROPIC_DEFAULT_SONNET_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            opus_model: env
                .and_then(|e| e.get("ANTHROPIC_DEFAULT_OPUS_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            fable_model: env
                .and_then(|e| e.get("ANTHROPIC_DEFAULT_FABLE_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            subagent_model: env
                .and_then(|e| e.get("CLAUDE_CODE_SUBAGENT_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            default_model: env
                .and_then(|e| e.get("ANTHROPIC_MODEL"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
        }
    }

    /// 根据原始模型名称获取映射后的模型
    pub fn map_model(&self, original_model: &str) -> String {
        let model_lower = original_model.to_lowercase();

        // 1. 按模型类型匹配
        if model_lower.contains("fable") {
            if let Some(ref m) = self.fable_model {
                return m.clone();
            }
            // 未单独配置 fable 档时归入 opus 档，与 Claude Code 官方
            // 分类器降级方向一致（fable→opus），避免落到 default 失去层级。
            if let Some(ref m) = self.opus_model {
                return m.clone();
            }
        }
        if model_lower.contains("haiku") {
            if let Some(ref m) = self.haiku_model {
                return m.clone();
            }
        }
        if model_lower.contains("opus") {
            if let Some(ref m) = self.opus_model {
                return m.clone();
            }
        }
        if model_lower.contains("sonnet") {
            if let Some(ref m) = self.sonnet_model {
                return m.clone();
            }
        }

        if let Some(ref m) = self.subagent_model {
            if strip_one_m_suffix_for_upstream(original_model) == strip_one_m_suffix_for_upstream(m)
            {
                return original_model.to_string();
            }
            // 接管时子代理模型会换成 Claude Code 目录里的 id（`claude-opus-5.5` →
            // `claude-opus-5-5`）。那一档没配时下面的默认模型会把它吞掉，所以目录形态
            // 也要认成同一个子代理模型，送回行里配置的原值。
            if strip_one_m_suffix_for_upstream(original_model)
                == strip_one_m_suffix_for_upstream(
                    &crate::live::project::claude::client_model_for_subagent(m),
                )
            {
                return m.clone();
            }
        }

        // 2. 默认模型
        if let Some(ref m) = self.default_model {
            return m.clone();
        }

        // 3. 无映射，保持原样
        original_model.to_string()
    }
}

/// Claude Code 通过 `[1M]` 后缀声明 100 万上下文能力；上游 API
/// 通常不接受这个本地能力标记，转发前需要剥离。
pub fn strip_one_m_suffix_for_upstream(model: &str) -> &str {
    let trimmed = model.trim_end();
    let marker = ONE_M_CONTEXT_MARKER.as_bytes();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= marker.len()
        && bytes[bytes.len() - marker.len()..].eq_ignore_ascii_case(marker)
    {
        return trimmed[..trimmed.len() - marker.len()].trim_end();
    }
    model
}

/// Codex 故障转移换家时的模型名。
///
/// Codex 的客户端配置写的是路由那家的真实模型名（没有 Claude 那样的档位别名），故障转移
/// 换到别家时原样发过去，别家多半不认（MiniMax 回 400 unknown model，队列就此停下）。
/// 这家发布的模型（目录里的，或行里的 `model`）里没有请求的模型名时，换成这家行里的
/// `model`；认得的照发。只在故障转移开着时调用：关着时只有一家，用户选的模型原样发。
/// 转移成功后路由会记到新的那家，客户端却还发原来的名字，所以按「这家认不认」判断，
/// 不按「是不是路由那家」判断。
pub fn map_codex_failover_model(mut body: Value, provider: &Provider) -> Value {
    let Some(requested) = body.get("model").and_then(Value::as_str) else {
        return body;
    };
    let config = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .unwrap_or("");
    let Some(own) = crate::codex_config::codex_top_level_model(config) else {
        // 行里没有模型（官方卡等）：不知道该换成什么，原样发。
        return body;
    };
    if requested == own
        || crate::codex_config::codex_published_models(&provider.settings_config, config)
            .iter()
            .any(|model| model == requested)
    {
        return body;
    }
    log::info!(
        "[ModelMapper] Codex 故障转移到 {}：这家没有模型 {requested}，改用 {own}",
        provider.name
    );
    body["model"] = serde_json::json!(own);
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_failover_swaps_in_the_targets_own_model_when_it_does_not_serve_the_request() {
        let minimax = codex_provider(
            "MiniMax",
            json!({"config": "model = \"MiniMax-M3\"\nmodel_provider = \"custom\"\n"}),
        );
        let body = json!({"model": "kimi-k3", "input": []});
        let result = map_codex_failover_model(body, &minimax);
        assert_eq!(result["model"], "MiniMax-M3");
        assert_eq!(result["input"], json!([]));
    }

    fn codex_provider(name: &str, config: Value) -> Provider {
        Provider::with_id(name.into(), name.into(), config, None)
    }

    #[test]
    fn codex_failover_keeps_a_model_the_target_publishes() {
        let kimi = codex_provider(
            "Kimi",
            json!({
                "config": "model = \"k3\"\n",
                "modelCatalog": {"models": [{"model": "k3"}, {"model": "k3.1-pro"}]}
            }),
        );
        for model in ["k3", "k3.1-pro"] {
            let result = map_codex_failover_model(json!({ "model": model }), &kimi);
            assert_eq!(result["model"], model);
        }
    }

    #[test]
    fn codex_failover_leaves_rows_without_a_model_alone() {
        let official = codex_provider("OpenAI Official", json!({"config": ""}));
        let result = map_codex_failover_model(json!({"model": "gpt-6-astra"}), &official);
        assert_eq!(result["model"], "gpt-6-astra");
    }
}
