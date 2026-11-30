use super::account_launch::*;
#[cfg(target_os = "macos")]
use super::macos::*;
use super::provider_config::*;
use super::unix::*;
use super::windows::*;
use super::*;
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::merge_path_segments_win;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;

fn agy_key_launch() -> ProviderLaunch {
    ProviderLaunch {
        title: "Using a private Antigravity profile for this provider:",
        detail: Some(PathBuf::from("/home/me/.agent-party/agy/relay")),
        program: "agy",
        args: vec!["--gemini_dir=/home/me/.agent-party/agy/relay".to_string()],
        batch_command: format!("agy \"--gemini_dir=%{AGY_DIR_BATCH_VAR}%\""),
        env: vec![
            ("GEMINI_API_KEY", Some("k'$(echo no)`x`%PATH%".to_string())),
            ("GOOGLE_GEMINI_BASE_URL", None),
        ],
        batch_vars: vec![(
            AGY_DIR_BATCH_VAR,
            r"C:\Users\张三\.agent-party\agy\relay".to_string(),
        )],
        cleanup: Vec::new(),
    }
}

mod arguments_and_shell;
mod claude_config;
#[cfg(target_os = "macos")]
mod macos_launchers;
mod provider_sessions;
mod windows_and_cwd;
