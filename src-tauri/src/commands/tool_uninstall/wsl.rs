#[cfg(target_os = "windows")]
use crate::commands::misc::{finish_lifecycle_output, ToolUninstallPlan, WslShellPreferenceInput};
#[cfg(target_os = "windows")]
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;
#[cfg(target_os = "windows")]
use crate::tool_runtime::process::{wait_child_output, CommandDeadline};
use crate::tool_runtime::registry::tool_spec;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::{
    default_flag_for_shell, is_valid_shell, is_valid_shell_flag, is_valid_wsl_distro_name,
    windows_cmd_double_quote_arg, CREATE_NO_WINDOW,
};
use crate::tool_runtime::shell::{shell_single_quote, WSL_AUTO_SHELL_FLAGS};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
pub(super) fn wsl_plan(
    tool: &str,
    distro: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<ToolUninstallPlan, String> {
    wsl_plan_and_process(tool, distro, pref).map(|(plan, _)| plan)
}

/// The plan plus the exact process it describes. Without an explicit shell, the probe
/// tries the version check's flags in order and the removal reuses the winning flag.
#[cfg(target_os = "windows")]
pub(super) fn wsl_plan_and_process(
    tool: &str,
    distro: &str,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<(ToolUninstallPlan, std::process::Command), String> {
    let shell = WslShell::from_pref(pref)?;
    let probe = wsl_probe_script(tool);
    let child = wsl_process(distro, &shell.probe_args(&probe))?
        .spawn()
        .map_err(|e| format!("Cannot inspect WSL installation: {e}"))?;
    let output = wait_child_output(
        child,
        CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
    )?;
    finish_lifecycle_output(&output)?;
    let stdout = decode_command_output(&output.stdout);
    let (path, real_path) = parse_wsl_installation(&stdout)?;
    let auto_flag = match shell {
        WslShell::Explicit { .. } => None,
        WslShell::Auto { .. } => Some(parse_wsl_shell_flag(&stdout)?),
    };
    let script = wsl_uninstall_command(tool, &path, &real_path)?;
    let process = wsl_process(distro, &shell.run_args(&script, auto_flag))?;
    let command = format!(
        "wsl.exe {}",
        process
            .get_args()
            .map(|arg| windows_cmd_double_quote_arg(&arg.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let plan = ToolUninstallPlan {
        tool: tool.into(),
        path,
        real_path,
        command,
        native: false,
        wsl_distro: Some(distro.into()),
    };
    Ok((plan, process))
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn wsl_probe_script(tool: &str) -> String {
    format!(
        "sh -c {}",
        shell_single_quote(&format!(
            "entry=$(command -v {tool}) && real=$(readlink -f -- \"$entry\") && [ -f \"$real\" ] && printf '__AGENT_PARTY_UNINSTALL__\\n%s\\n%s\\n' \"$entry\" \"$real\""
        ))
    )
}

#[cfg(any(target_os = "windows", test))]
pub(super) const WSL_SHELL_FLAG_MARKER: &str = "__AGENT_PARTY_SHELL_FLAG__ ";

/// Auto mode probe, run by an outer `sh -c`: `$1` is the probe, the remaining
/// arguments are flags. Like the version check, try each flag in `$SHELL` until
/// one succeeds (stderr kept only for the last), then report which flag won.
#[cfg(any(target_os = "windows", test))]
pub(super) const WSL_SHELL_PROBE_LAUNCHER: &str = r#"s=${SHELL:-sh}; script=$1; shift; while [ $# -gt 1 ]; do out=$("$s" "$1" "$script" 2>/dev/null) && { printf '__AGENT_PARTY_SHELL_FLAG__ %s\n%s\n' "$1" "$out"; exit 0; }; shift; done; out=$("$s" "$1" "$script") && printf '__AGENT_PARTY_SHELL_FLAG__ %s\n%s\n' "$1" "$out""#;

/// Auto mode removal: run `$1` in `$SHELL` with exactly the probe's flag `$2`.
/// Never retry with another flag; a different environment could reach another copy.
#[cfg(any(target_os = "windows", test))]
pub(super) const WSL_SHELL_RUN_LAUNCHER: &str = r#"s=${SHELL:-sh}; exec "$s" "$2" "$1""#;

#[cfg(any(target_os = "windows", test))]
pub(super) fn parse_wsl_shell_flag(stdout: &str) -> Result<&'static str, String> {
    let flag = stdout
        .rsplit_once(WSL_SHELL_FLAG_MARKER)
        .and_then(|(_, rest)| rest.lines().next())
        .map(str::trim);
    WSL_AUTO_SHELL_FLAGS
        .into_iter()
        .find(|known| Some(*known) == flag)
        .ok_or_else(|| {
            "Cannot identify the WSL shell. Use the original installer to uninstall it.".into()
        })
}

/// The shell WSL commands run in: the user's preference, or the version check's
/// auto mode (`$SHELL` with `WSL_AUTO_SHELL_FLAGS`, or one preferred flag).
#[cfg(target_os = "windows")]
pub(super) enum WslShell<'a> {
    Explicit { shell: &'a str, flag: &'a str },
    Auto { flag: Option<&'a str> },
}

#[cfg(target_os = "windows")]
impl<'a> WslShell<'a> {
    pub(super) fn from_pref(pref: Option<&'a WslShellPreferenceInput>) -> Result<Self, String> {
        let flag = pref.and_then(|p| p.wsl_shell_flag.as_deref());
        let shell = match pref.and_then(|p| p.wsl_shell.as_deref()) {
            Some(shell) => {
                let shell = shell.rsplit('/').next().unwrap_or(shell);
                if !is_valid_shell(shell) {
                    return Err(format!("Invalid WSL shell: {shell}"));
                }
                WslShell::Explicit {
                    shell,
                    flag: flag.unwrap_or_else(|| default_flag_for_shell(shell)),
                }
            }
            None => WslShell::Auto { flag },
        };
        if let WslShell::Explicit { flag, .. } | WslShell::Auto { flag: Some(flag) } = &shell {
            if !is_valid_shell_flag(flag) {
                return Err(format!("Invalid WSL shell flag: {flag}"));
            }
        }
        Ok(shell)
    }

    pub(super) fn probe_args<'s>(&'s self, script: &'s str) -> Vec<&'s str> {
        match self {
            WslShell::Explicit { shell, flag } => vec![*shell, *flag, script],
            WslShell::Auto { flag } => {
                let mut args = vec!["sh", "-c", WSL_SHELL_PROBE_LAUNCHER, "agent-party", script];
                match flag {
                    Some(flag) => args.push(*flag),
                    None => args.extend(WSL_AUTO_SHELL_FLAGS),
                }
                args
            }
        }
    }

    pub(super) fn run_args<'s>(
        &'s self,
        script: &'s str,
        auto_flag: Option<&'static str>,
    ) -> Vec<&'s str> {
        match self {
            WslShell::Explicit { shell, flag } => vec![*shell, *flag, script],
            WslShell::Auto { .. } => vec![
                "sh",
                "-c",
                WSL_SHELL_RUN_LAUNCHER,
                "agent-party",
                script,
                auto_flag.unwrap_or("-c"),
            ],
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) fn wsl_process(
    distro: &str,
    shell_args: &[&str],
) -> Result<std::process::Command, String> {
    if !is_valid_wsl_distro_name(distro) {
        return Err(format!("Invalid WSL distro name: {distro}"));
    }
    // Pass an argv directly and use --exec: cmd.exe / WSL's implicit shell must
    // not expand $entry or command substitutions before the chosen shell runs.
    let mut process = std::process::Command::new("wsl.exe");
    process
        .args(["-d", distro, "--exec"])
        .args(shell_args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    Ok(process)
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn parse_wsl_installation(stdout: &str) -> Result<(String, String), String> {
    let mut lines = stdout
        .rsplit_once("__AGENT_PARTY_UNINSTALL__\n")
        .map(|(_, paths)| paths.lines())
        .ok_or(
            "Cannot identify the WSL installation. Use the original installer to uninstall it.",
        )?;
    let path = lines.next().unwrap_or_default();
    let real = lines.next().unwrap_or_default();
    if !path.starts_with('/') || !real.starts_with('/') || lines.next().is_some() {
        return Err("Cannot identify the WSL installation paths. Use the original installer to uninstall it.".into());
    }
    Ok((path.into(), real.into()))
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn wsl_uninstall_command(tool: &str, path: &str, real: &str) -> Result<String, String> {
    if real.contains("/Cellar/") || real.contains("/Caskroom/") {
        // WSL support is limited to verified npm prefixes and Hermes' own uninstaller.
        // A formula's libexec/node_modules must not fall through to npm.
        return Err("Use Homebrew to uninstall this WSL application.".into());
    }
    let removal = if tool == "hermes" {
        format!("{} uninstall --yes", shell_single_quote(path))
    } else {
        let package = tool_spec(tool)
            .npm_package
            .ok_or("Use the original installer to uninstall this WSL application.")?;
        let (prefix, _) = real
            .split_once(&format!("/lib/node_modules/{package}/"))
            .filter(|(prefix, _)| !prefix.is_empty() && path == format!("{prefix}/bin/{tool}"))
            .ok_or(
                "Use the original installer or package manager to uninstall this WSL application.",
            )?;
        format!(
            "npm uninstall -g --prefix {} {package}",
            shell_single_quote(prefix)
        )
    };
    let removal = if tool == "openclaw" {
        format!(
            "{} uninstall --service --yes --non-interactive && {removal}",
            shell_single_quote(path)
        )
    } else {
        removal
    };
    // The outer shell may be fish. All POSIX syntax stays inside an explicit sh.
    // Recheck the target just before running; do not accept a dangling shim as success.
    let script = format!(
        "entry={} && [ \"$(command -v {tool})\" = \"$entry\" ] && [ \"$(readlink -f -- \"$entry\")\" = {} ] && {removal} && {{ {{ [ ! -e \"$entry\" ] && [ ! -L \"$entry\" ]; }} || {{ echo 'Application is still installed' >&2; exit 1; }}; }}",
        shell_single_quote(path), shell_single_quote(real)
    );
    Ok(format!("sh -c {}", shell_single_quote(&script)))
}
