//! Uninstall the detected installation, retaining configuration and user data.
//! Never fall back to a different package manager or delete an arbitrary directory.

#[path = "tool_uninstall/native.rs"]
mod native;
#[path = "tool_uninstall/package.rs"]
mod package;
#[cfg(any(target_os = "windows", test))]
#[path = "tool_uninstall/wsl.rs"]
mod wsl;

#[cfg(target_os = "windows")]
use super::finish_lifecycle_output;
use super::tool_discovery::{enumerate_tool_installations, ToolInstallation};
#[cfg(target_os = "windows")]
use super::tool_lifecycle_progress;
use super::tool_lifecycle_progress::ToolLifecycleProgress;
use super::{
    run_tool_lifecycle_silently, ToolUninstallCandidate, ToolUninstallPlan, WslShellPreferenceInput,
};
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::wsl_distro_for_tool;
use crate::tool_runtime::registry::tool_spec;
use native::{known_native_install, native_removal_paths, remove_native_files};
use package::{package_uninstall_command, quote};
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use wsl::{wsl_plan, wsl_plan_and_process};

/// Every detected installation with its own plan. The user picks one; the others stay.
pub(super) fn candidates(
    tool: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<Vec<ToolUninstallCandidate>, String> {
    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        let plan = wsl_plan(tool, &distro, pref)?;
        let install = ToolInstallation {
            path: plan.path.clone(),
            real: PathBuf::from(&plan.real_path),
            version: None,
            runnable: true,
            error: None,
            probe_skipped: false,
            exited_with_error: false,
            source: "wsl".into(),
            is_path_default: true,
        };
        return Ok(vec![ToolUninstallCandidate {
            install,
            plan: Some(plan),
            unavailable_reason: None,
            reinstalled_by_updater: false,
        }]);
    }
    let _ = pref;
    let installs = enumerate_tool_installations(tool);
    if installs.is_empty() {
        return Err(format!(
            "Cannot identify the installation of {} to uninstall. Check installations and try again.",
            tool_spec(tool).display_name
        ));
    }
    let has_grok_native = tool == "grok" && installs.iter().any(|i| known_native_install(tool, i));
    let grok_npm_mode = has_grok_native && grok_updater_uses_npm();
    Ok(installs
        .into_iter()
        .map(|install| {
            let (plan, unavailable_reason) = match plan_for_install(tool, &install) {
                Ok(plan) => (Some(plan), None),
                Err(reason) => (None, Some(reason)),
            };
            // `grok update` in npm mode reinstalls the global package next to the native one.
            let reinstalled_by_updater = grok_npm_mode
                && plan.as_ref().is_some_and(|plan| !plan.native)
                && install
                    .real
                    .to_string_lossy()
                    .replace('\\', "/")
                    .contains("/node_modules/");
            ToolUninstallCandidate {
                install,
                plan,
                unavailable_reason,
                reinstalled_by_updater,
            }
        })
        .collect())
}

fn grok_updater_uses_npm() -> bool {
    std::fs::read_to_string(crate::grok_config::get_grok_config_path())
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .is_some_and(|config| {
            config
                .get("cli")
                .and_then(|cli| cli.get("installer"))
                .and_then(toml::Value::as_str)
                == Some("npm")
        })
}

fn plan_for_install(tool: &str, inst: &ToolInstallation) -> Result<ToolUninstallPlan, String> {
    plan_and_removals(tool, inst).map(|(plan, _)| plan)
}

/// The plan plus, for native installs, the exact files it removes (the plan displays them).
fn plan_and_removals(
    tool: &str,
    inst: &ToolInstallation,
) -> Result<(ToolUninstallPlan, Vec<PathBuf>), String> {
    let mut removals = Vec::new();
    let (command, native) = if let Some(command) = package_uninstall_command(tool, inst)? {
        (command, false)
    } else if known_native_install(tool, inst) {
        removals = native_removal_paths(tool, inst);
        let paths: Vec<String> = removals
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        // Display the equivalent file operation; execution uses remove_file, never a shell.
        #[cfg(target_os = "windows")]
        let command = format!(
            "Remove-Item -LiteralPath {}",
            paths
                .iter()
                .map(|p| format!("'{}'", p.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(", ")
        );
        #[cfg(not(target_os = "windows"))]
        let command = format!(
            "rm -- {}",
            paths.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ")
        );
        (command, true)
    } else {
        return Err(format!(
            "Cannot automatically uninstall {} at {}. Use the original installer or package manager to uninstall it.",
            tool_spec(tool).display_name, inst.path
        ));
    };
    let command = if tool == "openclaw" {
        // The official CLI removes only the Gateway service with this scope.
        // Stop on failure; config, sessions and workspaces must remain untouched.
        #[cfg(target_os = "windows")]
        let next = "call ";
        #[cfg(not(target_os = "windows"))]
        let next = "";
        format!(
            "{} uninstall --service --yes --non-interactive && {next}{command}",
            quote(&inst.path)
        )
    } else {
        command
    };
    let plan = ToolUninstallPlan {
        tool: tool.into(),
        path: inst.path.clone(),
        real_path: inst.real.to_string_lossy().into_owned(),
        command,
        native,
        wsl_distro: None,
    };
    Ok((plan, removals))
}

pub(super) fn uninstall(
    tool: &str,
    pref: Option<&WslShellPreferenceInput>,
    confirmed: &ToolUninstallPlan,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    // Never execute a command supplied by the frontend or silently switch installations
    // while the dialog is open / this task is queued behind another lifecycle operation.
    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        // Run the very process the re-derived plan describes (same shell and flag).
        let (current, process) = wsl_plan_and_process(tool, &distro, pref)?;
        validate_confirmed_plan(&current, confirmed)?;
        let output = tool_lifecycle_progress::run_with_progress(process, progress)
            .map_err(|e| format!("Cannot start WSL uninstall: {e}"))?;
        return finish_lifecycle_output(&output);
    }
    let _ = pref;
    // Re-derive the plan for the installation the user picked, not whichever is the default now.
    let installs = enumerate_tool_installations(tool);
    let inst = installs
        .iter()
        .find(|inst| inst.path == confirmed.path)
        .ok_or(
        "Installation changed since the uninstall preview. Check installations and confirm again.",
    )?;
    let (current, removals) = plan_and_removals(tool, inst)?;
    validate_confirmed_plan(&current, confirmed)?;
    if current.native {
        remove_native_files(inst, &removals)?;
    } else {
        run_package_uninstall(&current.command, progress)?;
    }
    // Some managers return zero even if the selected package was not removed.
    verify_removed(tool, &current.path)
}

fn run_package_uninstall(command: &str, progress: &ToolLifecycleProgress) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let batch = format!("@chcp 65001>nul\r\n@echo off\r\ncall {command}\r\nexit /b %errorlevel%");
    #[cfg(target_os = "windows")]
    let command = batch.as_str();
    run_tool_lifecycle_silently(command, "tool_uninstall", progress)
}

fn validate_confirmed_plan(
    current: &ToolUninstallPlan,
    confirmed: &ToolUninstallPlan,
) -> Result<(), String> {
    if current != confirmed {
        return Err("Installation changed since the uninstall preview. Check installations and confirm again.".into());
    }
    Ok(())
}

fn verify_removed(tool: &str, path: &str) -> Result<(), String> {
    // exists() follows symlinks and would report a dangling manager shim as removed.
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot verify removal of {path}: {error}")),
        Ok(_) => Err(format!(
            "{} is still installed at {}. Use the original installer or package manager to uninstall it.",
            tool_spec(tool).display_name, path
        )),
    }
}

#[cfg(test)]
#[path = "tool_uninstall/tests.rs"]
mod tests;
