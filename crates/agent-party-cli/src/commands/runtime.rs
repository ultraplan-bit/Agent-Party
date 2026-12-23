//! `ap run`, `ap env`, `ap daemon`, and `ap completions` commands.

use std::process::Command;

use agent_party_core::control::{ControlClient, ControlServer, HostRole};
use agent_party_core::launch::{build_launch_spec, LaunchSpec};
use agent_party_core::{AppState, ProviderService};
use serde_json::json;

use crate::output::{
    parse_app_type, print_json, resolve_named, shell_quote_fish, shell_quote_pwsh, shell_quote_sh,
    Style,
};

fn resolve_launch(
    state: &AppState,
    app_str: &str,
    provider_query: Option<&str>,
    allow_temp_files: bool,
) -> Result<(LaunchSpec, Option<String>), String> {
    let app = parse_app_type(app_str)?;
    let resolved_provider = match provider_query {
        Some(q) => {
            let providers = ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
            let items: Vec<(String, String, agent_party_core::Provider)> = providers
                .into_iter()
                .map(|(id, p)| (id, p.name.clone(), p))
                .collect();
            let (_, name, provider) = resolve_named("供应商", q, &items)?;
            Some((name.clone(), provider.clone()))
        }
        None => None,
    };

    let spec = build_launch_spec(
        state,
        &app,
        resolved_provider.as_ref().map(|(_, p)| p),
        allow_temp_files,
    )
    .map_err(|e| e.to_string())?;

    Ok((spec, resolved_provider.map(|(name, _)| name)))
}

/// `ap env <agent> [--provider <name>] [--shell sh|pwsh|fish|raw] [--json]`
pub fn run_env(
    state: &AppState,
    app_str: &str,
    provider_query: Option<&str>,
    shell: &str,
    json_out: bool,
) -> Result<(), String> {
    let (spec, provider_name) = resolve_launch(state, app_str, provider_query, false)?;
    if json_out {
        return print_json(&json!({
            "program": spec.program,
            "provider": provider_name,
            "args": spec.args,
            "envSet": spec.env_set,
            "envUnset": spec.env_unset,
        }));
    }

    match shell.trim().to_ascii_lowercase().as_str() {
        "raw" | "dotenv" => {
            for (k, v) in &spec.env_set {
                println!("{k}={v}");
            }
        }
        "sh" | "bash" | "zsh" => {
            for k in &spec.env_unset {
                println!("unset {k}");
            }
            for (k, v) in &spec.env_set {
                println!("export {k}={}", shell_quote_sh(v));
            }
        }
        "fish" => {
            for k in &spec.env_unset {
                println!("set -e {k}");
            }
            for (k, v) in &spec.env_set {
                println!("set -gx {k} {}", shell_quote_fish(v));
            }
        }
        "pwsh" | "powershell" => {
            for k in &spec.env_unset {
                println!("Remove-Item Env:{k} -ErrorAction SilentlyContinue");
            }
            for (k, v) in &spec.env_set {
                println!("$env:{k} = {}", shell_quote_pwsh(v));
            }
        }
        other => {
            return Err(format!(
                "不支持的 shell 格式 '{other}'，可选: raw, sh, bash, zsh, fish, pwsh"
            ));
        }
    }
    Ok(())
}

/// `ap run <agent> [--provider <name>] -- [agent-args...]`
pub fn run_agent(
    state: &AppState,
    app_str: &str,
    provider_query: Option<&str>,
    extra_args: &[String],
    style: Style,
) -> Result<(), String> {
    let (spec, provider_name) = resolve_launch(state, app_str, provider_query, true)?;
    let cleanup_files = spec.cleanup_files.clone();

    if let Some(name) = provider_name {
        eprintln!(
            "{} 以 {} 启动 {} (不修改全局配置)",
            style.cyan("→"),
            style.bold(&name),
            spec.program
        );
    }

    let mut cmd = build_agent_run_command(&spec.program, &spec.args, extra_args);
    for key in &spec.env_unset {
        cmd.env_remove(key);
    }
    for (key, val) in &spec.env_set {
        cmd.env(key, val);
    }

    let status = cmd.status();
    for file in cleanup_files {
        let _ = std::fs::remove_file(file);
    }

    let status = status.map_err(|e| format!("启动 {} 失败: {e}", spec.program))?;
    if status.success() {
        Ok(())
    } else {
        std::process::exit(status.code().unwrap_or(1));
    }
}

fn build_agent_run_command(program: &str, base_args: &[String], extra_args: &[String]) -> Command {
    #[cfg(target_os = "windows")]
    {
        use agent_party_core::tool_runtime::discovery::locate_default_tool;
        use agent_party_core::tool_runtime::process::CommandDeadline;
        use agent_party_core::tool_runtime::shell::{
            win_quote_path_for_batch, windows_cmd_double_quote_arg, windows_shell_compatible_path,
        };
        use std::os::windows::process::CommandExt;

        let deadline = CommandDeadline::from_timeout(Some(std::time::Duration::from_secs(3)));
        if let Ok(resolved) = locate_default_tool(program, deadline) {
            let is_script = resolved
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat")
                });
            if is_script {
                let shell_path = windows_shell_compatible_path(&resolved);
                let quoted_args = base_args
                    .iter()
                    .chain(extra_args.iter())
                    .map(|arg| {
                        let escaped = if arg.contains('%') {
                            arg.replace('%', "%%")
                        } else {
                            arg.clone()
                        };
                        windows_cmd_double_quote_arg(&escaped)
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let line = format!(
                    "call {}{}",
                    win_quote_path_for_batch(&shell_path.to_string_lossy()),
                    if quoted_args.is_empty() {
                        String::new()
                    } else {
                        format!(" {quoted_args}")
                    }
                );
                let mut cmd = Command::new("cmd");
                cmd.args(["/D", "/S", "/C"]).raw_arg(&line);
                return cmd;
            }
            let mut cmd = Command::new(resolved);
            cmd.args(base_args);
            cmd.args(extra_args);
            return cmd;
        }
    }

    let mut cmd = Command::new(program);
    cmd.args(base_args);
    cmd.args(extra_args);
    cmd
}

/// `ap daemon run|status|stop` — headless host control plane (and optional CPA proxy) daemon.
pub async fn run_daemon_start(
    state: &AppState,
    with_cpa: bool,
    style: Style,
) -> Result<(), String> {
    if let Some((_, existing)) = ControlClient::connect_live().await {
        return Err(format!(
            "本机已有运行中的 Agent Party Host ({}, pid {}, {})",
            existing.role, existing.pid, existing.addr
        ));
    }

    if with_cpa {
        if let Err(err) = state.proxy_service.start().await {
            eprintln!(
                "{} 启动常驻 CPA 失败（控制面仍将继续运行）: {err}",
                style.amber("!")
            );
        }
    }

    let handle = ControlServer::start(state.clone(), HostRole::Daemon).await?;
    let info = handle.info().clone();
    println!(
        "{} Agent Party headless daemon running on {} (pid {})",
        style.green("●"),
        style.cyan(&info.addr),
        info.pid
    );
    println!(
        "  {}",
        style.dim("按 Ctrl+C 优雅停止，或运行 `ap daemon stop`")
    );

    wait_for_daemon_shutdown(&handle).await;
    println!("\n{} 正在停止 daemon…", style.dim("·"));
    handle.stop();
    if with_cpa {
        let _ = state.proxy_service.stop().await;
    }
    Ok(())
}

async fn wait_for_daemon_shutdown(handle: &agent_party_core::control::ControlServerHandle) {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(stream) = sigterm.as_mut() {
                    let _ = stream.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = handle.wait_for_shutdown() => {}
        }
    }
    #[cfg(not(unix))]
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = handle.wait_for_shutdown() => {}
        }
    }
}

pub async fn run_daemon_status(json_out: bool, style: Style) -> Result<(), String> {
    let live = ControlClient::connect_live().await;
    if json_out {
        return match live {
            Some((_, h)) => print_json(&json!({ "running": true, "host": h })),
            None => print_json(&json!({ "running": false })),
        };
    }
    match live {
        Some((_, h)) => {
            println!(
                "{} {} host running on {} (pid {}, v{})",
                style.green("●"),
                h.role,
                style.cyan(&h.addr),
                h.pid,
                h.version
            );
        }
        None => {
            println!("{} no Agent Party host running", style.amber("○"));
        }
    }
    Ok(())
}

pub async fn run_daemon_stop(style: Style) -> Result<(), String> {
    let Some((client, health)) = ControlClient::connect_live().await else {
        println!("{} 当前没有运行中的 Agent Party daemon", style.dim("○"));
        return Ok(());
    };
    if health.role != HostRole::Daemon {
        return Err(format!(
            "当前运行的是桌面端实例 (pid {})，请通过托盘或应用窗口退出",
            health.pid
        ));
    }
    client.shutdown_daemon().await?;
    println!(
        "{} 已向 daemon (pid {}) 发送停止信号",
        style.green("✓"),
        health.pid
    );
    Ok(())
}
