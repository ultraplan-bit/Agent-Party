//! Headless non-destructive agent launch specification builder.
//!
//! Computes the exact executable, CLI arguments, environment overrides, and
//! environment unsets needed to run an agent with a specific provider without
//! mutating the user's live configuration files. Used by `ap run` and `ap env`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::provider::codex_terminal;
use crate::store::AppState;

/// Pure launch specification for executing an agent process in the current terminal.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env_set: Vec<(String, String)>,
    pub env_unset: Vec<String>,
    /// Temporary files (e.g., Codex single-run model catalog) owned by the caller.
    #[serde(skip)]
    pub cleanup_files: Vec<PathBuf>,
}

/// Default CLI binary name for a given [`AppType`], if it has a terminal CLI.
pub fn default_cli_binary(app: &AppType) -> Option<&'static str> {
    match app {
        AppType::Claude => Some("claude"),
        AppType::Codex => Some("codex"),
        AppType::Gemini => Some("gemini"),
        AppType::OpenCode => Some("opencode"),
        AppType::GrokBuild => Some("grok"),
        AppType::Kimi => Some("kimi"),
        AppType::Copilot => Some("copilot"),
        AppType::Agy => Some("agy"),
        AppType::Pi => Some("pi"),
        AppType::Omp => Some("omp"),
        AppType::Mcode => Some("mcode"),
        AppType::Dsh => Some("dsh"),
        AppType::CodeBuddy => Some("codebuddy"),
        AppType::Hermes => Some("hermes"),
        AppType::OpenClaw => Some("openclaw"),
        AppType::ClaudeDesktop | AppType::WorkBuddy => None,
    }
}

/// Extract environment variable pairs from a provider's `settings_config`.
pub fn extract_env_vars_from_config(config: &Value, app_type: &AppType) -> Vec<(String, String)> {
    let mut env_vars = Vec::new();
    let Some(obj) = config.as_object() else {
        return env_vars;
    };

    if let Some(env) = obj.get("env").and_then(|v| v.as_object()) {
        for (key, value) in env {
            if let Some(str_val) = value.as_str() {
                env_vars.push((key.clone(), str_val.to_string()));
            }
        }
    }

    if *app_type == AppType::Codex {
        if let Some(auth) = obj.get("auth").and_then(|v| v.as_str()) {
            env_vars.push(("OPENAI_API_KEY".to_string(), auth.to_string()));
        }
    }

    if *app_type == AppType::Gemini {
        if let Some(api_key) = obj.get("api_key").and_then(|v| v.as_str()) {
            env_vars.push(("GEMINI_API_KEY".to_string(), api_key.to_string()));
        }
    }

    env_vars
}

/// Build a non-destructive [`LaunchSpec`] for running `app_type` with an optional
/// specific `provider` (if `None`, launches with the user's current live config).
pub fn build_launch_spec(
    state: &AppState,
    app_type: &AppType,
    provider: Option<&Provider>,
    allow_temp_files: bool,
) -> Result<LaunchSpec, AppError> {
    let program = default_cli_binary(app_type)
        .ok_or_else(|| {
            AppError::InvalidInput(format!(
                "Agent '{}' 没有对应的命令行启动入口",
                app_type.as_str()
            ))
        })?
        .to_string();

    let Some(provider) = provider else {
        return Ok(LaunchSpec {
            program,
            ..Default::default()
        });
    };

    match app_type {
        AppType::Codex => {
            let plan = codex_terminal::terminal_launch(state.db.as_ref(), provider)?;
            let mut args = Vec::new();
            let mut cleanup_files = Vec::new();
            for ov in plan.overrides {
                args.push("-c".to_string());
                args.push(ov);
            }
            if let Some(catalog) = plan.catalog {
                if allow_temp_files {
                    let path = std::env::temp_dir().join(format!(
                        "ap_codex_catalog_{}_{}.json",
                        std::process::id(),
                        uuid::Uuid::new_v4().simple()
                    ));
                    std::fs::write(&path, catalog).map_err(|e| AppError::io(&path, e))?;
                    args.push("-c".to_string());
                    args.push(codex_terminal::catalog_override(&path.to_string_lossy()));
                    cleanup_files.push(path);
                }
            }
            let mut env_set = Vec::new();
            let mut env_unset = Vec::new();
            for (k, v) in plan.env {
                match v {
                    Some(val) => env_set.push((k.to_string(), val)),
                    None => env_unset.push(k.to_string()),
                }
            }
            Ok(LaunchSpec {
                program,
                args,
                env_set,
                env_unset,
                cleanup_files,
            })
        }
        AppType::Claude => {
            let env_vars = extract_env_vars_from_config(&provider.settings_config, app_type);
            let drops =
                crate::services::provider::claude_switch_drops(state, &provider.settings_config)
                    .unwrap_or_default();
            let mut env_set = env_vars;
            let mut env_unset = Vec::new();
            for (key, _) in drops.env {
                if !env_set.iter().any(|(k, _)| k == &key) {
                    env_unset.push(key);
                }
            }
            // Ensure API key env overrides don't collide with stale empty values.
            env_set.retain(|(k, _)| !k.trim().is_empty());
            Ok(LaunchSpec {
                program,
                args: Vec::new(),
                env_set,
                env_unset,
                cleanup_files: Vec::new(),
            })
        }
        _ => {
            let env_set = extract_env_vars_from_config(&provider.settings_config, app_type);
            Ok(LaunchSpec {
                program,
                args: Vec::new(),
                env_set,
                env_unset: Vec::new(),
                cleanup_files: Vec::new(),
            })
        }
    }
}
