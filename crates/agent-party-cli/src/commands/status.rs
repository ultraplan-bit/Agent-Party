//! `ap status` and `ap doctor` commands.

use agent_party_core::control::{ControlClient, HostRole};
use agent_party_core::mode::current::{self, Purpose};
use agent_party_core::services::profile::ProfileScope;
use agent_party_core::tool_runtime::discovery::locate_default_tool;
use agent_party_core::tool_runtime::local_version::{probe_local_version, ShellProbe};
use agent_party_core::tool_runtime::process::CommandDeadline;
use agent_party_core::tool_runtime::registry::TOOLS;
use agent_party_core::{AppState, AppType, ProviderService};
use serde::Serialize;
use std::time::Duration;

use crate::output::{print_json, tilde_path, Style};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatusView {
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<HostRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub host_file: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatusRow {
    pub app: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_provider_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_provider_name: Option<String>,
    pub provider_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
    pub profile_stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    pub version: String,
    pub config_dir: String,
    pub host: HostStatusView,
    pub cpa_running: bool,
    pub cpa_origin: String,
    pub agents: Vec<AgentStatusRow>,
}

pub async fn run_status(
    state: &AppState,
    all_agents: bool,
    json: bool,
    style: Style,
) -> Result<(), String> {
    let host_file = agent_party_core::control::host_info_path();
    let live_host = ControlClient::connect_live().await;

    let (host_view, cpa_running, cpa_origin) = match live_host {
        Some((client, health)) => {
            let (cpa_running, cpa_origin) = match client.status().await {
                Ok(st) => (st.cpa_running, st.cpa_origin),
                Err(_) => (
                    state.resident_cpa.is_running().await,
                    state.resident_cpa.client_origin().await,
                ),
            };
            (
                HostStatusView {
                    running: true,
                    role: Some(health.role),
                    pid: Some(health.pid),
                    addr: Some(health.addr),
                    version: Some(health.version),
                    host_file: host_file.to_string_lossy().to_string(),
                },
                cpa_running,
                cpa_origin,
            )
        }
        None => (
            HostStatusView {
                running: false,
                role: None,
                pid: None,
                addr: None,
                version: None,
                host_file: host_file.to_string_lossy().to_string(),
            },
            state.resident_cpa.is_running().await,
            state.resident_cpa.client_origin().await,
        ),
    };

    let profiles = state.db.get_all_profiles().unwrap_or_default();
    let mut agents = Vec::new();

    for app in AppType::all() {
        let providers = ProviderService::list(state, app.clone()).unwrap_or_default();
        let is_proxy = app.spec().route_mode && current::is_proxy(&app);
        let purpose = if is_proxy {
            Purpose::InUse
        } else {
            Purpose::Direct
        };
        let current_id = current::provider_for(&state.db, &app, purpose)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty());
        let current_name = current_id
            .as_deref()
            .and_then(|id| providers.get(id))
            .map(|p| p.name.clone());

        let (active_profile, profile_stale) = match ProfileScope::for_app(&app) {
            Some(scope) => {
                let active_id = state
                    .db
                    .get_current_profile_id(scope.as_str())
                    .ok()
                    .flatten();
                let stale = state
                    .db
                    .is_current_profile_stale(scope.as_str())
                    .unwrap_or(false);
                let name = active_id.as_deref().map(|id| {
                    profiles
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| id.to_string())
                });
                (name, stale)
            }
            None => (None, false),
        };

        if !all_agents
            && providers.is_empty()
            && active_profile.is_none()
            && !is_proxy
            && !matches!(
                app,
                AppType::Claude | AppType::Codex | AppType::Gemini | AppType::OpenCode
            )
        {
            continue;
        }

        let mode = if !app.spec().route_mode {
            "native".to_string()
        } else if is_proxy {
            "proxy".to_string()
        } else {
            "direct".to_string()
        };

        agents.push(AgentStatusRow {
            app: app.as_str().to_string(),
            mode,
            current_provider_id: current_id,
            current_provider_name: current_name,
            provider_count: providers.len(),
            active_profile,
            profile_stale,
        });
    }

    let report = StatusReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        config_dir: agent_party_core::config::get_app_config_dir()
            .to_string_lossy()
            .to_string(),
        host: host_view,
        cpa_running,
        cpa_origin,
        agents,
    };

    if json {
        return print_json(&report);
    }

    if report.host.running {
        let role = report
            .host
            .role
            .map(|r| r.to_string())
            .unwrap_or_else(|| "host".into());
        let addr = report.host.addr.as_deref().unwrap_or("-");
        let pid = report.host.pid.unwrap_or(0);
        println!(
            "{} Agent Party {} ({role}) · {} · pid {pid}",
            style.green("●"),
            style.bold(report.host.version.as_deref().unwrap_or(&report.version)),
            style.cyan(addr),
        );
    } else {
        println!(
            "{} Agent Party {} · standalone (desktop/daemon not running)",
            style.amber("○"),
            style.bold(&report.version)
        );
    }

    let cpa_badge = if report.cpa_running {
        format!("{} {}", style.green("●"), report.cpa_origin)
    } else {
        format!("{} stopped ({})", style.dim("○"), report.cpa_origin)
    };
    println!(
        "  {}  {}   {}  {}",
        style.dim("config"),
        tilde_path(&report.config_dir),
        style.dim("cpa"),
        cpa_badge
    );
    println!();

    let app_w = report
        .agents
        .iter()
        .map(|r| r.app.len())
        .max()
        .unwrap_or(8)
        .max(8);
    let mode_w = 8;

    println!(
        "  {:<app_w$}  {:<mode_w$}  {:<26}  {}",
        style.dim("AGENT"),
        style.dim("MODE"),
        style.dim("PROVIDER"),
        style.dim("PROFILE"),
    );

    for row in &report.agents {
        let mode_str = match row.mode.as_str() {
            "proxy" => style.cyan(&format!("{:<mode_w$}", row.mode)),
            "direct" => style.green(&format!("{:<mode_w$}", row.mode)),
            _ => style.dim(&format!("{:<mode_w$}", row.mode)),
        };
        let provider_display = match (&row.current_provider_name, &row.current_provider_id) {
            (Some(name), _) => format!("{name} ({})", row.provider_count),
            (None, Some(id)) => format!("{id} ({})", row.provider_count),
            (None, None) => format!("- ({})", row.provider_count),
        };
        let profile_display = match &row.active_profile {
            Some(name) if row.profile_stale => format!("{name} {}", style.amber("[modified]")),
            Some(name) => name.clone(),
            None => style.dim("-"),
        };
        println!(
            "  {:<app_w$}  {}  {:<26}  {}",
            style.bold(&row.app),
            mode_str,
            provider_display,
            profile_display
        );
    }

    if !all_agents {
        println!(
            "\n{}",
            style.dim("  提示: 加 --all 查看全部受支持 Agent；加 --json 输出结构化数据")
        );
    }

    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCheck {
    pub id: String,
    pub display_name: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
    pub tools: Vec<ToolCheck>,
}

pub async fn run_doctor(state: &AppState, json: bool, style: Style) -> Result<(), String> {
    let mut checks = Vec::new();

    // 1. Settings format validation
    match agent_party_core::settings::validate_settings_format() {
        Ok(()) => checks.push(DoctorCheck {
            name: "settings".into(),
            ok: true,
            detail: "settings.json 校验通过".into(),
        }),
        Err(err) => checks.push(DoctorCheck {
            name: "settings".into(),
            ok: false,
            detail: err.to_string(),
        }),
    }

    // 2. Database integrity & schema check
    let db_path = agent_party_core::config::get_app_config_dir().join("agent-party.db");
    let db_check = state.db.get_all_profiles().map(|_| ());
    checks.push(DoctorCheck {
        name: "database".into(),
        ok: db_check.is_ok(),
        detail: match db_check {
            Ok(()) => format!(
                "{} (schema v{})",
                tilde_path(&db_path.to_string_lossy()),
                agent_party_core::database::SCHEMA_VERSION
            ),
            Err(e) => e.to_string(),
        },
    });

    // 3. Host Control Plane check
    match ControlClient::connect_live().await {
        Some((_, health)) => checks.push(DoctorCheck {
            name: "host-control".into(),
            ok: true,
            detail: format!("{} @ {} (pid {})", health.role, health.addr, health.pid),
        }),
        None => checks.push(DoctorCheck {
            name: "host-control".into(),
            ok: true,
            detail: "未检测到运行中的桌面端或 daemon（CLI 独立无头模式）".into(),
        }),
    }

    // 4. CPA core binary check
    match agent_party_core::cpa::install::get_cpa_core_status().await {
        Ok(status) => checks.push(DoctorCheck {
            name: "cpa-core".into(),
            ok: status.installed,
            detail: if status.installed {
                format!(
                    "v{} ({})",
                    status.version,
                    status.path.as_deref().unwrap_or("-")
                )
            } else {
                "本地 CPA 内核未安装（直连模式不受影响）".into()
            },
        }),
        Err(e) => checks.push(DoctorCheck {
            name: "cpa-core".into(),
            ok: false,
            detail: e,
        }),
    }

    // 5. Probe installed agent CLIs
    let tools = tokio::task::spawn_blocking(|| {
        let mut out = Vec::new();
        for spec in &TOOLS {
            let deadline = CommandDeadline::from_timeout(Some(Duration::from_secs(3)));
            let path = locate_default_tool(spec.id, deadline)
                .ok()
                .map(|p| p.to_string_lossy().to_string());
            let version = if path.is_some() {
                match probe_local_version(spec.id, None, None, None) {
                    ShellProbe::Found(v) => Some(v),
                    _ => None,
                }
            } else {
                None
            };
            out.push(ToolCheck {
                id: spec.id.to_string(),
                display_name: spec.display_name.to_string(),
                installed: path.is_some() || version.is_some(),
                version,
                path,
            });
        }
        out
    })
    .await
    .map_err(|e| format!("探测本机 Agent CLI 失败: {e}"))?;

    let ok = checks.iter().all(|c| c.ok);
    let report = DoctorReport { ok, checks, tools };

    if json {
        return print_json(&report);
    }

    println!("{}", style.bold("Agent Party Doctor"));
    println!();
    for check in &report.checks {
        let mark = if check.ok {
            style.green("✓")
        } else {
            style.red("✗")
        };
        println!("  {mark} {:<14} {}", style.bold(&check.name), check.detail);
    }

    println!("\n{}", style.bold("Agent CLIs"));
    for tool in &report.tools {
        if tool.installed {
            let ver = tool.version.as_deref().unwrap_or("installed");
            let loc = tool.path.as_deref().map(tilde_path).unwrap_or_default();
            println!(
                "  {} {:<12} {:<14} {}",
                style.green("●"),
                style.bold(&tool.id),
                ver,
                style.dim(&loc)
            );
        } else {
            println!(
                "  {} {:<12} {}",
                style.dim("○"),
                style.dim(&tool.id),
                style.dim("not found")
            );
        }
    }

    Ok(())
}
