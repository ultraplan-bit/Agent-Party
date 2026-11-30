//! 聚合供应商目录与共享历史、子代理工具配置。

use super::catalog::{codex_catalog_from_specs_for_row, codex_published_specs};
use super::catalog_models::{
    codex_catalog_model_specs, sink_row_windows, CodexCatalogModelSpec, RowWindows,
};
use super::official_models::{codex_openai_official_models, find_codex_official_model};
use super::CodexCatalogToolProfile;
use crate::error::AppError;
use serde_json::{json, Value};

/// 合并目录里的一家第三方供应商。
pub(crate) struct CodexCatalogRow<'a> {
    pub settings: &'a Value,
    /// 这一家归一化后的配置（`CodexProjection::catalog_input_text`）：地址、模型名、窗口。
    pub config_text: &'a str,
    /// 这一家自己的工具 profile：各家的请求走各自的转换，目录要和转换对得上。
    pub profile: CodexCatalogToolProfile,
}

/// 合并目录里的一家 Stack 供应商。
pub(crate) struct CodexStackCatalogMember<'a> {
    pub key: &'a str,
    pub provider_name: &'a str,
    pub row: CodexCatalogRow<'a>,
}

/// 合并目录里路由那家的行。
pub(crate) enum CodexStackRoute<'a> {
    /// 第三方路由：按它的行生成。
    ThirdParty(CodexCatalogRow<'a>),
    /// 官方路由：官方模型列表的原生行（已补齐、已校验），原样保留；`config_text` 是
    /// 官方卡归一化后的配置，只取窗口键。
    Official {
        native: Vec<Value>,
        config_text: &'a str,
    },
}

/// 合并目录里 Stack 行统一的 `comp_hash`。Codex 在一个会话记下的值变了时，会先用**上一个
/// 模型**压缩一次（codex-rs `maybe_run_previous_model_inline_compact`）；模板带来的值会随
/// 来源漂移（DeepSeek 官方目录是 "3000"，镜像官方的 GPT 行也是），固定值才稳定。
///
/// 第三方路由那家的行也写这个值：否则在它和 Stack 行之间切换都要先用上一家压缩，上一家
/// 不可用（额度用完）时压缩失败，而自定义供应商不会改用当前模型重试，会话从此每轮都卡在
/// 上一家（#8485）。代价是加进第一家、移除最后一家时，路由上原本带值的会话会用路由那家
/// 自己的模型压缩一次。官方路由的原生行不改：失败时 Codex 会改用当前模型重试，官方的
/// 压缩语义也要保留。
const CODEX_STACK_COMP_HASH: &str = "agent-party";

/// 让一行加入合并目录里共用历史的那组：`comp_hash` 按工具协议分组，同协议的行共用一个值。
///
/// 镜像官方条目的第三方 GPT 行带着 `tool_mode: "code_mode_only"`，shell 调用在历史里是
/// custom 工具 `exec`；其余第三方行是 direct，只有 `exec_command`。两者若共用一个值，切换时
/// 不压缩，direct 模型会照着历史调用不存在的 `exec`，每轮都报 `unsupported call: exec`
/// （#8676）。所以协议不同就分开：跨组切换先用上一家压缩，把对方协议的调用收进摘要；
/// 组内切换照旧不压缩（#8485）。代价是跨组切换时上一家若不可用，压缩会失败，#8485 在这条
/// 路径上回来；组内换一家或新开会话都能绕开。direct 行沿用 [`CODEX_STACK_COMP_HASH`]，
/// 老会话记下的值不变。
fn join_stack_history(obj: &mut serde_json::Map<String, Value>) {
    let comp_hash = match obj.get("tool_mode").and_then(Value::as_str) {
        Some(mode) => format!("{CODEX_STACK_COMP_HASH}-{mode}"),
        None => CODEX_STACK_COMP_HASH.to_string(),
    };
    obj.insert("comp_hash".to_string(), json!(comp_hash));
}

/// Stack 名单非空时的模型目录：路由那家的行在前，各 Stack 供应商的行按名单顺序在后，
/// `priority` 统一重新编号。
///
/// 窗口类全局键（`model_context_window`、`model_auto_compact_token_limit`）这时不写进
/// `config.toml`（Codex 会拿它覆盖所有行），改由各家写进自己的行，见 [`sink_row_windows`]。
///
/// `classic_subagents`：每一行都改用经典子 agent 工具，见 [`CODEX_CLASSIC_SUBAGENTS`]。
pub(crate) fn plan_codex_stack_catalog(
    route: CodexStackRoute<'_>,
    stack: &[CodexStackCatalogMember<'_>],
    classic_subagents: bool,
) -> Result<Value, AppError> {
    let mut entries = match route {
        CodexStackRoute::ThirdParty(row) => {
            let mut rows = codex_stack_third_party_rows(&row)?;
            for entry in &mut rows {
                if let Some(obj) = entry.as_object_mut() {
                    join_stack_history(obj);
                }
            }
            rows
        }
        CodexStackRoute::Official {
            mut native,
            config_text,
        } => {
            // 按官方的 priority 排好再重新编号，模型选择器里的顺序和默认模型都不变。
            native.sort_by_key(|entry| {
                entry
                    .get("priority")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX)
            });
            let windows = RowWindows::of(config_text);
            for entry in &mut native {
                sink_row_windows(entry, &windows, false);
            }
            native
        }
    };
    for member in stack {
        for mut entry in codex_stack_third_party_rows(&member.row)? {
            let Some(obj) = entry.as_object_mut() else {
                continue;
            };
            join_stack_history(obj);
            let Some(model) = obj.get("slug").and_then(Value::as_str).map(str::to_string) else {
                continue;
            };
            let display = obj
                .get("display_name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| model.clone());
            obj.insert(
                "slug".to_string(),
                json!(crate::mode::stack::encode(
                    &crate::app_config::AppType::Codex,
                    member.key,
                    &model,
                    false,
                )),
            );
            obj.insert(
                "display_name".to_string(),
                json!(crate::mode::stack::display_name(
                    &display,
                    member.provider_name
                )),
            );
            let window = obj
                .get("context_window")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            obj.insert(
                "description".to_string(),
                json!(crate::mode::stack::model_description(&model, window)),
            );
            entries.push(entry);
        }
    }
    for (index, entry) in entries.iter_mut().enumerate() {
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("priority".to_string(), json!(index + 1));
            if classic_subagents {
                obj.insert(
                    "multi_agent_version".to_string(),
                    json!(CODEX_CLASSIC_SUBAGENTS),
                );
            }
        }
    }
    Ok(json!({ "models": entries }))
}

/// Codex 按目录行的 `multi_agent_version` 决定子 agent 用哪套工具（codex-rs
/// `session/turn_context.rs`）。新版（`"v2"`）把派给子 agent 的任务交给主 agent 那家后端加密，
/// 子 agent 换到别家就解不开；经典（`"v1"`）的任务是明文。聚合模式下主、子 agent 可以是不同
/// 的供应商，用户打开设置后每一行都写经典（包括官方行：官方签发的密文第三方同样解不开）。
/// `config.toml` 里 `[features] multi_agent_v2 = true` 比目录优先，这时写了也不生效。
const CODEX_CLASSIC_SUBAGENTS: &str = "v1";

/// 一家第三方供应商在合并目录里的行（`comp_hash` 保持模板的值，由调用方经
/// [`join_stack_history`] 统一改写）。
pub(crate) fn codex_stack_third_party_rows(
    row: &CodexCatalogRow<'_>,
) -> Result<Vec<Value>, AppError> {
    let specs = codex_published_specs(row.settings, row.config_text);
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let catalog = codex_catalog_from_specs_for_row(&specs, row.config_text, row.profile)?;
    let mut entries = match catalog {
        Value::Object(mut obj) => match obj.remove("models") {
            Some(Value::Array(entries)) => entries,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let follows_codex_default = codex_catalog_model_specs(row.settings).is_empty();
    let windows = RowWindows::of(row.config_text);
    for entry in &mut entries {
        sink_row_windows(entry, &windows, true);
    }
    apply_codex_responses_lite(&mut entries, &specs, row.profile, follows_codex_default);
    Ok(entries)
}

/// 决定 Agent Party 替一家第三方生成的目录行用不用 Responses Lite。
///
/// 行里没配模型目录时，这家在直连、路由下不写目录，Codex 用自己的官方条目，GPT-6 系列
/// 走 Responses Lite（请求带 `reasoning.context = "all_turns"`）。Agent Party 不得不替它写
/// 目录时（聚合的合并目录、「打开终端」盖掉上一家留下的指针）照着来，同一家在各条路径上
/// 发的请求一致：按官方客户端转给官方后端的中转会自己加 Lite 头，请求里缺 all_turns 就被拒
/// （#9665）。显式配了目录的行、走转换的行仍不用 Lite（转换层不认识它）。
pub(super) fn apply_codex_responses_lite(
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
