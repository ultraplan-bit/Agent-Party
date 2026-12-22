//! `ap usage`, `ap quota`, and `ap statusline` commands.

use std::io::{self, IsTerminal, Read};
use std::time::Duration;

use agent_party_core::control::ControlClient;
use agent_party_core::mode::current::{self, Purpose};
use agent_party_core::services::subscription::{self, SubscriptionQuota};
use agent_party_core::{AppState, AppType, ProviderService};
use chrono::Local;
use serde_json::json;

use crate::output::{fmt_tokens, hbar, parse_app_type, print_json, Style};

// ── ap usage ─────────────────────────────────────────────────────

pub fn run_usage(
    state: &AppState,
    days_arg: &str,
    app_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = match app_filter {
        Some(a) => Some(parse_app_type(a)?),
        None => None,
    };
    let app_str = app.as_ref().map(|a| a.as_str());

    let now = Local::now().timestamp();
    let (start_date, range_label) = match days_arg.trim().to_ascii_lowercase().as_str() {
        "all" | "0" => (None, "all time".to_string()),
        "today" | "1" | "1d" => {
            let today_start = Local::now()
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| dt.and_local_timezone(Local).single())
                .map(|dt| dt.timestamp())
                .unwrap_or(now - 86_400);
            (Some(today_start), "today".to_string())
        }
        raw => {
            let digits = raw.trim_end_matches('d');
            let n: i64 = digits
                .parse()
                .map_err(|_| format!("无效的天数 '{days_arg}'（示例: 7, 30, today, all）"))?;
            if n <= 0 {
                (None, "all time".to_string())
            } else {
                (Some(now - n * 86_400), format!("last {n} days"))
            }
        }
    };

    let summary = state
        .db
        .get_usage_summary(start_date, Some(now), app_str, None, None)
        .map_err(|e| e.to_string())?;
    let trends = state
        .db
        .get_daily_trends(start_date, Some(now), app_str, None, None)
        .map_err(|e| e.to_string())?;
    let models = state
        .db
        .get_model_stats(start_date, Some(now), app_str, None, None)
        .map_err(|e| e.to_string())?;

    if json_out {
        return print_json(&json!({
            "range": range_label,
            "app": app_str,
            "summary": summary,
            "daily": trends,
            "models": models,
        }));
    }

    let total_tokens = summary.total_input_tokens
        + summary.total_output_tokens
        + summary.total_cache_creation_tokens
        + summary.total_cache_read_tokens;
    let prompt_total = summary.total_input_tokens
        + summary.total_cache_creation_tokens
        + summary.total_cache_read_tokens;
    let hit_pct = if prompt_total > 0 {
        format!(
            " ({:.0}% hit)",
            (summary.total_cache_read_tokens as f64 / prompt_total as f64) * 100.0
        )
    } else {
        String::new()
    };

    let scope_note = app_str.map(|a| format!(" · {a}")).unwrap_or_default();
    println!(
        "{} {} · ${} · {} requests · cache read {}{}",
        style.bold(&format!("{} tokens", fmt_tokens(total_tokens))),
        style.dim(&format!("{range_label}{scope_note}")),
        style.green(&summary.total_cost),
        summary.total_requests,
        fmt_tokens(summary.total_cache_read_tokens),
        style.dim(&hit_pct),
    );
    println!(
        "  {}",
        style.dim(&format!(
            "in {}  out {}  cache write {}  cache read {}",
            fmt_tokens(summary.total_input_tokens),
            fmt_tokens(summary.total_output_tokens),
            fmt_tokens(summary.total_cache_creation_tokens),
            fmt_tokens(summary.total_cache_read_tokens),
        ))
    );

    if !trends.is_empty() {
        let top = trends
            .iter()
            .map(|d| d.total_input_tokens + d.total_output_tokens + d.total_cache_read_tokens)
            .max()
            .unwrap_or(0);
        println!();
        println!(
            "  {}",
            style.dim(&format!(
                "{:<12}  {:>8}  {:>9}  {:>6}",
                "DATE", "TOKENS", "COST", "REQS"
            ))
        );
        for d in trends.iter().rev().take(14).rev() {
            let tok = d.total_input_tokens + d.total_output_tokens + d.total_cache_read_tokens;
            println!(
                "  {:<12}  {:>8}  {:>9}  {:>6}  {}",
                style.dim(&d.date),
                fmt_tokens(tok),
                format!("${}", d.total_cost),
                d.request_count,
                style.green(&hbar(tok, top, 20)),
            );
        }
    }

    if !models.is_empty() {
        println!();
        println!("  {}", style.dim("TOP MODELS"));
        let mw = models
            .iter()
            .take(8)
            .map(|m| m.model.len())
            .max()
            .unwrap_or(12)
            .min(40);
        for m in models.iter().take(8) {
            println!(
                "  {:<mw$}  {:>8}  {:>9}  {}",
                m.model,
                fmt_tokens(m.total_tokens),
                format!("${}", m.total_cost),
                style.dim(&format!("({} reqs)", m.request_count))
            );
        }
    }

    Ok(())
}

// ── ap quota ─────────────────────────────────────────────────────

const DEFAULT_QUOTA_TOOLS: &[&str] = &["claude", "codex", "gemini", "copilot", "grokbuild", "agy"];

pub async fn run_quota(
    tool_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let tools: Vec<String> = match tool_filter {
        Some(t) => vec![parse_app_type(t)
            .map(|a| a.as_str().to_string())
            .unwrap_or_else(|_| t.trim().to_ascii_lowercase())],
        None => DEFAULT_QUOTA_TOOLS.iter().map(|s| s.to_string()).collect(),
    };

    let mut handles = Vec::new();
    for tool in tools {
        handles.push(tokio::spawn(async move {
            let res = tokio::time::timeout(
                Duration::from_secs(12),
                subscription::get_subscription_quota(&tool),
            )
            .await;
            match res {
                Ok(Ok(q)) => q,
                Ok(Err(e)) => {
                    SubscriptionQuota::error(&tool, subscription::CredentialStatus::ParseError, e)
                }
                Err(_) => SubscriptionQuota::error(
                    &tool,
                    subscription::CredentialStatus::Valid,
                    "查询超时 (12s)".into(),
                ),
            }
        }));
    }

    let mut results = Vec::new();
    for h in handles {
        if let Ok(q) = h.await {
            results.push(q);
        }
    }

    if json_out {
        return print_json(&results);
    }

    for q in &results {
        let mark = if q.success {
            style.green("●")
        } else if matches!(
            q.credential_status,
            subscription::CredentialStatus::NotFound
        ) {
            style.dim("○")
        } else {
            style.amber("!")
        };
        let plan = q
            .plan_name
            .as_deref()
            .map(|p| format!(" ({p})"))
            .unwrap_or_default();

        if q.success && !q.tiers.is_empty() {
            let tier_summary: Vec<String> = q
                .tiers
                .iter()
                .map(|t| format!("{} {:.0}%", short_tier(&t.name), t.utilization))
                .collect();
            println!(
                "  {mark} {:<10} {}{}",
                style.bold(&q.tool),
                tier_summary.join(" · "),
                style.dim(&plan)
            );
        } else if q.success {
            println!(
                "  {mark} {:<10} ok{}",
                style.bold(&q.tool),
                style.dim(&plan)
            );
        } else {
            let msg = q
                .error
                .as_deref()
                .or(q.credential_message.as_deref())
                .unwrap_or("unavailable");
            println!("  {mark} {:<10} {}", style.dim(&q.tool), style.dim(msg));
        }
    }

    Ok(())
}

fn short_tier(name: &str) -> &str {
    match name {
        "five_hour" => "5h",
        "seven_day" => "7d",
        "seven_day_opus" => "7d-opus",
        "seven_day_sonnet" => "7d-sonnet",
        "seven_day_fable" => "7d-fable",
        other => other,
    }
}

// ── ap statusline ────────────────────────────────────────────────

#[derive(Debug, Default, serde::Deserialize)]
struct StatuslineStdin {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default, rename = "sessionId")]
    kimi_session_id: Option<String>,
    #[serde(default)]
    model: Option<serde_json::Value>,
}

/// Low-latency (<1s) read-only statusline command for Claude Code / Kimi / shell prompts.
/// Never contacts upstream vendors; reads only local SQLite/live-state and local host discovery.
pub async fn run_statusline(state: &AppState, agent_override: Option<&str>) -> Result<(), String> {
    let mut stdin_data = StatuslineStdin::default();
    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        let _ = io::stdin().take(256 * 1024).read_to_string(&mut buf);
        if let Ok(parsed) = serde_json::from_str::<StatuslineStdin>(&buf) {
            stdin_data = parsed;
        }
    }

    let app = if let Some(a) = agent_override {
        parse_app_type(a)?
    } else if stdin_data.kimi_session_id.is_some() {
        AppType::Kimi
    } else {
        AppType::Claude
    };

    let is_proxy = app.spec().route_mode && current::is_proxy(&app);
    let purpose = if is_proxy {
        Purpose::InUse
    } else {
        Purpose::Direct
    };
    let provider_id = current::provider_for(&state.db, &app, purpose)
        .ok()
        .flatten();
    let provider_name = provider_id.as_deref().and_then(|id| {
        ProviderService::list(state, app.clone())
            .ok()
            .and_then(|map| map.get(id).map(|p| p.name.clone()))
    });

    let model_label = stdin_data
        .model
        .as_ref()
        .and_then(|v| {
            v.as_str()
                .or_else(|| v.get("display_name").and_then(|d| d.as_str()))
                .or_else(|| v.get("id").and_then(|d| d.as_str()))
        })
        .map(str::to_string);

    let host_live = ControlClient::discover().is_some();
    let mode_tag = if !app.spec().route_mode {
        "native"
    } else if is_proxy {
        if host_live {
            "proxy"
        } else {
            "proxy(offline)"
        }
    } else {
        "direct"
    };

    let mut parts = Vec::new();
    parts.push(format!("AP:{}", app.as_str()));
    if let Some(m) = model_label {
        parts.push(m);
    }
    if let Some(name) = provider_name {
        parts.push(format!("{name} [{mode_tag}]"));
    } else {
        parts.push(format!("[{mode_tag}]"));
    }
    if let Some(sid) = stdin_data
        .session_id
        .as_deref()
        .or(stdin_data.kimi_session_id.as_deref())
    {
        let short = if sid.len() > 8 { &sid[..8] } else { sid };
        parts.push(format!("#{short}"));
    }

    println!("{}", parts.join(" · "));
    Ok(())
}
