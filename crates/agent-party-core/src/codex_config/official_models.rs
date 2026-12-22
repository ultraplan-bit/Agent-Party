//! 官方模型目录缓存、匹配和第三方镜像。

use super::catalog_templates::load_codex_classic_tool_template;
#[cfg(not(test))]
use super::load_codex_bundled_models;
use super::{normalize_codex_native_rows, CodexCatalogToolProfile};
use serde_json::{json, Value};

/// Codex 自带的 OpenAI 官方模型列表（`codex debug models --bundled`），给第三方的 GPT
/// 行按模型名找官方条目用。只缓存成功读到的列表：Codex 升级后要重启 Agent Party 才换新。
#[cfg(not(test))]
static CODEX_OPENAI_OFFICIAL_MODELS_CACHE: std::sync::Mutex<Option<Vec<Value>>> =
    std::sync::Mutex::new(None);

/// 编译期内置的 gpt-5.5：本机没有可用的 `codex` 时唯一的官方条目。
fn codex_static_official_models() -> Vec<Value> {
    normalize_codex_native_rows(vec![load_codex_classic_tool_template()]).unwrap_or_default()
}

/// 和账号无关的 OpenAI 官方模型列表。不用 `models_cache.json`：它是哪个账号、哪个版本
/// 写的证明不了（见 `codex_official_models`）。
#[cfg(not(test))]
pub(super) fn codex_openai_official_models() -> Vec<Value> {
    // 持锁加载：并发的首次调用排队等结果，不会同时各跑一遍 `codex`；没读到就不缓存。
    use crate::sync_utils::MutexExt;
    let mut cache = CODEX_OPENAI_OFFICIAL_MODELS_CACHE.lock_recover();
    if cache.is_none() {
        *cache = load_codex_bundled_models()
            .ok()
            .and_then(normalize_codex_native_rows);
    }
    cache.clone().unwrap_or_else(codex_static_official_models)
}

#[cfg(test)]
pub(super) fn codex_openai_official_models() -> Vec<Value> {
    CODEX_OPENAI_OFFICIAL_MODELS_OVERRIDE
        .with(|rows| rows.borrow().clone())
        .unwrap_or_else(codex_static_official_models)
}

/// 按 Codex 自己查模型信息的规则找官方条目（codex-rs `models-manager/src/manager.rs` 的
/// `construct_model_info_from_candidates`）：先按最长前缀，没有再去掉一层命名空间
/// （`openai/gpt-5.5`）重试；区分大小写。结果就是没有 Agent Party 的目录时 Codex 会用的那条。
pub(super) fn find_codex_official_model<'a>(
    model: &str,
    candidates: &'a [Value],
) -> Option<&'a Value> {
    fn longest_prefix<'a>(model: &str, candidates: &'a [Value]) -> Option<&'a Value> {
        candidates
            .iter()
            .filter_map(|candidate| {
                let slug = candidate.get("slug").and_then(Value::as_str)?;
                (!slug.is_empty() && model.starts_with(slug)).then_some((slug.len(), candidate))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, candidate)| candidate)
    }

    longest_prefix(model, candidates).or_else(|| {
        let (namespace, suffix) = model.split_once('/')?;
        let simple_namespace = !namespace.is_empty()
            && namespace
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if suffix.contains('/') || !simple_namespace {
            return None;
        }
        longest_prefix(suffix, candidates)
    })
}

/// 第三方供应商上命中官方的 GPT 行：保留官方的提示词和工具，窗口与档位接受显式覆盖，
/// 未配置时保持官方默认。其余只改掉属于官方账号或官方后端的字段。
pub(super) fn codex_official_model_entry(
    official: &Value,
    model: &str,
    priority: usize,
    profile: CodexCatalogToolProfile,
    context_window: Option<u64>,
    display_name: Option<&str>,
) -> Value {
    let mut entry = official.clone();
    let Some(obj) = entry.as_object_mut() else {
        return json!({});
    };
    // 前缀、命名空间命中的别名（`gpt-5.5-high`）不冒用官方的显示名；用户填的显示名只影响
    // 选择器里的文字，照用。
    if let Some(name) = display_name {
        obj.insert("display_name".to_string(), json!(name));
    } else if obj.get("slug").and_then(Value::as_str) != Some(model) {
        obj.insert("display_name".to_string(), json!(model));
    }
    obj.insert("slug".to_string(), json!(model));
    obj.insert("priority".to_string(), json!(1000 + priority));
    if let Some(window) = context_window {
        obj.insert("context_window".to_string(), json!(window));
        // Codex clamps model_context_window to max_context_window. A stale
        // official maximum would silently cap the user's explicit window.
        obj.insert("max_context_window".to_string(), json!(window));
    }
    // 官方隐藏的条目用户明确写了，也要出现在选择器里。
    obj.insert("visibility".to_string(), json!("list"));
    // 速度档、升级提示归官方账号。
    obj.insert("service_tiers".to_string(), json!([]));
    obj.insert("additional_speed_tiers".to_string(), json!([]));
    obj.insert("availability_nux".to_string(), Value::Null);
    obj.insert("upgrade".to_string(), Value::Null);
    // 第三方不支持 Responses Lite 协议。
    obj.insert("use_responses_lite".to_string(), Value::Bool(false));
    if profile == CodexCatalogToolProfile::ProxyChat {
        // 同 `codex_catalog_model_entry`：严格的 Chat 网关拒收 `original` 精度的图片。
        obj.insert("supports_image_detail_original".to_string(), json!(false));
    }
    entry
}

/// 官方镜像在没有用户覆盖时的样子（反向解析拿它比对）。
pub(super) fn codex_official_mirror_baseline(official: &Value, model: &str) -> Value {
    codex_official_model_entry(
        official,
        model,
        0,
        CodexCatalogToolProfile::NativeResponses,
        None,
        None,
    )
}

/// 除窗口外，反向解析会保留的显示名、模态、并行工具调用是否和官方镜像一致。
/// 镜像的官方能力不用存回表单，显式窗口、显示名另行还原。用户改过显示名的镜像
/// 仍带官方的 `description`；旧版 ProxyChat 克隆模板时把 `description` 写成显示名，
/// 靠这一点区分，免得把旧行误当镜像、丢掉用户填的窗口。
pub(super) fn is_codex_official_mirror(entry: &Value, model: &str, official: &Value) -> bool {
    let expected = codex_official_mirror_baseline(official, model);
    // 旧格式只有 base_instructions。提示词和工具也须匹配，避免把 Anthropic
    // 通用模板或从其他模型克隆的 Chat 条目误认成官方镜像。
    if entry
        .get("model_messages")
        .and_then(|messages| messages.get("instructions_template"))
        .is_none()
        && ["base_instructions", "apply_patch_tool_type"]
            .iter()
            .any(|key| entry.get(*key) != expected.get(*key))
    {
        return false;
    }
    let renamed_mirror = entry.get("description") == expected.get("description")
        && entry.get("description") != entry.get("display_name");
    (renamed_mirror || entry.get("display_name") == expected.get("display_name"))
        && ["input_modalities", "supports_parallel_tool_calls"]
            .iter()
            .all(|key| entry.get(*key) == expected.get(*key))
}
#[cfg(test)]
thread_local! {
    /// 测试里的官方列表（`None` 时只有编译期内置的 gpt-5.5），不跑本机的 `codex`。
    pub(super) static CODEX_OPENAI_OFFICIAL_MODELS_OVERRIDE: std::cell::RefCell<Option<Vec<Value>>> =
        const { std::cell::RefCell::new(None) };
}
