//! 聚合模型目录、路由目录约束与子代理选项。

use serde_json::Value;
use toml_edit::Value as TomlValue;

use crate::app_config::AppType;
use crate::codex_config::{
    codex_stack_third_party_rows, plan_codex_stack_catalog, CodexCatalogRow,
    CodexStackCatalogMember, CodexStackRoute,
};
use crate::error::AppError;
use crate::live::project::codex::{row_catalog_pointer, without_row_catalog, CodexProjection};
use crate::mode::stack::Member;
use crate::provider::Provider;

use super::super::codex_official_models::NativeRows;
use super::{is_official, project, Prepared};

/// 能不能加进 Stack：配置要能解析。之后才坏掉的成员在目录里跳过（见 [`stack_catalog`]）。
pub(crate) fn check_stack_member(provider: &Provider) -> Result<(), AppError> {
    project(provider).map(|_| ()).map_err(|error| {
        AppError::Message(format!(
            "「{name}」的配置有问题，不能加入聚合 (The configuration of \"{name}\" is invalid, so it cannot join the aggregation): {error}",
            name = provider.name
        ))
    })
}

/// 路由那家的行指定了自己管理的模型目录文件（`model_catalog_json`）：Codex 只读那个
/// 文件，Stack 模型合并不进去。
pub(crate) fn route_owns_catalog(route: &Provider) -> bool {
    project(route).is_ok_and(|projection| row_catalog_pointer(&projection.top).is_some())
}

/// 去掉路由那家行里自己指定的模型目录指针之后的 `settings_config`；行里没有时为 `None`。
pub(crate) fn settings_without_row_catalog(route: &Provider) -> Option<Value> {
    let text = without_row_catalog(route.settings_config.get("config")?.as_str()?)?;
    let mut settings = route.settings_config.clone();
    settings
        .as_object_mut()?
        .insert("config".to_string(), Value::String(text));
    Some(settings)
}

/// 发布了 Stack 模型时不写进 `config.toml` 的全局键：Codex 拿它们覆盖目录里的每一行。
pub(super) const STACK_SUNK_WINDOW_KEYS: &[&str] =
    &["model_context_window", "model_auto_compact_token_limit"];

/// `[agents]` 里的子代理模型和推理强度（`floor::CODEX_FLOOR_NESTED` 的前两项）。
pub(super) fn is_subagent_key(path: &[String]) -> bool {
    path.first().is_some_and(|table| table == "agents")
}

/// 聚合面板选的子代理模型和推理强度，按合并目录校验后写进 `[agents]`。Codex 在整张目录里按
/// slug 找子代理模型，找不到、或者推理强度不在那个模型的档位里，每次派子代理都会直接失败
/// （codex-rs `agent/child_config.rs`）：模型不在目录里（成员移除、模型不再发布）就都不写，
/// 子代理跟随主模型；强度不在档位里只写模型，用模型的默认档。父 agent 用新版工具时 Codex
/// 不接受 `multi_agent_version = "disabled"` 的模型，这种也不写。
pub(super) fn stack_subagent_nested(
    catalog: &Value,
    model: Option<&str>,
    effort: Option<&str>,
) -> Vec<(Vec<String>, TomlValue)> {
    let Some(model) = model else {
        return Vec::new();
    };
    let Some(entry) = catalog
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| {
            models
                .iter()
                .find(|entry| entry.get("slug").and_then(Value::as_str) == Some(model))
        })
    else {
        return Vec::new();
    };
    if entry.get("multi_agent_version").and_then(Value::as_str) == Some("disabled") {
        return Vec::new();
    }
    let path = |key: &str| vec!["agents".to_string(), key.to_string()];
    let mut nested = vec![(path("default_subagent_model"), TomlValue::from(model))];
    if let Some(effort) = effort.filter(|effort| catalog_entry_efforts(entry).any(|e| e == *effort))
    {
        nested.push((
            path("default_subagent_reasoning_effort"),
            TomlValue::from(effort),
        ));
    }
    nested
}

/// 聚合面板「子代理模型」下拉的选项：发布 Stack 模型的成员（按名单顺序）发布的每个模型，
/// 带上它在合并目录里的推理强度档位。和 [`stack_catalog`] 用同一份行（只算本地，不取官方
/// 列表），配置坏掉的成员同样跳过。
pub(crate) fn stack_subagent_choices(
    members: &[Member],
) -> Vec<crate::mode::stack::StackSubagentModel> {
    let mut choices = Vec::new();
    for member in members {
        let Ok(projection) = project(&member.provider) else {
            continue;
        };
        let config_text = projection.catalog_input_text();
        let row = CodexCatalogRow {
            settings: &member.provider.settings_config,
            config_text: &config_text,
            profile: crate::proxy::providers::resolve_codex_catalog_tool_profile(&member.provider),
        };
        let Ok(entries) = codex_stack_third_party_rows(&row) else {
            continue;
        };
        for entry in &entries {
            let Some(model) = entry.get("slug").and_then(Value::as_str) else {
                continue;
            };
            let display = entry
                .get("display_name")
                .and_then(Value::as_str)
                .unwrap_or(model);
            choices.push(crate::mode::stack::StackSubagentModel {
                id: crate::mode::stack::encode(&AppType::Codex, &member.key, model, false),
                provider_id: member.provider.id.clone(),
                display_name: crate::mode::stack::display_name(display, &member.provider.name),
                efforts: catalog_entry_efforts(entry).map(str::to_string).collect(),
                default_effort: entry
                    .get("default_reasoning_level")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }
    choices
}

/// 目录条目支持的推理强度（`supported_reasoning_levels[].effort`）。
fn catalog_entry_efforts(entry: &Value) -> impl Iterator<Item = &str> {
    entry
        .get("supported_reasoning_levels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|level| level.get("effort").and_then(Value::as_str))
}

/// 发布了 Stack 模型时的合并目录（路由那家的行在前，Stack 里的在后）；没有要发布的 Stack 模型，
/// 或者这次发布不了时为 `None`，目录照原来的规则算。
pub(super) fn stack_catalog(
    route: &Provider,
    projection: &CodexProjection,
    stack: &[Member],
    prepared: &Prepared,
) -> Result<Option<serde_json::Value>, AppError> {
    if stack.is_empty() {
        return Ok(None);
    }
    // 路由那家的行指定了自己管理的目录文件：Codex 只读那个文件，合并不进去（界面上
    // 由 `route_owns_catalog` 给出提示）。
    if row_catalog_pointer(&projection.top).is_some() {
        log::warn!(
            "Codex 路由供应商 {} 使用自己的模型目录文件，Stack 模型不发布",
            route.id
        );
        return Ok(None);
    }
    let route_text = projection.catalog_input_text();
    let route_row = if is_official(route) {
        // 写了目录之后 Codex 只认文件里的模型：拿不到官方行时不能写出只有 Stack 模型的目录。
        match prepared.native.as_ref().and_then(NativeRows::rows) {
            Some(rows) => CodexStackRoute::Official {
                native: rows.to_vec(),
                config_text: &route_text,
            },
            None => {
                if prepared.native.is_some() {
                    log::warn!("读取不到 Codex 模型列表，Stack 模型暂不发布");
                }
                return Ok(None);
            }
        }
    } else {
        CodexStackRoute::ThirdParty(CodexCatalogRow {
            settings: &route.settings_config,
            config_text: &route_text,
            profile: crate::proxy::providers::resolve_codex_catalog_tool_profile(route),
        })
    };

    // 一家的配置坏了（比如云同步带来的行解析不了）只跳过这一家：报错会让进出代理、换
    // 路由、启动时接上这些 Codex 写入全部失败。
    let inputs: Vec<_> = stack
        .iter()
        .filter_map(|member| match project(&member.provider) {
            Ok(projection) => Some((
                member,
                projection.catalog_input_text(),
                crate::proxy::providers::resolve_codex_catalog_tool_profile(&member.provider),
            )),
            Err(error) => {
                log::warn!(
                    "Stack 模型「{}」的配置有问题，这次不发布它: {error}",
                    member.provider.name
                );
                None
            }
        })
        .collect();
    let members: Vec<CodexStackCatalogMember<'_>> = inputs
        .iter()
        .map(|(member, config_text, profile)| CodexStackCatalogMember {
            key: &member.key,
            provider_name: &member.provider.name,
            row: CodexCatalogRow {
                settings: &member.provider.settings_config,
                config_text,
                profile: *profile,
            },
        })
        .collect();
    plan_codex_stack_catalog(
        route_row,
        &members,
        crate::settings::codex_stack_classic_tools(),
    )
    .map(Some)
}
