//! 从供应商读取应用快照，保留路由资格判断。

use super::quota::QuotaView;
use super::text::truncate_chars;
use super::usage::usage_view;
use super::TrayTexts;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;

/// 官方账号卡（同前端 `isOfficialAccount`）。
pub(super) fn is_official_account(app: &AppType, provider: &Provider) -> bool {
    provider.has_official_category()
        || (*app == AppType::Codex && crate::proxy::providers::is_codex_official_provider(provider))
}

/// 官方订阅不经过路由（Codex 官方卡除外）：路由 / 聚合下不能选。
pub(super) fn blocked_from_routing(app: &AppType, provider: &Provider) -> bool {
    is_official_account(app, provider)
        && !crate::services::provider::official_provider_supports_proxy_takeover(app, provider)
}

/// Codex / Grok Build 配置里当前供应商的 `wire_api`；TOML 读不懂时退回唯一的一条赋值。
pub(super) fn codex_wire_api(config_text: &str) -> Option<String> {
    if let Ok(doc) = config_text.parse::<toml::Value>() {
        return crate::codex_config::active_provider_str(&doc, "wire_api").map(str::to_string);
    }
    let mut found = config_text.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "wire_api").then(|| {
            value
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_string()
        })
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// 这家在这个应用下必须经过路由服务才能用（直连写进去也用不了）。和前端
/// `providerNeedsRouting`（`src/utils/providerCapabilities.ts`）是同一条规则，改一边要改另一边。
pub(crate) fn provider_needs_routing(app: &AppType, provider: &Provider) -> bool {
    if is_official_account(app, provider) {
        return false;
    }
    let meta = provider.meta.as_ref();
    let full_url = meta.and_then(|meta| meta.is_full_url) == Some(true);
    let api_format = meta
        .and_then(|meta| meta.api_format.as_deref())
        .filter(|fmt| !fmt.is_empty());
    match app {
        AppType::ClaudeDesktop => meta
            .and_then(|meta| meta.claude_desktop_mode.as_ref())
            .is_some_and(|mode| *mode == crate::provider::ClaudeDesktopMode::Proxy),
        AppType::Claude => full_url || api_format.is_some_and(|f| f != "anthropic"),
        AppType::Codex | AppType::GrokBuild => {
            full_url
                || matches!(api_format, Some("openai_chat" | "anthropic"))
                || provider
                    .settings_config
                    .get("config")
                    .and_then(|config| config.as_str())
                    .and_then(codex_wire_api)
                    .is_some_and(|wire_api| {
                        crate::codex_config::is_chat_wire_api(&wire_api)
                            || crate::codex_config::is_anthropic_wire_api(&wire_api)
                    })
        }
        _ => false,
    }
}

/// 应用子菜单的样子。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrayMode {
    Direct,
    Route,
    /// 路由 + 自动故障转移：子菜单只读（#6022）。
    Failover,
    #[cfg_attr(not(test), allow(dead_code))]
    Stack,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ProviderEntry {
    pub(super) id: String,
    pub(super) name: String,
    /// 同名时补在名字后面的区分词（备注或网址）。
    pub(super) hint: Option<String>,
    pub(super) needs_routing: bool,
    pub(super) official: bool,
    pub(super) blocked_from_routing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct AppSnapshot {
    pub(super) app: AppType,
    pub(super) mode: TrayMode,
    /// 按供应商页的顺序（sort_index → created_at → name）。
    pub(super) providers: Vec<ProviderEntry>,
    /// 在用的那家（`provider_for(InUse)`）。
    pub(super) current_id: Option<String>,
    /// 故障转移队列（按优先级）。
    pub(super) queue: Vec<String>,
    /// 聚合名单。
    pub(super) stack_members: Vec<String>,
    pub(super) quota: Option<QuotaView>,
    /// 路由服务该在跑却没在跑。
    pub(super) service_down: bool,
    pub(super) needs_attention: bool,
}

impl AppSnapshot {
    pub(super) fn current(&self) -> Option<&ProviderEntry> {
        let id = self.current_id.as_deref()?;
        self.providers.iter().find(|p| p.id == id)
    }

    /// 这个应用现在靠路由服务：路由 / 聚合中。
    fn uses_service(&self) -> bool {
        match self.mode {
            TrayMode::Route | TrayMode::Failover | TrayMode::Stack => true,
            TrayMode::Direct => false,
        }
    }
}

/// 对供应商列表排序：sort_index → created_at → name
fn sort_providers(providers: &indexmap::IndexMap<String, Provider>) -> Vec<(&String, &Provider)> {
    let mut sorted: Vec<_> = providers.iter().collect();
    sorted.sort_by(|(_, a), (_, b)| {
        match (a.sort_index, b.sort_index) {
            (Some(idx_a), Some(idx_b)) => return idx_a.cmp(&idx_b),
            (Some(_), None) => return std::cmp::Ordering::Less,
            (None, Some(_)) => return std::cmp::Ordering::Greater,
            _ => {}
        }

        match (a.created_at, b.created_at) {
            (Some(time_a), Some(time_b)) => return time_a.cmp(&time_b),
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            _ => {}
        }

        a.name.cmp(&b.name)
    });
    sorted
}

#[derive(Debug, Default)]
pub(super) struct TrayAccountLabels;

impl TrayAccountLabels {
    pub(super) fn load_from_disk(_data_dir: &std::path::Path) -> Self {
        Self
    }
}

/// 副标题：备注 > 官网域名。
pub(super) fn provider_hint(
    _app: &AppType,
    provider: &Provider,
    _accounts: &TrayAccountLabels,
) -> Option<String> {
    if let Some(notes) = provider
        .notes
        .as_deref()
        .and_then(|notes| notes.lines().next())
        .map(str::trim)
        .filter(|notes| !notes.is_empty())
    {
        return Some(truncate_chars(notes, 24));
    }
    let url = provider.website_url.as_deref()?.trim();
    let host = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()?
        .trim();
    (!host.is_empty()).then(|| host.to_string())
}

fn provider_entry(
    app: &AppType,
    provider: &Provider,
    accounts: &TrayAccountLabels,
) -> ProviderEntry {
    ProviderEntry {
        id: provider.id.clone(),
        name: provider.name.clone(),
        hint: provider_hint(app, provider, accounts),
        needs_routing: provider_needs_routing(app, provider),
        official: is_official_account(app, provider),
        blocked_from_routing: blocked_from_routing(app, provider),
    }
}

pub(super) fn tray_mode(app_state: &AppState, app: &AppType) -> TrayMode {
    if !crate::mode::current::is_proxy(app) {
        return TrayMode::Direct;
    }
    let (_, auto_failover) = app_state.db.get_proxy_flags_sync(app);
    if auto_failover {
        TrayMode::Failover
    } else {
        TrayMode::Route
    }
}

pub(super) fn collect_app_snapshot(
    app_state: &AppState,
    texts: &TrayTexts,
    app: &AppType,
    service_running: Option<bool>,
    accounts: &TrayAccountLabels,
) -> Result<AppSnapshot, AppError> {
    // 读不出来的行不进托盘（没有能切换的内容），也不拖垮整个菜单。
    let rows = app_state.db.get_provider_rows(app)?.readable;
    let providers: Vec<ProviderEntry> = sort_providers(&rows)
        .into_iter()
        .map(|(_, provider)| provider_entry(app, provider, accounts))
        .collect();
    // 代理模式下是代理路由到的那家（含故障转移切过去的）。
    let current_id = crate::mode::current::provider_for(
        &app_state.db,
        app,
        crate::mode::current::Purpose::InUse,
    )?
    .filter(|id| {
        let readable = rows.contains_key(id);
        if !readable {
            log::warn!(
                "{} 正在用的 {id} 读不出来，托盘按没有当前供应商显示",
                app.as_str()
            );
        }
        readable
    });
    let mode = tray_mode(app_state, app);

    let queue = if mode == TrayMode::Failover {
        app_state
            .db
            .get_failover_queue(app)?
            .into_iter()
            .map(|item| item.provider_id)
            .filter(|id| rows.contains_key(id))
            .collect()
    } else {
        Vec::new()
    };
    let stack_members = Vec::new();

    let quota = current_id.as_deref().and_then(|id| {
        let provider = rows.get(id)?;
        usage_view(&app_state.usage_cache, texts, app, provider, id)
    });

    let mut snapshot = AppSnapshot {
        app: app.clone(),
        mode,
        providers,
        current_id,
        queue,
        stack_members,
        quota,
        service_down: false,
        needs_attention: false,
    };
    snapshot.service_down = service_running == Some(false) && snapshot.uses_service();
    Ok(snapshot)
}
