//! Codex binding regressions.

use super::*;

#[test]
#[serial]
fn add_accepts_multiple_unbound_codex_official_cards() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        state
            .db
            .init_default_official_providers()
            .expect("seed official providers");
        let fixed_id = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
        state
            .db
            .set_current_provider(&AppType::Codex, fixed_id)
            .expect("set database current");
        crate::settings::set_current_provider(&AppType::Codex, Some(fixed_id))
            .expect("set local current");

        for id in ["follow-login-a", "follow-login-b"] {
            let mut provider = Provider::with_id(
                id.to_string(),
                id.to_string(),
                json!({ "auth": {}, "config": "" }),
                None,
            );
            provider.category = Some("official".to_string());
            ProviderService::add(state, AppType::Codex, provider, false)
                .expect("add unbound Official card");
        }

        let providers = state
            .db
            .get_all_providers(&AppType::Codex)
            .expect("read providers");
        assert!(providers.contains_key("follow-login-a"));
        assert!(providers.contains_key("follow-login-b"));
    });
}

#[test]
#[serial]
fn update_keeps_official_provider_id_when_binding_and_unbinding() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-access-token",
                    "managed-user",
                )
                .await
                .expect("seed managed account");
        });

        let provider_id = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
        let mut unbound = Provider::with_id(
            provider_id.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        unbound.category = Some("official".to_string());
        state
            .db
            .save_provider(&AppType::Codex, &unbound)
            .expect("save unbound card");
        state
            .db
            .set_current_provider(&AppType::Codex, provider_id)
            .expect("set database current");
        crate::settings::set_current_provider(&AppType::Codex, Some(provider_id))
            .expect("set local current");

        let mut bound = managed_codex_provider(provider_id, "acct-managed");
        bound.name = unbound.name.clone();
        ProviderService::update(state, AppType::Codex, Some(provider_id), bound)
            .expect("bind managed account");

        let saved_bound = state
            .db
            .get_provider_by_id(provider_id, &AppType::Codex)
            .expect("query bound card")
            .expect("bound card should keep its ID");
        assert_eq!(
            ProviderService::managed_codex_oauth_account_id(&saved_bound).as_deref(),
            Some("acct-managed")
        );
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read database current")
                .as_deref(),
            Some(provider_id)
        );
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Codex).as_deref(),
            Some(provider_id)
        );

        // 旧版「统一会话历史」注入进 live、又被回填进行里的形态，保存时剥掉。
        unbound.settings_config["config"] = Value::String("model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"OpenAI\"\nrequires_openai_auth = true\nsupports_websockets = true\nwire_api = \"responses\"\n".to_string());
        ProviderService::update(state, AppType::Codex, Some(provider_id), unbound)
            .expect("unbind managed account");

        let saved_unbound = state
            .db
            .get_provider_by_id(provider_id, &AppType::Codex)
            .expect("query unbound card")
            .expect("unbound card should keep its ID");
        assert!(ProviderService::managed_codex_oauth_account_id(&saved_unbound).is_none());
        assert_eq!(saved_unbound.settings_config["config"], json!(""));
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read database current")
                .as_deref(),
            Some(provider_id)
        );
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Codex).as_deref(),
            Some(provider_id)
        );
    });
}
