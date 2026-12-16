use super::credentials::credential_document;
use super::file_transaction::{edit_files_and_commit, edit_path_and_commit, FileLock};
use super::initialization::initialize_profiles_and_commit;
use super::mcp::{existing_mcp_entry, mcp_entries_from, sync_mcp_file_and_commit};
use super::provider_sync::{save_paths_and_commit, update_provider};
use super::providers::{get_providers_from, native_provider, provider_entry};
use super::yaml_patch::{replace_entry, INVALID_PROFILE_YAML};
use super::*;
use indexmap::IndexMap;
use serde_json::json;
use serde_json::Value;
use serde_yaml::Value as Yaml;

// @deepseek-ai/dsh-app-boot@0.2.1-rc.2 PROFILE_PATCH_TEMPLATE.
const FACTORY_PROFILE: &str = "# Your patch layer for this dsh profile, applied after every bundle layer:\n# a top-level YAML array of loader patch entries (id-targeted config\n# overrides, disables, and insert lists; `!!js` expressions allowed).\n[]\n";

fn editor_config() -> Value {
    json!({"name":"Gateway","api":"openai-responses","options":{"baseURL":"https://gateway.example/v1","apiKey":"test-value","headers":{"X-Client":"agent-party"}},"models":{"test-model":{"name":"Model","limit":{"context":100000,"output":1000},"modalities":{"input":["text","image"],"output":["text"]},"reasoningEfforts":{"off":null,"high":"high"},"compat":{"supportsStore":false}}}})
}

#[test]
fn provider_initializes_factory_profile_as_valid_block_yaml() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let credentials = temp.path().join(".credentials.yaml");
    fs::write(&path, FACTORY_PROFILE).unwrap();
    save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        Some(editor_config()),
        true,
        || Ok(()),
    )
    .unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.starts_with(FACTORY_PROFILE.trim_end_matches("[]\n")));
    assert_eq!(entries(&text).unwrap().len(), 1);
    assert_eq!(get_providers_from(&path, &credentials).unwrap().len(), 1);
    assert!(!text.lines().any(|line| line.trim() == "[]"));
}

#[test]
fn provider_write_names_the_profile_that_does_not_parse() {
    let temp = tempfile::tempdir().unwrap();
    let web = temp.path().join("web").join("cordis.patch.yml");
    let desktop = temp.path().join("desktop").join("cordis.patch.yml");
    let credentials = temp.path().join(".credentials.yaml");
    fs::create_dir_all(web.parent().unwrap()).unwrap();
    fs::create_dir_all(desktop.parent().unwrap()).unwrap();
    // A tool appended block entries after the factory `[]` instead of replacing it (#9297).
    let broken = format!("{FACTORY_PROFILE}\n- id: system-prompt\n  config: {{}}\n");
    fs::write(&web, &broken).unwrap();
    fs::write(&desktop, FACTORY_PROFILE).unwrap();
    let error = save_paths_and_commit(
        &[web.clone(), desktop.clone()],
        &credentials,
        "gateway",
        Some(editor_config()),
        true,
        || Ok(()),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains(INVALID_PROFILE_YAML), "{error}");
    assert!(error.contains(&web.display().to_string()), "{error}");
    assert_eq!(read_text(&web).unwrap(), broken);
    assert_eq!(read_text(&desktop).unwrap(), FACTORY_PROFILE);
    assert!(!credentials.exists());
}

#[test]
fn provider_input_keeps_only_modalities_llm_pi_ai_accepts() {
    let mut config = editor_config();
    config["models"]["test-model"]["modalities"]["input"] = json!(["text", "image", "pdf"]);
    config["models"]["pdf-only"] =
        json!({"name":"Pdf","modalities":{"input":["pdf"],"output":["text"]}});
    let (_, native) = native_provider("gateway", &config, "").unwrap();
    let models = native["models"].as_array().unwrap();
    let model = |id: &str| models.iter().find(|model| model["id"] == id).unwrap();
    assert_eq!(model("test-model")["input"], json!(["text", "image"]));
    assert!(model("pdf-only").get("input").is_none());
    assert!(model("pdf-only").get("modalities").is_none());
}

#[test]
fn provider_reasoning_efforts_normalizes_false_key_and_filters_unknown_entries() {
    let mut config = editor_config();
    config["models"]["false-alias"] = json!({
        "name": "False Alias",
        "reasoning": true,
        "reasoningEfforts": {
            "false": null,
            "low": "low",
            "medium": "medium",
            "max": "max",
            "turbo": "turbo",
            "high": 123
        }
    });
    config["models"]["explicit-off-wins"] = json!({
        "name": "Explicit Off",
        "reasoning": true,
        "reasoningEfforts": {
            "false": null,
            "off": "none",
            "low": "low"
        }
    });
    config["models"]["only-invalid-reasoning-on"] = json!({
        "name": "Only Invalid On",
        "reasoning": true,
        "reasoningEfforts": { "bogus": "x" }
    });
    config["models"]["only-invalid-no-flag"] = json!({
        "name": "Only Invalid",
        "reasoningEfforts": { "bogus": "x" }
    });
    config["models"]["disabled-efforts"] = json!({
        "name": "Disabled",
        "reasoningEfforts": false
    });

    let (_, native) = native_provider("gateway", &config, "").unwrap();
    let models = native["models"].as_array().unwrap();
    let model = |id: &str| models.iter().find(|model| model["id"] == id).unwrap();

    assert_eq!(
        model("false-alias")["reasoningEfforts"],
        json!({"off": null, "low": "low", "medium": "medium", "max": "max"})
    );
    assert_eq!(
        model("explicit-off-wins")["reasoningEfforts"],
        json!({"off": "none", "low": "low"})
    );
    assert_eq!(
        model("only-invalid-reasoning-on")["reasoningEfforts"],
        json!({"off": null, "low": "low", "medium": "medium", "high": "high"})
    );
    assert!(model("only-invalid-no-flag")
        .get("reasoningEfforts")
        .is_none());
    assert_eq!(model("disabled-efforts")["reasoningEfforts"], json!(false));
}

#[test]
fn get_providers_normalizes_yaml_boolean_false_reasoning_effort_key() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let credentials = temp.path().join(".credentials.yaml");
    fs::write(
        &path,
        "- id: llm-pi-ai\n  config:\n    providers:\n      volcengine:\n        api: openai-completions\n        baseURL: https://ark.example/v1\n        models:\n          - id: m1\n            name: Model 1\n            reasoningEfforts:\n              false: null\n              low: low\n              max: max\n              bogus: nope\n          - id: m2\n            name: Model 2\n            reasoningEfforts: false\n",
    )
    .unwrap();

    let providers = get_providers_from(&path, &credentials).unwrap();
    let m1 = &providers["volcengine"]["models"]["m1"];
    assert_eq!(m1["reasoning"], json!(true));
    assert_eq!(
        m1["reasoningEfforts"],
        json!({"off": null, "low": "low", "max": "max"})
    );
    let m2 = &providers["volcengine"]["models"]["m2"];
    assert_eq!(m2["reasoning"], json!(false));
    assert_eq!(m2["reasoningEfforts"], json!(false));
}

#[test]
fn mcp_initializes_factory_profile_as_valid_block_yaml() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    fs::write(&path, FACTORY_PROFILE).unwrap();
    sync_mcp_file_and_commit(
        &path,
        "test",
        Some(&json!({"type":"http","url":"https://example.com/mcp"})),
        || Ok(()),
    )
    .unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.starts_with(FACTORY_PROFILE.trim_end_matches("[]\n")));
    let entries = entries(&text).unwrap();
    assert_eq!(entries.len(), 1);
    // DSH only creates plugins from insert lists; id-only patches cannot
    // create a plugin absent from the bundle's existing entry list.
    let plugins = entries[0]["insert"].as_sequence().unwrap();
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0]["id"], "agent-party-mcp-test");
    assert_eq!(plugins[0]["name"], "@deepseek-ai/dsh-mcp-client");
    assert_eq!(plugins[0]["config"]["serverName"], "test");
    assert_eq!(plugins[0]["config"]["transport"], "streamable-http");
    assert_eq!(mcp_entries_from(&text).unwrap(), *plugins);
    assert!(!text.lines().any(|line| line.trim() == "[]"));
}

#[test]
fn removing_last_mcp_restores_an_empty_yaml_sequence() {
    for original in [FACTORY_PROFILE, ""] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cordis.patch.yml");
        fs::write(&path, original).unwrap();
        sync_mcp_file_and_commit(&path, "test", Some(&json!({"command":"node"})), || Ok(()))
            .unwrap();
        sync_mcp_file_and_commit(&path, "test", None, || Ok(())).unwrap();
        let text = read_text(&path).unwrap();
        let document: Yaml = serde_yaml::from_str(&text).unwrap();
        assert_eq!(document, Yaml::Sequence(vec![]));
        assert_eq!(
            text,
            if original.is_empty() {
                "[]\n"
            } else {
                original
            }
        );
    }
    assert_eq!(replace_entry("- id: last\n", "last", None).unwrap(), "[]\n");
}

#[test]
fn provider_credentials_allow_missing_or_null_refs_and_preserve_login_records() {
    for refs in ["", "refs: null\n"] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cordis.patch.yml");
        let credentials = temp.path().join(".credentials.yaml");
        let original =
            format!("version: 1\n{refs}records: {{owner: {{account: {{value: keep}}}}}}\n");
        fs::write(&credentials, &original).unwrap();
        let original_document: Yaml = serde_yaml::from_str(&original).unwrap();
        assert!(get_providers_from(&path, &credentials).unwrap().is_empty());
        // Existing providers also remain readable without a stored ref.
        fs::write(&path, "- id: llm-pi-ai\n  config:\n    providers:\n      native: {apiKeyEnv: AGENT_PARTY_DSH_TEST_MISSING_REF, models: []}\n").unwrap();
        assert_eq!(get_providers_from(&path, &credentials).unwrap().len(), 1);
        assert_eq!(read_text(&credentials).unwrap(), original);
        save_paths_and_commit(
            std::slice::from_ref(&path),
            &credentials,
            "gateway",
            Some(editor_config()),
            true,
            || Ok(()),
        )
        .unwrap();
        let saved = credential_document(&credentials).unwrap();
        assert_eq!(saved["records"], original_document["records"]);
        assert_eq!(saved["refs"]["AGENT_PARTY_DSH_GATEWAY"], "test-value");
        assert_eq!(
            get_providers_from(&path, &credentials).unwrap()["gateway"]["options"]["apiKey"],
            "test-value"
        );
    }
}

#[test]
fn provider_credentials_still_reject_invalid_refs_sections() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(".credentials.yaml");
    for refs in ["[]", "invalid", "123"] {
        fs::write(&path, format!("version: 1\nrefs: {refs}\n")).unwrap();
        assert!(credential_document(&path).is_err());
    }
}

#[test]
fn provider_round_trip_uses_private_credentials_and_preserves_extensions() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let credentials = temp.path().join(".credentials.yaml");
    let original = "# native plugin\n- id: other\n  name: my-plugin\n  config: {value: keep}\n";
    fs::write(&path, original).unwrap();
    fs::write(
        &credentials,
        "version: 1\nrefs: {OTHER_KEY: other}\nrecords: {owner: {account: {value: keep}}}\n",
    )
    .unwrap();
    save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        Some(editor_config()),
        true,
        || Ok(()),
    )
    .unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.starts_with(original));
    assert!(!text.contains("test-value"));
    let entry = provider_entry(&text).unwrap();
    let model = &entry["config"]["providers"]["gateway"]["models"][0];
    assert_eq!(model["contextWindow"], 100000);
    assert_eq!(model["input"][1], "image");
    assert_eq!(model["compat"]["supportsStore"], false);
    let imported = get_providers_from(&path, &credentials).unwrap();
    assert_eq!(imported["gateway"]["options"]["apiKey"], "test-value");
    let previous_credentials = fs::read(&credentials).unwrap();
    let mut edited = imported["gateway"].clone();
    edited["name"] = json!("Renamed");
    save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        Some(edited),
        false,
        || Ok(()),
    )
    .unwrap();
    assert_eq!(fs::read(&credentials).unwrap(), previous_credentials);
    assert_eq!(
        credential_document(&credentials).unwrap()["refs"]["OTHER_KEY"],
        "other"
    );
    save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        None,
        false,
        || Ok(()),
    )
    .unwrap();
    assert!(get_providers_from(&path, &credentials).unwrap().is_empty());
    assert_eq!(fs::read(&credentials).unwrap(), previous_credentials);
}

#[test]
fn provider_and_credentials_roll_back_together_on_failure() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let credentials = temp.path().join(".credentials.yaml");
    fs::write(&path, "- id: other\n").unwrap();
    let fail = || Err::<(), _>(AppError::Database("injected failure".into()));
    assert!(save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        Some(editor_config()),
        true,
        fail
    )
    .is_err());
    assert_eq!(read_text(&path).unwrap(), "- id: other\n");
    assert!(!credentials.exists());
    let _guard = FileLock::acquire(&path).unwrap();
    assert!(save_paths_and_commit(
        std::slice::from_ref(&path),
        &credentials,
        "gateway",
        Some(editor_config()),
        true,
        || Ok(())
    )
    .is_err());
    assert!(!credentials.exists());
}

#[test]
fn mcp_transport_changes_preserve_native_options_and_other_plugins() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    fs::write(&path,"# keep\n- id: other\n  config: {dynamic: !!js process.env.VALUE}\n- id: github\n  name: '@deepseek-ai/dsh-mcp-client'\n  disabled: true\n  config:\n    serverName: github\n    transport: stdio\n    command: node\n    toolCallTimeoutMs: 12345\n").unwrap();
    sync_mcp_file_and_commit(
        &path,
        "github",
        Some(&json!({"type":"http","url":"https://example.com/mcp"})),
        || Ok(()),
    )
    .unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.contains("dynamic: !!js process.env.VALUE"));
    let entry = entries(&text).unwrap().remove(1);
    assert_eq!(entry["config"]["toolCallTimeoutMs"], 12345);
    assert_eq!(entry["config"]["transport"], "streamable-http");
    assert!(entry["config"].get("command").is_none());
    assert!(entry.get("disabled").is_none());
    assert!(sync_mcp_file_and_commit(
        &path,
        "github",
        Some(&json!({"type":"sse","url":"https://example.com/sse"})),
        || Ok(())
    )
    .is_err());
    assert_eq!(read_text(&path).unwrap(), text);
}

#[test]
fn mcp_edits_and_removes_inserted_plugins_without_removing_siblings() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let untouched = "# keep\n- id: other\n  config: {dynamic: !!js process.env.VALUE}\n";
    let group = "- insert:\n  - id: github\n    name: '@deepseek-ai/dsh-mcp-client'\n    disabled: true\n    config: {serverName: github, transport: stdio, command: node, toolCallTimeoutMs: 12345}\n  - id: sibling\n    name: custom-plugin\n    config: {dynamic: other}\n";
    fs::write(&path, format!("{untouched}{group}")).unwrap();
    let sibling = entries(group).unwrap()[0]["insert"][1].clone();
    assert_eq!(mcp_entries_from(group).unwrap().len(), 1);
    sync_mcp_file_and_commit(
        &path,
        "github",
        Some(&json!({"type":"http","url":"https://example.com/mcp"})),
        || Ok(()),
    )
    .unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.starts_with(untouched));
    let entry = mcp_entries_from(&text).unwrap().remove(0);
    assert_eq!(entry["config"]["toolCallTimeoutMs"], 12345);
    assert_eq!(entry["config"]["transport"], "streamable-http");
    assert!(entry["config"].get("command").is_none());
    assert!(entry.get("disabled").is_none());
    sync_mcp_file_and_commit(&path, "github", None, || Ok(())).unwrap();
    let text = read_text(&path).unwrap();
    assert!(text.starts_with(untouched));
    assert!(mcp_entries_from(&text).unwrap().is_empty());
    assert_eq!(
        entries(&text).unwrap()[1]["insert"],
        Yaml::Sequence(vec![sibling])
    );
}

#[test]
fn mcp_edits_refuse_to_drop_tags_from_rewritten_entries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let spec = json!({"type":"stdio","command":"node"});
    // Editing or removing one plugin rewrites its whole insert group.
    let group = "- insert:\n  - id: github\n    name: '@deepseek-ai/dsh-mcp-client'\n    config: {serverName: github, transport: stdio, command: node}\n  - id: sibling\n    name: custom-plugin\n    config: {dynamic: !!js process.env.OTHER}\n";
    fs::write(&path, group).unwrap();
    for next in [Some(&spec), None] {
        assert!(sync_mcp_file_and_commit(&path, "github", next, || Ok(())).is_err());
        assert_eq!(read_text(&path).unwrap(), group);
    }
    // A tagged top-level entry can't be edited, but removing it rewrites nothing else.
    let own = "- id: agent-party-mcp-github\n  name: '@deepseek-ai/dsh-mcp-client'\n  config: {serverName: github, transport: stdio, command: node, env: {TOKEN: !!js process.env.TOKEN}}\n";
    fs::write(&path, own).unwrap();
    assert!(sync_mcp_file_and_commit(&path, "github", Some(&spec), || Ok(())).is_err());
    assert_eq!(read_text(&path).unwrap(), own);
    sync_mcp_file_and_commit(&path, "github", None, || Ok(())).unwrap();
    assert_eq!(read_text(&path).unwrap(), "[]\n");
}

#[test]
fn mcp_rejects_plugin_id_collisions_and_rolls_back_failed_commit() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    let original = "- id: agent-party-mcp-test\n  name: unrelated-plugin\n";
    fs::write(&path, original).unwrap();
    assert!(
        sync_mcp_file_and_commit(&path, "test", Some(&json!({"command":"node"})), || Ok(()))
            .is_err()
    );
    assert_eq!(read_text(&path).unwrap(), original);
    assert!(
        sync_mcp_file_and_commit(&path, "other", Some(&json!({"command":"node"})), || Err::<
            (),
            _,
        >(
            AppError::Database("injected".into())
        ))
        .is_err()
    );
    assert_eq!(read_text(&path).unwrap(), original);
}

#[test]
fn additive_profile_edit_preserves_other_plugins_and_providers() {
    let original = "# user comment\n- id: other\n  name: custom-plugin\n  config:\n    value: !!js process.env.USER_VALUE\n- id: llm-pi-ai\n  config:\n    retryPolicy: {mode: normal}\n    providers:\n      existing: {apiKeyEnv: EXISTING_KEY}\n";
    let next = update_provider(
        original,
        "new-provider",
        Some(json!({"api":"openai-responses","models":[{"id":"model"}]})),
        true,
    )
    .unwrap();
    assert!(next.starts_with(original.split("- id: llm-pi-ai").next().unwrap()));
    let entry = provider_entry(&next).unwrap();
    assert_eq!(entry["config"]["retryPolicy"]["mode"], "normal");
    assert_eq!(
        entry["config"]["providers"]["existing"]["apiKeyEnv"],
        "EXISTING_KEY"
    );
    assert!(update_provider(&next, "new-provider", Some(json!({})), true).is_err());
    let removed = update_provider(&next, "new-provider", None, false).unwrap();
    assert!(provider_entry(&removed).unwrap()["config"]["providers"]
        .get("new-provider")
        .is_none());
}

#[test]
fn provider_edits_refuse_to_reserialize_tags_and_anchors() {
    for native in [
        "      native: {apiKey: !!js process.env.NATIVE_KEY}\n",
        "      native: &shared {apiKeyEnv: NATIVE_KEY}\n      copy: *shared\n",
    ] {
        let original = format!("- id: llm-pi-ai\n  config:\n    providers:\n{native}");
        let error = update_provider(
            &original,
            "new-provider",
            Some(json!({"api":"openai-responses","models":[{"id":"model"}]})),
            true,
        )
        .unwrap_err();
        assert!(error.to_string().contains("YAML tags"));
    }
    // Tag-like text inside quotes and comments is plain data.
    let quoted = "- id: llm-pi-ai\n  config:\n    providers:\n      native: {name: '!!js not a tag', apiKeyEnv: KEY} # !!js note\n";
    let next = update_provider(quoted, "new-provider", Some(json!({"models":[]})), true).unwrap();
    assert_eq!(
        provider_entry(&next).unwrap()["config"]["providers"]["native"]["name"],
        "!!js not a tag"
    );
}

#[test]
fn malformed_yaml_and_duplicate_overrides_are_rejected() {
    for text in [
        "{broken",
        "providers: {}",
        "- id: llm-pi-ai\n- id: llm-pi-ai\n",
    ] {
        assert!(update_provider(text, "test", Some(json!({})), false).is_err());
    }
}

#[test]
fn profile_write_holds_native_lock_and_rolls_back_database_failure() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cordis.patch.yml");
    fs::write(&path, "# keep\n[]\n").unwrap();
    let result: Result<(), AppError> = edit_path_and_commit(
        &path,
        |_| Ok("- id: test\n".into()),
        || {
            assert!(path.with_extension("yml.lock").exists());
            Err(AppError::Database("injected failure".into()))
        },
    );
    assert!(result.is_err());
    assert_eq!(read_text(&path).unwrap(), "# keep\n[]\n");
    let guard = FileLock::acquire(&path).unwrap();
    assert!(edit_path_and_commit(&path, |_| Ok(String::new()), || Ok(())).is_err());
    drop(guard);
    assert!(!path.with_extension("yml.lock").exists());
}

#[test]
fn panicking_commit_restores_all_profiles_before_releasing_native_locks() {
    let temp = tempfile::tempdir().unwrap();
    let existing = temp.path().join("existing.yml");
    let fresh = temp.path().join("new.yml");
    fs::write(&existing, "# original\n[]\n").unwrap();
    assert!(std::panic::catch_unwind(|| {
        let _: Result<(), AppError> = edit_files_and_commit(
            &[existing.clone(), fresh.clone()],
            |_| Ok(vec!["- id: changed\n".into(), "- id: new\n".into()]),
            || {
                assert!(existing.with_extension("yml.lock").exists());
                assert!(fresh.with_extension("yml.lock").exists());
                panic!("commit interrupted");
            },
        );
    })
    .is_err());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "# original\n[]\n");
    assert!(!fresh.exists());
    assert!(!existing.with_extension("yml.lock").exists());
    assert!(!fresh.with_extension("yml.lock").exists());
    edit_path_and_commit(&existing, |_| Ok("[]\n".into()), || Ok(())).unwrap();
}

/// Points `DSH_HOME` at a temporary directory for one test and restores it afterwards.
struct DshHome {
    dir: tempfile::TempDir,
    previous: Option<std::ffi::OsString>,
}
impl DshHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("DSH_HOME");
        std::env::set_var("DSH_HOME", dir.path());
        Self { dir, previous }
    }
}
impl Drop for DshHome {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => std::env::set_var("DSH_HOME", value),
            None => std::env::remove_var("DSH_HOME"),
        }
    }
}

fn init_profiles(home: &Path, names: &[&str]) {
    for name in names {
        let path = home.join("profiles").join(name).join("cordis.patch.yml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, FACTORY_PROFILE).unwrap();
    }
}

fn profile_text(home: &Path, name: &str) -> Option<String> {
    fs::read_to_string(home.join("profiles").join(name).join("cordis.patch.yml")).ok()
}

/// Makes `link` an alias of the `target` directory. Returns false where the platform refuses
/// to create links (Windows without developer mode or elevation), so tests can skip.
fn link_dir(link: &Path, target: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        // A junction needs neither elevation nor developer mode, unlike a directory symlink.
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (link, target);
        false
    }
}

#[test]
#[serial_test::serial]
fn provider_writes_prepare_web_and_desktop_and_keep_optional_profiles_native_owned() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "headless"]);
    // sdk profiles are for embedding and stay native-owned
    init_profiles(root, &["sdk"]);

    set_provider("gateway", editor_config()).unwrap();
    for name in ["web", "desktop", "headless"] {
        assert!(profile_text(root, name)
            .unwrap()
            .contains("apiKeyEnv: AGENT_PARTY_DSH_GATEWAY"));
    }
    assert_eq!(profile_text(root, "sdk").unwrap(), FACTORY_PROFILE);
    assert!(root.join("profiles/desktop/cordis.patch.yml").exists());
    assert!(!root.join("profiles/acp").exists());
    assert!(provider_key_exists("gateway").unwrap());
    assert_eq!(
        get_providers().unwrap()["gateway"]["options"]["apiKey"],
        "test-value"
    );

    save_and_commit("gateway", None, false, || Ok(())).unwrap();
    for name in ["web", "desktop", "headless"] {
        assert!(!profile_text(root, name).unwrap().contains("gateway"));
    }
    assert!(root.join("profiles/desktop/cordis.patch.yml").exists());
}

/// `profiles/desktop` pointing at `profiles/web` is one file, not two: it must be locked and
/// written once instead of twice (#9100).
#[test]
#[serial_test::serial]
fn target_paths_dedupes_alias_profiles() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);
    if !link_dir(&root.join("profiles/desktop"), &root.join("profiles/web")) {
        return;
    }

    let paths = target_paths();
    assert_eq!(paths.len(), 1, "alias profile written twice: {paths:?}");
    assert_eq!(paths[0], profile_path("web"));
}

/// The end-to-end shape of the bug: with `desktop` aliasing `web`, every provider and MCP
/// write used to fail with a concurrency conflict, because the second `create_new` on the
/// same `<file>.lock` hit `AlreadyExists`.
#[test]
#[serial_test::serial]
fn provider_and_mcp_writes_succeed_when_desktop_aliases_web() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);
    if !link_dir(&root.join("profiles/desktop"), &root.join("profiles/web")) {
        return;
    }

    set_provider("gateway", editor_config()).unwrap();
    assert!(get_providers().unwrap().contains_key("gateway"));
    assert!(provider_key_exists("gateway").unwrap());

    let spec = json!({"command":"node","args":["fetch.js"]});
    sync_mcp_and_commit("fetch", Some(&spec), || Ok(())).unwrap();
    assert_eq!(mcp_entries().unwrap().len(), 1);

    // The single file really holds both, written once each.
    let text = profile_text(root, "web").unwrap();
    assert_eq!(
        text.matches("apiKeyEnv: AGENT_PARTY_DSH_GATEWAY").count(),
        1
    );
    assert_eq!(text.matches("serverName: fetch").count(), 1);
    assert!(!root.join("profiles/web/cordis.patch.yml.lock").exists());

    // Removal goes through the same path list.
    save_and_commit("gateway", None, false, || Ok(())).unwrap();
    assert!(!get_providers().unwrap().contains_key("gateway"));
}

/// Deduplication must not merge genuinely separate profiles.
#[test]
#[serial_test::serial]
fn target_paths_keeps_independent_profiles_apart() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "desktop", "headless"]);
    let paths = target_paths();
    assert_eq!(paths.len(), 3, "{paths:?}");
    assert_eq!(paths[0], profile_path("web"));
    assert_eq!(paths[1], profile_path("desktop"));
    assert_eq!(paths[2], profile_path("headless"));
}

#[test]
#[serial_test::serial]
fn display_source_prefers_web_then_desktop() {
    let home = DshHome::new();
    let root = home.dir.path();
    assert_eq!(config_path(), root.join("profiles/web/cordis.patch.yml"));
    init_profiles(root, &["headless"]);
    assert_eq!(
        config_path(),
        root.join("profiles/headless/cordis.patch.yml")
    );
    init_profiles(root, &["desktop"]);
    assert_eq!(
        config_path(),
        root.join("profiles/desktop/cordis.patch.yml")
    );
    init_profiles(root, &["web"]);
    assert_eq!(config_path(), root.join("profiles/web/cordis.patch.yml"));
}

#[test]
#[serial_test::serial]
fn newly_initialized_desktop_imports_managed_configuration_only_once() {
    use crate::app_config::{AppType, McpApps, McpServer};
    use crate::provider::{Provider, ProviderMeta};
    use crate::services::provider::{initialize_dsh_profiles, ProviderService};

    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);
    let web = profile_path("web");
    // Existing users only had Web when these rows were written.
    save_paths_and_commit(
        std::slice::from_ref(&web),
        &credentials_path(),
        "gateway",
        Some(editor_config()),
        true,
        || Ok(()),
    )
    .unwrap();
    let spec = json!({"command":"node","args":["fetch.js"]});
    sync_mcp_file_and_commit(&web, "fetch", Some(&spec), || Ok(())).unwrap();
    let before_web = read_text(&web)
        .unwrap()
        .replace("command: node", "command: native-node");
    fs::write(&web, &before_web).unwrap();
    let native_credentials = read_text(&credentials_path())
        .unwrap()
        .replace("test-value", "native-key");
    fs::write(credentials_path(), native_credentials).unwrap();
    let before_credentials = fs::read(credentials_path()).unwrap();
    let state = crate::store::AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    for (id, managed) in [("gateway", true), ("parked", false)] {
        let mut provider = Provider::with_id(id.into(), id.into(), editor_config(), None);
        provider.meta = Some(ProviderMeta {
            live_config_managed: Some(managed),
            ..Default::default()
        });
        state.db.save_provider(&AppType::Dsh, &provider).unwrap();
    }
    for (id, enabled) in [("fetch", true), ("disabled", false)] {
        state
            .db
            .save_mcp_server(&McpServer {
                id: id.into(),
                name: id.into(),
                server: spec.clone(),
                apps: McpApps {
                    dsh: enabled,
                    ..Default::default()
                },
                description: None,
                homepage: None,
                docs: None,
                tags: vec![],
            })
            .unwrap();
    }
    // First Desktop launch happens after the managed Web setup.
    init_profiles(root, &["desktop"]);
    let desktop = profile_path("desktop");
    let native = "- id: native-plugin\n  config: {value: !!js process.env.VALUE}\n";
    fs::write(&desktop, native).unwrap();
    let listed = ProviderService::list(&state, AppType::Dsh).unwrap();
    assert!(listed.contains_key("gateway"));
    let providers = get_providers_from(&desktop, &credentials_path()).unwrap();
    assert!(providers.contains_key("gateway"));
    assert_eq!(providers["gateway"]["options"]["apiKey"], "native-key");
    assert!(!providers.contains_key("parked"));
    let text = read_text(&desktop).unwrap();
    assert!(text.starts_with(native));
    assert_eq!(
        mcp_entries_from(&text).unwrap(),
        mcp_entries_from(&before_web).unwrap()
    );
    assert!(text.contains("native-node"));
    assert_eq!(read_text(&web).unwrap(), before_web);
    assert_eq!(fs::read(credentials_path()).unwrap(), before_credentials);

    // Even deleting every managed node natively must survive startup and page refresh.
    fs::write(&desktop, native).unwrap();
    initialize_dsh_profiles(&state).unwrap();
    ProviderService::list(&state, AppType::Dsh).unwrap();
    assert_eq!(read_text(&desktop).unwrap(), native);

    // Optional profiles that appear later receive the same one-time initialization.
    init_profiles(root, &["headless"]);
    initialize_dsh_profiles(&state).unwrap();
    assert!(
        get_providers_from(&profile_path("headless"), &credentials_path())
            .unwrap()
            .contains_key("gateway")
    );
    assert_eq!(read_text(&desktop).unwrap(), native);
    assert!(!profile_path("acp").exists());
}

fn seed_rows_with_one_unreadable_mcp(dsh_enabled: bool) -> crate::store::AppState {
    use crate::app_config::{AppType, McpApps, McpServer};
    use crate::provider::{Provider, ProviderMeta};

    let state = crate::store::AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let mut provider = Provider::with_id("gateway".into(), "gateway".into(), editor_config(), None);
    provider.meta = Some(ProviderMeta {
        live_config_managed: Some(true),
        ..Default::default()
    });
    state.db.save_provider(&AppType::Dsh, &provider).unwrap();
    for (id, dsh) in [("fetch", true), ("broken", dsh_enabled)] {
        state
            .db
            .save_mcp_server(&McpServer {
                id: id.into(),
                name: id.into(),
                server: json!({"command":"node","args":["fetch.js"]}),
                apps: McpApps {
                    dsh,
                    claude: true,
                    ..Default::default()
                },
                description: None,
                homepage: None,
                docs: None,
                tags: vec![],
            })
            .unwrap();
    }
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE mcp_servers SET server_config = '{\"command\":' WHERE id = 'broken'",
            [],
        )
        .unwrap();
    state
}

#[test]
#[serial_test::serial]
fn profile_initialization_ignores_an_unreadable_mcp_row_of_another_app() {
    use crate::services::provider::initialize_dsh_profiles;

    let home = DshHome::new();
    init_profiles(home.dir.path(), &["web"]);
    let state = seed_rows_with_one_unreadable_mcp(false);

    initialize_dsh_profiles(&state).expect("another app's bad row must not block DSH");

    let web = profile_path("web");
    assert!(get_providers_from(&web, &credentials_path())
        .unwrap()
        .contains_key("gateway"));
    let text = read_text(&web).unwrap();
    assert!(existing_mcp_entry(&text, "fetch").unwrap().is_some());
    assert!(existing_mcp_entry(&text, "broken").unwrap().is_none());
}

#[test]
#[serial_test::serial]
fn profile_initialization_defers_while_a_dsh_row_is_unreadable() {
    use crate::app_config::AppType;
    use crate::services::provider::initialize_dsh_profiles;

    let home = DshHome::new();
    init_profiles(home.dir.path(), &["web"]);
    let web = profile_path("web");
    let before = read_text(&web).unwrap();
    let state = seed_rows_with_one_unreadable_mcp(true);

    // Seeding is one-time: going ahead without the row would leave it out for good.
    assert!(initialize_dsh_profiles(&state).is_err());
    assert_eq!(read_text(&web).unwrap(), before);
    assert!(has_uninitialized_profiles().unwrap());

    // Once the bad row is gone, the deferred profile is seeded on the next attempt.
    state.db.delete_mcp_server("broken").unwrap();
    initialize_dsh_profiles(&state).unwrap();
    assert!(existing_mcp_entry(&read_text(&web).unwrap(), "fetch")
        .unwrap()
        .is_some());
    assert!(!has_uninitialized_profiles().unwrap());

    // With nothing waiting, a bad DSH row no longer fails later syncs.
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE provider_app_bindings SET app_config = '{\"providers\":' WHERE app_type = ?1 AND provider_id = 'gateway'",
            [AppType::Dsh.as_str()],
        )
        .unwrap();
    initialize_dsh_profiles(&state).expect("no profile is waiting");
}

#[test]
#[serial_test::serial]
fn profile_initialization_rolls_back_its_receipt_and_can_retry() {
    let _home = DshHome::new();
    let providers = IndexMap::from([("gateway".into(), editor_config())]);
    let servers = IndexMap::from([("fetch".into(), json!({"command":"node"}))]);
    let receipt = data_dir().join(".agent-party-profile-sync.json");
    let result = initialize_profiles_and_commit(&providers, &servers, || {
        Err::<(), _>(AppError::Database("injected".into()))
    });
    assert!(result.is_err());
    assert!(!receipt.exists());
    assert!(!credentials_path().exists());
    for name in ["web", "desktop"] {
        assert!(!profile_path(name).exists());
    }
    initialize_profiles(&providers, &servers).unwrap();
    for name in ["web", "desktop"] {
        assert!(get_providers_from(&profile_path(name), &credentials_path())
            .unwrap()
            .contains_key("gateway"));
        assert_eq!(
            mcp_entries_from(&read_text(&profile_path(name)).unwrap())
                .unwrap()
                .len(),
            1
        );
    }
    let _guard = FileLock::acquire(&profile_path("desktop")).unwrap();
    // A completed import needs no native writes or locks on subsequent startup.
    initialize_profiles(&providers, &servers).unwrap();
}

#[test]
#[serial_test::serial]
fn profile_initialization_is_not_blocked_by_a_home_level_provider_config() {
    let home = DshHome::new();
    let root = home.dir.path();
    fs::write(
        root.join("cordis.patch.yml"),
        "- id: llm-pi-ai\n  config:\n    providers: {}\n",
    )
    .unwrap();
    let providers = IndexMap::from([("gateway".into(), editor_config())]);
    initialize_profiles(&providers, &IndexMap::new()).unwrap();
    assert!(data_dir().join(".agent-party-profile-sync.json").exists());
    for name in ["web", "desktop"] {
        assert!(get_providers_from(&profile_path(name), &credentials_path())
            .unwrap()
            .contains_key("gateway"));
    }
}

#[test]
#[serial_test::serial]
fn multi_profile_provider_write_rolls_back_every_file() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "desktop"]);
    let credentials = root.join(".credentials.yaml");
    fs::write(&credentials, "version: 1\nrefs:\n  OTHER: kept\n").unwrap();
    let before = |name| profile_text(root, name).unwrap();
    let (web, desktop) = (before("web"), before("desktop"));

    // A failed database commit restores both profiles and the credentials.
    let failed: Result<(), AppError> =
        save_and_commit("gateway", Some(editor_config()), true, || {
            Err(AppError::Database("injected failure".into()))
        });
    assert!(failed.is_err());
    assert_eq!(profile_text(root, "web").unwrap(), web);
    assert_eq!(profile_text(root, "desktop").unwrap(), desktop);
    assert_eq!(
        fs::read_to_string(&credentials).unwrap(),
        "version: 1\nrefs:\n  OTHER: kept\n"
    );

    // An edit one profile refuses writes nothing anywhere.
    let tagged = "- id: llm-pi-ai\n  config:\n    providers:\n      native: !!js \"x\"\n";
    fs::write(root.join("profiles/desktop/cordis.patch.yml"), tagged).unwrap();
    assert!(set_provider("gateway", editor_config()).is_err());
    assert_eq!(profile_text(root, "web").unwrap(), web);
    assert_eq!(profile_text(root, "desktop").unwrap(), tagged);
    assert!(!fs::read_to_string(&credentials)
        .unwrap()
        .contains("AGENT_PARTY_DSH_GATEWAY"));
    assert!(!root.join("profiles/web/cordis.patch.yml.lock").exists());
    assert!(!root.join(".credentials.yaml.lock").exists());
}

#[test]
#[serial_test::serial]
fn home_patch_llm_pi_ai_config_blocks_provider_writes() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);
    fs::write(
        root.join("cordis.patch.yml"),
        "- id: other\n  config: {}\n- id: llm-pi-ai\n  disabled: false\n",
    )
    .unwrap();
    set_provider("gateway", editor_config()).unwrap();
    let written = profile_text(root, "web").unwrap();

    fs::write(
        root.join("cordis.patch.yml"),
        "- id: llm-pi-ai\n  config:\n    providers: {}\n",
    )
    .unwrap();
    let error = set_provider("gateway", editor_config()).unwrap_err();
    assert!(error.to_string().contains("cordis.patch.yml"), "{error}");
    assert_eq!(profile_text(root, "web").unwrap(), written);
    save_and_commit("gateway", None, false, || Ok(())).unwrap();
    assert!(get_providers().unwrap().is_empty());
}

#[test]
#[serial_test::serial]
fn mcp_is_written_to_every_initialized_profile_and_rolls_back_together() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "acp"]);
    let spec = json!({"type":"stdio","command":"node","args":["server.js"]});

    sync_mcp_and_commit("memory", Some(&spec), || Ok(())).unwrap();
    for name in ["web", "desktop", "acp"] {
        assert_eq!(
            mcp_entries_from(&profile_text(root, name).unwrap())
                .unwrap()
                .len(),
            1
        );
    }
    assert!(root.join("profiles/desktop/cordis.patch.yml").exists());
    assert_eq!(mcp_entries().unwrap().len(), 1);

    let (web, acp) = (
        profile_text(root, "web").unwrap(),
        profile_text(root, "acp").unwrap(),
    );
    let failed: Result<(), AppError> = sync_mcp_and_commit("memory", None, || {
        Err(AppError::Database("injected failure".into()))
    });
    assert!(failed.is_err());
    assert_eq!(profile_text(root, "web").unwrap(), web);
    assert_eq!(profile_text(root, "acp").unwrap(), acp);

    sync_mcp_and_commit("memory", None, || Ok(())).unwrap();
    assert!(mcp_entries().unwrap().is_empty());
}

/// 用户在 DSH 原生界面里加的一条供应商：只写进 headless 的 profile。
const NATIVE_HEADLESS_PROVIDER: &str = "---\n- id: llm-pi-ai\n  config:\n    providers:\n      native-headless:\n        displayName: Native Headless Route\n        api: openai-completions\n        baseURL: https://native-headless.example/v1\n        apiKeyEnv: NATIVE_HEADLESS_KEY\n        models:\n          - id: native-model\n            contextWindow: 128000\n";

/// 只写进某个 profile 的供应商也要出现在列表里：否则列表看不到它、`provider_key_exists`
/// 又把它算成已占用，用户既加不进去也找不到，无法自救。
#[test]
#[serial_test::serial]
fn providers_that_only_exist_in_another_profile_are_listed() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "headless"]);
    fs::write(
        root.join("profiles/headless/cordis.patch.yml"),
        NATIVE_HEADLESS_PROVIDER,
    )
    .unwrap();

    let listed = get_providers().unwrap();
    assert!(
        listed.contains_key("native-headless"),
        "headless 里的供应商应当出现在列表里: {:?}",
        listed.keys().collect::<Vec<_>>()
    );
    // 列表与 key 占用检查给出同一个结论
    assert!(provider_key_exists("native-headless").unwrap());
    assert_eq!(
        listed["native-headless"]["options"]["baseURL"],
        "https://native-headless.example/v1"
    );

    // 权威 profile（web）里的供应商仍然优先显示
    set_provider("gateway", editor_config()).unwrap();
    let listed = get_providers().unwrap();
    assert!(listed.contains_key("gateway") && listed.contains_key("native-headless"));
    assert_eq!(
        listed["gateway"]["options"]["baseURL"],
        "https://gateway.example/v1"
    );
}

/// 同名节点在别的 profile 里被原生改过时，改写会把那份修改静默抹掉：宁可拒绝并指名。
#[test]
#[serial_test::serial]
fn editing_a_provider_is_refused_when_another_profile_differs() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "desktop"]);
    set_provider("gateway", editor_config()).unwrap();

    // 用户在 DSH Desktop 原生界面里把这个 key 的 endpoint 改成了别处
    let desktop_path = root.join("profiles/desktop/cordis.patch.yml");
    let edited = profile_text(root, "desktop")
        .unwrap()
        .replace("https://gateway.example/v1", "https://desktop.example/v1");
    fs::write(&desktop_path, &edited).unwrap();
    let web_before = profile_text(root, "web").unwrap();

    let mut renamed = editor_config();
    renamed["name"] = json!("Renamed");
    let error = set_provider("gateway", renamed).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("desktop"), "{message}");
    assert!(message.contains("gateway"), "{message}");
    // 一个字节都没写
    assert_eq!(profile_text(root, "desktop").unwrap(), edited);
    assert_eq!(profile_text(root, "web").unwrap(), web_before);
    assert!(!root.join("profiles/web/cordis.patch.yml.lock").exists());

    // 删除同理：不能把 diverged 的那份一起删掉
    let error = save_and_commit("gateway", None, false, || Ok(())).unwrap_err();
    assert!(error.to_string().contains("desktop"));
    assert_eq!(profile_text(root, "desktop").unwrap(), edited);

    // 把两边改回一致后照常可写
    fs::write(&desktop_path, &web_before).unwrap();
    set_provider("gateway", editor_config()).unwrap();
}

/// 添加时若 key 已被别的 profile 占用，报错要指名是哪个 profile。
#[test]
#[serial_test::serial]
fn adding_a_key_that_another_profile_uses_names_that_profile() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "headless"]);
    fs::write(
        root.join("profiles/headless/cordis.patch.yml"),
        NATIVE_HEADLESS_PROVIDER,
    )
    .unwrap();
    let before = profile_text(root, "headless").unwrap();

    let mut config = editor_config();
    config["name"] = json!("Native Headless");
    let error = save_and_commit("native-headless", Some(config), true, || Ok(())).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("headless"), "{message}");
    assert_eq!(profile_text(root, "headless").unwrap(), before);
}

fn credentials_rows(text: &str) -> Vec<Yaml> {
    entries(text)
        .unwrap()
        .into_iter()
        .filter(|entry| entry["id"].as_str() == Some("credentials"))
        .collect()
}

/// DSH 自带的 headless 关掉了凭据存储，只从环境变量取 Key：存在 .credentials.yaml 里的
/// Key 在那里找不到。写进 headless 时补上 DSH 文档给的恢复行，其余 profile 不动。
#[test]
#[serial_test::serial]
fn headless_gets_the_credentials_store_back_for_stored_keys() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "headless", "acp"]);
    set_provider("gateway", editor_config()).unwrap();

    let headless = profile_text(root, "headless").unwrap();
    let rows = credentials_rows(&headless);
    assert_eq!(rows.len(), 1, "{headless}");
    assert_eq!(rows[0]["disabled"], Yaml::Bool(false));
    for name in ["web", "acp"] {
        assert!(credentials_rows(&profile_text(root, name).unwrap()).is_empty());
    }

    // 再改一次 Key 不会重复加行
    let mut rotated = editor_config();
    rotated["options"]["apiKey"] = json!("rotated");
    set_provider("gateway", rotated).unwrap();
    assert_eq!(
        credentials_rows(&profile_text(root, "headless").unwrap()).len(),
        1
    );
}

/// 用户自己在 headless 里写了 credentials 行（哪怕是显式禁用），就按他的来。
#[test]
#[serial_test::serial]
fn headless_keeps_an_explicit_credentials_choice() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);
    let explicit = "- id: credentials\n  disabled: true\n";
    let path = root.join("profiles/headless/cordis.patch.yml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, explicit).unwrap();

    set_provider("gateway", editor_config()).unwrap();
    let headless = profile_text(root, "headless").unwrap();
    assert!(headless.starts_with(explicit), "{headless}");
    let rows = credentials_rows(&headless);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["disabled"], Yaml::Bool(true));
}

/// Key 走原生环境变量引用、没存进 .credentials.yaml 时，headless 本来就能取到，不加行。
#[test]
#[serial_test::serial]
fn headless_is_untouched_for_providers_without_a_stored_key() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "headless"]);
    let mut env_backed = editor_config();
    env_backed["options"]
        .as_object_mut()
        .unwrap()
        .remove("apiKey");
    env_backed["apiKeyEnv"] = json!("AGENT_PARTY_TEST_ENV_ONLY_KEY");
    set_provider("local", env_backed).unwrap();
    assert!(credentials_rows(&profile_text(root, "headless").unwrap()).is_empty());
}

/// 首次见到 headless 时补写的供应商同样带上恢复行。
#[test]
#[serial_test::serial]
fn seeding_a_new_headless_profile_restores_the_credentials_store() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["headless"]);
    let providers = IndexMap::from([("gateway".into(), editor_config())]);
    initialize_profiles(&providers, &IndexMap::new()).unwrap();
    assert_eq!(
        credentials_rows(&profile_text(root, "headless").unwrap()).len(),
        1
    );
    assert!(credentials_rows(&profile_text(root, "web").unwrap()).is_empty());
}

/// MCP 同款：别的 profile 里的同名服务器内容不同就拒绝改写。
#[test]
#[serial_test::serial]
fn mcp_edit_is_refused_when_another_profile_differs() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "desktop"]);
    let spec = json!({"type":"stdio","command":"node","args":["server.js"]});
    sync_mcp_and_commit("memory", Some(&spec), || Ok(())).unwrap();

    let desktop_path = root.join("profiles/desktop/cordis.patch.yml");
    let edited = profile_text(root, "desktop")
        .unwrap()
        .replace("command: node", "command: python3");
    fs::write(&desktop_path, &edited).unwrap();

    let error = sync_mcp_and_commit("memory", Some(&spec), || Ok(())).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("desktop"), "{message}");
    assert_eq!(profile_text(root, "desktop").unwrap(), edited);
}

#[test]
#[serial_test::serial]
fn mcp_missing_from_web_can_be_edited_and_removed() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["desktop"]);
    let desktop = profile_path("desktop");
    fs::write(&desktop, "- insert:\n  - id: native-fetch\n    name: '@deepseek-ai/dsh-mcp-client'\n    config: {serverName: fetch, transport: stdio, command: node, args: [old.js], toolCallTimeoutMs: 12345}\n").unwrap();
    init_profiles(root, &["web"]);

    let updated = json!({"command":"node","args":["new.js"]});
    sync_mcp_and_commit("fetch", Some(&updated), || Ok(())).unwrap();
    for name in ["web", "desktop"] {
        let text = profile_text(root, name).unwrap();
        assert!(text.contains("new.js"));
        assert!(text.contains("native-fetch"));
        assert!(text.contains("toolCallTimeoutMs: 12345"));
    }
    // Exercise deletion in the same missing-copy window, before first-import runs.
    init_profiles(root, &["web"]);
    sync_mcp_and_commit("fetch", None, || Ok(())).unwrap();
    assert!(mcp_entries().unwrap().is_empty());
}

#[test]
#[serial_test::serial]
fn mcp_missing_from_web_still_rejects_divergent_existing_copies() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web", "desktop", "headless"]);
    for (name, command) in [("desktop", "node"), ("headless", "python")] {
        sync_mcp_file_and_commit(
            &profile_path(name),
            "fetch",
            Some(&json!({"command":command})),
            || Ok(()),
        )
        .unwrap();
    }
    let before = profile_text(root, "desktop");
    for spec in [Some(json!({"command":"npx"})), None] {
        let error = sync_mcp_and_commit("fetch", spec.as_ref(), || Ok(())).unwrap_err();
        assert!(error.to_string().contains("headless"));
        assert_eq!(profile_text(root, "desktop"), before);
        assert_eq!(profile_text(root, "web").unwrap(), FACTORY_PROFILE);
    }
}

/// 崩溃留下的 `<file>.lock` 不该把之后的写入永久卡死，但活着的写入方仍然要被尊重。
#[test]
#[serial_test::serial]
fn a_stale_lock_file_does_not_block_writes() {
    let home = DshHome::new();
    let root = home.dir.path();
    init_profiles(root, &["web"]);

    // 主人已经不在了：接管
    let stale = root.join("profiles/web/cordis.patch.yml.lock");
    fs::write(&stale, "4194303\n").unwrap();
    set_provider("gateway", editor_config()).unwrap();
    assert!(!stale.exists(), "残留锁应当被清掉");

    // 主人就是自己：仍然当冲突处理
    fs::write(&stale, format!("{}\n", std::process::id())).unwrap();
    let error = set_provider("other", editor_config()).unwrap_err();
    assert!(
        error.to_string().contains("saving its configuration"),
        "{error}"
    );
    fs::remove_file(&stale).unwrap();
    set_provider("other", editor_config()).unwrap();
}

#[test]
fn removing_an_entry_refuses_to_strand_an_alias() {
    let text = "- id: a\n  config: &shared\n    x: 1\n- id: b\n  config: *shared\n";
    assert!(replace_entry(text, "a", None).is_err());
    assert!(replace_entry(text, "b", None).is_ok());
}

#[test]
#[serial_test::serial]
fn shared_account_grant_is_read_and_removed_without_touching_api_keys() {
    let home = DshHome::new();
    assert_eq!(account_grant().unwrap(), None);
    let credentials = home.dir.path().join(".credentials.yaml");
    fs::write(
        &credentials,
        concat!(
            "version: 1\n",
            "refs:\n",
            "  DEEPSEEK_API_KEY: sk-test\n",
            "records:\n",
            "  deepseek-account-platform/default:\n",
            "    kind: grant\n",
            "    payload: {version: 1, token: tok, issuer: 'https://platform.deepseek.com'}\n",
            "  deepseek-account-platform/device:\n",
            "    kind: grant\n",
            "    payload: {id: 00000000-0000-4000-8000-000000000000}\n",
        ),
    )
    .unwrap();
    assert_eq!(
        account_grant().unwrap(),
        Some(("tok".into(), "https://platform.deepseek.com".into()))
    );

    assert_eq!(
        remove_account_grant().unwrap(),
        Some(("tok".into(), "https://platform.deepseek.com".into()))
    );
    assert_eq!(account_grant().unwrap(), None);
    let document: Yaml = serde_yaml::from_str(&fs::read_to_string(&credentials).unwrap()).unwrap();
    assert_eq!(document["refs"]["DEEPSEEK_API_KEY"], Yaml::from("sk-test"));
    assert!(!document["records"]["deepseek-account-platform/device"].is_null());
    assert_eq!(remove_account_grant().unwrap(), None);
}
