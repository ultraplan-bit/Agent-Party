//! Stack catalog regressions.

use super::*;

#[test]
fn stacked_official_gpt_rows_keep_each_providers_context_window() {
    with_official_models(official_gpt_rows(), || {
        let route = json!({ "modelCatalog": { "models": [
            { "model": "gpt-6-sol", "contextWindow": 1_050_000 }
        ] } });
        let member = json!({ "modelCatalog": { "models": [
            { "model": "gpt-6-sol", "contextWindow": 512_000 }
        ] } });
        let catalog = plan_codex_stack_catalog(
            CodexStackRoute::ThirdParty(CodexCatalogRow {
                settings: &route,
                config_text: "",
                profile: CodexCatalogToolProfile::NativeResponses,
            }),
            &[CodexStackCatalogMember {
                key: "relay",
                provider_name: "Relay",
                row: CodexCatalogRow {
                    settings: &member,
                    config_text: "",
                    profile: CodexCatalogToolProfile::ProxyChat,
                },
            }],
            false,
        )
        .unwrap();
        let models = catalog["models"].as_array().unwrap();
        for (model, window) in models.iter().zip([1_050_000, 512_000]) {
            assert_eq!(model["context_window"], window);
            assert_eq!(model["max_context_window"], window);
            assert_eq!(model["auto_compact_token_limit"], window * 9 / 10);
            assert_eq!(
                model["model_messages"]["instructions_template"],
                "GPT-6 Sol prompt"
            );
        }
    });
}

#[test]
fn stacked_gpt_rows_mirror_under_their_prefixed_id() {
    let models = with_official_models(official_gpt_rows(), || {
        let route = json!({ "modelCatalog": { "models": [{ "model": "gpt-6-sol" }] } });
        let member = json!({ "modelCatalog": { "models": [{ "model": "gpt-6-sol" }] } });
        plan_codex_stack_catalog(
            CodexStackRoute::ThirdParty(CodexCatalogRow {
                settings: &route,
                config_text: "",
                profile: CodexCatalogToolProfile::NativeResponses,
            }),
            &[CodexStackCatalogMember {
                key: "relay",
                provider_name: "Relay",
                row: CodexCatalogRow {
                    settings: &member,
                    config_text: "",
                    profile: CodexCatalogToolProfile::ProxyChat,
                },
            }],
            false,
        )
        .unwrap()["models"]
            .as_array()
            .unwrap()
            .clone()
    });
    // 两家都有 GPT-6 Sol：各一条，内容都是官方的。
    assert_eq!(models[0]["slug"], "gpt-6-sol");
    assert_eq!(models[1]["slug"], "ccs-relay/gpt-6-sol");
    for model in &models {
        assert_eq!(
            model["model_messages"]["instructions_template"],
            "GPT-6 Sol prompt"
        );
        assert_eq!(model["use_responses_lite"], false);
    }
    // 各家按自己的链路：走 Chat 的那家不发 original 精度的图片。
    assert_eq!(models[0]["supports_image_detail_original"], true);
    assert_eq!(models[1]["supports_image_detail_original"], false);
}

/// #9665：没配目录的行在直连下由 Codex 用官方条目（GPT-6 走 Lite），聚合下要一致；
/// 显式配了目录的行、走 Chat 转换的行仍不用 Lite。
#[test]
fn stacked_rows_without_catalog_follow_codex_responses_lite_default() {
    let models = with_official_models(official_gpt_rows(), || {
        let bare = json!({});
        let explicit = json!({ "modelCatalog": { "models": [{ "model": "gpt-6-sol" }] } });
        let member = |key, settings, profile| CodexStackCatalogMember {
            key,
            provider_name: key,
            row: CodexCatalogRow {
                settings,
                config_text: "model = \"gpt-6-sol\"\n",
                profile,
            },
        };
        plan_codex_stack_catalog(
            CodexStackRoute::ThirdParty(CodexCatalogRow {
                settings: &bare,
                config_text: "model = \"gpt-6-sol\"\n",
                profile: CodexCatalogToolProfile::NativeResponses,
            }),
            &[
                member("bare", &bare, CodexCatalogToolProfile::NativeResponses),
                member(
                    "listed",
                    &explicit,
                    CodexCatalogToolProfile::NativeResponses,
                ),
                member("chat", &bare, CodexCatalogToolProfile::ProxyChat),
            ],
            false,
        )
        .unwrap()["models"]
            .as_array()
            .unwrap()
            .clone()
    });
    let lite: Vec<_> = models
        .iter()
        .map(|model| {
            (
                model["slug"].as_str().unwrap().to_string(),
                model["use_responses_lite"].clone(),
            )
        })
        .collect();
    assert_eq!(
        lite,
        vec![
            ("gpt-6-sol".to_string(), json!(true)),
            ("ccs-bare/gpt-6-sol".to_string(), json!(true)),
            ("ccs-listed/gpt-6-sol".to_string(), json!(false)),
            ("ccs-chat/gpt-6-sol".to_string(), json!(false)),
        ]
    );
}

#[test]
fn official_rows_stay_native_and_stacked_rows_follow() {
    let native = normalize_codex_native_rows(vec![
        native_row(
            "gpt-6-sol",
            json!({ "priority": 4, "base_instructions": "x", "use_responses_lite": true }),
        ),
        native_row(
            "gpt-5.5",
            json!({ "priority": 12, "base_instructions": "x", "visibility": "hide" }),
        ),
        native_row(
            "gpt-6-astra",
            json!({ "priority": 1, "base_instructions": "x", "use_responses_lite": true }),
        ),
    ])
    .unwrap();
    let stacked_settings = json!({});
    let catalog = plan_codex_stack_catalog(
        CodexStackRoute::Official {
            native,
            config_text: "",
        },
        &[CodexStackCatalogMember {
            key: "ds",
            provider_name: "DS",
            row: CodexCatalogRow {
                settings: &stacked_settings,
                config_text: "model = \"deepseek-v4-pro\"\n",
                profile: CodexCatalogToolProfile::NativeResponses,
            },
        }],
        false,
    )
    .unwrap();
    let models = catalog["models"].as_array().unwrap();
    let slugs: Vec<&str> = models.iter().map(|m| m["slug"].as_str().unwrap()).collect();
    // 官方的顺序（按 priority）不变，Stack 的在后面。
    assert_eq!(
        slugs,
        vec![
            "gpt-6-astra",
            "gpt-6-sol",
            "gpt-5.5",
            "ccs-ds/deepseek-v4-pro"
        ]
    );
    assert_eq!(
        models[1]["use_responses_lite"], true,
        "official Lite rows keep Lite"
    );
    assert_eq!(models[1]["comp_hash"], "3000");
    assert_eq!(models[2]["visibility"], "hide", "native visibility stays");
    assert!(models[0].get("auto_compact_token_limit").is_none());
    assert_eq!(models[3]["comp_hash"], "agent-party");
}

/// 打开「经典子 agent」后每一行都写 v1（官方行、Stack 行都写）；关着时官方行保持原值，
/// Stack 行沿用模板的值。
#[test]
fn multi_agent_v2_override_is_read_in_both_shapes() {
    assert!(codex_config_forces_multi_agent_v2(
        "[features]\nmulti_agent_v2 = true\n"
    ));
    assert!(codex_config_forces_multi_agent_v2(
        "[features.multi_agent_v2]\nenabled = true\nmax_threads = 4\n"
    ));
    assert!(codex_config_forces_multi_agent_v2(
        "features = { multi_agent_v2 = { enabled = true } }\n"
    ));
    for text in [
        "",
        "[features]\nmulti_agent_v2 = false\n",
        "[features.multi_agent_v2]\nmax_threads = 4\n",
        "[features]\nmulti_agent = true\n",
        "not toml = [",
    ] {
        assert!(!codex_config_forces_multi_agent_v2(text), "{text}");
    }
}

#[test]
fn classic_subagents_stamp_every_stacked_catalog_row() {
    let plan = |classic: bool| {
        let native = normalize_codex_native_rows(vec![
            native_row(
                "gpt-6-sol",
                json!({ "base_instructions": "x", "multi_agent_version": "v2" }),
            ),
            native_row("gpt-5.5", json!({ "base_instructions": "x" })),
        ])
        .unwrap();
        let stacked_settings = json!({});
        plan_codex_stack_catalog(
            CodexStackRoute::Official {
                native,
                config_text: "",
            },
            &[CodexStackCatalogMember {
                key: "ds",
                provider_name: "DS",
                row: CodexCatalogRow {
                    settings: &stacked_settings,
                    config_text: "model = \"deepseek-v4-pro\"\n",
                    profile: CodexCatalogToolProfile::NativeResponses,
                },
            }],
            classic,
        )
        .unwrap()
    };

    let classic = plan(true);
    let models = classic["models"].as_array().unwrap();
    assert_eq!(models.len(), 3);
    for model in models {
        assert_eq!(model["multi_agent_version"], "v1", "{}", model["slug"]);
    }

    let native = plan(false);
    let models = native["models"].as_array().unwrap();
    assert_eq!(models[0]["slug"], "gpt-6-sol");
    assert_eq!(models[0]["multi_agent_version"], "v2");
    assert!(models[1].get("multi_agent_version").is_none());
}

#[test]
fn build_simplified_catalog_leaves_stack_models_out_of_the_route_row() {
    let catalog = r#"{
            "models": [
                { "slug": "deepseek/deepseek-v4" },
                { "slug": "ccs-kimi/kimi-k3" }
            ]
        }"#;
    let result = build_simplified_catalog_from_texts("", catalog).expect("entries");
    let models: Vec<&str> = result["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["model"].as_str().unwrap())
        .collect();
    // 路由那家自己的 `vendor/model` 名字不受影响。
    assert_eq!(models, vec!["deepseek/deepseek-v4"]);
}

/// #8485：第三方路由那家的行和 Stack 行同一个 `comp_hash`，两者之间切换时 Codex 不会先
/// 用上一家压缩（上一家额度用完时压缩失败，会话每轮都卡在上一家）。名单为空时的目录
/// 仍是模板的值。
#[test]
fn third_party_route_rows_share_the_stack_comp_hash() {
    let route_settings = json!({ "modelCatalog": { "models": [{ "model": "deepseek-v4-pro" }] } });
    let route_text = "model_provider = \"deepseek\"\nmodel = \"deepseek-v4-pro\"\n\
                          [model_providers.deepseek]\nbase_url = \"https://api.deepseek.com/v1\"\n";
    let profile = CodexCatalogToolProfile::NativeResponses;
    let plain = codex_model_catalog_from_settings(&route_settings, route_text, profile)
        .unwrap()
        .unwrap();
    assert_eq!(plain["models"][0]["comp_hash"], "3000");

    let stacked_settings = json!({});
    let stacked = plan_codex_stack_catalog(
        CodexStackRoute::ThirdParty(CodexCatalogRow {
            settings: &route_settings,
            config_text: route_text,
            profile,
        }),
        &[CodexStackCatalogMember {
            key: "ds",
            provider_name: "DS",
            row: CodexCatalogRow {
                settings: &stacked_settings,
                config_text: route_text,
                profile,
            },
        }],
        false,
    )
    .unwrap();
    let models = stacked["models"].as_array().unwrap();
    assert_eq!(models[0]["slug"], "deepseek-v4-pro");
    assert_eq!(models[1]["slug"], "ccs-ds/deepseek-v4-pro");
    for model in models {
        assert_eq!(model["comp_hash"], "agent-party", "{}", model["slug"]);
    }
}

/// #8676：共用 `comp_hash` 的行切换时不压缩，所以按工具协议分组。镜像官方条目的第三方
/// GPT 行（路由那家和 Stack 成员）保留 code mode，自成一组；direct 行仍是原来的值。
/// 除 `comp_hash` 外，GPT 行和直连目录里的同一行一致。
#[test]
fn stack_rows_share_history_only_within_one_tool_protocol() {
    let gpt_settings = json!({ "modelCatalog": { "models": [{ "model": "gpt-6-sol" }] } });
    let gpt_text = "model = \"gpt-6-sol\"\n";
    let ds_settings = json!({ "modelCatalog": { "models": [{ "model": "deepseek-v4-pro" }] } });
    let ds_text = "model = \"deepseek-v4-pro\"\n";
    let profile = CodexCatalogToolProfile::NativeResponses;
    let row = |settings, config_text| CodexCatalogRow {
        settings,
        config_text,
        profile,
    };
    let (direct, stacked) = with_official_models(official_gpt_rows(), || {
        let direct = codex_model_catalog_from_settings(&gpt_settings, gpt_text, profile)
            .unwrap()
            .unwrap();
        let stacked = plan_codex_stack_catalog(
            CodexStackRoute::ThirdParty(row(&gpt_settings, gpt_text)),
            &[
                CodexStackCatalogMember {
                    key: "relay",
                    provider_name: "Relay",
                    row: row(&gpt_settings, gpt_text),
                },
                CodexStackCatalogMember {
                    key: "ds",
                    provider_name: "DS",
                    row: row(&ds_settings, ds_text),
                },
            ],
            false,
        )
        .unwrap();
        (direct, stacked)
    });

    let models = stacked["models"].as_array().unwrap();
    let slugs: Vec<&str> = models.iter().map(|m| m["slug"].as_str().unwrap()).collect();
    assert_eq!(
        slugs,
        vec!["gpt-6-sol", "ccs-relay/gpt-6-sol", "ccs-ds/deepseek-v4-pro"]
    );
    let mirrored = &direct["models"][0];
    assert_eq!(mirrored["tool_mode"], "code_mode_only");
    for gpt in &models[..2] {
        assert_eq!(
            gpt["comp_hash"], "agent-party-code_mode_only",
            "{}",
            gpt["slug"]
        );
        for key in ["tool_mode", "supports_search_tool", "model_messages"] {
            assert_eq!(gpt[key], mirrored[key], "{} {key}", gpt["slug"]);
        }
    }
    assert!(models[2].get("tool_mode").is_none());
    assert_eq!(models[2]["comp_hash"], "agent-party");
}

#[test]
fn stacked_rows_keep_their_own_tool_profile_and_never_use_responses_lite() {
    let route_settings = json!({ "modelCatalog": { "models": [{ "model": "route-model" }] } });
    let route_text = "model = \"route-model\"\n";
    let stacked_settings = json!({});
    let stacked_text = "model = \"claude-opus-5\"\nmodel_context_window = 400000\n";
    let catalog = plan_codex_stack_catalog(
        CodexStackRoute::ThirdParty(CodexCatalogRow {
            settings: &route_settings,
            config_text: route_text,
            profile: CodexCatalogToolProfile::NativeResponses,
        }),
        &[CodexStackCatalogMember {
            key: "anth",
            provider_name: "Anth",
            row: CodexCatalogRow {
                settings: &stacked_settings,
                config_text: stacked_text,
                profile: CodexCatalogToolProfile::Anthropic,
            },
        }],
        false,
    )
    .expect("catalog");
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    let stacked = &models[1];
    assert_eq!(stacked["slug"], "ccs-anth/claude-opus-5");
    assert_eq!(stacked["display_name"], "claude-opus-5（Anth）");
    assert_eq!(stacked["description"], "claude-opus-5 · 400K");
    assert_eq!(stacked["shell_type"], "shell_command");
    assert!(stacked.get("apply_patch_tool_type").is_none());
    assert_eq!(stacked["context_window"], 400000);
    assert_eq!(stacked["auto_compact_token_limit"], 360000);
    assert_ne!(stacked["use_responses_lite"], json!(true));
    let priorities: Vec<u64> = models
        .iter()
        .map(|entry| entry["priority"].as_u64().unwrap())
        .collect();
    assert_eq!(priorities, vec![1, 2]);
}
