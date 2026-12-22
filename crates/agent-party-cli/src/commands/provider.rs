//! `ap provider` and `ap mode` commands.

use agent_party_core::control::ControlClient;
use agent_party_core::mode::controller;
use agent_party_core::mode::current::{self, Purpose};
use agent_party_core::{AppState, ProviderService};
use serde::Serialize;
use serde_json::json;

use crate::output::{parse_app_type, print_json, resolve_named, Style};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    pub needs_routing: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderListOutput {
    pub app: String,
    pub mode: String,
    pub providers: Vec<ProviderRow>,
}

pub fn run_provider_list(
    state: &AppState,
    app_str: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let providers = ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
    let is_proxy = app.spec().route_mode && current::is_proxy(&app);
    let purpose = if is_proxy {
        Purpose::InUse
    } else {
        Purpose::Direct
    };
    let current_id = current::provider_for(&state.db, &app, purpose)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    let rows: Vec<ProviderRow> = providers
        .values()
        .map(|p| ProviderRow {
            id: p.id.clone(),
            name: p.name.clone(),
            current: p.id == current_id,
            category: p.category.clone(),
            website_url: p.website_url.clone(),
            needs_routing: agent_party_core::provider::provider_needs_routing(&app, p),
        })
        .collect();

    let mode = if !app.spec().route_mode {
        "native"
    } else if is_proxy {
        "proxy"
    } else {
        "direct"
    }
    .to_string();

    if json_out {
        return print_json(&ProviderListOutput {
            app: app.as_str().to_string(),
            mode,
            providers: rows,
        });
    }

    println!(
        "{} ({}) · {} 个供应商",
        style.bold(app.as_str()),
        style.cyan(&mode),
        rows.len()
    );
    if rows.is_empty() {
        println!("  {}", style.dim("暂无已配置供应商"));
        return Ok(());
    }

    let name_w = rows
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(10)
        .min(36);
    for row in &rows {
        let marker = if row.current {
            style.green("●")
        } else {
            style.dim("○")
        };
        let extra = if row.needs_routing {
            style.amber(" [route]")
        } else {
            String::new()
        };
        println!(
            "  {marker} {:<name_w$}  {}{}",
            if row.current {
                style.bold(&row.name)
            } else {
                row.name.clone()
            },
            style.dim(&row.id),
            extra
        );
    }
    Ok(())
}

pub fn run_provider_current(
    state: &AppState,
    app_str: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let is_proxy = app.spec().route_mode && current::is_proxy(&app);
    let purpose = if is_proxy {
        Purpose::InUse
    } else {
        Purpose::Direct
    };
    let current_id = current::provider_for(&state.db, &app, purpose)
        .map_err(|e| e.to_string())?
        .filter(|s| !s.is_empty());
    let providers = ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
    let current_provider = current_id.as_deref().and_then(|id| providers.get(id));

    if json_out {
        return print_json(&json!({
            "app": app.as_str(),
            "mode": if !app.spec().route_mode { "native" } else if is_proxy { "proxy" } else { "direct" },
            "providerId": current_id,
            "providerName": current_provider.map(|p| &p.name),
        }));
    }

    match (current_id, current_provider) {
        (Some(id), Some(p)) => {
            println!(
                "{} {} ({})",
                style.green("●"),
                style.bold(&p.name),
                style.dim(&id)
            );
        }
        (Some(id), None) => {
            println!("{} {}", style.amber("○"), id);
        }
        (None, _) => {
            println!("{} {} 未选择当前供应商", style.dim("○"), app.as_str());
        }
    }
    Ok(())
}

pub async fn run_provider_use(
    state: &AppState,
    app_str: &str,
    target: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let providers = ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
    let items: Vec<(String, String, ())> = providers
        .values()
        .map(|p| (p.id.clone(), p.name.clone(), ()))
        .collect();
    let (resolved_id, resolved_name, _) = resolve_named("供应商", target, &items)?;
    let resolved_id = resolved_id.clone();
    let resolved_name = resolved_name.clone();

    let is_proxy = app.spec().route_mode && current::is_proxy(&app);
    let mode_used = if is_proxy {
        controller::set_route(state, &app, &resolved_id).await?;
        "proxy"
    } else {
        ProviderService::switch(state, app.clone(), &resolved_id).map_err(|e| e.to_string())?;
        "direct"
    };

    let host_notified = ControlClient::notify_best_effort(
        vec![(
            "provider-switched",
            json!({
                "appType": app.as_str(),
                "providerId": resolved_id,
            }),
        )],
        true,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "app": app.as_str(),
            "mode": mode_used,
            "providerId": resolved_id,
            "providerName": resolved_name,
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} {} 已切换到 {} ({}) [{}]",
        style.green("✓"),
        style.bold(app.as_str()),
        style.bold(&resolved_name),
        style.dim(&resolved_id),
        style.cyan(mode_used)
    );
    Ok(())
}

pub async fn run_mode(
    state: &AppState,
    app_str: &str,
    mode_target: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    if !app.spec().route_mode {
        return Err(format!("Agent '{}' 不支持直连/代理模式切换", app.as_str()));
    }

    let Some(target) = mode_target else {
        let is_proxy = current::is_proxy(&app);
        let mode = if is_proxy { "proxy" } else { "direct" };
        if json_out {
            return print_json(&json!({ "app": app.as_str(), "mode": mode }));
        }
        println!(
            "{} {} 当前模式: {}",
            style.green("●"),
            style.bold(app.as_str()),
            style.cyan(mode)
        );
        return Ok(());
    };

    let normalized = target.trim().to_ascii_lowercase();
    let new_mode = match normalized.as_str() {
        "proxy" | "route" | "cpa" => {
            controller::enter(state, &app).await?;
            "proxy"
        }
        "direct" | "native" => {
            controller::exit(state, &app).await?;
            "direct"
        }
        other => {
            return Err(format!("不支持的模式 '{other}'，可选: direct, proxy"));
        }
    };

    let host_notified = ControlClient::notify_best_effort(
        vec![("cpa-resident-status-changed", serde_json::Value::Null)],
        true,
        true,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "app": app.as_str(),
            "mode": new_mode,
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} {} 模式已切换为 {}",
        style.green("✓"),
        style.bold(app.as_str()),
        style.cyan(new_mode)
    );
    Ok(())
}
