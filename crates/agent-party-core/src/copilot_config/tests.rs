use super::file_transaction::{transact, update_at};
use super::provider_edit::apply_provider;
use super::providers::{current_provider_in, providers_in};
use super::*;
use crate::error::AppError;
use serde_json::json;
use serial_test::serial;
use std::fs;
use std::path::Path;

fn card() -> Value {
    json!({
        "provider": {"type":"openai","wireApi":"completions","baseUrl":"https://api.example.test/v1","apiKey":"sk-fixture","headers":{"X-A":"1"}},
        "models": [
            {"id":"m1","name":"Model 1","maxContextWindowTokens":128000,"maxOutputTokens":8192},
            {"id":"m2"}
        ],
        "reasoningEffort": "high"
    })
}

fn foreign_document() -> Value {
    json!({
        "providers": [
            {"name":"foundry","type":"openai","baseUrl":"http://localhost:5272/v1"},
            {"name":"other","type":"anthropic","baseUrl":"https://other.test"}
        ],
        "models": [
            {"id":"phi","provider":"foundry"},
            {"id":"o1","provider":"other"}
        ],
        "futureTopLevel": {"keep": true}
    })
}

fn write(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}

#[test]
fn foreign_entries_with_unknown_fields_or_whole_float_limits_do_not_block_writes() {
    // Copilot 1.0.107 实测：未知字段、0、128000.0 都能启动；128000.5 起不来。
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let mut doc = foreign_document();
    doc["providers"][0]["futureField"] = json!({"x": 1});
    doc["models"][0]["futureModelField"] = json!(true);
    doc["models"][0]["maxContextWindowTokens"] = json!(0);
    doc["models"][1]["maxOutputTokens"] = json!(128000.0);
    write(&path, &doc);
    update_at(&path, None, "deepseek", Some(&card()), true).unwrap();
    let after = read_providers(&path).unwrap();
    assert_eq!(after["providers"][0]["futureField"], json!({"x": 1}));

    doc["models"][1]["maxOutputTokens"] = json!(128000.5);
    write(&path, &doc);
    assert!(update_at(&path, None, "deepseek", Some(&card()), true).is_err());
    assert_eq!(read_providers(&path).unwrap(), doc);
}

#[test]
fn reject_unusable_limits_and_system_messages_before_writing_a_card() {
    let mut settings = card();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let original = foreign_document();
    write(&path, &original);
    for message in [
        json!({"mode":"unexpected"}),
        json!({"mode":"replace"}),
        json!({"mode":"replace","content":5}),
        json!({"mode":"append","sections":{}}),
        json!({"mode":"customize","sections":{"identity":{"action":"transform"}}}),
    ] {
        settings["models"][0]["systemMessage"] = message;
        assert!(update_at(&path, None, "mine", Some(&settings), true).is_err());
        assert_eq!(read_providers(&path).unwrap(), original);
    }
    for message in [
        json!({}),
        json!({"mode":"replace","content":""}),
        json!({"mode":"customize","sections":{"identity":{"action":"prepend","content":"hello"}}}),
    ] {
        settings["models"][0]["systemMessage"] = message;
        validate_provider("mine", &settings).unwrap();
    }
    settings["models"][0]["maxOutputTokens"] = json!(262144);
    settings["models"][0]["maxContextWindowTokens"] = json!(262144);
    assert!(validate_provider("mine", &settings).is_err());
}

#[test]
fn control_characters_in_card_strings_are_rejected() {
    let mut model = card();
    model["models"][0]["id"] = json!("m1\r\ncalc");
    assert!(validate_provider("x", &model).is_err());
    let mut header = card();
    header["provider"]["headers"] = json!({"X-A": "1\nX-B: 2"});
    assert!(validate_provider("x", &header).is_err());
    let mut key = card();
    key["provider"]["apiKey"] = json!("sk\u{0007}");
    assert!(validate_provider("x", &key).is_err());
}

#[test]
fn a_change_made_between_read_and_write_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    write(&path, &foreign_document());
    let mut changed = foreign_document();
    changed["providers"][0]["baseUrl"] = json!("http://localhost:9999/v1");
    let error = transact(
        &path,
        |before| {
            // 模拟 Copilot 在 Agent Party 读完之后写了文件
            write(&path, &changed);
            apply_provider(before, "deepseek", Some(&card()), true).map(Some)
        },
        || Ok(()),
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("providers.json") || matches!(error, AppError::Localized { .. })
    );
    assert_eq!(read_providers(&path).unwrap(), changed);
}

#[test]
fn a_failed_commit_rolls_back_only_while_the_file_is_still_ours() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    write(&path, &foreign_document());
    let original = fs::read(&path).unwrap();
    let result: Result<(), AppError> = transact(
        &path,
        |before| apply_provider(before, "deepseek", Some(&card()), true).map(Some),
        || Err(AppError::Message("db failed".into())),
    );
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), original);

    let mut changed = foreign_document();
    changed["models"][0]["name"] = json!("Phi (edited by Copilot)");
    let result: Result<(), AppError> = transact(
        &path,
        |before| apply_provider(before, "deepseek", Some(&card()), true).map(Some),
        || {
            write(&path, &changed);
            Err(AppError::Message("db failed".into()))
        },
    );
    assert!(result.is_err());
    assert_eq!(read_providers(&path).unwrap(), changed);
}

#[test]
fn panicking_commit_restores_ours_but_preserves_external_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    write(&path, &foreign_document());
    let original = fs::read(&path).unwrap();
    for external_edit in [false, true] {
        let caught = std::panic::catch_unwind(|| {
            let _: Result<(), AppError> = transact(
                &path,
                |before| apply_provider(before, "deepseek", Some(&card()), true).map(Some),
                || {
                    if external_edit {
                        fs::write(&path, b"external edit").unwrap();
                    }
                    panic!("commit interrupted");
                },
            );
        });
        assert!(caught.is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            if external_edit {
                b"external edit".to_vec()
            } else {
                original.clone()
            }
        );
    }
}

#[cfg(unix)]
#[test]
fn a_failed_first_write_through_a_dangling_symlink_removes_the_target_and_keeps_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let target = dir.path().join("dotfiles").join("providers.json");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let result: Result<(), AppError> = transact(
        &path,
        |before| apply_provider(before, "deepseek", Some(&card()), true).map(Some),
        || Err(AppError::Message("db failed".into())),
    );
    assert!(result.is_err());
    assert!(!target.exists());
    assert!(fs::symlink_metadata(&path)
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn adding_appends_only_this_card_and_keeps_everything_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    write(&path, &foreign_document());
    update_at(&path, None, "deepseek", Some(&card()), true).unwrap();
    let after = read_providers(&path).unwrap();
    let names: Vec<_> = after["providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["foundry", "other", "deepseek"]);
    assert_eq!(after["futureTopLevel"], json!({"keep": true}));
    // reasoningEffort 不进文件；name / provider 由卡片 id 补上。
    assert!(!serde_json::to_string(&after)
        .unwrap()
        .contains("reasoningEffort"));
    assert_eq!(after["providers"][2]["apiKey"], "sk-fixture");
    let models = after["models"].as_array().unwrap();
    assert_eq!(models.len(), 4);
    assert_eq!(
        models[2],
        json!({"id":"m1","provider":"deepseek","name":"Model 1","maxContextWindowTokens":128000,"maxOutputTokens":8192,"maxPromptTokens":119808})
    );
    assert_eq!(models[3], json!({"id":"m2","provider":"deepseek"}));
    // 读回是卡片形状
    let back = &providers_in(&after)["deepseek"];
    assert_eq!(back["provider"]["baseUrl"], "https://api.example.test/v1");
    assert!(back["provider"].get("name").is_none());
    assert_eq!(back["models"][1], json!({"id":"m2"}));
    // 新建同名拒绝
    assert!(update_at(&path, None, "deepseek", Some(&card()), true).is_err());
}

#[test]
fn missing_prompt_limit_is_derived_from_window_and_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let mut settings = card();
    settings["models"] = json!([
        {"id":"a","maxContextWindowTokens":1048576,"maxOutputTokens":393216},
        {"id":"b","maxContextWindowTokens":1000000,"maxOutputTokens":384000,"maxPromptTokens":500000},
        {"id":"c","maxContextWindowTokens":1000000},
        {"id":"d","maxOutputTokens":8192}
    ]);
    update_at(&path, None, "deepseek", Some(&settings), true).unwrap();
    let after = read_providers(&path).unwrap();
    let models = after["models"].as_array().unwrap();
    // 只给窗口和最大输出：补成窗口减输出。
    assert_eq!(models[0]["maxPromptTokens"], json!(655360));
    // 用户自己写了的不动。
    assert_eq!(models[1]["maxPromptTokens"], json!(500000));
    // 缺最大输出或缺窗口：不补。
    assert!(models[2].get("maxPromptTokens").is_none());
    assert!(models[3].get("maxPromptTokens").is_none());
    // 读回卡片形状：补出来的默认值去掉，用户自己写的保留。
    let back = &providers_in(&after)["deepseek"];
    assert!(back["models"][0].get("maxPromptTokens").is_none());
    assert_eq!(back["models"][1]["maxPromptTokens"], json!(500000));
}

#[test]
fn supported_provider_and_model_fields_round_trip_through_the_native_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let mut settings = card();
    settings["provider"]["wireApi"] = json!("responses");
    settings["provider"]["transport"] = json!("websockets");
    settings["provider"]["modelProvider"] = json!("relay-openai");
    settings["models"][0]["capabilities"] = json!({
        "supportsReasoning": true,
        "input": ["text", "image"]
    });
    settings["models"][0]["systemMessage"] = json!({
        "mode": "customize",
        "sections": {
            "identity": {"action": "prepend", "content": "You are a coding assistant."},
            "tools": {"action": "remove"}
        }
    });

    update_at(&path, None, "deepseek", Some(&settings), true).unwrap();
    let document = read_providers(&path).unwrap();
    let provider = &document["providers"][0];
    assert_eq!(provider["transport"], "websockets");
    assert_eq!(provider["modelProvider"], "relay-openai");
    assert_eq!(
        document["models"][0]["capabilities"]["supportsReasoning"],
        true
    );
    assert_eq!(
        document["models"][0]["systemMessage"]["sections"]["identity"]["action"],
        "prepend"
    );

    let round_trip = providers_in(&document);
    assert_eq!(
        round_trip["deepseek"]["provider"]["transport"],
        "websockets"
    );
    assert_eq!(
        round_trip["deepseek"]["provider"]["modelProvider"],
        "relay-openai"
    );
    assert_eq!(
        round_trip["deepseek"]["models"][0]["capabilities"]["input"],
        json!(["text", "image"])
    );
    assert_eq!(
        round_trip["deepseek"]["models"][0]["systemMessage"]["sections"]["tools"]["action"],
        "remove"
    );
}

#[test]
fn supported_native_fields_keep_their_strict_validation_shapes() {
    let mut settings = card();
    settings["provider"]["wireApi"] = json!("responses");
    settings["provider"]["transport"] = json!("websockets");
    settings["provider"]["modelProvider"] = json!("relay-openai");
    settings["models"][0]["capabilities"] = json!({"supportsReasoning": true});
    settings["models"][0]["systemMessage"] = json!({
        "mode": "replace",
        "content": "Use this system message."
    });
    assert!(validate_provider("mine", &settings).is_ok());

    settings["provider"]["transport"] = json!("grpc");
    assert!(validate_provider("mine", &settings).is_err());
    settings["provider"]["transport"] = json!("websockets");
    settings["provider"]["wireApi"] = json!("completions");
    assert!(validate_provider("mine", &settings).is_err());

    settings["provider"]["wireApi"] = json!("responses");
    settings["models"][0]["capabilities"] = json!([]);
    assert!(validate_provider("mine", &settings).is_err());
    settings["models"][0]["capabilities"] = json!({});
    settings["models"][0]["systemMessage"] = json!({"mode": "replace"});
    assert!(validate_provider("mine", &settings).is_err());
    settings["models"][0]["systemMessage"] = json!({
        "mode": "append",
        "unknown": true
    });
    assert!(validate_provider("mine", &settings).is_err());
}

#[test]
fn updating_replaces_in_place_and_keeps_model_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    let mut document = foreign_document();
    document["providers"]
        .as_array_mut()
        .unwrap()
        .insert(1, json!({"name":"mine","baseUrl":"https://old.test"}));
    document["models"]
        .as_array_mut()
        .unwrap()
        .insert(1, json!({"id":"old","provider":"mine"}));
    write(&path, &document);
    update_at(&path, None, "mine", Some(&card()), false).unwrap();
    let after = read_providers(&path).unwrap();
    let names: Vec<_> = after["providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["foundry", "mine", "other"]);
    let models: Vec<_> = after["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            format!(
                "{}/{}",
                m["provider"].as_str().unwrap(),
                m["id"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(models, ["foundry/phi", "mine/m1", "mine/m2", "other/o1"]);
}

#[test]
fn removing_deletes_only_this_card() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    write(&path, &foreign_document());
    update_at(&path, None, "deepseek", Some(&card()), true).unwrap();
    update_at(&path, None, "deepseek", None, false).unwrap();
    assert_eq!(read_providers(&path).unwrap(), foreign_document());
    // 不在文件里时什么都不写
    update_at(&path, None, "missing", None, false).unwrap();
    assert_eq!(read_providers(&path).unwrap(), foreign_document());
}

#[test]
fn missing_file_is_created_with_private_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("providers.json");
    update_at(&path, None, "deepseek", Some(&card()), true).unwrap();
    let after = read_providers(&path).unwrap();
    assert_eq!(after["providers"][0]["name"], "deepseek");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn broken_or_invalid_documents_are_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    for text in [
        "{ not json",
        "// comment\n{}",
        "[]",
        r#"{"providers":{}}"#,
        r#"{"providers":[{"name":"a/b","baseUrl":"https://x.test"}]}"#,
        r#"{"providers":[{"name":"a","baseUrl":"https://x.test"},{"name":"a","baseUrl":"https://y.test"}]}"#,
        r#"{"models":[{"id":"m","provider":"a","maxOutputTokens":1.5}],"providers":[{"name":"a","baseUrl":"https://x.test"}]}"#,
        r#"{"providers":[{"name":"a","baseUrl":"https://x.test","transport":"websockets","wireApi":"completions"}]}"#,
        r#"{"models":[{"id":"m","provider":"ghost"}]}"#,
    ] {
        fs::write(&path, text).unwrap();
        assert!(
            update_at(&path, None, "deepseek", Some(&card()), true).is_err(),
            "{text}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn cards_that_copilot_would_reject_are_refused() {
    let ok = card();
    assert!(validate_provider("deepseek", &ok).is_ok());
    for id in ["", "a/b", "a b", "a\tb", &"x".repeat(65)] {
        assert!(validate_provider(id, &ok).is_err(), "{id:?}");
    }
    let mut no_models = card();
    no_models["models"] = json!([]);
    assert!(validate_provider("x", &no_models).is_err());
    let mut dup = card();
    dup["models"] = json!([{"id":"m"},{"id":"m"}]);
    assert!(validate_provider("x", &dup).is_err());
    let mut unknown = card();
    unknown["provider"]["region"] = json!("us");
    assert!(validate_provider("x", &unknown).is_err());
    let mut unknown_model = card();
    unknown_model["models"][0]["temperature"] = json!(1);
    assert!(validate_provider("x", &unknown_model).is_err());
    let mut ws = card();
    ws["provider"]["transport"] = json!("websockets");
    assert!(validate_provider("x", &ws).is_err());
    ws["provider"]["wireApi"] = json!("responses");
    assert!(validate_provider("x", &ws).is_ok());
    let mut bad_url = card();
    bad_url["provider"]["baseUrl"] = json!("ftp://x.test");
    assert!(validate_provider("x", &bad_url).is_err());
    let mut bad_effort = card();
    bad_effort["reasoningEffort"] = json!("turbo");
    assert!(validate_provider("x", &bad_effort).is_err());
    let mut bad_limit = card();
    bad_limit["models"][0]["maxOutputTokens"] = json!(8192.5);
    assert!(validate_provider("x", &bad_limit).is_err());
    // 官方卡
    assert!(validate_provider("default", &json!({"env":{}})).is_ok());
    assert!(validate_provider("default", &json!({"env":{"COPILOT_MODEL":"auto"}})).is_ok());
}

#[test]
fn the_default_provider_and_its_selected_model_cannot_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("providers.json");
    update_at(&path, None, "deepseek", Some(&card()), true).unwrap();
    let selected = Some("deepseek/m2");
    let error = update_at(&path, selected, "deepseek", None, false).unwrap_err();
    assert!(matches!(
        error,
        AppError::Localized {
            key: "copilot.provider.default_cannot_remove",
            ..
        }
    ));
    let mut fewer = card();
    fewer["models"] = json!([{"id":"m1"}]);
    let error = update_at(&path, selected, "deepseek", Some(&fewer), false).unwrap_err();
    assert!(matches!(
        error,
        AppError::Localized {
            key: "copilot.provider.default_model_cannot_drop",
            ..
        }
    ));
    // 选中的模型还在就可以改；选的是别家时随便移除
    let mut renamed = card();
    renamed["models"] = json!([{"id":"m2","name":"Two"}]);
    update_at(&path, selected, "deepseek", Some(&renamed), false).unwrap();
    update_at(&path, Some("other/x"), "deepseek", None, false).unwrap();
    assert_eq!(
        current_provider_in(Some("deepseek/m2"), &read_providers(&path).unwrap()),
        None
    );
}

#[test]
fn launch_clears_every_byok_variable_and_selects_the_card_model() {
    let launch = prepare_launch("deepseek", &card()).unwrap();
    assert!(launch.byok);
    assert_eq!(launch.model.as_deref(), Some("deepseek/m1"));
    assert_eq!(launch.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(launch.env.len(), BYOK_ENV_KEYS.len() + 1);
    assert!(launch.env.iter().all(|(_, value)| value.is_none()));
    assert!(launch.env.iter().any(|(key, _)| *key == MODEL_ENV));

    let official = prepare_launch(
        "default",
        &json!({"env":{"COPILOT_MODEL":"claude-sonnet-4.6"},"reasoningEffort":"none"}),
    )
    .unwrap();
    assert!(!official.byok);
    assert_eq!(official.model.as_deref(), Some("claude-sonnet-4.6"));
    assert_eq!(official.reasoning_effort.as_deref(), Some("none"));
    assert_eq!(official.env.len(), BYOK_ENV_KEYS.len());
    assert!(official.env.iter().all(|(_, value)| value.is_none()));
}

#[test]
fn only_settings_with_a_model_are_imported() {
    assert!(!has_managed_content(&json!({"env":{}})));
    assert!(has_managed_content(
        &json!({"env":{"COPILOT_MODEL":"gpt-5.6-terra"}})
    ));
}

#[test]
#[serial]
fn providers_config_variable_overrides_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let _home = test_support::CopilotHomeGuard::new(dir.path());
    assert_eq!(providers_path(), dir.path().join("providers.json"));
    let custom = dir.path().join("custom.json");
    std::env::set_var(PROVIDERS_CONFIG_ENV, &custom);
    assert_eq!(providers_path(), custom);
    save_and_commit("deepseek", Some(&card()), true, || Ok(())).unwrap();
    assert!(custom.exists());
    assert!(!dir.path().join("providers.json").exists());
    assert!(get_providers().unwrap().contains_key("deepseek"));
}

#[test]
#[serial]
fn failed_commit_restores_the_previous_file() {
    let dir = tempfile::tempdir().unwrap();
    let _home = test_support::CopilotHomeGuard::new(dir.path());
    let path = providers_path();
    write(&path, &foreign_document());
    let before = fs::read(&path).unwrap();
    let result: Result<(), AppError> = save_and_commit("deepseek", Some(&card()), true, || {
        Err(AppError::Message("db".into()))
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
#[serial]
fn current_provider_follows_the_selected_model() {
    let dir = tempfile::tempdir().unwrap();
    let _home = test_support::CopilotHomeGuard::new(dir.path());
    assert_eq!(current_provider().unwrap(), "");
    save_and_commit("deepseek", Some(&card()), true, || Ok(())).unwrap();
    fs::write(settings_path(), r#"{"model":"deepseek/m1"}"#).unwrap();
    assert_eq!(current_provider().unwrap(), "deepseek");
    // 官方模型的编辑器读回不把 BYOK 选择当成官方模型
    assert_eq!(read_live_settings().unwrap(), json!({"env":{}}));
    fs::write(settings_path(), r#"{"model":"ghost/m1"}"#).unwrap();
    assert_eq!(current_provider().unwrap(), "");
    fs::write(settings_path(), r#"{"model":"gpt-5-mini"}"#).unwrap();
    assert_eq!(current_provider().unwrap(), "");
    assert_eq!(
        read_live_settings().unwrap(),
        json!({"env":{"COPILOT_MODEL":"gpt-5-mini"}})
    );
    assert!(save_and_commit("deepseek", None, false, || Ok(())).is_ok());
}
