//! 单供应商模型目录规划、卡片覆盖和发布模型列表。

use super::catalog_models::{
    apply_codex_reasoning_level_override, codex_catalog_model_entry, codex_catalog_model_specs,
    sink_row_windows, CodexCatalogModelSpec, RowWindows,
};
use super::catalog_templates::{
    codex_official_vendor_catalog_models, codex_vendor_catalog_model_entry,
    load_codex_classic_tool_template, load_codex_native_responses_template,
};
use super::official_models::{
    codex_official_model_entry, codex_openai_official_models, find_codex_official_model,
};
use super::{codex_native_gateway_rejects_web_search, codex_top_level_model, CodexCatalogPlan};
use crate::error::AppError;
use serde_json::{json, Value};

fn apply_codex_responses_lite(
    entries: &mut [Value],
    specs: &[CodexCatalogModelSpec],
    profile: CodexCatalogToolProfile,
    row_has_no_catalog: bool,
) {
    let official = if row_has_no_catalog && profile == CodexCatalogToolProfile::NativeResponses {
        codex_openai_official_models()
    } else {
        Vec::new()
    };
    for (entry, spec) in entries.iter_mut().zip(specs) {
        let lite = find_codex_official_model(&spec.model, &official)
            .and_then(|found| found.get("use_responses_lite"))
            == Some(&Value::Bool(true));
        if let Some(obj) = entry.as_object_mut() {
            if lite {
                obj.insert("use_responses_lite".to_string(), Value::Bool(true));
            } else if obj.get("use_responses_lite") == Some(&Value::Bool(true)) {
                obj.insert("use_responses_lite".to_string(), Value::Bool(false));
            }
        }
    }
}

/// Which Codex tool surface the generated model catalog should target.
///
/// - `ProxyChat`: agent-party's proxy takes over and converts Responses<->Chat,
///   so the catalog keeps Codex's default tool set (incl. the freeform
///   `apply_patch` custom tool, which the proxy rewrites to a function tool).
/// - `NativeResponses`: Codex talks directly to a provider's native
///   `/responses` endpoint (no proxy). Such gateways (e.g. Xiaomi MiMo,
///   MiniMax) reject `type=="custom"` tools, so the catalog must suppress the
///   freeform `apply_patch` and rely on `shell_type="shell_command"` for edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexCatalogToolProfile {
    ProxyChat,
    /// Copilot selects Responses or Chat per model, but both paths run through
    /// the local proxy. Keep proxy-compatible tools while disabling Codex's
    /// hosted web-search endpoint, which Copilot does not expose.
    Copilot,
    NativeResponses,
    /// Codex talks (through agent-party's proxy) to a native Anthropic Messages
    /// gateway. Like `NativeResponses` it must suppress Codex's freeform custom
    /// tools — the Responses→Anthropic transform keeps only `function` tools.
    /// Additionally the Codex `web_search` hosted tool is unusable on this path
    /// (the transform drops it), so it is always disabled — see
    /// `codex_disables_web_search`.
    Anthropic,
}

impl CodexCatalogToolProfile {
    /// Pick the catalog tool profile from a provider's `apiFormat` meta value.
    ///
    /// Prefer [`crate::proxy::providers::codex::resolve_codex_catalog_tool_profile`],
    /// which also honors settings-level `apiFormat` and the TOML `wire_api` (matching
    /// the proxy router). This string-only mapping is the fallback for non-Anthropic
    /// cases.
    pub fn from_api_format(api_format: Option<&str>) -> Self {
        match api_format {
            Some("anthropic") => CodexCatalogToolProfile::Anthropic,
            // Native (direct) Responses gateways reject Codex's freeform custom
            // tools (apply_patch, etc.); strip them via the NativeResponses profile.
            Some("openai_responses") => CodexCatalogToolProfile::NativeResponses,
            _ => CodexCatalogToolProfile::ProxyChat,
        }
    }
}

#[cfg(test)]
pub(super) fn codex_model_catalog_from_specs(
    specs: &[CodexCatalogModelSpec],
    template: &Value,
    profile: CodexCatalogToolProfile,
    default_context_window: u64,
) -> Value {
    let entries: Vec<Value> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            codex_catalog_model_entry(template, spec, index, profile, default_context_window)
        })
        .collect();

    json!({ "models": entries })
}

pub(super) fn codex_model_catalog_from_settings(
    settings: &Value,
    config_text: &str,
    profile: CodexCatalogToolProfile,
) -> Result<Option<Value>, AppError> {
    let specs = codex_catalog_model_specs(settings);
    if specs.is_empty() {
        return Ok(None);
    }
    let mut catalog = codex_catalog_from_specs_for_row(&specs, config_text, profile)?;
    if let Some(model) = codex_card_auto_review_model(settings) {
        apply_codex_auto_review_model(&mut catalog, model);
    }
    if codex_card_keeps_official_speed_tiers(settings) {
        apply_codex_official_speed_tiers(&mut catalog, config_text, profile);
    }
    Ok(Some(catalog))
}

/// 卡上的「保留官方 Fast 档」（`modelCatalog.officialSpeedTiers`）。和自动审批模型一样只在
/// 直连、路由下生效，聚合下不看。
fn codex_card_keeps_official_speed_tiers(settings: &Value) -> bool {
    settings
        .get("modelCatalog")
        .and_then(|catalog| catalog.get("officialSpeedTiers"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// 把官方的速度档还给镜像官方的 GPT 行（[`codex_official_model_entry`] 默认清空）。
///
/// Codex 只在目录行声明了这一档时才发 `service_tier`：没声明时 `config.toml` 里的
/// `service_tier = "fast"` 会被略过并打一条警告，声明了就照发 `"priority"`（0.166 实测）。
/// 所以只有后面接官方账号的中转（如 CPA）才该打开，而且打开后之前在官方卡下选过的 Fast
/// 会立刻在这家生效。只认原生 Responses：Chat 转换会把这个字段原样转给不认识它的上游。
fn apply_codex_official_speed_tiers(
    catalog: &mut Value,
    config_text: &str,
    profile: CodexCatalogToolProfile,
) {
    if profile != CodexCatalogToolProfile::NativeResponses
        || codex_official_vendor_catalog_models(config_text, profile).is_some()
    {
        return;
    }
    let Some(entries) = catalog.get_mut("models").and_then(Value::as_array_mut) else {
        return;
    };
    let official = codex_openai_official_models();
    for entry in entries.iter_mut() {
        let Some(slug) = entry.get("slug").and_then(Value::as_str) else {
            continue;
        };
        // 生成时按同一规则找官方条目：找得到的行就是镜像出来的那些。
        let Some(found) = find_codex_official_model(slug, &official) else {
            continue;
        };
        let tiers =
            ["service_tiers", "additional_speed_tiers"].map(|key| (key, found.get(key).cloned()));
        if let Some(obj) = entry.as_object_mut() {
            for (key, value) in tiers {
                if let Some(value) = value {
                    obj.insert(key.to_string(), value);
                }
            }
        }
    }
}

/// 卡上选的自动审批模型（`modelCatalog.autoReviewModel`），空串当作没选。只在直连、路由
/// 下生效：聚合下用聚合设置里的（`settings::codex_stack_auto_review_model`）。
fn codex_card_auto_review_model(settings: &Value) -> Option<&str> {
    settings
        .get("modelCatalog")
        .and_then(|catalog| catalog.get("autoReviewModel"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|model| !model.is_empty())
}

/// Codex 自动审批（Auto Review）用的模型：写进目录每一行的 `auto_review_model_override`。
/// Codex 按主模型那一行的这个字段选审批模型（codex-rs `ext/guardian-reviewer/src/model.rs`），
/// 主模型可以是目录里任何一行，所以每行都写。审批请求和主对话走同一家：直连、路由下只能
/// 选这一家目录里的模型，聚合下可以选别家发布的 `ccs-*` 模型。
///
/// 不写时 Codex 用供应商默认的 `codex-auto-review`，目录里没有它（第三方的目录）就由主模型
/// 自己审批。`model` 不在目录里时不写：Codex 照样会拿这个名字发请求，上游多半不认。
/// 返回是否写了。
pub(crate) fn apply_codex_auto_review_model(catalog: &mut Value, model: &str) -> bool {
    let Some(entries) = catalog.get_mut("models").and_then(Value::as_array_mut) else {
        return false;
    };
    if !entries
        .iter()
        .any(|entry| entry.get("slug").and_then(Value::as_str) == Some(model))
    {
        return false;
    }
    for entry in entries.iter_mut() {
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("auto_review_model_override".to_string(), json!(model));
        }
    }
    true
}

/// The catalog for one provider's models: its official vendor catalog when the
/// gateway ships one, otherwise the profile's template.
pub(super) fn codex_catalog_from_specs_for_row(
    specs: &[CodexCatalogModelSpec],
    config_text: &str,
    profile: CodexCatalogToolProfile,
) -> Result<Value, AppError> {
    let windows = RowWindows::of(config_text);
    // Vendors that publish an OFFICIAL Codex models.json for their native
    // `/responses` gateway get it mirrored verbatim instead of the neutral
    // template: its freeform apply_patch, vendor harness base_instructions and
    // reasoning levels are load-bearing (the harness tells the model to use
    // apply_patch, so catalog and harness must stay consistent).
    if let Some(vendor_models) = codex_official_vendor_catalog_models(config_text, profile) {
        let entries: Vec<Value> = specs
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let mut entry = codex_vendor_catalog_model_entry(&vendor_models, spec, index);
                if windows.window.is_some()
                    || windows.limit.is_some()
                    || spec.context_window.is_some()
                {
                    sink_row_windows(&mut entry, &windows, true);
                }
                entry
            })
            .collect();
        return Ok(json!({ "models": entries }));
    }

    let configured_context_window = windows.window;
    let default_context_window = configured_context_window.unwrap_or(128_000);

    // Native providers use the bundled clean template (no freeform apply_patch);
    // ProxyChat and Copilot clone the bundled classic tool template so their
    // proxy paths retain custom<->function tool support.
    let template = match profile {
        CodexCatalogToolProfile::NativeResponses | CodexCatalogToolProfile::Anthropic => {
            load_codex_native_responses_template()
        }
        CodexCatalogToolProfile::ProxyChat | CodexCatalogToolProfile::Copilot => {
            load_codex_classic_tool_template()
        }
    };
    // 命中 OpenAI 官方条目的行照搬官方（写了目录之后 Codex 只认文件里的条目，通用模板
    // 会顶掉 GPT 自己的提示词），其余行照旧按模板生成。Responses→Anthropic 的转换会丢掉
    // 官方条目里的 custom 工具，这条路不照搬。Copilot 仍按自身的目录配置生成，
    // 保留账号模型的上下文窗口和并行工具能力，而不是套用官方 GPT 的能力。
    let official = match profile {
        CodexCatalogToolProfile::Anthropic | CodexCatalogToolProfile::Copilot => Vec::new(),
        CodexCatalogToolProfile::NativeResponses | CodexCatalogToolProfile::ProxyChat => {
            codex_openai_official_models()
        }
    };
    let entries: Vec<Value> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let mut entry = match find_codex_official_model(&spec.model, &official) {
                Some(found) => {
                    let mut entry = codex_official_model_entry(
                        found,
                        &spec.model,
                        index,
                        profile,
                        // Match Codex's global override and Stack's sink_row_windows:
                        // a provider-wide window takes precedence over a model's.
                        configured_context_window.or(spec.context_window),
                        spec.display_name.as_deref(),
                    );
                    if let Some(obj) = entry.as_object_mut() {
                        apply_codex_reasoning_level_override(
                            obj,
                            found.get("default_reasoning_level").and_then(Value::as_str),
                            spec,
                        );
                    }
                    entry
                }
                None => codex_catalog_model_entry(
                    &template,
                    spec,
                    index,
                    profile,
                    default_context_window,
                ),
            };
            // A changed window needs a matching compaction threshold in single-provider
            // catalogs too. Otherwise an official/template threshold can stay at 244800
            // even after the user requests 1M. Keep untouched official defaults intact.
            if windows.window.is_some() || windows.limit.is_some() || spec.context_window.is_some()
            {
                sink_row_windows(&mut entry, &windows, true);
            }
            entry
        })
        .collect();
    Ok(json!({ "models": entries }))
}

/// 要不要关掉 web_search：Responses→Anthropic 的转换会丢掉这个内置工具，Copilot 也不
/// 提供这个托管工具，两者一律关；原生
/// Responses 网关按拒收名单判定（MiMo、LongCat、MiniMax 等按域名或模型品牌，Qwen3-Coder
/// 按模型）；其余保持 Codex 的默认。只在有模型目录时才看名单。
pub(crate) fn codex_disables_web_search(
    settings: &Value,
    config_text: &str,
    profile: CodexCatalogToolProfile,
) -> bool {
    match profile {
        CodexCatalogToolProfile::Anthropic | CodexCatalogToolProfile::Copilot => true,
        CodexCatalogToolProfile::NativeResponses => {
            !codex_catalog_model_specs(settings).is_empty()
                && codex_native_gateway_rejects_web_search(config_text)
        }
        CodexCatalogToolProfile::ProxyChat => false,
    }
}

/// 在内存里算出模型目录，不写盘。`config_text` 是归一化后的配置（选路、路由表地址、
/// 模型名、窗口），见 `CodexProjection::catalog_input_text`。
pub(crate) fn plan_codex_model_catalog(
    settings: &Value,
    config_text: &str,
    profile: CodexCatalogToolProfile,
) -> Result<CodexCatalogPlan, AppError> {
    Ok(CodexCatalogPlan {
        catalog: codex_model_catalog_from_settings(settings, config_text, profile)?,
    })
}

/// 只含一个模型的目录（GPT 模型照样镜像官方条目）：行里没配目录、又得盖掉别家留下的目录
/// 指针时用（`-c` 删不掉键）。
pub(crate) fn codex_single_model_catalog(
    model: &str,
    config_text: &str,
    profile: CodexCatalogToolProfile,
) -> Result<Value, AppError> {
    let specs = [CodexCatalogModelSpec {
        model: model.to_string(),
        ..CodexCatalogModelSpec::default()
    }];
    let mut catalog = codex_catalog_from_specs_for_row(&specs, config_text, profile)?;
    // 行里本来就没配目录：Lite 跟 Codex 自己的默认（同 `codex_stack_third_party_rows`）。
    if let Some(Value::Array(entries)) = catalog.get_mut("models") {
        apply_codex_responses_lite(entries, &specs, profile, true);
    }
    Ok(catalog)
}

/// 一家第三方供应商发布的模型：行里的模型目录；没有配置目录时只有行的 `model`。
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn codex_published_specs(
    settings: &Value,
    config_text: &str,
) -> Vec<CodexCatalogModelSpec> {
    let specs = codex_catalog_model_specs(settings);
    if !specs.is_empty() {
        return specs;
    }
    codex_top_level_model(config_text)
        .map(|model| {
            vec![CodexCatalogModelSpec {
                model,
                ..CodexCatalogModelSpec::default()
            }]
        })
        .unwrap_or_default()
}

/// Stack 模型用：一家第三方供应商发布的模型名（按目录顺序）。`config_text` 是行里的
/// `config`（只读顶层 `model`）。
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn codex_published_models(settings: &Value, config_text: &str) -> Vec<String> {
    codex_published_specs(settings, config_text)
        .into_iter()
        .map(|spec| spec.model)
        .collect()
}
