use super::claude::*;
use super::cli::*;
use super::codex::*;
use super::manifest::*;
use super::*;
use crate::database::Database;
use serde_json::json;
use std::path::{Path, PathBuf};

fn apply_toggle(text: &str, id: &str, enabled: bool) -> Result<String, String> {
    use crate::live::patch::LivePatch;
    codex_plugin_enabled_patch(id, enabled)
        .apply(Path::new("config.toml"), Some(text.as_bytes()))
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .map_err(|e| e.to_string())
}

fn failed_with_stderr(stderr: String) -> CliOutput {
    CliOutput {
        success: false,
        stdout: String::new(),
        stderr,
    }
}

/// 临时 HOME，结束时还原（`AGENT_PARTY_TEST_HOME` 是进程级的，用到它的测试都要 `#[serial]`）。
struct HomeGuard(tempfile::TempDir, Option<std::ffi::OsString>);

impl HomeGuard {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("AGENT_PARTY_TEST_HOME");
        std::env::set_var("AGENT_PARTY_TEST_HOME", dir.path());
        crate::settings::reload_settings().unwrap();
        Self(dir, previous)
    }
}

impl Drop for HomeGuard {
    fn drop(&mut self) {
        match self.1.take() {
            Some(value) => std::env::set_var("AGENT_PARTY_TEST_HOME", value),
            None => std::env::remove_var("AGENT_PARTY_TEST_HOME"),
        }
        let _ = crate::settings::reload_settings();
    }
}

mod cli_execution;
mod codex_state;
mod listing;
mod validation;
