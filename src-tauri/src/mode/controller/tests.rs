//! CPA 路由契约与启动/退出顺序测试。
use super::claude_contract::claude_contract;
use super::*;
use crate::live::project::claude::{direct_patch, PROXY_TOKEN_PLACEHOLDER};

use serde_json::Map;
use std::path::Path;

/// 启动、退出、重写路由按这个顺序处理各应用，Claude Desktop 在最后。
#[test]
fn route_mode_apps_keep_desktop_last() {
    assert_eq!(
        route_mode_apps().collect::<Vec<_>>(),
        [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
            AppType::ClaudeDesktop,
        ]
    );
}

fn assert_env_str(env: &Map<String, Value>, key: &str, expected: Option<&str>) {
    assert_eq!(env.get(key).and_then(Value::as_str), expected, "{key}");
}

/// 以 `live` 为底写入 `provider` 的 CPA 路由契约。
fn takeover(live: &Value, provider: &Provider) -> Value {
    let (projection, _) =
        claude_contract(provider, "http://127.0.0.1:8317", PROXY_TOKEN_PLACEHOLDER);
    let mut doc = live.clone();
    direct_patch(None, &projection)
        .apply_to(Path::new("settings.json"), &mut doc)
        .expect("apply proxy contract");
    doc
}

#[test]
fn normal_claude_takeover_without_token_keeps_auth_token_fallback() {
    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.example.com",
            "ANTHROPIC_MODEL": "claude-haiku-4.5"
        }
    });

    let plain = Provider::with_id(
        "plain".to_string(),
        "Plain".to_string(),
        live_config.clone(),
        None,
    );
    live_config = takeover(&live_config, &plain);

    assert_eq!(
        live_config
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_AUTH_TOKEN"))
            .and_then(|value| value.as_str()),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
    assert!(
        live_config
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_API_KEY"))
            .is_none(),
        "non-managed providers should retain the legacy fallback behavior"
    );
}

#[test]
fn normal_claude_takeover_keeps_api_key_rows_off_the_local_hop() {
    let provider = Provider::with_id(
        "opencode-go".to_string(),
        "OpenCode Go".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go",
                "ANTHROPIC_API_KEY": "sk-go"
            }
        }),
        None,
    );
    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://stale.example.com",
            "ANTHROPIC_API_KEY": "stale-key"
        }
    });
    live_config = takeover(&live_config, &provider);

    let env = live_config
        .get("env")
        .and_then(|value| value.as_object())
        .expect("env should exist");
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
    assert_env_str(env, "ANTHROPIC_API_KEY", None);
}
