use super::credentials::{dotenv_value, resolve_usage_api_key_with};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::paths::data_dir;
use super::paths::{native_agent_dir, normalize_profile};
use super::yaml_edit::{edit_provider, parse, providers};
use super::*;
use serde_json::json;
use serde_json::Value;
use std::fs;
use std::path::Path;

fn provider() -> Value {
    json!({"baseUrl":"https://example.com/v1", "apiKey":"LITERAL_KEY", "api":"openai-completions", "models":[{"id":"model-a"}]})
}

#[test]
fn native_profile_and_config_root_resolution() {
    let home = tempfile::tempdir().expect("home");
    assert_eq!(normalize_profile(Some("").or(Some("work"))).unwrap(), None);
    assert_eq!(
        normalize_profile(Some("default").or(Some("work"))).unwrap(),
        None
    );
    assert_eq!(
        normalize_profile(None.or(Some("work"))).unwrap().as_deref(),
        Some("work")
    );
    assert_eq!(
        native_agent_dir(home.path(), Some(".custom"), None, None, None).unwrap(),
        home.path().join(".custom/agent")
    );
    assert_eq!(
        native_agent_dir(
            home.path(),
            Some(".custom"),
            Some("work"),
            None,
            Some(Path::new("ignored"))
        )
        .unwrap(),
        home.path().join(".custom/profiles/work/agent")
    );
    let inherited = home.path().join(".custom/profiles/work/agent");
    assert_eq!(
        native_agent_dir(
            home.path(),
            Some(".custom"),
            None,
            Some("work"),
            Some(&inherited)
        )
        .unwrap(),
        home.path().join(".custom/agent")
    );
    let custom = home.path().join("custom-agent");
    assert_eq!(
        native_agent_dir(
            home.path(),
            Some(".custom"),
            None,
            Some("work"),
            Some(&custom)
        )
        .unwrap(),
        custom
    );
    for invalid in ["../other", "UPPER", "con", "nul.txt", "trailing."] {
        assert!(normalize_profile(Some(invalid)).is_err(), "{invalid}");
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn xdg_data_root_follows_existing_profile_and_agent_override() {
    let home = tempfile::tempdir().expect("home");
    let xdg = tempfile::tempdir().expect("xdg");
    let default = home.path().join(".omp/agent");
    std::fs::create_dir_all(xdg.path().join("omp")).unwrap();
    assert_eq!(
        data_dir(&default, &default, None, Some(xdg.path())),
        xdg.path().join("omp")
    );
    let custom = home.path().join("custom-agent");
    assert_eq!(data_dir(&custom, &default, None, Some(xdg.path())), custom);
    let work = home.path().join(".omp/profiles/work/agent");
    assert_eq!(data_dir(&work, &work, Some("work"), Some(xdg.path())), work);
    std::fs::create_dir_all(xdg.path().join("omp/profiles/work")).unwrap();
    assert_eq!(
        data_dir(&work, &work, Some("work"), Some(xdg.path())),
        xdg.path().join("omp/profiles/work")
    );
}

#[test]
fn surgical_edits_preserve_every_untouched_byte() {
    let before = "# before\nother: 'quoted' # keep\nproviders: # catalog\n    first:\n        baseUrl: https://first.example\n\n    # comment for target\n    target:\n        apiKey: old # replaced\n\n    # comment for last\n    last:\n        headers: {X-Test: 'verbatim'}\n\n# after\nother2: [1, 2]\n";
    let replacement = provider();
    let after = edit_provider(before, "target", Some(&replacement)).unwrap();
    let prefix = before.split("    target:").next().unwrap();
    let suffix = &before[before.find("\n    # comment for last").unwrap()..];
    assert!(after.starts_with(prefix));
    assert!(after.ends_with(suffix));
    assert_eq!(
        providers(&parse(&after).unwrap()).unwrap()["target"],
        replacement
    );
    let removed = edit_provider(&after, "target", None).unwrap();
    assert!(removed.starts_with(prefix) && removed.ends_with(suffix));
    let added = edit_provider(&removed, "new", Some(&provider())).unwrap();
    assert!(added.starts_with(prefix));
    assert!(added.ends_with("# after\nother2: [1, 2]\n"));
}

#[test]
fn refuses_unsafe_yaml_without_reemitting_it() {
    for text in [
        "providers: {p: {apiKey: key}}\n",
        "providers:\n  p: &anchor\n    apiKey: key\n",
        "providers:\n  p:\n    headers: *anchor\n",
        "providers:\n  p: !custom {apiKey: key}\n",
        "providers:\n  <<: {p: {apiKey: key}}\n",
        "providers:\n  p:\n    apiKey: key\n    <<: {headers: {}}\n",
        "providers:\n  p: {apiKey: a}\n  p: {apiKey: b}\n",
        "providers:\n  p:\n    apiKey: a\n    apiKey: b\n",
        "providers:\n\tp: {}\n",
        "[]\n",
        "providers: 42\n",
        "---\nproviders:\n...\n",
    ] {
        assert!(
            edit_provider(text, "p", Some(&provider())).is_err(),
            "{text}"
        );
    }
}

#[test]
fn edits_plain_scalars_that_contain_indicator_characters() {
    // Bun's YAML.stringify (omp's models.json migration) and serde_yaml both leave
    // these unquoted; they are text, not anchors, aliases or tags.
    let text = "providers:\n  other:\n    baseUrl: https://x.example/v1?a=1&b=2\n    models:\n      - id: m\n        name: Search & Fetch * x\n        note: Claude! a-b 'n # c *d\n        tip: 'it''s \"quoted: * text\"'\n        why: What?! a-!b\n        flag: -!important\n  p:\n    apiKey: old\n";
    let after = edit_provider(text, "p", Some(&provider())).unwrap();
    assert_eq!(providers(&parse(&after).unwrap()).unwrap()["p"], provider());

    let mut named = provider();
    named["models"][0]["name"] = json!("Search & Fetch * x ! What?! a-!b");
    let once = edit_provider("", "p", Some(&named)).unwrap();
    let twice = edit_provider(&once, "p", Some(&provider())).unwrap();
    assert_eq!(providers(&parse(&twice).unwrap()).unwrap()["p"], provider());

    for text in [
        "providers:\n  p:\n    apiKey: a\n    headers: [*anchor]\n",
        "providers:\n  p:\n    models:\n      - &m {id: a}\n",
        "providers:\n  p:\n    apiKey: key\n    compat: {a: !!str b}\n",
        "providers:\n  p:\n    apiKey: key\n    headers: {'a'' \"x:\"': &a hello}\n",
        "providers:\n  p:\n    apiKey: key\n    headers: {X: -'abc, Y: &a b}\n",
        "providers:\n  p:\n    models:\n      - - *anchor\n",
    ] {
        assert!(
            edit_provider(text, "p", Some(&provider())).is_err(),
            "{text}"
        );
    }
}

#[test]
fn handles_empty_null_and_last_removal_without_invalid_native_null() {
    for text in [
        "",
        "# keep\n",
        "providers:\n",
        "providers: null # keep\n",
        "providers: ~\n",
    ] {
        let added = edit_provider(text, "p", Some(&provider())).unwrap();
        assert_eq!(providers(&parse(&added).unwrap()).unwrap().len(), 1);
        let removed = edit_provider(&added, "p", None).unwrap();
        assert!(
            parse(&removed).unwrap()["providers"].is_mapping(),
            "{removed}"
        );
        assert!(edit_provider(&removed, "p", Some(&provider())).is_ok());
    }
}

#[test]
fn validates_only_the_replacement_node() {
    for node in [
        json!({}),
        json!({"baseUrl":1}),
        json!({"apiKey":""}),
        json!({"apiKey":"k","api":"not-an-api"}),
        json!({"baseUrl":"url","models":[{"id":"x"}]}),
        json!({"apiKey":"k","models":{}}),
        json!({"baseUrl":"url", "apiKey":"k", "models":[{"id":"x"}]}),
        json!({"apiKey":"k", "compat": []}),
        json!({"apiKey":"k", "compat": {"supportsStore":"yes"}}),
        json!({"headers":{"X":1}}),
    ] {
        assert!(validate_provider("p", &node).is_err(), "{node}");
    }
    for (key, value) in [
        ("headers", json!({"X": 1})),
        ("input", json!(["audio"])),
        ("contextWindow", json!("large")),
        ("maxTokens", json!(0)),
        ("cost", json!({"input": 1})),
        (
            "cost",
            json!({"input": "free", "output": 0, "cacheRead": 0, "cacheWrite": 0}),
        ),
        ("api", json!("future-api")),
        ("compat", json!({"supportsStore": "yes"})),
        ("id", json!("")),
    ] {
        let mut invalid = provider();
        invalid["models"][0][key] = value;
        assert!(validate_provider("p", &invalid).is_err(), "{key}");
    }
    assert!(validate_provider(
        "p",
        &json!({"baseUrl":"url", "discovery":{"type":"future"}})
    )
    .is_err());
    assert!(validate_provider("p", &provider()).is_ok());
    assert!(validate_provider("builtin", &json!({"baseUrl":"https://example.com"})).is_ok());
    let mut no_auth = provider();
    no_auth.as_object_mut().unwrap().remove("apiKey");
    no_auth["auth"] = json!("none");
    assert!(validate_provider("p", &no_auth).is_ok());
    no_auth["auth"] = json!("oauth");
    assert!(validate_provider("p", &no_auth).is_ok());
    let mut per_model_api = provider();
    let api = per_model_api
        .as_object_mut()
        .unwrap()
        .remove("api")
        .unwrap();
    per_model_api["models"][0]["api"] = api;
    assert!(validate_provider("p", &per_model_api).is_ok());
    let before = "providers:\n  bad: {models: [{id: x}]}\n  future: {api: future-api, kind: future-kind, discovery: {type: future}, thinking: {mode: future}}\n";
    let edited = edit_provider(before, "p", Some(&provider())).unwrap();
    assert!(edited.starts_with(before));
    let mut replacement = provider();
    replacement["apiKey"] = json!("next-key");
    assert!(edit_provider(&edited, "p", Some(&replacement))
        .unwrap()
        .starts_with(before));
    assert!(edit_provider(before, "bad", None).is_ok());
}

#[test]
fn revisions_size_limit_private_write_and_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("models.yml");
    fs::write(&path, "external").unwrap();
    assert!(write_and_commit(&path, Some(b"expected"), b"ours", || Ok(())).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"external");
    let result: Result<(), AppError> = write_and_commit(&path, Some(b"external"), b"ours", || {
        Err(AppError::Database("read only".into()))
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"external");
    fs::remove_file(&path).unwrap();
    let result: Result<(), AppError> = write_and_commit(&path, None, b"ours", || {
        Err(AppError::Database("read only".into()))
    });
    assert!(result.is_err() && !path.exists());
    write_and_commit(&path, None, b"ours", || Ok(())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    fs::write(&path, vec![b' '; MAX_FILE_BYTES as usize + 1]).unwrap();
    assert!(read_bytes(&path).is_err());
}

#[test]
fn panicking_commit_restores_ours_but_preserves_external_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("models.yml");
    for before in [None, Some(b"original".as_slice())] {
        if let Some(bytes) = before {
            fs::write(&path, bytes).unwrap();
        }
        assert!(std::panic::catch_unwind(|| {
            let _: Result<(), AppError> =
                write_and_commit(&path, before, b"ours", || panic!("commit interrupted"));
        })
        .is_err());
        assert_eq!(read_bytes(&path).unwrap().as_deref(), before);
    }
    assert!(std::panic::catch_unwind(|| {
        let _: Result<(), AppError> = write_and_commit(&path, Some(b"original"), b"ours", || {
            fs::write(&path, b"external edit").unwrap();
            panic!("commit interrupted");
        });
    })
    .is_err());
    assert_eq!(fs::read(&path).unwrap(), b"external edit");
}

#[test]
fn rejects_enum_and_discovery_values_omp_would_refuse() {
    // Each of these makes omp disable every custom provider in models.yml.
    for compat in [
        json!({"thinkingFormat": "deepseek"}),
        json!({"maxTokensField": "max_output_tokens"}),
        json!({"reasoningContentField": 1}),
        json!({"whenThinking": {"thinkingFormat": "deepseek"}}),
        json!({"reasoningEffortMap": {"high": 1}}),
    ] {
        let mut invalid = provider();
        invalid["models"][0]["compat"] = compat.clone();
        assert!(validate_provider("p", &invalid).is_err(), "{compat}");
    }
    for (key, value) in [
        ("auth", json!("bearer")),
        ("authHeader", json!("yes")),
        ("requestMetadata", json!({"team": 1})),
        ("remoteCompaction", json!({"enabled": "yes"})),
        ("remoteCompaction", json!({"unknownOption": true})),
        ("discovery", json!({"type": "ollama", "injectV1": false})),
        (
            "discovery",
            json!({"type": "openai-models-list", "injectV1": "no"}),
        ),
        ("discovery", json!({"type": "ollama", "timeoutMs": 0})),
        ("discovery", json!({})),
    ] {
        let mut invalid = provider();
        invalid[key] = value.clone();
        assert!(validate_provider("p", &invalid).is_err(), "{key}: {value}");
    }
    let mut valid = provider();
    valid["compat"] =
        json!({"thinkingFormat": "qwen", "whenThinking": {"maxTokensField": "max_tokens"}});
    valid["discovery"] = json!({"type": "openai-models-list", "injectV1": false, "timeoutMs": 500});
    valid["auth"] = json!("apiKey");
    valid["requestMetadata"] = json!({"team": "platform"});
    valid["remoteCompaction"] = json!({
        "enabled": true,
        "api": "openai-responses",
        "endpoint": "https://example.com/compact",
        "model": "compact-model",
        "v2StreamingEnabled": false,
        "v2Endpoint": "https://example.com/compact-v2",
        "streamingEndpoint": "https://example.com/stream"
    });
    valid["models"][0]["compat"] = json!({"reasoningEffortMap": {"high": "high", "none": null}});
    assert!(validate_provider("p", &valid).is_ok());
}

#[test]
#[serial_test::serial]
fn leaves_a_legacy_models_json_for_omp_to_migrate() {
    let _agent = test_support::TestAgentDir::new();
    let dir = get_omp_agent_dir().unwrap();
    fs::write(dir.join("models.json"), r#"{"providers":{}}"#).unwrap();
    let result = change_and_commit("p", Some(&provider()), Change::Insert, |_| Ok(()));
    assert!(matches!(result, Err(AppError::Config(key)) if key == "omp.errors.legacyModelsJson"));
    assert!(!dir.join("models.yml").exists());
    // Removing a provider that is not there writes nothing, so it still goes through.
    change_and_commit("p", None, Change::Remove, |_| Ok(())).unwrap();
    // Once omp has migrated, edits work as usual.
    fs::write(dir.join("models.yml"), "# migrated by omp\n").unwrap();
    change_and_commit("p", Some(&provider()), Change::Insert, |_| Ok(())).unwrap();
}

#[test]
fn usage_api_key_follows_omp_resolution() {
    let env = |name: &str| (name == "DS_KEY").then(|| "sk-env".to_string());
    let resolve = |value: &str| resolve_usage_api_key_with(value, env);
    assert_eq!(resolve("DS_KEY"), "sk-env");
    // Unset names fall back to the literal string, as in omp.
    assert_eq!(resolve("UNSET_NAME"), "UNSET_NAME");
    assert_eq!(resolve("sk-literal"), "sk-literal");
    // omp has no `$NAME` syntax; the value is a literal.
    assert_eq!(resolve("$DS_KEY"), "$DS_KEY");
    assert_eq!(resolve("!op read op://dev/key"), "");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".env");
    fs::write(
        &path,
        "# DS_KEY=commented\nexport DS_KEY=\"sk-first\"\nOTHER=x\nDS_KEY=sk-last # note\nQUOTED='a # b'\nEMPTY=\nINLINE=sk-good#comment\nCLEARED=sk-old\nCLEARED=\n",
    )
    .unwrap();
    assert_eq!(dotenv_value(&path, "DS_KEY").as_deref(), Some("sk-last"));
    assert_eq!(dotenv_value(&path, "QUOTED").as_deref(), Some("a # b"));
    assert_eq!(dotenv_value(&path, "EMPTY"), None);
    assert_eq!(dotenv_value(&path, "INLINE").as_deref(), Some("sk-good"));
    // A later empty assignment clears an earlier key in the same file.
    assert_eq!(dotenv_value(&path, "CLEARED"), None);
    assert_eq!(dotenv_value(&path, "MISSING"), None);
    assert_eq!(dotenv_value(&dir.path().join("none"), "DS_KEY"), None);
}

#[test]
#[serial_test::serial]
fn yaml_extension_follows_native_precedence() {
    let _agent = test_support::TestAgentDir::new();
    let dir = get_omp_agent_dir().unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("models.yaml"), "providers: {}\n").unwrap();
    assert_eq!(get_omp_models_path().unwrap(), dir.join("models.yaml"));
    fs::write(dir.join("models.yml"), "providers: {}\n").unwrap();
    assert_eq!(get_omp_models_path().unwrap(), dir.join("models.yml"));
}
