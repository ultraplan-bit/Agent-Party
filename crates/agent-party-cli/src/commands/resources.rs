//! `ap mcp`, `ap skill`, and `ap prompt` commands.

use agent_party_core::control::ControlClient;
use agent_party_core::{AppState, AppType, McpService, PromptService, SkillService};
use serde::Serialize;
use serde_json::json;

use crate::output::{parse_app_type, print_json, resolve_named, Style};

// ── MCP ──────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub enabled_apps: Vec<String>,
}

fn enabled_mcp_apps(apps: &agent_party_core::McpApps) -> Vec<String> {
    AppType::all()
        .filter(|app| apps.is_enabled_for(app))
        .map(|app| app.as_str().to_string())
        .collect()
}

pub fn run_mcp_list(
    state: &AppState,
    app_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let filter_app = match app_filter {
        Some(a) => Some(parse_app_type(a)?),
        None => None,
    };
    let servers = McpService::get_all_servers(state).map_err(|e| e.to_string())?;
    let rows: Vec<McpRow> = servers
        .values()
        .map(|s| {
            let enabled_apps = enabled_mcp_apps(&s.apps);
            let enabled = match &filter_app {
                Some(app) => s.apps.is_enabled_for(app),
                None => !enabled_apps.is_empty(),
            };
            McpRow {
                id: s.id.clone(),
                name: s.name.clone(),
                enabled,
                enabled_apps,
            }
        })
        .collect();

    if json_out {
        return print_json(&rows);
    }

    if rows.is_empty() {
        println!("{}", style.dim("暂无已配置的 MCP 服务器"));
        return Ok(());
    }

    let name_w = rows
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(10)
        .min(34);
    for row in &rows {
        let mark = if row.enabled {
            style.green("●")
        } else {
            style.dim("○")
        };
        let apps = if row.enabled_apps.is_empty() {
            style.dim("disabled")
        } else {
            style.cyan(&row.enabled_apps.join(", "))
        };
        println!(
            "  {mark} {:<name_w$}  {}  {apps}",
            row.name,
            style.dim(&row.id)
        );
    }
    Ok(())
}

pub async fn run_mcp_toggle(
    state: &AppState,
    name_or_id: &str,
    app_str: &str,
    enabled: bool,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let servers = McpService::get_all_servers(state).map_err(|e| e.to_string())?;
    let items: Vec<(String, String, ())> = servers
        .values()
        .map(|s| (s.id.clone(), s.name.clone(), ()))
        .collect();
    let (id, name, _) = resolve_named("MCP 服务器", name_or_id, &items)?;
    let id = id.clone();
    let name = name.clone();

    McpService::toggle_app_locked(state, &id, app.clone(), enabled)
        .await
        .map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        false,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "id": id,
            "name": name,
            "app": app.as_str(),
            "enabled": enabled,
            "hostNotified": host_notified,
        }));
    }

    let verb = if enabled { "已启用" } else { "已停用" };
    println!(
        "{} MCP {} ({}) 在 {} {verb}",
        style.green("✓"),
        style.bold(&name),
        style.dim(&id),
        style.cyan(app.as_str())
    );
    Ok(())
}

// ── Skills ───────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRow {
    pub id: String,
    pub name: String,
    pub directory: String,
    pub enabled: bool,
    pub enabled_apps: Vec<String>,
}

fn enabled_skill_apps(apps: &agent_party_core::SkillApps) -> Vec<String> {
    AppType::all()
        .filter(|app| apps.is_enabled_for(app))
        .map(|app| app.as_str().to_string())
        .collect()
}

pub fn run_skill_list(
    state: &AppState,
    app_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let filter_app = match app_filter {
        Some(a) => Some(parse_app_type(a)?),
        None => None,
    };
    let installed = SkillService::get_all_installed(&state.db).map_err(|e| e.to_string())?;
    let rows: Vec<SkillRow> = installed
        .into_iter()
        .map(|s| {
            let enabled_apps = enabled_skill_apps(&s.apps);
            let enabled = match &filter_app {
                Some(app) => s.apps.is_enabled_for(app),
                None => !enabled_apps.is_empty(),
            };
            SkillRow {
                id: s.id,
                name: s.name,
                directory: s.directory,
                enabled,
                enabled_apps,
            }
        })
        .collect();

    if json_out {
        return print_json(&rows);
    }

    if rows.is_empty() {
        println!("{}", style.dim("暂无已安装的 Skills"));
        return Ok(());
    }

    let name_w = rows
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(10)
        .min(34);
    for row in &rows {
        let mark = if row.enabled {
            style.green("●")
        } else {
            style.dim("○")
        };
        let apps = if row.enabled_apps.is_empty() {
            style.dim("disabled")
        } else {
            style.cyan(&row.enabled_apps.join(", "))
        };
        println!(
            "  {mark} {:<name_w$}  {}  {apps}",
            row.name,
            style.dim(&row.directory)
        );
    }
    Ok(())
}

pub async fn run_skill_toggle(
    state: &AppState,
    name_or_id: &str,
    app_str: &str,
    enabled: bool,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let installed = SkillService::get_all_installed(&state.db).map_err(|e| e.to_string())?;
    let items: Vec<(String, String, String)> = installed
        .into_iter()
        .map(|s| (s.id, s.name, s.directory))
        .collect();
    let (id, name, _) = resolve_named("Skill", name_or_id, &items)?;
    let id = id.clone();
    let name = name.clone();

    SkillService::toggle_app(&state.db, &id, &app, enabled).map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        false,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "id": id,
            "name": name,
            "app": app.as_str(),
            "enabled": enabled,
            "hostNotified": host_notified,
        }));
    }

    let verb = if enabled { "已启用" } else { "已停用" };
    println!(
        "{} Skill {} ({}) 在 {} {verb}",
        style.green("✓"),
        style.bold(&name),
        style.dim(&id),
        style.cyan(app.as_str())
    );
    Ok(())
}

// ── Prompts ──────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRow {
    pub id: String,
    pub name: String,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub fn run_prompt_list(
    state: &AppState,
    app_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let target_app = match app_filter {
        Some(a) => Some(parse_app_type(a)?),
        None => None,
    };
    let active_id = match &target_app {
        Some(app) => PromptService::get_target(state, app.clone())
            .ok()
            .and_then(|snap| snap.applied_prompt_id),
        None => None,
    };
    let prompts = PromptService::get_prompts(state).map_err(|e| e.to_string())?;
    let rows: Vec<PromptRow> = prompts
        .values()
        .map(|p| PromptRow {
            id: p.id.clone(),
            name: p.name.clone(),
            active: active_id.as_deref() == Some(p.id.as_str()),
            description: p.description.clone(),
        })
        .collect();

    if json_out {
        return print_json(&rows);
    }

    if rows.is_empty() {
        println!("{}", style.dim("暂无已保存的提示词"));
        return Ok(());
    }

    let name_w = rows
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(10)
        .min(34);
    for row in &rows {
        let mark = if row.active {
            style.green("●")
        } else {
            style.dim("○")
        };
        let desc = row.description.as_deref().unwrap_or("");
        println!(
            "  {mark} {:<name_w$}  {}  {}",
            if row.active {
                style.bold(&row.name)
            } else {
                row.name.clone()
            },
            style.dim(&row.id),
            style.dim(desc)
        );
    }
    Ok(())
}

pub async fn run_prompt_use(
    state: &AppState,
    name_or_id: &str,
    app_str: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    let prompts = PromptService::get_prompts(state).map_err(|e| e.to_string())?;
    let items: Vec<(String, String, ())> = prompts
        .values()
        .map(|p| (p.id.clone(), p.name.clone(), ()))
        .collect();
    let (id, name, _) = resolve_named("提示词", name_or_id, &items)?;
    let id = id.clone();
    let name = name.clone();

    PromptService::enable_prompt(state, app.clone(), &id).map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        false,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "id": id,
            "name": name,
            "app": app.as_str(),
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} 已为 {} 应用提示词 {} ({})",
        style.green("✓"),
        style.cyan(app.as_str()),
        style.bold(&name),
        style.dim(&id)
    );
    Ok(())
}

pub async fn run_prompt_clear(
    state: &AppState,
    app_str: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let app = parse_app_type(app_str)?;
    PromptService::disable_prompt(state, app.clone()).map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        false,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "app": app.as_str(),
            "cleared": true,
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} 已取消 {} 当前应用的提示词",
        style.green("✓"),
        style.cyan(app.as_str())
    );
    Ok(())
}
