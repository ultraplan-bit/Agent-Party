use super::*;
use serial_test::serial;

fn with_test_home(test: impl FnOnce(&Database, &PathBuf)) {
    let temp = tempfile::tempdir().expect("tempdir");
    let env = crate::test_support::EnvVars::new().set("AGENT_PARTY_TEST_HOME", temp.path());

    let db = Database::memory().expect("memory database");
    let path = model_pricing_file_path();
    test(&db, &path);

    drop(env);
}

fn sample_pricing() -> ModelPricingInfo {
    ModelPricingInfo {
        model_id: "custom-model".to_string(),
        display_name: "Custom Model".to_string(),
        input_cost_per_million: "1.25".to_string(),
        output_cost_per_million: "5".to_string(),
        cache_read_cost_per_million: "0.1".to_string(),
        cache_creation_cost_per_million: "1.5".to_string(),
    }
}

#[test]
#[serial]
fn failed_sql_commit_restores_pricing_file_for_update_and_delete() {
    with_test_home(|db, path| {
        update_model_pricing(db, sample_pricing()).unwrap();
        let original = fs::read(path).unwrap();
        #[cfg(unix)]
        let original_mode = {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(path).unwrap().permissions().mode()
        };
        let expected = original.clone();
        let checked_path = path.clone();
        // Let the initial file-to-DB sync commit, but reject the later
        // mutation once its new file is visible to SQLite's commit hook.
        db.conn
            .lock()
            .unwrap()
            .commit_hook(Some(move || fs::read(&checked_path).unwrap() != expected));
        let mut changed = sample_pricing();
        changed.input_cost_per_million = "9".into();
        assert!(update_model_pricing(db, changed).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
        assert!(delete_model_pricing(db, "custom-model").is_err());
        assert_eq!(fs::read(path).unwrap(), original);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode(),
                original_mode
            );
        }
        let conn = db.conn.lock().unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT input_cost_per_million FROM model_pricing WHERE model_id = 'custom-model'",
                [],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
            "1.25"
        );
    });
}

#[test]
#[serial]
fn creates_local_file_with_auto_sync_enabled_by_default() {
    with_test_home(|db, path| {
        let state = get_models_dev_sync_state(db).expect("sync state");
        assert!(path.exists());
        assert!(state.config.auto_sync_enabled);
        assert!(state.config.include_common_models);
        assert_eq!(state.config_path, path.display().to_string());

        let content = fs::read_to_string(path).expect("read pricing file");
        let file: ModelPricingFile = serde_json::from_str(&content).expect("parse file");
        assert!(file.models.is_empty());
    });
}

#[test]
#[serial]
fn existing_file_with_auto_sync_disabled_stays_disabled() {
    with_test_home(|db, path| {
        // Files written before the default flipped carry an explicit `false`.
        fs::create_dir_all(path.parent().expect("pricing file parent")).expect("create config dir");
        fs::write(
            path,
            r#"{"version":1,"modelsDevSync":{"autoSyncEnabled":false}}"#,
        )
        .expect("write pricing file");

        let state = get_models_dev_sync_state(db).expect("sync state");
        assert!(!state.config.auto_sync_enabled);
    });
}

#[test]
#[serial]
fn empty_override_file_does_not_roll_back_builtin_pricing_repairs() {
    with_test_home(|db, path| {
        get_models_dev_sync_state(db).expect("create override file");
        {
            let conn = db.conn.lock().expect("lock test database");
            assert_eq!(
                conn.execute(
                    "UPDATE model_pricing
                         SET input_cost_per_million = '99'
                         WHERE model_id = 'claude-sonnet-5'",
                    [],
                )
                .expect("simulate built-in pricing repair"),
                1
            );
        }

        assert_eq!(sync_local_model_pricing(db).expect("reload overrides"), 0);

        let conn = db.conn.lock().expect("lock test database");
        let input: String = conn
            .query_row(
                "SELECT input_cost_per_million
                     FROM model_pricing WHERE model_id = 'claude-sonnet-5'",
                [],
                |row| row.get(0),
            )
            .expect("query repaired pricing");
        drop(conn);
        assert_eq!(input, "99");

        let content = fs::read_to_string(path).expect("read override file");
        let file: ModelPricingFile = serde_json::from_str(&content).expect("parse file");
        assert!(file.models.is_empty());
    });
}

#[test]
#[serial]
fn models_dev_batch_sync_overwrites_existing_manual_pricing() {
    with_test_home(|db, path| {
        let mut manual = sample_pricing();
        manual.input_cost_per_million = "9".to_string();
        manual.output_cost_per_million = "18".to_string();
        update_model_pricing(db, manual).expect("save manual pricing");

        let synced = sample_pricing();
        update_model_pricing_batch(db, vec![synced.clone()]).expect("sync models.dev pricing");

        let conn = db.conn.lock().expect("lock test database");
        let input: String = conn
            .query_row(
                "SELECT input_cost_per_million FROM model_pricing WHERE model_id = ?1",
                params!["custom-model"],
                |row| row.get(0),
            )
            .expect("query synced pricing");
        drop(conn);
        assert_eq!(input, synced.input_cost_per_million);

        let content = fs::read_to_string(path).expect("read pricing file");
        let file: ModelPricingFile = serde_json::from_str(&content).expect("parse file");
        let saved = file
            .models
            .iter()
            .find(|entry| entry.model_id == "custom-model")
            .expect("saved synced pricing");
        assert_eq!(saved, &synced);
    });
}

#[test]
#[serial]
fn batch_update_and_delete_are_persisted_to_local_file() {
    with_test_home(|db, path| {
        assert_eq!(
            update_model_pricing_batch(db, vec![sample_pricing()]).expect("batch update"),
            1
        );
        let content = fs::read_to_string(path).expect("read pricing file");
        let file: ModelPricingFile = serde_json::from_str(&content).expect("parse file");
        assert!(file
            .models
            .iter()
            .any(|entry| entry.model_id == "custom-model"));

        delete_model_pricing(db, "custom-model").expect("delete pricing");
        let content = fs::read_to_string(path).expect("read updated file");
        let file: ModelPricingFile = serde_json::from_str(&content).expect("parse updated file");
        assert!(!file
            .models
            .iter()
            .any(|entry| entry.model_id == "custom-model"));
        assert!(file
            .deleted_model_ids
            .iter()
            .any(|entry| entry == "custom-model"));
    });
}

#[test]
#[serial]
fn reloads_manual_file_edits_and_deletion_tombstones() {
    with_test_home(|db, path| {
        get_models_dev_sync_state(db).expect("create pricing file");
        let content = fs::read_to_string(path).expect("read pricing file");
        let mut file: ModelPricingFile =
            serde_json::from_str(&content).expect("parse pricing file");
        file.models.push(sample_pricing());
        fs::write(
            path,
            serde_json::to_vec_pretty(&file).expect("serialize file"),
        )
        .expect("write manual edit");

        assert_eq!(sync_local_model_pricing(db).expect("reload file"), 1);
        {
            let conn = db.conn.lock().expect("lock test database");
            let input: String = conn
                .query_row(
                    "SELECT input_cost_per_million FROM model_pricing WHERE model_id = ?1",
                    params!["custom-model"],
                    |row| row.get(0),
                )
                .expect("query manually added pricing");
            assert_eq!(input, "1.25");
        }

        let content = fs::read_to_string(path).expect("read updated pricing file");
        let mut file: ModelPricingFile =
            serde_json::from_str(&content).expect("parse updated pricing file");
        file.deleted_model_ids.push("custom-model".to_string());
        fs::write(
            path,
            serde_json::to_vec_pretty(&file).expect("serialize tombstone"),
        )
        .expect("write tombstone");

        assert_eq!(sync_local_model_pricing(db).expect("apply tombstone"), 1);
        let conn = db.conn.lock().expect("lock test database");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM model_pricing WHERE model_id = ?1",
                params!["custom-model"],
                |row| row.get(0),
            )
            .expect("query deleted pricing");
        assert_eq!(count, 0);
    });
}

#[test]
#[serial]
fn repeated_seeded_tombstone_deletion_does_not_backfill_unrelated_usage() {
    with_test_home(|db, _path| {
        get_models_dev_sync_state(db).expect("create override file");
        {
            let conn = db.conn.lock().expect("lock test database");
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model, request_model,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd, latency_ms,
                        status_code, created_at, data_source
                    ) VALUES (
                        'pending-cost', 'test-provider', 'codex', 'gpt-5', 'gpt-5',
                        1000000, 0, 0, 0, '0', '0', '0', '0', '0', 100, 200, 1, 'proxy'
                    )",
                [],
            )
            .expect("insert zero-cost usage");
        }

        delete_model_pricing(db, "claude-sonnet-5").expect("create tombstone");
        db.ensure_model_pricing_seeded()
            .expect("reseed built-in pricing");
        assert_eq!(sync_local_model_pricing(db).expect("apply tombstone"), 1);

        let conn = db.conn.lock().expect("lock test database");
        let deleted_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM model_pricing
                     WHERE model_id = 'claude-sonnet-5'",
                [],
                |row| row.get(0),
            )
            .expect("query tombstoned pricing");
        let total_cost: f64 = conn
            .query_row(
                "SELECT CAST(total_cost_usd AS REAL)
                     FROM proxy_request_logs WHERE request_id = 'pending-cost'",
                [],
                |row| row.get(0),
            )
            .expect("query pending usage cost");
        assert_eq!(deleted_count, 0);
        assert_eq!(total_cost, 0.0);
    });
}

#[test]
#[serial]
fn recording_sync_result_preserves_user_selection_and_switches() {
    with_test_home(|db, _path| {
        let config = ModelsDevSyncConfig {
            auto_sync_enabled: false,
            include_common_models: false,
            selected_model_keys: vec!["relay/custom-model".to_string()],
            excluded_common_model_keys: vec!["openai/gpt-5".to_string()],
            last_sync_at: Some(123),
            last_sync_error: Some("old error".to_string()),
        };
        save_models_dev_sync_config(db, config.clone()).expect("save sync config");

        record_models_dev_sync_result(db, Some(456), None).expect("record success");
        let state = get_models_dev_sync_state(db).expect("read sync state");
        assert_eq!(state.config.auto_sync_enabled, config.auto_sync_enabled);
        assert_eq!(
            state.config.include_common_models,
            config.include_common_models
        );
        assert_eq!(state.config.selected_model_keys, config.selected_model_keys);
        assert_eq!(
            state.config.excluded_common_model_keys,
            config.excluded_common_model_keys
        );
        assert_eq!(state.config.last_sync_at, Some(456));
        assert_eq!(state.config.last_sync_error, None);

        record_models_dev_sync_result(db, None, Some("offline".to_string()))
            .expect("record failure");
        let state = get_models_dev_sync_state(db).expect("read failure state");
        assert_eq!(state.config.last_sync_at, Some(456));
        assert_eq!(state.config.last_sync_error.as_deref(), Some("offline"));
    });
}

#[test]
fn models_dev_size_cap_rejects_oversized_content_length() {
    assert!(!is_models_dev_response_too_large(
        MODELS_DEV_MAX_RESPONSE_BYTES
    ));
    assert!(is_models_dev_response_too_large(
        MODELS_DEV_MAX_RESPONSE_BYTES + 1
    ));
}

#[test]
fn models_dev_size_cap_enforced_while_streaming() {
    let mut buf = Vec::with_capacity(MODELS_DEV_MAX_RESPONSE_BYTES);
    buf.resize(MODELS_DEV_MAX_RESPONSE_BYTES - 1, 0);
    assert!(append_models_dev_chunk(&mut buf, &[1]).is_ok());
    assert_eq!(buf.len(), MODELS_DEV_MAX_RESPONSE_BYTES);
    // 超过上限时 chunk 仍被追加，调用方才能报告真实的累计字节数
    assert!(append_models_dev_chunk(&mut buf, &[1]).is_err());
    assert_eq!(buf.len(), MODELS_DEV_MAX_RESPONSE_BYTES + 1);
}

#[test]
fn models_dev_decode_passes_through_plain_body() {
    let body = br#"{"schema_version":1}"#.to_vec();
    let decoded = decode_models_dev_body(None, body.clone()).expect("pass through");
    assert_eq!(decoded, body);
}

#[test]
fn models_dev_decode_gunzips_response() {
    let payload = br#"{"schema_version":1}"#;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, payload).expect("gzip encode");
    let compressed = encoder.finish().expect("finish gzip");

    let decoded = decode_models_dev_body(Some("gzip"), compressed).expect("gunzip");
    assert_eq!(decoded, payload);
}

#[test]
fn models_dev_decode_rejects_unsupported_encoding() {
    // 不能把压缩字节当 JSON 透传给前端
    let err = decode_models_dev_body(Some("snappy"), vec![0, 1, 2]).expect_err("reject");
    assert!(err.contains("Unsupported models.dev content-encoding"));
}

#[test]
fn models_dev_decode_rejects_decompressed_bomb() {
    // 请求声明了 gzip，解压输出必须同样受 32MB 上限约束
    let payload = vec![0u8; MODELS_DEV_MAX_RESPONSE_BYTES + 1];
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, &payload).expect("gzip encode");
    let compressed = encoder.finish().expect("finish gzip");

    let err = decode_models_dev_body(Some("gzip"), compressed).expect_err("too large");
    assert!(err.contains("Failed to decompress models.dev response"));
}
