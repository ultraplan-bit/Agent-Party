use super::*;
use crate::provider::ProviderMeta;
use serde_json::json;

fn create_provider(config: serde_json::Value) -> Provider {
    Provider {
        id: "test".to_string(),
        name: "Test Claude".to_string(),
        settings_config: config,
        website_url: None,
        category: Some("claude".to_string()),
        created_at: None,
        sort_index: None,
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn create_provider_with_meta(config: serde_json::Value, meta: ProviderMeta) -> Provider {
    Provider {
        id: "test".to_string(),
        name: "Test Claude".to_string(),
        settings_config: config,
        website_url: None,
        category: Some("claude".to_string()),
        created_at: None,
        sort_index: None,
        notes: None,
        meta: Some(meta),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

#[test]
fn test_extract_base_url_from_env() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
        }
    }));

    let url = adapter.extract_base_url(&provider).unwrap();
    assert_eq!(url, "https://api.anthropic.com");
}

#[test]
fn test_extract_auth_anthropic_auth_token_uses_claude_auth_strategy() {
    // ANTHROPIC_AUTH_TOKEN 在 Anthropic SDK 里语义就是 Authorization: Bearer，
    // 因此走 ClaudeAuth strategy 而不是 Anthropic（x-api-key）。
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-ant-test-key"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-ant-test-key");
    assert_eq!(auth.strategy, AuthStrategy::ClaudeAuth);
}

#[test]
fn test_extract_auth_anthropic_api_key() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
            "ANTHROPIC_API_KEY": "sk-ant-test-key"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-ant-test-key");
    assert_eq!(auth.strategy, AuthStrategy::Anthropic);
}

#[test]
fn test_extract_auth_anthropic_format_keeps_env_var_semantics() {
    // Anthropic Messages 上游照旧按变量名区分（bdc4c1e8b 修的严格端点不能回退）。
    let adapter = ClaudeAdapter::new();
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_API_KEY": "sk-test"
            }
        }),
        ProviderMeta {
            api_format: Some("anthropic".to_string()),
            ..Default::default()
        },
    );
    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::Anthropic);
}

#[test]
fn test_extract_auth_both_env_vars_prefer_auth_token() {
    // 两个变量都填时，extract_key 选 AUTH_TOKEN，strategy 推断也必须保持一致。
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-from-auth-token",
            "ANTHROPIC_API_KEY": "sk-from-api-key"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-from-auth-token");
    assert_eq!(auth.strategy, AuthStrategy::ClaudeAuth);
}

#[test]
fn test_extract_auth_apikey_field_fallback_uses_anthropic_strategy() {
    // 当用户没填任一 ANTHROPIC_* env，而是直接使用 apiKey 字段时，
    // 视为没有显式语义偏好，默认走 Anthropic 官方协议（x-api-key）。
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "apiKey": "sk-direct",
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-direct");
    assert_eq!(auth.strategy, AuthStrategy::Anthropic);
}

#[test]
fn test_extract_auth_reads_bedrock_bearer_token_env() {
    // 新版 Bedrock API Key 预设把 Key 放在 env.AWS_BEARER_TOKEN_BEDROCK；
    // 鉴权策略与旧版顶层 apiKey 保持一致，不在这次改动里变。
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "apiKey": "stale-top-level",
        "env": {
            "ANTHROPIC_BASE_URL": "https://bedrock-runtime.us-west-2.amazonaws.com",
            "AWS_BEARER_TOKEN_BEDROCK": "bedrock-key",
            "CLAUDE_CODE_USE_BEDROCK": "1"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "bedrock-key");
    assert_eq!(auth.strategy, AuthStrategy::Anthropic);
}

#[test]
fn test_extract_auth_openrouter() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://openrouter.ai/api",
            "OPENROUTER_API_KEY": "sk-or-test-key"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-or-test-key");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
}

#[test]
fn test_extract_auth_gemini_api_key() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com/v1beta",
                "GEMINI_API_KEY": "gemini-test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "gemini-test-key");
    assert_eq!(auth.strategy, AuthStrategy::Google);
}

#[test]
fn test_extract_auth_claude_auth_mode() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://some-proxy.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-proxy-key"
        },
        "auth_mode": "bearer_only"
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-proxy-key");
    assert_eq!(auth.strategy, AuthStrategy::ClaudeAuth);
}

#[test]
fn test_extract_auth_claude_auth_env_mode() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://some-proxy.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-proxy-key",
            "AUTH_MODE": "bearer_only"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-proxy-key");
    assert_eq!(auth.strategy, AuthStrategy::ClaudeAuth);
}

/// Refresh-only credentials must remain classified as OAuth so CPA refuses
/// unsupported account authentication instead of treating JSON as an API key.
#[test]
fn gemini_refresh_only_credentials_remain_oauth() {
    let adapter = ClaudeAdapter::new();
    let refresh_only_json = r#"{"refresh_token":"rt-abc","client_id":"cid","client_secret":"cs"}"#;
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": refresh_only_json
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GoogleOAuth);
}

/// Expired credentials are still OAuth, not static API keys.
#[test]
fn gemini_expired_credentials_remain_oauth() {
    let adapter = ClaudeAdapter::new();
    let expired_json =
        r#"{"access_token":"","refresh_token":"rt-abc","client_id":"cid","client_secret":"cs"}"#;
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": expired_json
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GoogleOAuth);
}

/// Valid account credentials must not be misclassified as an API key either.
#[test]
fn gemini_valid_credentials_remain_oauth() {
    let adapter = ClaudeAdapter::new();
    let valid_json = r#"{"access_token":"ya29.valid","refresh_token":"rt"}"#;
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": valid_json
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GoogleOAuth);
}

/// 回归:从 oauth_creds.json 复制时常带前导换行/空格。未 trim 时
/// `starts_with('{')` 会落空,导致误分类为 `ProviderType::Gemini`,再
/// 以 raw JSON 当 `x-goog-api-key` 发出去触发 401。trim 应在 provider
/// 类型判定和 OAuth 解析前统一生效。
#[test]
fn test_extract_auth_gemini_cli_json_with_leading_whitespace_classifies_correctly() {
    let adapter = ClaudeAdapter::new();
    let valid_json = r#"{"access_token":"ya29.valid","refresh_token":"rt"}"#;
    let key_with_whitespace = format!("\n  {valid_json}\n");
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": key_with_whitespace
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    assert_eq!(adapter.provider_type(&provider), ProviderType::GeminiCli);

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GoogleOAuth);
}

/// 回归:裸 `ya29.` access_token 若带前导换行,也应被 trim 后识别为
/// Gemini CLI OAuth,避免前导空白把 `starts_with("ya29.")` 检查顶穿。
#[test]
fn test_extract_auth_gemini_cli_access_token_with_leading_newline_classifies_correctly() {
    let adapter = ClaudeAdapter::new();
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": "\nya29.raw-token-value\n"
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );

    assert_eq!(adapter.provider_type(&provider), ProviderType::GeminiCli);

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GoogleOAuth);
}

#[test]
fn test_provider_type_detection() {
    let adapter = ClaudeAdapter::new();

    // Anthropic 官方
    let anthropic = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-ant-test"
        }
    }));
    assert_eq!(adapter.provider_type(&anthropic), ProviderType::Claude);

    // OpenRouter
    let openrouter = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://openrouter.ai/api",
            "OPENROUTER_API_KEY": "sk-or-test"
        }
    }));
    assert_eq!(adapter.provider_type(&openrouter), ProviderType::OpenRouter);

    // ClaudeAuth
    let claude_auth = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://some-proxy.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-test"
        },
        "auth_mode": "bearer_only"
    }));
    assert_eq!(
        adapter.provider_type(&claude_auth),
        ProviderType::ClaudeAuth
    );
}

#[test]
fn test_github_copilot_detection_by_url() {
    let adapter = ClaudeAdapter::new();

    // GitHub Copilot by base_url
    let copilot = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
        }
    }));
    assert_eq!(adapter.provider_type(&copilot), ProviderType::GitHubCopilot);
}

#[test]
fn test_github_copilot_detection_by_meta() {
    let adapter = ClaudeAdapter::new();

    // GitHub Copilot by meta.provider_type
    let copilot_meta = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com"
            }
        }),
        ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        adapter.provider_type(&copilot_meta),
        ProviderType::GitHubCopilot
    );
}

#[test]
fn copilot_legacy_url_in_any_base_url_field() {
    let adapter = ClaudeAdapter::new();
    for field in ["base_url", "baseURL", "apiEndpoint"] {
        let legacy = create_provider(json!({ field: "https://api.githubcopilot.com" }));
        assert!(!legacy.is_github_copilot(), "{field}");
        assert_eq!(
            adapter.provider_type(&legacy),
            ProviderType::GitHubCopilot,
            "{field}"
        );
    }
}

/// Declared OAuth identity takes precedence over a stored endpoint URL.
#[test]
fn declared_oauth_kind_beats_copilot_url() {
    let adapter = ClaudeAdapter::new();
    let codex = create_provider_with_meta(
        json!({ "env": { "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com" } }),
        ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(adapter.provider_type(&codex), ProviderType::CodexOAuth);
    assert!(!codex.is_github_copilot());
}

#[test]
fn test_github_copilot_auth() {
    let adapter = ClaudeAdapter::new();

    let copilot = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
        }
    }));

    let auth = adapter.extract_auth(&copilot).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::GitHubCopilot);
}
