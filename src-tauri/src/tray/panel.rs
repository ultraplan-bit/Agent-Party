//! 将共享菜单快照投影成可序列化的托盘面板数据。

use super::{PanelApp, PanelLink, PanelModel, PanelProvider, PanelQuota, PanelQuotaLine, PanelRow};

use super::menu::{
    app_children, collect_status, problem_id, problem_text, TrayEntry, INSTALL_UPDATE_ID,
};
use super::quota::{quota_note, QuotaView};
use super::snapshot::{AppSnapshot, TrayMode};
use super::status::feedback_text;
use super::text::{app_display_name, fill};
use super::usage::{cached_usage_view, tray_usage_source, TrayUsageSource};
use super::{TrayTexts, WARN_BELOW_PERCENT};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::usage_cache::UsageCache;
use crate::store::AppState;

fn panel_quota(
    texts: &TrayTexts,
    view: &QuotaView,
    now: chrono::DateTime<chrono::Local>,
    reset_credits: Option<usize>,
) -> PanelQuota {
    match view {
        QuotaView::Lines(lines) => PanelQuota {
            lines: lines
                .iter()
                .map(|line| PanelQuotaLine {
                    text: line.text.clone(),
                    left: line.left.is_finite().then(|| line.left.clamp(0.0, 100.0)),
                    warn: line.left < WARN_BELOW_PERCENT,
                    resets_at: line.resets_at.clone(),
                    emphasis: line.emphasis.clone(),
                })
                .collect(),
            note: None,
            reset_credits,
        },
        QuotaView::Failed(_) => PanelQuota {
            lines: Vec::new(),
            note: quota_note(texts, view, now),
            reset_credits: None,
        },
    }
}

/// 缓存里 ChatGPT 订阅（客户端登录或托管 Codex 账号）还能用几次额度重置。
fn cached_reset_credits(
    usage_cache: &UsageCache,
    app_type: &AppType,
    source: Option<&TrayUsageSource>,
) -> Option<usize> {
    let count = |quota: &crate::services::subscription::SubscriptionQuota| {
        quota
            .reset_credits
            .as_ref()
            .map(|credits| credits.expires_at.len())
    };
    match source? {
        TrayUsageSource::ManagedCodex(account_id) => {
            usage_cache.with_codex_oauth(account_id, count).flatten()
        }
        TrayUsageSource::Subscription => usage_cache.with_subscription(app_type, count).flatten(),
        TrayUsageSource::ClaudeAccount(_) | TrayUsageSource::Script => None,
    }
}

/// 菜单 id 里带的供应商 id：`prov:<应用>:<id>`、`nav:needs:<应用>:<id>`、`info:<应用>:blocked:<id>`。
fn row_provider_id<'a>(id: &'a str, app: &str) -> Option<&'a str> {
    id.strip_prefix(&format!("prov:{app}:"))
        .or_else(|| id.strip_prefix(&format!("nav:needs:{app}:")))
        .or_else(|| id.strip_prefix(&format!("info:{app}:blocked:")))
        .filter(|id| !id.is_empty())
}

fn panel_rows(
    usage_cache: &UsageCache,
    texts: &TrayTexts,
    snapshot: &AppSnapshot,
    rows: &indexmap::IndexMap<String, Provider>,
    now: chrono::DateTime<chrono::Local>,
) -> (Option<String>, Vec<PanelRow>) {
    let app = snapshot.app.as_str();
    let header_id = format!("info:{app}:header");
    let children = app_children(texts, snapshot, now);
    let mut header = None;
    let rows = children
        .into_iter()
        .filter_map(|entry| {
            let (id, text, enabled, checked) = match entry {
                TrayEntry::Separator => {
                    return Some(PanelRow {
                        kind: "separator",
                        id: String::new(),
                        text: String::new(),
                        enabled: false,
                        checked: false,
                        provider: None,
                    })
                }
                TrayEntry::Submenu { .. } => return None,
                TrayEntry::Item { id, text, enabled } => (id, text, enabled, false),
                TrayEntry::Check {
                    id,
                    text,
                    enabled,
                    checked,
                } => (id, text, enabled, checked),
            };
            if id == header_id {
                header = Some(text);
                return None;
            }
            let provider = row_provider_id(&id, app).and_then(|provider_id| {
                let provider = rows.get(provider_id)?;
                let source = tray_usage_source(&snapshot.app, provider);
                Some(PanelProvider {
                    name: provider.name.clone(),
                    hint: snapshot
                        .providers
                        .iter()
                        .find(|entry| entry.id == provider_id)
                        .and_then(|entry| entry.hint.clone()),
                    icon: provider.icon.clone(),
                    icon_color: provider.icon_color.clone(),
                    quota: cached_usage_view(
                        usage_cache,
                        texts,
                        &snapshot.app,
                        provider_id,
                        source.as_ref(),
                    )
                    .map(|view| {
                        let credits =
                            cached_reset_credits(usage_cache, &snapshot.app, source.as_ref());
                        panel_quota(texts, &view, now, credits)
                    }),
                })
            });
            let kind = if provider.is_some() {
                "provider"
            } else if id.starts_with("profile_") {
                "check"
            } else if enabled {
                "item"
            } else {
                "label"
            };
            Some(PanelRow {
                kind,
                id,
                text,
                enabled,
                checked,
                provider,
            })
        })
        .collect();
    (header, rows)
}

pub(crate) fn collect_panel_model(app_state: &AppState) -> Result<PanelModel, AppError> {
    let texts = TrayTexts::current();
    let (snapshots, status) = collect_status(app_state, &texts)?;
    let now = chrono::Local::now();

    let mut apps = Vec::with_capacity(snapshots.len());
    for snapshot in &snapshots {
        let app = snapshot.app.as_str();
        let providers = app_state.db.get_provider_rows(&snapshot.app)?.readable;
        let (header, rows) = panel_rows(&app_state.usage_cache, &texts, snapshot, &providers, now);
        let credits = snapshot
            .current_id
            .as_deref()
            .and_then(|id| providers.get(id))
            .and_then(|provider| {
                let source = tray_usage_source(&snapshot.app, provider);
                cached_reset_credits(&app_state.usage_cache, &snapshot.app, source.as_ref())
            });
        let quota = snapshot
            .quota
            .as_ref()
            .map(|view| panel_quota(&texts, view, now, credits));
        apps.push(PanelApp {
            app: app.to_string(),
            name: app_display_name(&snapshot.app),
            current: snapshot.current().map(|p| p.name.clone()),
            mode: match snapshot.mode {
                TrayMode::Direct => texts.header_direct,
                TrayMode::Route | TrayMode::Failover => texts.mode_route,
                TrayMode::Stack => texts.mode_stack,
            },
            mode_kind: match snapshot.mode {
                TrayMode::Direct => "direct",
                TrayMode::Route | TrayMode::Failover => "route",
                TrayMode::Stack => "stack",
            },
            header,
            attention: snapshot.needs_attention.then_some(texts.needs_attention),
            quota,
            add_id: snapshot
                .providers
                .is_empty()
                .then(|| format!("nav:add:{app}")),
            add_text: texts.add_provider.to_string(),
            rows,
        });
    }

    Ok(PanelModel {
        update: status.update_ready.as_ref().map(|version| PanelLink {
            id: INSTALL_UPDATE_ID.to_string(),
            text: fill(texts.install_update, &[("version", version)]),
        }),
        problems: status
            .problems
            .iter()
            .map(|problem| PanelLink {
                id: problem_id(problem),
                text: problem_text(&texts, problem),
            })
            .collect(),
        feedback: status
            .feedback
            .as_ref()
            .map(|feedback| feedback_text(&texts, feedback)),
        apps,
        lightweight: crate::lightweight::is_lightweight_mode(),
        quit_hint: status
            .routing_in_use
            .then(|| texts.quit_stops_routing.to_string()),
    })
}
