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
