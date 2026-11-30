//! Context windows regressions.

use super::*;

#[test]
fn official_gpt_rows_honor_explicit_context_windows() {
    with_official_models(official_gpt_rows(), || {
        for profile in [
            CodexCatalogToolProfile::NativeResponses,
            CodexCatalogToolProfile::ProxyChat,
        ] {
            let models = catalog_for(
                json!([
                    { "model": "gpt-6-sol", "contextWindow": 1_050_000 },
                    { "model": "openai/gpt-5.5", "contextWindow": "512000" },
                    { "model": "gpt-6-sol-high", "contextWindow": 128_000 },
                    { "model": "gpt-6", "contextWindow": "" }
                ]),
                "",
                profile,
            );
            for (model, window) in models.iter().zip([1_050_000, 512_000, 128_000]) {
                assert_eq!(model["context_window"], window);
                assert_eq!(model["max_context_window"], window);
                assert_eq!(model["auto_compact_token_limit"], window * 9 / 10);
                assert_eq!(model["effective_context_window_percent"], 95);
                assert_eq!(model["apply_patch_tool_type"], "freeform");
            }
            assert_eq!(
                models[0]["model_messages"]["instructions_template"],
                "GPT-6 Sol prompt"
            );
            assert_eq!(models[3]["context_window"], 272_000);
            assert_eq!(models[3]["max_context_window"], 872_000);
            assert_eq!(models[3]["auto_compact_token_limit"], 244_800);
        }
    });
}

#[test]
fn official_gpt_rows_honor_global_context_window_overrides() {
    with_official_models(official_gpt_rows(), || {
        let models = catalog_for(
            json!([
                { "model": "gpt-6-sol" },
                { "model": "gpt-5.5", "contextWindow": 512_000 }
            ]),
            "model_context_window = 1000000\nmodel_auto_compact_token_limit = 900000\n",
            CodexCatalogToolProfile::NativeResponses,
        );
        for model in models {
            // Codex clamps config overrides to max_context_window, so both must match.
            assert_eq!(model["context_window"], 1_000_000);
            assert_eq!(model["max_context_window"], 1_000_000);
            assert_eq!(model["auto_compact_token_limit"], 900_000);
        }
    });
}

#[test]
fn gemini_context_windows_and_compaction_limits_agree_in_every_catalog_mode() {
    for profile in [
        CodexCatalogToolProfile::NativeResponses,
        CodexCatalogToolProfile::ProxyChat,
    ] {
        for window in [272_000_u64, 1_000_000] {
            let settings = json!({ "modelCatalog": { "models": [
                { "model": "gemini-3.8-flash-high", "contextWindow": window },
                { "model": "gemini-3.8-pro" }
            ] } });
            let single = codex_model_catalog_from_settings(&settings, "", profile)
                .unwrap()
                .unwrap();
            assert_eq!(single["models"][0]["context_window"], window);
            assert_eq!(single["models"][0]["max_context_window"], window);
            assert_eq!(
                single["models"][0]["auto_compact_token_limit"],
                window * 9 / 10
            );
            assert_eq!(single["models"][1]["context_window"], 128_000);

            let stacked = plan_codex_stack_catalog(
                CodexStackRoute::ThirdParty(CodexCatalogRow {
                    settings: &json!({}),
                    config_text: "",
                    profile,
                }),
                &[CodexStackCatalogMember {
                    key: "gemini",
                    provider_name: "Gemini",
                    row: CodexCatalogRow {
                        settings: &settings,
                        config_text: "",
                        profile,
                    },
                }],
                false,
            )
            .unwrap();
            let model = &stacked["models"][0];
            assert_eq!(model["slug"], "ccs-gemini/gemini-3.8-flash-high");
            assert_eq!(model["context_window"], window);
            assert_eq!(model["auto_compact_token_limit"], window * 9 / 10);

            let global = codex_model_catalog_from_settings(
                &settings,
                "model_context_window = 512000\nmodel_auto_compact_token_limit = 400000\n",
                profile,
            )
            .unwrap()
            .unwrap();
            for model in global["models"].as_array().unwrap() {
                assert_eq!(model["context_window"], 512_000);
                assert_eq!(model["max_context_window"], 512_000);
                assert_eq!(model["auto_compact_token_limit"], 400_000);
            }
        }
    }
}

#[test]
fn official_gpt_context_windows_survive_catalog_round_trip() {
    with_official_models(official_gpt_rows(), || {
        for window in [128_000, 512_000, 1_050_000] {
            let input = json!([{ "model": "gpt-6-sol", "contextWindow": window }]);
            let catalog = json!({ "models": catalog_for(
                input.clone(), "", CodexCatalogToolProfile::NativeResponses,
            ) });
            let simplified = build_simplified_catalog_from_texts("", &catalog.to_string()).unwrap();
            // Only the user's window is restored, without sticky official capabilities.
            assert_eq!(simplified["models"], input);
            let regenerated = codex_model_catalog_from_settings(
                &json!({ "modelCatalog": simplified }),
                "",
                CodexCatalogToolProfile::NativeResponses,
            )
            .unwrap()
            .unwrap();
            assert_eq!(regenerated, catalog);
        }
    });
}

#[test]
fn official_gpt_global_context_windows_do_not_become_per_model_overrides() {
    with_official_models(official_gpt_rows(), || {
        let config = "model_context_window = 1000000\n";
        let catalog = json!({ "models": catalog_for(
            json!([{ "model": "gpt-6-sol" }]),
            config,
            CodexCatalogToolProfile::NativeResponses,
        ) });
        let simplified = build_simplified_catalog_from_texts(config, &catalog.to_string()).unwrap();
        assert_eq!(simplified["models"], json!([{ "model": "gpt-6-sol" }]));
        let regenerated = codex_model_catalog_from_settings(
            &json!({ "modelCatalog": simplified }),
            config,
            CodexCatalogToolProfile::NativeResponses,
        )
        .unwrap()
        .unwrap();
        assert_eq!(regenerated, catalog);
    });
}
