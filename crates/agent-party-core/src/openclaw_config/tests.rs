use super::health::scan_openclaw_health_from_value;
use super::*;
use crate::config::get_app_config_dir;
use crate::sync_utils::MutexExt;
use serial_test::serial;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock_recover()
}

fn with_test_paths<T>(source: &str, test: impl FnOnce(&Path) -> T) -> T {
    let _guard = test_guard();
    let temp = tempfile::tempdir().unwrap();
    let openclaw_dir = temp.path().join(".openclaw");
    fs::create_dir_all(&openclaw_dir).unwrap();
    let config_path = openclaw_dir.join("openclaw.json");
    fs::write(&config_path, source).unwrap();
    let env = crate::test_support::EnvVars::new()
        .set("AGENT_PARTY_TEST_HOME", temp.path())
        .set("HOME", temp.path());
    let result = test(&config_path);
    drop(env);
    result
}

#[test]
fn scan_health_detects_known_openclaw_issues() {
    let config = json!({
        "tools": { "profile": "default" },
        "agents": { "defaults": { "timeout": 30 } },
        "env": { "vars": "[object Object]", "shellEnv": "oops" }
    });

    let warnings = scan_openclaw_health_from_value(&config);
    let codes = warnings
        .into_iter()
        .map(|warning| warning.code)
        .collect::<Vec<_>>();
    assert!(codes.contains(&"invalid_tools_profile".to_string()));
    assert!(codes.contains(&"legacy_agents_timeout".to_string()));
    assert!(codes.contains(&"stringified_env_vars".to_string()));
    assert!(codes.contains(&"stringified_env_shell_env".to_string()));
}

#[test]
#[serial]
fn default_model_write_preserves_top_level_comments() {
    let source = r#"{
  // top-level comment
  models: {
    mode: 'merge',
    providers: {},
  },
}
"#;

    with_test_paths(source, |_| {
        let outcome = set_default_model(&OpenClawDefaultModel {
            primary: "provider/model".to_string(),
            fallbacks: Vec::new(),
            extra: HashMap::new(),
        })
        .unwrap();

        assert!(outcome.backup_path.is_some());

        let written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        assert!(written.contains("// top-level comment"));
        assert!(written.contains("agents: {"));
        assert!(written.contains("provider/model"));
    });
}

#[test]
#[serial]
fn default_model_noop_write_skips_backup() {
    let source = r#"{
  models: {
    mode: 'merge',
    providers: {},
  },
}
"#;

    with_test_paths(source, |_| {
        let model = OpenClawDefaultModel {
            primary: "provider/model".to_string(),
            fallbacks: vec!["provider/fallback".to_string()],
            extra: HashMap::new(),
        };

        let first_outcome = set_default_model(&model).unwrap();
        assert!(first_outcome.backup_path.is_some());

        let first_written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        let backup_dir = get_app_config_dir().join("backups").join("openclaw");
        let backup_count = fs::read_dir(&backup_dir).unwrap().count();
        assert_eq!(backup_count, 1);

        let second_outcome = set_default_model(&model).unwrap();
        assert!(second_outcome.backup_path.is_none());

        let second_written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        assert_eq!(second_written, first_written);
        assert_eq!(fs::read_dir(&backup_dir).unwrap().count(), backup_count);
    });
}

#[test]
#[serial]
fn save_detects_external_conflict() {
    let source = r#"{
  models: {
    mode: 'merge',
    providers: {},
  },
}
"#;

    with_test_paths(source, |config_path| {
        let mut document = OpenClawConfigDocument::load().unwrap();
        document
            .set_root_section("env", &json!({ "TOKEN": "value" }))
            .unwrap();

        fs::write(config_path, "{ changedExternally: true }\n").unwrap();
        let err = document.save().unwrap_err();
        assert!(err.to_string().contains("OpenClaw config changed on disk"));
    });
}

#[test]
#[serial]
fn remove_last_provider_writes_empty_providers_without_panic() {
    let source = r#"{
  models: {
    mode: 'merge',
    providers: {
      '1-copy': {
        api: 'anthropic-messages',
      },
    },
  },
}
"#;

    with_test_paths(source, |_| {
        let outcome = remove_provider("1-copy").unwrap();
        assert!(outcome.backup_path.is_some());

        let config = read_openclaw_config().unwrap();
        let providers = config
            .get("models")
            .and_then(|models| models.get("providers"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        assert!(providers.is_empty());

        let written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        assert!(written.contains("\"providers\": {}"));
    });
}

#[test]
#[serial]
fn provider_write_keeps_block_comments_closed() {
    let source = r#"{
  /* my gateway */
  gateway: { port: 18789 /* default */ },
  /**
   * Model providers.
   */
  models: {
    mode: 'merge',
    providers: {},
  },
}
"#;

    with_test_paths(source, |_| {
        set_provider("demo", json!({ "api": "openai-completions" })).unwrap();

        let written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        assert!(written.contains("  /* my gateway */\n"));
        assert!(written.contains("{ port: 18789 /* default */ },"));
        assert!(written.contains("  /**\n   * Model providers.\n   */\n"));

        let config = read_openclaw_config().unwrap();
        assert_eq!(config["gateway"]["port"], json!(18789));
        assert_eq!(
            config["models"]["providers"]["demo"]["api"],
            json!("openai-completions")
        );
    });
}

#[test]
#[serial]
fn provider_write_accepts_non_ascii_comment_at_end_of_file() {
    let source = "{\n  models: {\n    mode: 'merge',\n    providers: {},\n  },\n}\n// 手动维护";

    with_test_paths(source, |_| {
        set_provider("demo", json!({ "api": "openai-completions" })).unwrap();

        let written = fs::read_to_string(get_openclaw_config_path()).unwrap();
        assert!(written.ends_with("}\n// 手动维护"));
        assert!(read_openclaw_config().is_ok());
    });
}

#[test]
#[serial]
fn typed_provider_roundtrip_preserves_optional_native_fields() {
    let source = "{ models: { mode: 'merge', providers: {} } }";
    let expected = json!({
        "baseUrl": "https://api.example.test/v1",
        "apiKey": "test-key",
        "api": "openai-completions",
        "authHeader": true,
        "headers": {
            "X-Title": "Agent Party",
            "User-Agent": "custom-agent"
        },
        "models": [{
            "id": "model-id",
            "name": "Model name",
            "alias": "Short name",
            "contextWindow": 128000,
            "compat": {
                "maxTokensField": "max_completion_tokens",
                "supportsTools": true,
                "supportedReasoningEfforts": ["low", "high"]
            }
        }]
    });

    with_test_paths(source, |_| {
        let typed: OpenClawProviderConfig =
            serde_json::from_value(expected.clone()).expect("typed provider should parse");
        set_typed_provider("example", &typed).expect("provider should save");

        assert_eq!(get_provider("example").unwrap(), Some(expected.clone()));
        let loaded = get_typed_providers().unwrap();
        assert_eq!(
            serde_json::to_value(loaded.get("example").expect("provider should load")).unwrap(),
            expected
        );
    });
}
