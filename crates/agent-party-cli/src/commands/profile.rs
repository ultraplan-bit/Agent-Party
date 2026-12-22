//! `ap profile` commands: list, apply (global), deploy (project).

use std::path::PathBuf;

use agent_party_core::control::ControlClient;
use agent_party_core::services::profile::{ProfilePayload, ProfileScope, ProfileService};
use agent_party_core::services::project_profile::{ConflictResolution, ProjectProfileService};
use agent_party_core::{AppState, ProfileTarget};
use serde::Serialize;
use serde_json::json;

use crate::output::{parse_app_type, print_json, resolve_named, tilde_path, Style};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRow {
    pub id: String,
    pub name: String,
    pub target: String,
    pub scopes: Vec<String>,
    pub active_in: Vec<String>,
}

fn parse_scope(raw: &str) -> Result<ProfileScope, String> {
    if let Ok(scope) = ProfileScope::parse(raw) {
        return Ok(scope);
    }
    let app = parse_app_type(raw)?;
    ProfileScope::for_app(&app).ok_or_else(|| {
        format!(
            "Agent '{}' 暂不支持配置方案（可选 scope: claude, codex, claude-desktop）",
            app.as_str()
        )
    })
}

fn captured_scopes(payload_json: &str) -> Vec<String> {
    let Ok(payload) = serde_json::from_str::<ProfilePayload>(payload_json) else {
        return Vec::new();
    };
    ProfileScope::ALL
        .into_iter()
        .filter(|scope| payload.scope_captured(*scope))
        .map(|s| s.as_str().to_string())
        .collect()
}

pub fn run_profile_list(
    state: &AppState,
    scope_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let filter = match scope_filter {
        Some(s) => Some(parse_scope(s)?),
        None => None,
    };

    let profiles = ProfileService::list(state).map_err(|e| e.to_string())?;
    let active_map: Vec<(ProfileScope, Option<String>)> = ProfileScope::ALL
        .iter()
        .map(|&s| {
            let cur = state.db.get_current_profile_id(s.as_str()).ok().flatten();
            (s, cur)
        })
        .collect();

    let mut rows = Vec::new();
    for p in profiles {
        let scopes = captured_scopes(&p.payload);
        if let Some(f) = filter {
            if !scopes.iter().any(|s| s == f.as_str()) {
                continue;
            }
        }
        let active_in: Vec<String> = active_map
            .iter()
            .filter(|(_, cur)| cur.as_deref() == Some(p.id.as_str()))
            .map(|(s, _)| s.as_str().to_string())
            .collect();
        rows.push(ProfileRow {
            id: p.id,
            name: p.name,
            target: p.target.as_str().to_string(),
            scopes,
            active_in,
        });
    }

    if json_out {
        return print_json(&rows);
    }

    if rows.is_empty() {
        println!("{}", style.dim("暂无配置方案"));
        return Ok(());
    }

    let name_w = rows
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(10)
        .min(32);
    for row in &rows {
        let mark = if !row.active_in.is_empty() {
            style.green("●")
        } else {
            style.dim("○")
        };
        let target_tag = if row.target == "project" {
            style.cyan("[project]")
        } else {
            style.dim("[global]")
        };
        let scopes = if row.scopes.is_empty() {
            "-".to_string()
        } else {
            row.scopes.join(",")
        };
        let active_note = if !row.active_in.is_empty() {
            format!(
                " {}",
                style.green(&format!("active: {}", row.active_in.join(",")))
            )
        } else {
            String::new()
        };
        println!(
            "  {mark} {:<name_w$}  {target_tag}  {}  {}{}",
            if !row.active_in.is_empty() {
                style.bold(&row.name)
            } else {
                row.name.clone()
            },
            style.dim(&scopes),
            style.dim(&row.id),
            active_note
        );
    }
    Ok(())
}

pub async fn run_profile_apply(
    state: &AppState,
    name_or_id: &str,
    scope_str: &str,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let scope = parse_scope(scope_str)?;
    let profiles = ProfileService::list(state).map_err(|e| e.to_string())?;
    let global_items: Vec<(String, String, ())> = profiles
        .into_iter()
        .filter(|p| p.target == ProfileTarget::Global)
        .map(|p| (p.id, p.name, ()))
        .collect();
    let (profile_id, profile_name, _) = resolve_named("全局方案", name_or_id, &global_items)?;
    let profile_id = profile_id.clone();
    let profile_name = profile_name.clone();

    let warnings = ProfileService::apply(state, &profile_id, scope).map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        true,
        true,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "profileId": profile_id,
            "profileName": profile_name,
            "scope": scope.as_str(),
            "warnings": warnings,
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} 已应用方案 {} ({}) 到 {}",
        style.green("✓"),
        style.bold(&profile_name),
        style.dim(&profile_id),
        style.cyan(scope.as_str())
    );
    for w in &warnings {
        println!("  {} {w}", style.amber("!"));
    }
    Ok(())
}

pub async fn run_profile_deploy(
    state: &AppState,
    name_or_id: &str,
    scope_str: &str,
    dir: Option<&str>,
    overwrite: bool,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let scope = parse_scope(scope_str)?;
    let target_dir = match dir {
        Some(d) => PathBuf::from(d),
        None => std::env::current_dir().map_err(|e| format!("获取当前目录失败: {e}"))?,
    };
    let target_dir_str = target_dir.to_string_lossy().to_string();

    let profiles = ProfileService::list(state).map_err(|e| e.to_string())?;
    let project_items: Vec<(String, String, ())> = profiles
        .into_iter()
        .filter(|p| p.target == ProfileTarget::Project)
        .map(|p| (p.id, p.name, ()))
        .collect();
    let (profile_id, profile_name, _) = resolve_named("项目方案", name_or_id, &project_items)?;
    let profile_id = profile_id.clone();
    let profile_name = profile_name.clone();

    // Ensure the directory is registered in profile projects so deploy succeeds smoothly.
    let _ = ProfileService::add_project(state, &target_dir_str);

    let resolution = overwrite.then_some(ConflictResolution::Overwrite);
    let outcome =
        ProjectProfileService::deploy(state, &profile_id, scope, &target_dir_str, resolution)
            .map_err(|e| e.to_string())?;

    let host_notified = ControlClient::notify_best_effort(
        vec![("profile-applied", serde_json::Value::Null)],
        false,
        false,
    )
    .await;

    if json_out {
        return print_json(&json!({
            "profileId": profile_id,
            "profileName": profile_name,
            "scope": scope.as_str(),
            "dir": target_dir_str,
            "result": outcome,
            "hostNotified": host_notified,
        }));
    }

    println!(
        "{} 已部署项目方案 {} ({}) 到 {}",
        style.green("✓"),
        style.bold(&profile_name),
        style.cyan(scope.as_str()),
        tilde_path(&target_dir_str)
    );
    Ok(())
}
