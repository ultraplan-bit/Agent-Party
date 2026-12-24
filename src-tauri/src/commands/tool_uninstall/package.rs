use crate::commands::misc::tool_discovery::ToolInstallation;
#[cfg(target_os = "windows")]
use crate::commands::misc::tool_lifecycle_command::sibling_bin_with_ext;
use crate::commands::misc::tool_lifecycle_command::{
    is_native_executable, mcode_receipt_install_root, mcode_script_install_root, McodeLayout,
};
#[cfg(not(target_os = "windows"))]
use crate::commands::misc::tool_lifecycle_command::{parent_dir, sibling_bin};
use crate::tool_runtime::discovery::resolve_path_default;
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
use crate::tool_runtime::process::CommandDeadline;
use crate::tool_runtime::registry::tool_spec;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::shell::shell_single_quote;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::{win_quote_path_for_batch, windows_shell_compatible_path};
use std::path::{Path, PathBuf};

pub(super) fn brew_uninstall_command(tool: &str, real: &str) -> Result<Option<String>, String> {
    for (marker, flag) in [("/Caskroom/", "--cask"), ("/Cellar/", "--formula")] {
        if let Some((prefix, rest)) = real.split_once(marker) {
            let token = rest.split('/').next().unwrap_or_default();
            let owners: &[(&str, &str)] = match tool {
                "claude" => &[
                    ("/Caskroom/", "claude-code"),
                    ("/Caskroom/", "claude-code@latest"),
                ],
                "codex" => &[("/Caskroom/", "codex")],
                "gemini" => &[("/Cellar/", "gemini-cli")],
                "opencode" => &[("/Cellar/", "opencode")],
                "agy" => &[("/Caskroom/", "antigravity-cli")],
                "copilot" => &[("/Caskroom/", "copilot-cli")],
                _ => &[],
            };
            if !owners.contains(&(marker, token)) {
                return Err(format!("Cannot automatically uninstall {}: Homebrew package {token} is not a verified owner. Use the original installer or package manager.", tool_spec(tool).display_name));
            }
            let brew = format!("{prefix}/bin/brew");
            if !Path::new(&brew).is_file() {
                return Err(format!("Cannot find the Homebrew executable at {brew}. Use the original package manager to uninstall this application."));
            }
            return Ok(Some(format!(
                "{} uninstall {flag} {}",
                quote(&brew),
                quote(token)
            )));
        }
    }
    Ok(None)
}

pub(super) fn package_uninstall_command(
    tool: &str,
    inst: &ToolInstallation,
) -> Result<Option<String>, String> {
    // Check Homebrew ownership before npm: formulae can contain lib/node_modules.
    if let Some(command) =
        brew_uninstall_command(tool, &inst.real.to_string_lossy().replace('\\', "/"))?
    {
        return Ok(Some(command));
    }
    if tool == "hermes" {
        // The official installer uses a uv venv, often without pip. Let the selected
        // CLI remove its own installation; omitting --full retains config and data.
        return Ok(Some(format!("{} uninstall --yes", quote(&inst.path))));
    }
    Ok(node_package_uninstall_command(tool, inst))
}

pub(super) fn quote(value: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        win_quote_path_for_batch(value)
    }
    #[cfg(not(target_os = "windows"))]
    {
        shell_single_quote(value)
    }
}

pub(super) fn manager_next_to(entry: &str, manager: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        sibling_bin_with_ext(entry, manager, &["cmd", "exe"])
    }
    #[cfg(not(target_os = "windows"))]
    {
        let path = sibling_bin(entry, manager)?;
        Path::new(&path).is_file().then_some(path)
    }
}

/// Read package metadata instead of assuming every script or native binary is npm-owned.
/// The explicit prefix also supports user npm prefixes without a sibling npm executable.
pub(super) fn npm_prefix(tool: &str, inst: &ToolInstallation) -> Option<PathBuf> {
    npm_prefix_for_layout(tool, inst, cfg!(target_os = "windows"))
}

pub(super) fn npm_prefix_for_layout(
    tool: &str,
    inst: &ToolInstallation,
    windows: bool,
) -> Option<PathBuf> {
    let package = tool_spec(tool).npm_package?;
    let launcher = Path::new(&inst.path);
    let bin = launcher.parent()?;
    // A local node_modules/.bin entry is never a global npm launcher. Pi's
    // managed releases use precisely that layout, even though they contain npm metadata.
    let prefix = if windows {
        if bin.file_name().is_some_and(|name| name == ".bin") {
            return None;
        }
        bin
    } else {
        if bin.file_name()? != "bin" {
            return None;
        }
        bin.parent()?
    };
    let modules = prefix.join(if windows {
        "node_modules"
    } else {
        "lib/node_modules"
    });
    let package_dir = std::fs::canonicalize(modules.join(package)).ok()?;
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(package_dir.join("package.json")).ok()?).ok()?;
    if value.get("name").and_then(|name| name.as_str()) != Some(package) {
        return None;
    }
    let owns_target = inst.real.starts_with(&package_dir);
    // Windows npm shims are files, not symlinks. Their package reference is
    // required as well as the manifest and the global launcher layout.
    let owns_shim = windows
        && !is_native_executable(launcher)
        && std::fs::read_to_string(launcher).is_ok_and(|script| {
            script
                .replace('\\', "/")
                .contains(&format!("node_modules/{package}/"))
        });
    (owns_target || owns_shim).then(|| prefix.to_path_buf())
}

fn resolve_manager_executable(entry: &str, manager: &str) -> Option<String> {
    manager_next_to(entry, manager).or_else(|| {
        resolve_path_default(
            manager,
            CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
        )
        .ok()
        .flatten()
        .filter(|path| path.is_file())
        .map(|path| {
            // PATH lookup canonicalizes Windows paths; batch `call` rejects verbatim paths.
            #[cfg(target_os = "windows")]
            let path = windows_shell_compatible_path(&path);
            path.to_string_lossy().into_owned()
        })
    })
}

fn wrap_unix_manager_path(manager_bin: &str, command: String) -> String {
    #[cfg(not(target_os = "windows"))]
    if Path::new(manager_bin).is_absolute() {
        return format!("PATH={}:\"$PATH\" {command}", quote(&parent_dir(manager_bin)));
    }
    #[cfg(target_os = "windows")]
    let _ = manager_bin;
    command
}

fn verify_package_json_name(package_dir: &Path, expected_package: &str) -> bool {
    std::fs::read(package_dir.join("package.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get("name")?.as_str().map(str::to_string))
        .is_some_and(|name| name == expected_package)
}

fn verified_volta_uninstall_command(package: &str, inst: &ToolInstallation) -> Option<String> {
    let launcher = Path::new(&inst.path);
    let bin_dir = launcher.parent()?;
    let volta_root = bin_dir.parent()?;
    let receipt = volta_root
        .join("tools")
        .join("user")
        .join("packages")
        .join(format!("{package}.json"));
    if !receipt.is_file() {
        return None;
    }
    let volta = resolve_manager_executable(&inst.path, "volta")?;
    let command = format!("{} uninstall {package}", quote(&volta));
    Some(wrap_unix_manager_path(&volta, command))
}

fn verified_bun_uninstall_command(package: &str, inst: &ToolInstallation) -> Option<String> {
    let launcher = Path::new(&inst.path);
    let bin_dir = launcher.parent()?;
    let bun_root = bin_dir.parent()?;
    let package_dir = std::fs::canonicalize(
        bun_root
            .join("install")
            .join("global")
            .join("node_modules")
            .join(package),
    )
    .ok()?;
    if !verify_package_json_name(&package_dir, package) {
        return None;
    }
    let owns_target = inst.real.starts_with(&package_dir);
    let owns_shim = !is_native_executable(launcher)
        && std::fs::read_to_string(launcher).is_ok_and(|script| {
            script
                .replace('\\', "/")
                .contains(&format!("node_modules/{package}/"))
        });
    if !(owns_target || owns_shim) {
        return None;
    }
    let bun = resolve_manager_executable(&inst.path, "bun")?;
    let command = format!("{} remove -g {package}", quote(&bun));
    Some(wrap_unix_manager_path(&bun, command))
}

fn verified_pnpm_uninstall_command(package: &str, inst: &ToolInstallation) -> Option<String> {
    let launcher = Path::new(&inst.path);
    let bin_dir = launcher.parent()?;
    let global_dir = bin_dir.join("global");
    let mut verified_pkg_dir: Option<PathBuf> = None;
    if let Ok(entries) = std::fs::read_dir(&global_dir) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("node_modules").join(package);
            if let Ok(canon) = std::fs::canonicalize(&candidate) {
                if verify_package_json_name(&canon, package) {
                    verified_pkg_dir = Some(canon);
                    break;
                }
            }
        }
    }
    let package_dir = verified_pkg_dir?;
    let owns_target = inst.real.starts_with(&package_dir);
    let owns_shim = !is_native_executable(launcher)
        && std::fs::read_to_string(launcher).is_ok_and(|script| {
            script
                .replace('\\', "/")
                .contains(&format!("node_modules/{package}/"))
        });
    if !(owns_target || owns_shim) {
        return None;
    }
    let pnpm = resolve_manager_executable(&inst.path, "pnpm")?;
    let command = format!("{} remove -g {package}", quote(&pnpm));
    Some(wrap_unix_manager_path(&pnpm, command))
}

pub(super) fn node_package_uninstall_command(
    tool: &str,
    inst: &ToolInstallation,
) -> Option<String> {
    let package = tool_spec(tool).npm_package?;
    if tool == "mcode"
        && (mcode_receipt_install_root(&inst.path, McodeLayout::NATIVE).is_some()
            || mcode_script_install_root(
                &inst.path,
                &inst.real.to_string_lossy(),
                McodeLayout::NATIVE,
            )
            .is_some())
    {
        return None;
    }

    match inst.source.as_str() {
        "volta" => return verified_volta_uninstall_command(package, inst),
        "bun" => return verified_bun_uninstall_command(package, inst),
        "pnpm" => return verified_pnpm_uninstall_command(package, inst),
        "system" | "nvm" | "fnm" | "homebrew" | "mise" => {}
        _ => return None,
    }

    let prefix = npm_prefix(tool, inst)?;
    let npm = resolve_manager_executable(&inst.path, "npm")?;
    let command = format!(
        "{} uninstall -g --prefix {} {package}",
        quote(&npm),
        quote(&prefix.to_string_lossy())
    );
    Some(wrap_unix_manager_path(&npm, command))
}
