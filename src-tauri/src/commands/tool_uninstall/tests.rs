use super::native::*;
use super::package::*;
use super::wsl::*;
use super::*;
#[cfg(target_os = "windows")]
use crate::tool_runtime::discovery::resolve_path_default;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;
#[cfg(target_os = "windows")]
use crate::tool_runtime::process::CommandDeadline;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::{windows_shell_compatible_path, CREATE_NO_WINDOW};
use crate::tool_runtime::shell::{wsl_auto_shell_command, WSL_AUTO_SHELL_FLAGS};
use std::path::Path;

fn installation(path: &Path) -> ToolInstallation {
    ToolInstallation {
        path: path.to_string_lossy().into_owned(),
        real: std::fs::canonicalize(path).unwrap(),
        version: None,
        runnable: false,
        error: None,
        probe_skipped: false,
        exited_with_error: false,
        source: "system".into(),
        is_path_default: true,
    }
}

fn write_fixture_npm(entry: &Path) -> PathBuf {
    let npm = entry
        .parent()
        .unwrap()
        .join(if cfg!(target_os = "windows") {
            "npm.cmd"
        } else {
            "npm"
        });
    std::fs::write(&npm, "fixture manager").unwrap();
    npm
}

#[path = "tests/native_files.rs"]
mod native_files;
#[path = "tests/packages.rs"]
mod packages;
#[path = "tests/wsl_execution.rs"]
mod wsl_execution;
