//! Catalog roundtrip regressions.

use super::*;

#[test]
fn build_simplified_catalog_round_trips_user_input() {
    let config = "";
    let catalog = r#"{
            "models": [
                { "slug": "deepseek-v4-pro", "display_name": "deepseek-v4-pro", "context_window": 1000000 },
                { "slug": "deepseek-v4-flash", "display_name": "DeepSeek Flash", "context_window": 1000000 }
            ]
        }"#;
    let result = build_simplified_catalog_from_texts(config, catalog).expect("entries found");
    let models = result
        .get("models")
        .and_then(|m| m.as_array())
        .expect("models array");
    assert_eq!(models.len(), 2);

    // First entry: display_name == slug → displayName squashed; explicit
    // context_window != default 128_000 → preserved.
    assert_eq!(
        models[0].get("model").and_then(|v| v.as_str()),
        Some("deepseek-v4-pro")
    );
    assert!(models[0].get("displayName").is_none());
    assert_eq!(
        models[0].get("contextWindow").and_then(|v| v.as_u64()),
        Some(1_000_000)
    );

    // Second entry: display_name distinct from slug → preserved.
    assert_eq!(
        models[1].get("displayName").and_then(|v| v.as_str()),
        Some("DeepSeek Flash")
    );
}

#[test]
fn mirrored_rows_round_trip_as_bare_models() {
    let (catalog, simplified) = with_official_models(official_gpt_rows(), || {
        let catalog = json!({
            "models": catalog_for(
                json!([
                    { "model": "gpt-6-sol" },
                    { "model": "glm-5", "displayName": "GLM 5", "contextWindow": 200_000 }
                ]),
                "",
                CodexCatalogToolProfile::NativeResponses,
            )
        });
        let simplified = build_simplified_catalog_from_texts("", &catalog.to_string());
        (catalog, simplified)
    });
    // 官方的显示名、窗口、档位不能被当成用户填的存回去。
    assert_eq!(catalog["models"][0]["display_name"], "GPT-6-SOL");
    let rows = simplified.unwrap()["models"].as_array().unwrap().clone();
    assert_eq!(rows[0], json!({ "model": "gpt-6-sol" }));
    assert_eq!(rows[1]["model"], "glm-5");
    assert_eq!(rows[1]["displayName"], "GLM 5");
    assert_eq!(rows[1]["contextWindow"], 200_000);
}

#[test]
fn mirrored_rows_use_and_round_trip_the_configured_display_name() {
    let (catalog, simplified) = with_official_models(official_gpt_rows(), || {
        let catalog = json!({
            "models": catalog_for(
                json!([
                    // 精确命中和前缀命中的别名都用用户填的显示名（#9380）。
                    { "model": "gpt-6-sol", "displayName": "My Sol" },
                    { "model": "gpt-6-sol-special", "displayName": "gpt-6-sol" }
                ]),
                "",
                CodexCatalogToolProfile::NativeResponses,
            )
        });
        let simplified = build_simplified_catalog_from_texts("", &catalog.to_string());
        (catalog, simplified)
    });
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models[0]["display_name"], "My Sol");
    assert_eq!(models[1]["display_name"], "gpt-6-sol");
    // 显示名不影响照搬官方的提示词。
    assert_eq!(
        models[1]["model_messages"]["instructions_template"],
        "GPT-6 Sol prompt"
    );
    let rows = simplified.unwrap()["models"].as_array().unwrap().clone();
    assert_eq!(
        rows[0],
        json!({ "model": "gpt-6-sol", "displayName": "My Sol" })
    );
    assert_eq!(
        rows[1],
        json!({ "model": "gpt-6-sol-special", "displayName": "gpt-6-sol" })
    );
}

#[test]
fn renamed_mirror_is_told_apart_from_an_old_clone_by_description() {
    let rows = official_gpt_rows();
    let official = &rows[2];
    let mut mirror = codex_official_mirror_baseline(official, "gpt-5.5");
    mirror["description"] = json!("Official description");
    let mut official = official.clone();
    official["description"] = json!("Official description");
    mirror["display_name"] = json!("My GPT");
    assert!(is_codex_official_mirror(&mirror, "gpt-5.5", &official));
    // 旧版克隆模板时 description 跟着显示名走。
    let mut clone = mirror.clone();
    clone["description"] = json!("My GPT");
    assert!(!is_codex_official_mirror(&clone, "gpt-5.5", &official));
}

#[test]
fn old_proxy_chat_clones_keep_their_user_values_on_round_trip() {
    // 旧版 ProxyChat 克隆 gpt-5.5 模板（带 model_messages），再叠用户填的值。
    let rows = official_gpt_rows();
    let settings = json!({ "modelCatalog": { "models": [
        { "model": "gpt-5.5", "displayName": "My GPT", "contextWindow": 200_000 },
        { "model": "gpt-6-sol" },
        // 窗口恰好等于官方默认、模态和并行也和官方一致：只有显示名能认出是旧克隆。
        { "model": "gpt-6", "displayName": "Old Six", "contextWindow": 272_000 }
    ] } });
    let old = codex_model_catalog_from_specs(
        &codex_catalog_model_specs(&settings),
        &rows[2],
        CodexCatalogToolProfile::ProxyChat,
        128_000,
    );
    let simplified = with_official_models(rows, || {
        build_simplified_catalog_from_texts("", &old.to_string())
    })
    .unwrap();
    let models = simplified["models"].as_array().unwrap();
    assert_eq!(models[0]["displayName"], "My GPT");
    assert_eq!(models[0]["contextWindow"], 200_000);
    // 克隆 gpt-5.5 的 gpt-6-sol 行：显示名、窗口都不是官方的，照旧还原，不当成镜像。
    assert_eq!(models[1]["model"], "gpt-6-sol");
    assert_ne!(models[1], json!({ "model": "gpt-6-sol" }));
    assert_eq!(models[2]["displayName"], "Old Six");
    assert_eq!(models[2]["contextWindow"], 272_000);
}

#[test]
fn build_simplified_catalog_squashes_default_context_window() {
    // Default fallback is 128_000 when config.toml has no model_context_window.
    let catalog = r#"{
            "models": [{ "slug": "kimi", "display_name": "kimi", "context_window": 128000 }]
        }"#;
    let result = build_simplified_catalog_from_texts("", catalog).expect("entry");
    let entry = &result.get("models").unwrap().as_array().unwrap()[0];
    assert!(
        entry.get("contextWindow").is_none(),
        "default 128_000 should be squashed so the form shows blank, matching the user's blank input"
    );
}

#[test]
fn build_simplified_catalog_respects_explicit_model_context_window() {
    // When config.toml sets model_context_window, that becomes the default fallback.
    let config = r#"model_context_window = 200000
"#;
    let catalog = r#"{
            "models": [
                { "slug": "a", "display_name": "a", "context_window": 200000 },
                { "slug": "b", "display_name": "b", "context_window": 500000 }
            ]
        }"#;
    let result = build_simplified_catalog_from_texts(config, catalog).expect("entries");
    let models = result.get("models").unwrap().as_array().unwrap();
    // Matches default → squashed.
    assert!(models[0].get("contextWindow").is_none());
    // Different from default → preserved.
    assert_eq!(
        models[1].get("contextWindow").and_then(|v| v.as_u64()),
        Some(500_000)
    );
}

#[test]
fn build_simplified_catalog_squashes_inferred_modalities_and_keeps_overrides() {
    let catalog = r#"{
            "models": [
                { "slug": "gpt-5.4", "input_modalities": ["text", "image"] },
                { "slug": "qwen3-coder-plus", "input_modalities": ["text"] },
                { "slug": "gpt-text-override", "input_modalities": ["text"] },
                { "slug": "glm-5.2", "input_modalities": ["text", "image"] }
            ]
        }"#;

    let result = build_simplified_catalog_from_texts("", catalog).expect("entries");
    let models = result.get("models").unwrap().as_array().unwrap();

    assert!(
        models[0].get("inputModalities").is_none(),
        "GPT text+image is inferred and must not become a sticky hidden override"
    );
    assert!(
        models[1].get("inputModalities").is_none(),
        "confirmed text-only capability is inferred and must remain registry-driven"
    );
    assert_eq!(
        models[2].get("inputModalities"),
        Some(&json!(["text"])),
        "an unknown model explicitly forced to text-only must round-trip"
    );
    assert_eq!(
        models[3].get("inputModalities"),
        Some(&json!(["text", "image"])),
        "an explicit image override for a registered text-only model must round-trip"
    );
}

#[test]
fn build_simplified_catalog_returns_none_when_unparseable() {
    assert!(build_simplified_catalog_from_texts("", "not json").is_none());
    assert!(build_simplified_catalog_from_texts("", "{}").is_none());
    assert!(
        build_simplified_catalog_from_texts("", r#"{"models": []}"#).is_none(),
        "empty models array should yield None so the field is not inserted at all"
    );
    assert!(
        build_simplified_catalog_from_texts("", r#"{"models": [{"display_name": "no slug"}]}"#,)
            .is_none(),
        "entries lacking slug are skipped; a fully-skipped catalog yields None"
    );
}
