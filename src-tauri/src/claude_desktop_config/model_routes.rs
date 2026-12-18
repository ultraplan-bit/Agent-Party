//! Desktop模型菜单与原生route标识解析。

use super::request_mapping::claude_role_rank;
use super::{
    is_official_provider, needs_routing, validate_direct_provider, ClaudeDesktopDefaultRoute,
    InferenceModelSpec, ResolvedModelRoute, ANTHROPIC_CLAUDE_ROUTE_PREFIX, CLAUDE_ROUTE_PREFIX,
    CURRENT_HAIKU_ROUTE_ID, DEFAULT_CREATED_AT, DEFAULT_PROXY_ROUTES, LEGACY_HAIKU_ROUTE_ID,
    ONE_M_CONTEXT_MARKER,
};
use crate::error::AppError;
use crate::provider::Provider;
use serde_json::json;
use serde_json::Value;

#[cfg_attr(not(test), allow(dead_code))]
pub(super) const MAX_MODEL_DESCRIPTION_CHARS: usize = 100;

pub fn default_proxy_routes() -> Vec<ClaudeDesktopDefaultRoute> {
    DEFAULT_PROXY_ROUTES.to_vec()
}

pub fn is_claude_safe_model_id(model: &str) -> bool {
    let normalized = model.trim().to_ascii_lowercase();
    if normalized.contains(ONE_M_CONTEXT_MARKER) {
        return false;
    }

    let Some(route_tail) = normalized
        .strip_prefix(ANTHROPIC_CLAUDE_ROUTE_PREFIX)
        .or_else(|| normalized.strip_prefix(CLAUDE_ROUTE_PREFIX))
    else {
        return false;
    };

    // 角色前缀后必须还有实际模型标识，拒绝 claude-sonnet- 这类退化值
    // （否则会写入 profile 并触发 Claude Desktop fail-all 拒收整组）。
    // Claude Desktop 1.12603.1+ 的 fail-all validator 角色白名单已纳入 fable
    // （app.asar 内 ["sonnet","opus","haiku","fable","mythos"]），故 claude-fable-*
    // 可安全写入 profile。mythos 官方未公开发布，暂不暴露给用户。
    ["sonnet-", "opus-", "haiku-", "fable-"]
        .iter()
        .any(|prefix| {
            route_tail
                .strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty())
        })
}

pub(super) fn inference_model_json(spec: &InferenceModelSpec) -> Value {
    if spec.supports_1m || spec.label_override.is_some() {
        let mut item = json!({ "name": spec.name });
        if let Some(label_override) = spec.label_override.as_deref() {
            item["labelOverride"] = json!(label_override);
        }
        if spec.supports_1m {
            item["supports1m"] = json!(true);
            // 只有 `supports1m` 时 Desktop 每个模型列两行（原名 + 「1M context window」）。
            // 加上 `prefer1m`（1.21459.0 起）只列原名，交给内嵌 CLI 时自动补 `[1m]`。
            item["prefer1m"] = json!(true);
        }
        item
    } else {
        Value::String(spec.name.clone())
    }
}

pub(super) fn direct_inference_model_specs(
    provider: &Provider,
) -> Result<Vec<InferenceModelSpec>, AppError> {
    let Some(routes) = provider
        .meta
        .as_ref()
        .map(|meta| &meta.claude_desktop_model_routes)
    else {
        return Ok(Vec::new());
    };

    let mut result = Vec::new();
    for (route_id, route) in routes {
        let supports_1m = route.supports_1m.unwrap_or(false);
        let route_id = route_id.trim();
        if route_id.is_empty() {
            continue;
        }
        if !is_claude_safe_model_id(route_id) {
            return Err(AppError::localized(
                "claude_desktop.provider.route_invalid",
                format!(
                    "Claude Desktop 直连模型必须使用 claude-* 或 anthropic/claude-* 名称: {route_id}"
                ),
                format!(
                    "Claude Desktop direct model must use a claude-* or anthropic/claude-* name: {route_id}"
                ),
            ));
        }
        let upstream_model = route.model.trim();
        if !upstream_model.is_empty() && upstream_model != route_id {
            return Err(AppError::localized(
                "claude_desktop.provider.direct_mapping_unsupported",
                format!(
                    "Claude Desktop 直连模式不能映射模型: {route_id} -> {upstream_model}；非 Claude 官方模型请使用本地路由模式"
                ),
                format!(
                    "Claude Desktop direct mode cannot map models: {route_id} -> {upstream_model}; use proxy mode for non-Claude official models"
                ),
            ));
        }
        result.push(InferenceModelSpec {
            name: route_id.to_string(),
            label_override: route
                .label_override
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            supports_1m,
        });
    }

    // 档位序（sonnet → opus → fable → haiku）优先，档位内保持字典序；
    // supports_1m=true 排前，保证后续 dedup_by（保留首个）留住 1M 档变体。
    result.sort_by(|a, b| {
        claude_role_rank(&a.name)
            .cmp(&claude_role_rank(&b.name))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| b.supports_1m.cmp(&a.supports_1m))
    });
    result.dedup_by(|a, b| a.name == b.name);
    Ok(result)
}

pub(super) fn uses_default_proxy_routes(provider: &Provider) -> bool {
    !is_official_provider(provider)
        && !needs_routing(provider)
        && provider
            .meta
            .as_ref()
            .is_none_or(|meta| meta.claude_desktop_model_routes.is_empty())
}

pub fn proxy_model_routes(provider: &Provider) -> Result<Vec<ResolvedModelRoute>, AppError> {
    // 原生直连卡允许留空模型列表。先用同名角色路由进入代理，之后才能保存模型映射，
    // 否则「先开路由」和「先存映射」会互相阻挡。显式映射卡仍须配置模型。
    if uses_default_proxy_routes(provider) {
        validate_direct_provider(provider)?;
        let mut routes = DEFAULT_PROXY_ROUTES
            .iter()
            .map(|route| ResolvedModelRoute {
                route_id: route.route_id.to_string(),
                upstream_model: route.route_id.to_string(),
                label_override: None,
                supports_1m: false,
            })
            .collect::<Vec<_>>();
        routes.sort_by_key(|route| (claude_role_rank(&route.route_id), route.route_id.clone()));
        return Ok(routes);
    }

    configured_proxy_model_routes(provider)
}

/// 聚合成员只能发布用户配置过的模型，不能把路由引导用的默认角色当成上游目录。
pub(crate) fn configured_proxy_model_routes(
    provider: &Provider,
) -> Result<Vec<ResolvedModelRoute>, AppError> {
    let routes = provider
        .meta
        .as_ref()
        .map(|meta| &meta.claude_desktop_model_routes)
        .ok_or_else(|| {
            AppError::localized(
                "claude_desktop.provider.routes_missing",
                "Claude Desktop 本地路由模式缺少模型路由映射",
                "Claude Desktop proxy mode is missing model route mappings",
            )
        })?;

    let reserved_route_ids = routes
        .keys()
        .map(|route_id| route_id.trim())
        .filter(|route_id| is_claude_safe_model_id(route_id))
        .map(str::to_string)
        .collect::<std::collections::HashSet<_>>();
    let mut result = Vec::new();
    let mut entries = routes.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(left, _)| *left);
    for (route_id, route) in entries {
        let supports_1m = route.supports_1m.unwrap_or(false);
        let route_id = route_id.trim();
        let upstream_model = route.model.trim();
        if route_id.is_empty() || upstream_model.is_empty() {
            continue;
        }
        let repaired_route_id = if is_claude_safe_model_id(route_id) {
            route_id.to_string()
        } else {
            next_catalog_safe_route_id(&result, &reserved_route_ids)
        };
        result.push(ResolvedModelRoute {
            route_id: published_route_id(repaired_route_id, upstream_model, &reserved_route_ids),
            upstream_model: upstream_model.to_string(),
            label_override: route
                .label_override
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    (!is_claude_safe_model_id(route_id)).then(|| upstream_model.to_string())
                }),
            supports_1m,
        });
    }

    result.sort_by(|a, b| {
        claude_role_rank(&a.route_id)
            .cmp(&claude_role_rank(&b.route_id))
            .then_with(|| a.route_id.cmp(&b.route_id))
    });
    result.dedup_by(|a, b| a.route_id == b.route_id);

    if result.is_empty() {
        return Err(AppError::localized(
            "claude_desktop.provider.routes_missing",
            "Claude Desktop 本地路由模式至少需要一个模型路由映射",
            "Claude Desktop proxy mode requires at least one model route mapping",
        ));
    }

    Ok(result)
}

/// 发布给 Desktop 的模型名。Desktop 按这个名字决定请求参数：映射表里的 Opus / Sonnet 键固定是
/// `claude-opus-5` / `claude-sonnet-5`，目标是 5.5 时照写，5.5 上游会拒收按 5 组的请求（#8082）。
/// 和 Claude Code 的路由契约一样换成目录里的 5.5 名字；映射表里的键不变，旧 profile 发来的
/// 原键仍按键查到目标（见 [`super::request_mapping::legacy_raw_route_upstream_model`]）。用户自己配了这个名字的路由
/// 时不换，免得两条撞名。
///
/// Haiku 档的键是 `claude-haiku-4-5`，Desktop 把它当旧模型：只有 extended 思考、没有 effort
/// 档位，和 Claude Code 路由契约早已改用的 `claude-haiku-5-5` 不一致（#8118、#9096）。目标
/// 不是旧 Haiku（4.x / 3.x）时同样发布 `claude-haiku-5-5`；目标就是旧 Haiku 时照旧，免得
/// Desktop 按新模型组请求。只换用户自己的键：修复非法 route 时借来的 `claude-haiku-4-5`
/// 不在 `reserved` 里，换名后下一条还能再借到它，两条会撞名。
pub(super) fn published_route_id(
    route_id: String,
    upstream_model: &str,
    reserved: &std::collections::HashSet<String>,
) -> String {
    crate::live::project::claude::point_release_client_id(&route_id, upstream_model)
        .or_else(|| {
            (route_id == LEGACY_HAIKU_ROUTE_ID
                && reserved.contains(LEGACY_HAIKU_ROUTE_ID)
                && !is_pre_5_claude_haiku(upstream_model))
            .then_some(CURRENT_HAIKU_ROUTE_ID)
        })
        .filter(|catalog_id| !reserved.contains(*catalog_id))
        .map_or(route_id, str::to_string)
}

/// 上游是 Haiku 5 之前的 Claude Haiku（`claude-haiku-4-5-20251001`、`claude-3-5-haiku` 等）。
pub(super) fn is_pre_5_claude_haiku(upstream_model: &str) -> bool {
    let id = upstream_model.to_ascii_lowercase();
    ["haiku-4", "haiku-3", "-3-haiku", "-3-5-haiku", "-3.5-haiku"]
        .iter()
        .any(|old| id.contains(old))
}

pub(super) fn next_catalog_safe_route_id(
    existing: &[ResolvedModelRoute],
    reserved: &std::collections::HashSet<String>,
) -> String {
    if let Some(default_route) = DEFAULT_PROXY_ROUTES
        .iter()
        .map(|route| route.route_id)
        .find(|route_id| {
            // 借来的键会被 published_route_id 换成小版本目录名（claude-fable-5 →
            // claude-fable-5-2），换了名也算占用，否则下一条会再借到它、两条撞名被去重。
            !reserved.contains(*route_id)
                && !existing.iter().any(|route| {
                    route.route_id == *route_id
                        || crate::live::project::claude::point_release_client_id(
                            route_id,
                            &route.upstream_model,
                        ) == Some(route.route_id.as_str())
                })
        })
    {
        return default_route.to_string();
    }

    let mut index = 2usize;
    loop {
        let route_id = format!("{}-r{index}", DEFAULT_PROXY_ROUTES[0].route_id);
        if !reserved.contains(&route_id) && !existing.iter().any(|route| route.route_id == route_id)
        {
            return route_id;
        }
        index += 1;
    }
}

/// 本地 `/v1/models` 给 Desktop 的模型说明。没有说明时 Desktop 按 id 里的档位词显示
/// Anthropic 写死的那句（`claude-fable-*` 一律是 Fable 的），映射到别家模型就名不副实；
/// 上游就是 Claude 模型也看不出走的是哪家。所以一律写 `<供应商名> · <上游模型名> · <窗口>`。
#[cfg_attr(not(test), allow(dead_code))]
pub fn discovered_model_description(
    provider_name: &str,
    upstream: &str,
    supports_1m: bool,
) -> String {
    let window = if supports_1m { 1_000_000 } else { 0 };
    crate::live::project::claude::provider_model_description(provider_name, upstream, window)
        .chars()
        .take(MAX_MODEL_DESCRIPTION_CHARS)
        .collect()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn model_list_response(provider: &Provider) -> Result<Value, AppError> {
    let routes = proxy_model_routes(provider)?;
    let data: Vec<Value> = routes
        .iter()
        .map(|route| {
            let model_id = route.route_id.clone();
            let mut item = json!({
                "type": "model",
                "id": model_id,
                "created_at": DEFAULT_CREATED_AT,
            });
            if route.supports_1m {
                item["supports1m"] = json!(true);
            }
            item["description"] = json!(discovered_model_description(
                &provider.name,
                &route.upstream_model,
                route.supports_1m,
            ));
            item
        })
        .collect();
    let first_id = data
        .first()
        .and_then(|item| item.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let last_id = data
        .last()
        .and_then(|item| item.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(json!({
        "data": data,
        "has_more": false,
        "first_id": first_id,
        "last_id": last_id,
    }))
}
