//! Mcp secrets regressions.

use super::*;

#[test]
fn project_mcp_allows_inline_credentials_for_claude_and_codex() {
    let inline = serde_json::json!({ "command": "node", "env": { "API_KEY": "secret-value" } });
    assert_eq!(
        project_mcp_spec(&inline, &AppType::Claude).unwrap()["env"]["API_KEY"],
        "secret-value"
    );
    assert_eq!(
        project_mcp_spec(&inline, &AppType::Codex).unwrap()["env"]["API_KEY"],
        "secret-value"
    );

    let headers = serde_json::json!({
        "type": "http",
        "url": "https://example.test",
        "headers": { "Authorization": "Bearer secret" }
    });
    assert_eq!(
        project_mcp_spec(&headers, &AppType::Claude).unwrap()["headers"]["Authorization"],
        "Bearer secret"
    );
    assert_eq!(
        project_mcp_spec(&headers, &AppType::Codex).unwrap()["headers"]["Authorization"],
        "Bearer secret"
    );
}

#[test]
fn project_mcp_accepts_inline_credentials_but_keeps_codex_url_reference_restriction() {
    let spec = serde_json::json!({
        "type": "http",
        "url": "${API_BASE_URL:-https://example.test}/mcp",
        "headers": {"Authorization": "Bearer ${API_KEY}", "Content-Type": "application/json"},
        "env": {"NODE_ENV": "production", "DEBUG": "1", "TOKEN": "${TOKEN}"}
    });
    assert!(project_mcp_spec(&spec, &AppType::Claude).is_ok());
    assert!(project_mcp_spec(&spec, &AppType::Codex).is_err());
    let safe_codex = serde_json::json!({
        "command": "node", "env": {"NODE_ENV": "production"}, "env_vars": ["TOKEN"],
        "env_http_headers": {"Authorization": "TOKEN"},
        "http_headers": {"Content-Type": "application/json"}
    });
    assert!(project_mcp_spec(&safe_codex, &AppType::Codex).is_ok());
    let url_ref =
        serde_json::json!({"type":"http", "url":"https://example.test/mcp?api_key=${API_KEY}"});
    assert!(project_mcp_spec(&url_ref, &AppType::Claude).is_ok());
    let url_query_ref =
        serde_json::json!({"url":"https://example.test/mcp?api_key=${API_KEY}&version=1"});
    assert!(project_mcp_spec(&url_query_ref, &AppType::Claude).is_ok());
    let url_with_credential =
        serde_json::json!({"url":"https://user:password@example.test/mcp?token=literal-secret"});
    assert!(project_mcp_spec(&url_with_credential, &AppType::Claude).is_ok());
    assert!(project_mcp_spec(&url_with_credential, &AppType::Codex).is_ok());
    assert!(project_mcp_spec(&url_ref, &AppType::Codex).is_err());
    let headers = serde_json::json!({"url":"https://example.test/mcp", "headers":{"Content-Type":"application/json"}});
    let exported = project_mcp_spec(&headers, &AppType::Codex).unwrap();
    assert_eq!(exported["headers"]["Content-Type"], "application/json");
    for secret in [
        "${TOKEN:-arbitrary-secret}",
        "Bearer ${TOKEN:-arbitrary-secret}",
        "Bearer secret ${TOKEN}",
    ] {
        let inline = serde_json::json!({"url": "https://example.test/mcp", "headers": {"Authorization": secret}});
        assert!(project_mcp_spec(&inline, &AppType::Claude).is_ok());
        assert!(project_mcp_spec(&inline, &AppType::Codex).is_ok());
    }
    assert!(!is_env_reference("${TOKEN:-arbitrary-secret}"));
    let inline_env =
        serde_json::json!({"command": "node", "env": {"TOKEN": "${TOKEN:-arbitrary-secret}"}});
    assert!(project_mcp_spec(&inline_env, &AppType::Claude).is_ok());
    assert!(project_mcp_spec(&inline_env, &AppType::Codex).is_ok());
}

#[test]
fn project_mcp_export_validates_environment_reference_fields() {
    let safe = serde_json::json!({
        "url": "https://example.test/mcp",
        "bearer_token_env_var": "MCP_TOKEN",
        "env_http_headers": { "Authorization": "_AUTH_TOKEN2" }
    });
    assert!(project_mcp_spec(&safe, &AppType::Codex).is_ok());
    for invalid in [
        serde_json::json!({ "bearer_token_env_var": "sk-secret" }),
        serde_json::json!({ "bearer_token_env_var": "Bearer secret" }),
        serde_json::json!({ "bearer_token_env_var": ["TOKEN"] }),
        serde_json::json!({ "bearer_token_env_var": "2TOKEN" }),
        serde_json::json!({ "env_http_headers": { "Authorization": "Bearer sk-secret" } }),
        serde_json::json!({ "env_http_headers": { "Authorization": { "token": "secret" } } }),
        serde_json::json!({ "env_http_headers": "TOKEN" }),
    ] {
        assert!(project_mcp_spec(&invalid, &AppType::Codex).is_err());
    }
}

#[test]
fn project_mcp_accepts_inline_credentials_but_validates_env_and_header_shapes() {
    let nested_credentials = serde_json::json!({
        "command": "node",
        "credentials": { "authorization": { "token": "secret-value" } }
    });
    let api_key_argument = serde_json::json!({
        "command": "node",
        "args": ["--api-key=arbitrary-secret"]
    });
    let token_argument = serde_json::json!({
        "command": "node",
        "args": ["--token=arbitrary-secret"]
    });
    let token_env_reference = serde_json::json!({
        "command": "node",
        "args": ["--token=${TOKEN}"]
    });
    let invalid_env = serde_json::json!({ "command": "node", "env": "API_KEY=secret" });
    let invalid_headers = serde_json::json!({
        "type": "http",
        "url": "https://example.test",
        "headers": "Authorization: Bearer secret-value"
    });

    for app in [AppType::Claude, AppType::Codex] {
        assert!(project_mcp_spec(&nested_credentials, &app).is_ok());
        assert!(project_mcp_spec(&api_key_argument, &app).is_ok());
        assert!(project_mcp_spec(&token_argument, &app).is_ok());
        assert!(project_mcp_spec(&token_env_reference, &app).is_ok());
        assert!(project_mcp_spec(&invalid_env, &app).is_err());
        assert!(project_mcp_spec(&invalid_headers, &app).is_err());
    }
}
