use crate::commands::misc::tool_discovery::ToolInstallation;
use crate::commands::misc::tool_lifecycle_command::is_native_executable;
use crate::tool_runtime::discovery::tool_executable_candidates;
use crate::tool_runtime::search_paths::build_tool_search_paths;
use std::path::{Path, PathBuf};

pub(super) fn known_native_install(tool: &str, inst: &ToolInstallation) -> bool {
    if inst.source != "system" {
        return false;
    }
    let real = inst.real.to_string_lossy();
    let normalized = real.replace('\\', "/").to_ascii_lowercase();
    if normalized.contains("/node_modules/") || !is_native_executable(&inst.real) {
        return false;
    }
    match tool {
        "claude" => {
            normalized
                .split_once("/.local/share/claude/versions/")
                .is_some_and(|(_, version)| !version.is_empty() && !version.contains('/'))
                || normalized.ends_with("/.local/bin/claude")
                || normalized.ends_with("/.local/bin/claude.exe")
        }
        "codex" => normalized
            .split_once("/packages/standalone/releases/")
            .and_then(|(_, release)| release.split_once('/'))
            .is_some_and(|(version, binary)| {
                !version.is_empty()
                    && matches!(
                        binary,
                        "bin/codex" | "bin/codex.exe" | "codex" | "codex.exe"
                    )
            }),
        "grok" => grok_native_root(&inst.real).is_some(),
        // The current curl installer (including Git Bash on Windows) uses this
        // directory. Do not invent OPENCODE_INSTALL_DIR / XDG_BIN_DIR layouts.
        "opencode" => {
            normalized.ends_with("/.opencode/bin/opencode")
                || normalized.ends_with("/.opencode/bin/opencode.exe")
        }
        // Official install.sh / install.ps1 targets. A cask binary the self-updater
        // replaced in place sits in Homebrew's bin and stays a manual uninstall.
        "agy" => {
            normalized.ends_with("/.local/bin/agy") || normalized.ends_with("/agy/bin/agy.exe")
        }
        // Official install.sh (`~/.local/bin`) / install.ps1 (`%LOCALAPPDATA%\omp`) targets.
        "omp" => normalized.ends_with("/.local/bin/omp") || normalized.ends_with("/omp/omp.exe"),
        _ => false,
    }
}

const GROK_PLATFORMS: [&str; 6] = [
    "macos-aarch64",
    "macos-x86_64",
    "linux-aarch64",
    "linux-x86_64",
    "windows-aarch64.exe",
    "windows-x86_64.exe",
];

/// Names the official Grok installer writes: `bin/grok`, `bin/grok-<version>` (0.2.112+),
/// `downloads/grok-<platform>` and `downloads/grok-<version>-<platform>`.
pub(super) fn is_grok_binary_name(dir: &str, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("grok-") else {
        return dir == "bin" && matches!(name.as_str(), "grok" | "grok.exe");
    };
    match dir {
        "bin" => is_grok_version(rest.strip_suffix(".exe").unwrap_or(rest)),
        "downloads" => GROK_PLATFORMS.iter().any(|platform| {
            rest == *platform
                || rest
                    .strip_suffix(platform)
                    .and_then(|version| version.strip_suffix('-'))
                    .is_some_and(is_grok_version)
        }),
        _ => false,
    }
}

pub(super) fn is_grok_version(version: &str) -> bool {
    version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

/// The `.grok` directory owning an installer binary, or None for any other file.
pub(super) fn grok_native_root(real: &Path) -> Option<PathBuf> {
    let name = real.file_name()?.to_str()?;
    let dir = real.parent()?;
    let kind = dir.file_name()?.to_str()?.to_ascii_lowercase();
    let root = dir.parent()?;
    (root.file_name()?.eq_ignore_ascii_case(".grok") && is_grok_binary_name(&kind, name))
        .then(|| root.to_path_buf())
}

/// The Grok installer keeps every version it fetched plus `grok` / `agent` links to one of
/// them. Removing only the current binary would leave the others and a working `agent`.
pub(super) fn grok_installer_files(root: &Path) -> Vec<PathBuf> {
    let mut launchers = Vec::new();
    let mut binaries = Vec::new();
    for kind in ["bin", "downloads"] {
        let Ok(entries) = std::fs::read_dir(root.join(kind)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if metadata.file_type().is_symlink() {
                // Only installer launchers that still point at one of its binaries.
                let launcher = kind == "bin"
                    && matches!(name.as_str(), "grok" | "grok.exe" | "agent" | "agent.exe");
                if launcher
                    && std::fs::canonicalize(&path)
                        .is_ok_and(|target| grok_native_root(&target).as_deref() == Some(root))
                {
                    launchers.push(path);
                }
            } else if metadata.is_file()
                && is_grok_binary_name(kind, &name)
                && is_native_executable(&path)
            {
                binaries.push(path);
            }
        }
    }
    launchers.sort();
    binaries.sort();
    launchers.extend(binaries);
    launchers
}

/// Files removed for a native install: the selected launcher, other launcher symlinks to
/// the same binary in the search directories, the binary, and for Grok the rest of the
/// installer's binaries. Launchers first, so a failure never leaves a dangling command.
pub(super) fn native_removal_paths(tool: &str, inst: &ToolInstallation) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(&inst.path)];
    for dir in build_tool_search_paths(tool) {
        for launcher in tool_executable_candidates(tool, &dir) {
            let is_symlink = std::fs::symlink_metadata(&launcher)
                .is_ok_and(|metadata| metadata.file_type().is_symlink());
            if is_symlink && std::fs::canonicalize(&launcher).is_ok_and(|real| real == inst.real) {
                paths.push(launcher);
            }
        }
    }
    paths.push(inst.real.clone());
    if tool == "grok" {
        if let Some(root) = grok_native_root(&inst.real) {
            paths.extend(grok_installer_files(&root));
        }
    }
    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths
}

/// Remove only the listed files. No recursive deletion:
/// native installers may keep settings, sessions and projects next to their binaries.
pub(super) fn remove_native_files(
    inst: &ToolInstallation,
    paths: &[PathBuf],
) -> Result<(), String> {
    let entry = Path::new(&inst.path);
    // Validate before changing anything. A replaced symlink must not delete a new target.
    if std::fs::canonicalize(entry).map_err(|e| e.to_string())? != inst.real {
        return Err(
            "Installation changed during uninstall. Check installations and try again.".into(),
        );
    }
    for path in paths {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
                std::fs::remove_file(path)
                    .map_err(|e| format!("Cannot remove {}: {e}", path.display()))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => return Err(format!("Refusing to remove directory {}", path.display())),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}
