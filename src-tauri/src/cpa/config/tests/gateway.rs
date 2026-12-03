use super::*;
use crate::cpa::policy::CpaRoutingStrategy;
use crate::provider::{AuthBinding, AuthBindingSource};
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use std::sync::Arc;

#[tokio::test]
async fn dynamic_models_keep_source_apps_and_respect_published_prefixes() {
    let mut claude = claude("shared-id");
    claude.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !key.ends_with("_MODEL"));
    let gemini = Provider::with_id(
        "gemini".into(),
        "Gemini".into(),
        json!({"env": {
            "GOOGLE_GEMINI_BASE_URL": "http://127.0.0.1:12345",
            "GEMINI_API_KEY": "test-key"
        }}),
        None,
    );
    let mut plan = CpaPlan::universal(
        &[
            (AppType::Claude, claude, Some("anth".into())),
            (AppType::Codex, codex("shared-id"), None),
            (AppType::Gemini, gemini, None),
        ],
        CpaRoutingStrategy::RoundRobin,
        2,
        0,
        None,
    )
    .await
    .unwrap();

    assert!(plan.include_requested_model("project-model").unwrap());
    let models: Vec<_> = plan
        .models
        .iter()
        .filter(|m| m.alias == "project-model")
        .collect();
    assert_eq!(models.len(), 2);
    assert!(models
        .iter()
        .any(|m| m.source_app.as_deref() == Some("codex")));
    assert!(models
        .iter()
        .any(|m| m.source_app.as_deref() == Some("gemini")));
    assert!(models.iter().all(|m| m.upstream_model == "project-model"));
    for protocol in ["codex", "gemini"] {
        assert!(plan.provider_groups()[protocol][0]["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["alias"] == "project-model"));
    }
    assert!(plan.provider_groups()["claude"][0]["models"]
        .as_array()
        .unwrap()
        .is_empty());

    assert!(plan.include_requested_model("anth/new-model").unwrap());
    let models: Vec<_> = plan
        .models
        .iter()
        .filter(|m| m.alias == "anth/new-model")
        .collect();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].source_app.as_deref(), Some("claude"));
    assert_eq!(models[0].upstream_model, "new-model");
    assert!(!plan.include_requested_model("anth/new-model").unwrap());

    let mut prefixed_only = CpaPlan::universal(
        &[(AppType::Codex, codex("prefixed"), Some("openai".into()))],
        CpaRoutingStrategy::FillFirst,
        2,
        0,
        None,
    )
    .await
    .unwrap();
    let before = prefixed_only.provider_groups();
    assert!(prefixed_only
        .include_requested_model("unprefixed-model")
        .is_err());
    assert_eq!(prefixed_only.provider_groups(), before);
}

#[tokio::test]
async fn dynamic_oauth_models_keep_the_bound_credential_and_source_app() {
    let temp = tempfile::tempdir().unwrap();
    let manager = Arc::new(CodexOAuthManager::new(temp.path().to_path_buf()));
    manager
        .add_test_account_with_user_identity("account", "test-access-token", "test-user")
        .await
        .unwrap();
    let mut provider = Provider::with_id(
        "shared-id".into(),
        "Codex".into(),
        json!({"config":"", "auth":{}}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".into()),
            account_id: Some("account".into()),
        }),
        ..Default::default()
    });
    let mut plan = CpaPlan::universal(
        &[
            (AppType::Claude, claude("shared-id"), Some("anth".into())),
            (AppType::Codex, provider, None),
        ],
        CpaRoutingStrategy::FillFirst,
        2,
        0,
        Some(&manager),
    )
    .await
    .unwrap();
    assert!(plan
        .models
        .iter()
        .all(|m| m.source_app.as_deref() == Some("claude")));
    let file_name = plan.oauth_credentials[0].file_name.clone();
    plan.bind_oauth_auth_indices(&HashMap::from([(file_name, "runtime-index".into())]));
    assert_eq!(plan.provider_auth_indices.len(), 2);
    assert_eq!(
        plan.provider_auth_indices["codex:shared-id"],
        ["runtime-index"]
    );

    assert!(plan.include_requested_model("new-codex-model").unwrap());
    let model = plan
        .models
        .iter()
        .find(|m| m.alias == "new-codex-model")
        .unwrap();
    assert_eq!(model.source_app.as_deref(), Some("codex"));
    assert_eq!(model.protocol, "codex");
    assert_eq!(model.auth_index, "runtime-index");
    assert!(model.is_oauth);
    assert_eq!(
        plan.oauth_credentials[0].payload["model_aliases"][0]["alias"],
        "new-codex-model"
    );
}
