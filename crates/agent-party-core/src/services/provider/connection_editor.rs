//! Save reusable provider API/model defaults, syncing live Agent configuration when editing
//! the currently active direct-mode provider (unless deferred by an inline Profile edit).
use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, TableLike};

use super::ProviderService;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{EndpointChanges, Provider};
use crate::services::profile::native_config::{
    claude_connection_env, claude_connection_top, codex_connection_top,
};
use crate::store::AppState;

const CLAUDE_PROVIDER_MODEL_ENV: &[&str] = &[
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

const CODEX_PROVIDER_MODEL_KEYS: &[&[&str]] = &[&["model"], &["agents", "default_subagent_model"]];

fn item_at(doc: &DocumentMut, path: &[&str]) -> Option<Item> {
    let (last, parents) = path.split_last()?;
    let mut current: &dyn TableLike = doc.as_table();
    for segment in parents {
        current = current.get(segment)?.as_table_like()?;
    }
    current.get(last).cloned()
}

fn merge_settings(app: &AppType, stored: &Value, edited: &Value) -> Result<Value, AppError> {
    let mut result = stored
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::InvalidInput("供应商配置必须是对象".into()))?;
    let edited = edited
        .as_object()
        .ok_or_else(|| AppError::InvalidInput("供应商连接必须是对象".into()))?;
    if app == &AppType::Claude {
        result.retain(|key, _| !claude_connection_top(key));
        result.extend(
            edited
                .iter()
                .filter(|(key, _)| claude_connection_top(key))
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        let mut env = result
            .get("env")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        env.retain(|key, _| {
            !claude_connection_env(key) && !CLAUDE_PROVIDER_MODEL_ENV.contains(&key.as_str())
        });
        if let Some(next) = edited.get("env") {
            let next = next
                .as_object()
                .ok_or_else(|| AppError::InvalidInput("供应商 env 必须是对象".into()))?;
            env.extend(
                next.iter()
                    .filter(|(key, _)| claude_connection_env(key))
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        if let Some(edited_env) = edited.get("env") {
            let edited_env = edited_env
                .as_object()
                .ok_or_else(|| AppError::InvalidInput("供应商 env 必须是对象".into()))?;
            env.extend(
                edited_env
                    .iter()
                    .filter(|(key, _)| CLAUDE_PROVIDER_MODEL_ENV.contains(&key.as_str()))
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        if !env.is_empty() || result.contains_key("env") {
            result.insert("env".into(), Value::Object(env));
        }
    } else {
        let parse = |value: Option<&Value>| -> Result<DocumentMut, AppError> {
            let text = value
                .map(|value| {
                    value.as_str().ok_or_else(|| {
                        AppError::InvalidInput("Codex config 必须是 TOML 字符串".into())
                    })
                })
                .transpose()?
                .unwrap_or("");
            text.parse()
                .map_err(|error| AppError::Config(format!("Codex TOML 无效: {error}")))
        };
        let mut config = parse(result.get("config"))?;
        let edited_config = parse(edited.get("config"))?;
        let keys: Vec<_> = config
            .iter()
            .filter(|(key, _)| codex_connection_top(key))
            .map(|(key, _)| key.to_string())
            .collect();
        for key in keys {
            config.remove(&key);
        }
        for (key, value) in edited_config
            .iter()
            .filter(|(key, _)| codex_connection_top(key))
        {
            config.insert(key, value.clone());
        }
        for segments in CODEX_PROVIDER_MODEL_KEYS {
            let path: Vec<_> = segments
                .iter()
                .map(|segment| (*segment).to_string())
                .collect();
            if let Some(value) = item_at(&edited_config, segments) {
                super::editor_toml::insert_at(&mut config, &path, value);
            } else {
                super::editor_toml::remove_at(&mut config, &path);
            }
        }
        if let Some(model_catalog) = edited.get("modelCatalog") {
            if !model_catalog.is_object() {
                return Err(AppError::InvalidInput(
                    "Codex modelCatalog 必须是对象".into(),
                ));
            }
            result.insert("modelCatalog".into(), model_catalog.clone());
        } else {
            result.remove("modelCatalog");
        }
        let auth = edited
            .get("auth")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));
        if !auth.is_object() {
            return Err(AppError::InvalidInput("Codex auth 必须是对象".into()));
        }
        result.insert("auth".into(), auth);
        result.insert("config".into(), Value::String(config.to_string()));
    }
    Ok(Value::Object(result))
}

pub(super) fn save(
    state: &AppState,
    app: AppType,
    mut provider: Provider,
    adding: bool,
    defer_live_sync: bool,
    endpoint_changes: Option<EndpointChanges>,
) -> Result<bool, AppError> {
    if !matches!(app, AppType::Claude | AppType::Codex) {
        return Err(AppError::InvalidInput(
            "此 Agent 尚未支持独立供应商连接".into(),
        ));
    }
    let mut changes = endpoint_changes.unwrap_or_default();
    changes.normalize()?;
    let _profile_guard = futures::executor::block_on(crate::services::profile::PROFILE_LOCK.lock());
    let _guard = crate::mode::controller::lock_settled_blocking(state, &app)?;
    let mode = crate::mode::current::mode_state(&app);
    let stored = ProviderService::provider_for_edit_mode(state, &app, &provider.id, &mode)?;
    if adding {
        if stored.is_some() {
            return Err(AppError::InvalidInput("供应商已存在".into()));
        }
        // Keep preset defaults available when the user configures a Profile later.
        ProviderService::prepare_new_provider(&app, &mut provider)?;
        state.db.save_provider(&app, &provider)?;
        return Ok(true);
    }
    let stored = stored.ok_or_else(|| AppError::InvalidInput("供应商不存在".into()))?;
    provider.settings_config =
        merge_settings(&app, &stored.settings_config, &provider.settings_config)?;
    if matches!(app, AppType::Codex) && provider.has_official_category() {
        crate::codex_config::strip_codex_unified_session_bucket_from_settings(
            &mut provider.settings_config,
        )?;
    }
    if let Some(meta) = provider.meta.as_mut() {
        if !meta.custom_endpoints.is_empty() {
            return Err(AppError::InvalidInput(
                "请使用端点增量更新供应商连接".into(),
            ));
        }
        meta.stack_models = stored
            .meta
            .as_ref()
            .and_then(|meta| meta.stack_models.clone());
    }
    ProviderService::validate_provider_settings(&app, &provider)?;
    ProviderService::normalize_usage_script_credential_overrides(&app, &mut provider);

    if mode.is_proxy() {
        if !changes.add.is_empty() || !changes.remove.is_empty() {
            return Err(AppError::InvalidInput(
                "CPA 路由实例暂不支持修改共享备用端点，请在供应商库中管理端点".into(),
            ));
        }
        return ProviderService::save_cpa_route_instance(state, &app, &provider);
    }
    let is_direct_current = !mode.is_proxy()
        && crate::mode::current::provider_for(
            &state.db,
            &app,
            crate::mode::current::Purpose::Direct,
        )?
        .as_deref()
            == Some(provider.id.as_str());
    let sync_live = !defer_live_sync && is_direct_current;
    if sync_live && matches!(app, AppType::Codex) {
        super::codex_direct::preflight(state.db.as_ref(), &provider)?;
    }

    let mut stale_profile = None;
    if let Some(current) = state.db.get_current_profile_id(app.as_str())? {
        if let Some(profile) = state.db.get_profile(&current)? {
            let payload: crate::services::profile::ProfilePayload =
                serde_json::from_str(&profile.payload)
                    .map_err(|error| AppError::Config(error.to_string()))?;
            let used = match payload.providers.get(&app).and_then(Option::as_ref) {
                Some(id) => id == &provider.id,
                None => {
                    crate::mode::current::provider_for(
                        &state.db,
                        &app,
                        crate::mode::current::Purpose::InUse,
                    )?
                    .as_deref()
                        == Some(&provider.id)
                }
            };
            if used || sync_live {
                // The connection it was applied with changed (or live was updated directly);
                // it stays current but has to be applied again to take effect.
                stale_profile = Some(current);
            }
        }
    }
    let previous_stale = stale_profile
        .as_deref()
        .map(|_| state.db.is_current_profile_stale(app.as_str()))
        .transpose()?;
    state
        .db
        .update_provider_connection(&app, &provider, &changes, stale_profile.as_deref())?;
    if sync_live {
        let written = match app {
            AppType::Claude => {
                super::claude_direct::reapply(state.db.as_ref(), Some(&stored), &provider)
                    .map(|_| ())
            }
            AppType::Codex => super::codex_direct::write_direct(
                state.db.as_ref(),
                crate::mode::state::op::APPLY,
                super::codex_direct::Owner::Provider(&stored),
                Some(&provider),
                crate::mode::state::PendingTarget::default(),
            )
            .map(|_| ()),
            _ => unreachable!("guarded above"),
        };
        if let Err(error) = written {
            if crate::mode::operation::has_pending(app.as_str()) {
                return Err(error);
            }
            if let Err(rollback) = state.db.save_provider(&app, &stored) {
                log::warn!(
                    "恢复 {} 供应商 '{}' 失败: {rollback}",
                    app.as_str(),
                    provider.id
                );
            }
            if let (Some(profile_id), Some(was_stale)) = (stale_profile.as_deref(), previous_stale)
            {
                if let Err(rollback) =
                    state
                        .db
                        .set_current_profile(app.as_str(), Some(profile_id), was_stale)
                {
                    log::warn!("恢复 {} 当前方案状态失败: {rollback}", app.as_str());
                }
            }
            return Err(error);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use serial_test::serial;

    #[test]
    #[serial]
    fn endpoint_changes_are_scoped_incremental_and_only_allowed_on_connections() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let connection =
            || serde_json::from_value(json!({"base": {}, "connectionOnly": true})).unwrap();
        let changes = || EndpointChanges {
            add: vec![
                " https://new.example/ ".into(),
                "https://new.example".into(),
            ],
            remove: vec!["https://original.example/".into()],
        };
        for app in [AppType::Claude, AppType::Codex] {
            let shared_id = format!("{}-shared", app.as_str());
            let copy_id = format!("{}-project-copy", app.as_str());
            let settings = if app == AppType::Claude {
                json!({"env": {"ANTHROPIC_BASE_URL":"https://original.example", "ANTHROPIC_AUTH_TOKEN":"fixture-key"}})
            } else {
                json!({"auth":{"OPENAI_API_KEY":"fixture-key"},"config":"model_provider = \"custom\"\n[model_providers.custom]\nname = \"Custom\"\nbase_url = \"https://original.example\"\nwire_api = \"responses\"\n"})
            };
            let mut original =
                Provider::with_id(shared_id.clone(), "Shared".into(), settings, None);
            original.meta = Some(
                serde_json::from_value(json!({"custom_endpoints": {
                    "https://original.example": {"url":"https://original.example", "addedAt": 11}
                }}))
                .unwrap(),
            );
            for id in [&shared_id, &copy_id] {
                let mut copy = original.clone();
                copy.id = id.clone();
                ProviderService::add_from_editor(
                    &state,
                    app.clone(),
                    copy,
                    false,
                    Some(connection()),
                )
                .unwrap();
            }
            let mut edited = original;
            edited.id = copy_id.clone();
            edited.name = "Updated".into();
            let update = |provider: &Provider, editor, delta| {
                ProviderService::update_from_editor_with_endpoints(
                    &state,
                    app.clone(),
                    Some(copy_id.as_str()),
                    provider.clone(),
                    editor,
                    Some(delta),
                )
            };
            assert!(update(&edited, Some(connection()), changes()).is_err());
            edited.meta.as_mut().unwrap().custom_endpoints.clear();
            assert!(update(&edited, None, changes()).is_err());
            for invalid in ["  /", "https://original.example"] {
                assert!(update(
                    &edited,
                    Some(connection()),
                    EndpointChanges {
                        add: vec![invalid.into()],
                        ..changes()
                    }
                )
                .is_err());
            }
            assert_eq!(
                state
                    .db
                    .get_provider_by_id(&copy_id, &app)
                    .unwrap()
                    .unwrap()
                    .name,
                "Shared"
            );
            state
                .db
                .add_custom_endpoint(&app, &copy_id, "https://concurrent.example")
                .unwrap();
            update(&edited, Some(connection()), changes()).unwrap();
            update(&edited, Some(connection()), changes()).unwrap();
            let saved = state.db.get_all_providers(&app).unwrap();
            assert_eq!(saved[&copy_id].name, "Updated");
            let urls = &saved[&copy_id].meta.as_ref().unwrap().custom_endpoints;
            assert_eq!(urls.len(), 2);
            assert!(urls.contains_key("https://new.example"));
            assert!(urls.contains_key("https://concurrent.example"));
            let shared = &saved[&shared_id].meta.as_ref().unwrap().custom_endpoints;
            assert_eq!(shared.len(), 1);
            assert_eq!(shared["https://original.example"].added_at, 11);
            let count: i64 = state
                .db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM provider_endpoints WHERE provider_id = ?1",
                    [&copy_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 2);
        }
    }

    #[test]
    #[serial]
    fn endpoint_failure_rolls_back_connection_and_profile_status() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let app = AppType::Claude;
        let mut provider = Provider::with_id(
            "relay".into(),
            "Initial".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":"https://old.example", "ANTHROPIC_AUTH_TOKEN":"fixture-key"}}),
            None,
        );
        state.db.save_provider(&app, &provider).unwrap();
        state
            .db
            .add_custom_endpoint(&app, "relay", "https://old.example")
            .unwrap();
        state
            .db
            .save_profile(&crate::database::Profile {
                id: "active".into(),
                name: "Active".into(),
                target: crate::database::ProfileTarget::Global,
                payload: json!({"providers":{"claude":"relay","codex":null,"claude-desktop":null}})
                    .to_string(),
                sort_order: None,
                created_at: None,
                updated_at: None,
            })
            .unwrap();
        state
            .db
            .set_current_profile_id("claude", Some("active"))
            .unwrap();
        provider.name = "Changed".into();
        let save = || {
            ProviderService::update_from_editor_with_endpoints(
                &state,
                app.clone(),
                Some("relay"),
                provider.clone(),
                Some(serde_json::from_value(json!({"base":{},"connectionOnly":true})).unwrap()),
                Some(EndpointChanges {
                    add: vec!["https://new.example".into()],
                    remove: vec!["https://old.example".into()],
                }),
            )
        };
        state
            .db
            .conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER reject_endpoint BEFORE INSERT ON provider_endpoints
             BEGIN SELECT RAISE(ABORT, 'test endpoint failure'); END;",
            )
            .unwrap();
        assert!(save()
            .unwrap_err()
            .to_string()
            .contains("test endpoint failure"));
        let rows = state.db.get_all_providers(&app).unwrap();
        assert_eq!(rows["relay"].name, "Initial");
        assert!(rows["relay"]
            .meta
            .as_ref()
            .unwrap()
            .custom_endpoints
            .contains_key("https://old.example"));
        assert!(!state.db.is_current_profile_stale("claude").unwrap());
        state
            .db
            .conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_endpoint")
            .unwrap();
        save().unwrap();
        assert!(state.db.is_current_profile_stale("claude").unwrap());
    }

    #[test]
    #[serial]
    fn connection_library_save_never_writes_live_or_switches_provider() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let live = "{\"env\":{\"ANTHROPIC_MODEL\":\"live-profile-model\"},\"hooks\":{\"Stop\":[]}}";
        std::fs::write(&path, live).unwrap();
        let provider = Provider::with_id(
            "connection".into(),
            "Connection".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":"https://old.example", "ANTHROPIC_AUTH_TOKEN":"old-key", "ANTHROPIC_MODEL":"preset-model"}}),
            None,
        );
        let editor = || serde_json::from_value(json!({"base":{}, "connectionOnly":true})).unwrap();
        ProviderService::add_from_editor(
            &state,
            AppType::Claude,
            provider.clone(),
            true,
            Some(editor()),
        )
        .unwrap();
        assert!(ProviderService::current(&state, AppType::Claude)
            .unwrap()
            .is_empty());
        let mut changed = provider;
        changed.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://new.example");
        changed.settings_config["env"]["ANTHROPIC_MODEL"] = json!("stale-model");
        ProviderService::update_from_editor(&state, AppType::Claude, None, changed, Some(editor()))
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), live);
        let saved = state
            .db
            .get_provider_by_id("connection", &AppType::Claude)
            .unwrap()
            .unwrap();
        assert_eq!(
            saved.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://new.example"
        );
        assert_eq!(
            saved.settings_config["env"]["ANTHROPIC_MODEL"],
            "stale-model"
        );
        state
            .db
            .set_current_profile_id("claude", Some("previous-profile"))
            .unwrap();
        assert!(ProviderService::switch(&state, AppType::Claude, "missing").is_err());
        assert!(!state.db.is_current_profile_stale("claude").unwrap());
        assert_eq!(
            state
                .db
                .get_current_profile_id("claude")
                .unwrap()
                .as_deref(),
            Some("previous-profile")
        );
        // Saving or switching a new connection never creates a Profile.
        assert!(state.db.get_all_profiles().unwrap().is_empty());
        ProviderService::switch(&state, AppType::Claude, "connection").unwrap();
        let activated: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(activated["env"]["ANTHROPIC_MODEL"], "stale-model");
        assert!(state.db.get_all_profiles().unwrap().is_empty());
        assert_eq!(
            state
                .db
                .get_current_profile_id("claude")
                .unwrap()
                .as_deref(),
            Some("previous-profile")
        );
        assert!(state.db.is_current_profile_stale("claude").unwrap());
    }

    #[test]
    #[serial]
    fn adding_providers_leaves_profiles_empty_until_explicit_creation() {
        use crate::services::profile::{ProfileScope, ProfileService, ProfileSource};

        for app in [AppType::Claude, AppType::Codex] {
            let _home = crate::test_support::TestHome::new();
            let state = AppState::new(std::sync::Arc::new(
                crate::database::Database::memory().unwrap(),
            ));
            let scope = ProfileScope::for_app(&app).unwrap();
            let settings = match app {
                AppType::Claude => json!({"env": {
                    "ANTHROPIC_BASE_URL": "https://provider.example",
                    "ANTHROPIC_AUTH_TOKEN": "test-key",
                    "ANTHROPIC_MODEL": "saved-model"
                }}),
                AppType::Codex => json!({
                    "auth": {"OPENAI_API_KEY": "test-key"},
                    "config": "model = \"saved-model\"\nmodel_provider = \"custom\"\n[model_providers.custom]\nname = \"Custom\"\nbase_url = \"https://provider.example/v1\"\nwire_api = \"responses\"\n"
                }),
                _ => unreachable!(),
            };
            // Connection-only, full (stack) editor, and add without editor metadata.
            for (index, connection_only) in [Some(true), Some(false), None].into_iter().enumerate()
            {
                let provider = Provider::with_id(
                    format!("provider-{index}"),
                    format!("Provider {index}"),
                    settings.clone(),
                    None,
                );
                let editor = connection_only.map(|connection_only| super::super::EditorSave {
                    connection_only,
                    defer_live_sync: false,
                    base: settings.clone(),
                    draft: Some(settings.clone()),
                    on_conflict: Default::default(),
                });
                ProviderService::add_from_editor(
                    &state,
                    app.clone(),
                    provider.clone(),
                    false,
                    editor,
                )
                .unwrap();
                assert!(state
                    .db
                    .get_provider_by_id(&provider.id, &app)
                    .unwrap()
                    .is_some());
                assert!(ProfileService::list(&state).unwrap().is_empty());
                assert!(state.db.get_all_profiles().unwrap().is_empty());
            }
            let profile = ProfileService::create_from(
                &state,
                "My profile",
                scope,
                ProfileSource::Blank,
                crate::database::ProfileTarget::Global,
            )
            .unwrap();
            let profiles = ProfileService::list(&state).unwrap();
            assert_eq!(profiles.len(), 1);
            assert_eq!(profiles[0].id, profile.id);
        }
    }
    #[test]
    fn connection_edits_update_claude_model_defaults_and_preserve_other_fields() {
        let original = json!({"env": {"ANTHROPIC_BASE_URL":"old", "ANTHROPIC_AUTH_TOKEN":"old-key", "ANTHROPIC_MODEL":"profile-model", "ANTHROPIC_DEFAULT_SONNET_MODEL":"old-sonnet", "ANTHROPIC_DEFAULT_OPUS_MODEL":"old-opus", "DEBUG":"1"}, "hooks":{"Stop":[]}, "future":{"value":42}, "apiKeyHelper":"old-helper"});
        let edited = json!({"env":{"ANTHROPIC_BASE_URL":"new", "ANTHROPIC_API_KEY":"new-key", "ANTHROPIC_MODEL":"stale-model", "ANTHROPIC_DEFAULT_SONNET_MODEL":"new-sonnet", "DEBUG":"0"}, "hooks":{}, "apiKeyHelper":"new-helper"});
        let merged = merge_settings(&AppType::Claude, &original, &edited).unwrap();
        assert_eq!(merged["env"]["ANTHROPIC_BASE_URL"], "new");
        assert!(merged["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
        assert_eq!(merged["env"]["ANTHROPIC_API_KEY"], "new-key");
        assert_eq!(merged["env"]["ANTHROPIC_MODEL"], "stale-model");
        assert_eq!(
            merged["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
            "new-sonnet"
        );
        assert!(merged["env"].get("ANTHROPIC_DEFAULT_OPUS_MODEL").is_none());
        assert_eq!(merged["env"]["DEBUG"], "1");
        assert_eq!(merged["hooks"], original["hooks"]);
        assert_eq!(merged["future"], original["future"]);
        assert_eq!(merged["apiKeyHelper"], "new-helper");
    }

    #[test]
    fn connection_edits_update_codex_model_defaults_and_preserve_agent_behavior() {
        let original = json!({"auth":{"OPENAI_API_KEY":"old"}, "config":"# keep behavior\nmodel = \"profile-model\"\nmodel_reasoning_effort = \"high\"\napproval_policy = \"on-request\"\nmodel_provider = \"custom\"\n[model_providers.custom]\nbase_url = \"https://old.example\"\n[agents]\ndefault_subagent_model = \"old-subagent\"\n", "modelCatalog":{"models":[{"model":"profile-model"}]}});
        let edited = json!({"auth":{"OPENAI_API_KEY":"new"}, "config":"model = \"new-model\"\nmodel_provider = \"custom\"\n[model_providers.custom]\nbase_url = \"https://new.example\"\nhttp_headers = {X-Custom = \"value\"}\n[agents]\ndefault_subagent_model = \"new-subagent\"\n", "modelCatalog":{"models":[{"model":"new-model"}]}});
        let merged = merge_settings(&AppType::Codex, &original, &edited).unwrap();
        let text = merged["config"].as_str().unwrap();
        let config: toml::Value = text.parse().unwrap();
        assert!(text.contains("# keep behavior"));
        assert_eq!(config["model"].as_str(), Some("new-model"));
        assert_eq!(
            config["agents"]["default_subagent_model"].as_str(),
            Some("new-subagent")
        );
        assert_eq!(config["model_reasoning_effort"].as_str(), Some("high"));
        assert_eq!(config["approval_policy"].as_str(), Some("on-request"));
        assert_eq!(
            config["model_providers"]["custom"]["base_url"].as_str(),
            Some("https://new.example")
        );
        assert_eq!(merged["modelCatalog"]["models"][0]["model"], "new-model");
        assert_eq!(merged["auth"]["OPENAI_API_KEY"], "new");
    }

    #[test]
    #[serial]
    fn claude_desktop_add_with_add_to_live_false_never_activates_globally() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let provider = Provider::with_id(
            "desktop-profile-provider".into(),
            "Desktop Profile Provider".into(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://desktop.example",
                    "ANTHROPIC_AUTH_TOKEN": "desktop-key"
                }
            }),
            None,
        );
        ProviderService::add_from_editor(
            &state,
            AppType::ClaudeDesktop,
            provider.clone(),
            false,
            None,
        )
        .unwrap();
        assert!(state
            .db
            .get_provider_by_id(&provider.id, &AppType::ClaudeDesktop)
            .unwrap()
            .is_some());
        assert!(ProviderService::current(&state, AppType::ClaudeDesktop)
            .unwrap()
            .is_empty());
    }

    #[test]
    #[serial]
    fn active_direct_claude_provider_edit_syncs_models_to_live_and_preserves_globals() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"env":{"DEBUG":"1"},"hooks":{"Stop":[]}}"#).unwrap();

        let provider = Provider::with_id(
            "active-claude".into(),
            "Active Claude".into(),
            json!({"env":{
                "ANTHROPIC_BASE_URL":"https://old.example",
                "ANTHROPIC_AUTH_TOKEN":"old-key",
                "ANTHROPIC_MODEL":"old-model",
                "ANTHROPIC_DEFAULT_SONNET_MODEL":"old-sonnet"
            }}),
            None,
        );
        let editor = || serde_json::from_value(json!({"base":{}, "connectionOnly":true})).unwrap();
        ProviderService::add_from_editor(
            &state,
            AppType::Claude,
            provider.clone(),
            false,
            Some(editor()),
        )
        .unwrap();
        ProviderService::switch(&state, AppType::Claude, "active-claude").unwrap();

        let mut updated = provider;
        updated.settings_config["env"]["ANTHROPIC_MODEL"] = json!("new-model");
        updated.settings_config["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"] = json!("new-sonnet");
        ProviderService::update_from_editor(
            &state,
            AppType::Claude,
            Some("active-claude"),
            updated,
            Some(editor()),
        )
        .unwrap();

        let live: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(live["env"]["ANTHROPIC_MODEL"], "new-model");
        assert_eq!(live["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"], "new-sonnet");
        assert_eq!(live["env"]["DEBUG"], "1");
        assert_eq!(live["hooks"], json!({"Stop": []}));
        assert_eq!(
            crate::services::profile::ProfileService::current_model(&AppType::Claude)
                .unwrap()
                .as_deref(),
            Some("new-model")
        );
    }

    #[test]
    #[serial]
    fn active_direct_codex_provider_edit_syncs_models_and_catalog_to_live() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let config_path = crate::codex_config::get_codex_config_path();
        std::fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        std::fs::write(&config_path, "approval_policy = \"on-request\"\n").unwrap();

        let provider = Provider::with_id(
            "active-codex".into(),
            "Active Codex".into(),
            json!({
                "auth": {"OPENAI_API_KEY": "codex-key"},
                "config": "model = \"old-model\"\nmodel_reasoning_effort = \"high\"\nmodel_provider = \"custom\"\n[model_providers.custom]\nname = \"Custom\"\nbase_url = \"https://codex.example/v1\"\nwire_api = \"responses\"\n[agents]\ndefault_subagent_model = \"old-sub\"\n",
                "modelCatalog": {"models": [{"model": "old-model"}]}
            }),
            None,
        );
        let editor = || serde_json::from_value(json!({"base":{}, "connectionOnly":true})).unwrap();
        ProviderService::add_from_editor(
            &state,
            AppType::Codex,
            provider.clone(),
            false,
            Some(editor()),
        )
        .unwrap();
        ProviderService::switch(&state, AppType::Codex, "active-codex").unwrap();

        let mut updated = provider;
        updated.settings_config["config"] = json!(
            "model = \"new-model\"\nmodel_provider = \"custom\"\n[model_providers.custom]\nname = \"Custom\"\nbase_url = \"https://codex.example/v1\"\nwire_api = \"responses\"\n[agents]\ndefault_subagent_model = \"new-sub\"\n"
        );
        updated.settings_config["modelCatalog"] = json!({"models": [{"model": "new-model"}]});
        ProviderService::update_from_editor(
            &state,
            AppType::Codex,
            Some("active-codex"),
            updated,
            Some(editor()),
        )
        .unwrap();

        let live_toml: toml::Value = std::fs::read_to_string(&config_path)
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(live_toml["model"].as_str(), Some("new-model"));
        assert_eq!(
            live_toml["agents"]["default_subagent_model"].as_str(),
            Some("new-sub")
        );
        assert_eq!(live_toml["approval_policy"].as_str(), Some("on-request"));
        assert_eq!(live_toml["model_reasoning_effort"].as_str(), Some("high"));
        assert_eq!(
            crate::services::profile::ProfileService::current_model(&AppType::Codex)
                .unwrap()
                .as_deref(),
            Some("new-model")
        );
        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        let catalog: Value =
            serde_json::from_slice(&std::fs::read(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "new-model");
    }

    #[test]
    #[serial]
    fn deferred_connection_edit_keeps_live_untouched_and_marks_profile_stale() {
        let _home = crate::test_support::TestHome::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();

        let provider = Provider::with_id(
            "active-claude".into(),
            "Active Claude".into(),
            json!({"env":{
                "ANTHROPIC_BASE_URL":"https://old.example",
                "ANTHROPIC_AUTH_TOKEN":"old-key",
                "ANTHROPIC_MODEL":"provider-model"
            }}),
            None,
        );
        let editor = || serde_json::from_value(json!({"base":{}, "connectionOnly":true})).unwrap();
        ProviderService::add_from_editor(
            &state,
            AppType::Claude,
            provider.clone(),
            false,
            Some(editor()),
        )
        .unwrap();
        ProviderService::switch(&state, AppType::Claude, "active-claude").unwrap();
        // Simulate a Profile having written its own model into live.
        std::fs::write(
            &path,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://old.example","ANTHROPIC_AUTH_TOKEN":"old-key","ANTHROPIC_MODEL":"profile-model"}}"#,
        )
        .unwrap();
        state
            .db
            .save_profile(&crate::database::Profile {
                id: "active-profile".into(),
                name: "Active".into(),
                target: crate::database::ProfileTarget::Global,
                payload: json!({"providers":{"claude":"active-claude","codex":null,"claude-desktop":null}})
                    .to_string(),
                sort_order: None,
                created_at: None,
                updated_at: None,
            })
            .unwrap();
        state
            .db
            .set_current_profile_id("claude", Some("active-profile"))
            .unwrap();

        let mut updated = provider;
        updated.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://new.example");
        let deferred =
            serde_json::from_value(json!({"base":{}, "connectionOnly":true, "deferLiveSync":true}))
                .unwrap();
        ProviderService::update_from_editor(
            &state,
            AppType::Claude,
            Some("active-claude"),
            updated,
            Some(deferred),
        )
        .unwrap();

        let live: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(live["env"]["ANTHROPIC_MODEL"], "profile-model");
        assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://old.example");
        assert!(state.db.is_current_profile_stale("claude").unwrap());
    }
}
