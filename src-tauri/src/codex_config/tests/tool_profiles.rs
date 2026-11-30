//! Tool profiles regressions.

use super::*;

#[test]
fn catalog_tool_profile_from_api_format() {
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("anthropic")),
        CodexCatalogToolProfile::Anthropic
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("openai_responses")),
        CodexCatalogToolProfile::NativeResponses
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("openai_chat")),
        CodexCatalogToolProfile::ProxyChat
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(None),
        CodexCatalogToolProfile::ProxyChat
    );
}

#[test]
fn dynamic_template_backfills_parser_required_fields_from_static() {
    // Simulate an official row from a Codex build whose ModelInfo lacks parser-side required fields such
    // as `supports_reasoning_summaries` (codex >= 0.144.5 rejects the
    // whole catalog file without it).
    let mut template = json!({
        "slug": "gpt-5.5",
        "context_window": 272_000,
        "supports_parallel_tool_calls": false
    });
    fill_template_fields_from_static(&mut template);

    assert_eq!(
        template
            .get("supports_reasoning_summaries")
            .and_then(Value::as_bool),
        Some(true)
    );
    // Keys already present in the dynamic template are never overwritten.
    assert_eq!(
        template
            .get("supports_parallel_tool_calls")
            .and_then(Value::as_bool),
        Some(false)
    );
    assert_eq!(
        template.get("context_window").and_then(Value::as_u64),
        Some(272_000)
    );
    // Optional capability fields must NOT be backfilled: for the catalog
    // parser "missing" means the parser default, not the static
    // template's value.
    assert!(template.get("supports_search_tool").is_none());
    assert!(template.get("supports_image_detail_original").is_none());
    assert!(template.get("web_search_tool_type").is_none());

    // A cache template missing supports_parallel_tool_calls gets the
    // static gpt-5.5 default backfilled (codex 0.148.0 rejects the
    // catalog without it, #6661).
    let mut stale = json!({ "slug": "gpt-5.5" });
    fill_template_fields_from_static(&mut stale);
    assert_eq!(
        stale
            .get("supports_parallel_tool_calls")
            .and_then(Value::as_bool),
        Some(true)
    );
}

#[test]
fn proxy_chat_catalog_entries_carry_reasoning_summaries_flag() {
    // End to end: a stale dynamic template, once backfilled, must yield
    // catalog entries codex 0.144.5+ can parse.
    let mut template = json!({ "slug": "gpt-5.5" });
    fill_template_fields_from_static(&mut template);
    let specs = vec![CodexCatalogModelSpec {
        model: "k3".to_string(),
        display_name: Some("Kimi K3".to_string()),
        context_window: Some(262_144),
        supports_parallel_tool_calls: None,
        input_modalities: None,
        base_instructions: None,
        reasoning_levels: None,
        default_reasoning_level: None,
    }];
    let catalog = codex_model_catalog_from_specs(
        &specs,
        &template,
        CodexCatalogToolProfile::ProxyChat,
        128_000,
    );
    assert_eq!(
        catalog["models"][0]
            .get("supports_reasoning_summaries")
            .and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        catalog["models"][0]
            .get("supports_parallel_tool_calls")
            .and_then(Value::as_bool),
        Some(true)
    );
}

#[test]
fn provider_catalog_models_do_not_inherit_hidden_template_visibility() {
    let template = json!({ "slug": "gpt-5.5", "visibility": "hide" });
    let settings = json!({
        "modelCatalog": { "models": [
            { "model": "glm-5.3-flash" },
            { "model": "glm-5.3" }
        ] }
    });
    let specs = codex_catalog_model_specs(&settings);
    let catalog = codex_model_catalog_from_specs(
        &specs,
        &template,
        CodexCatalogToolProfile::ProxyChat,
        128_000,
    );
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    for model in models {
        assert_eq!(model["visibility"], "list");
    }
    assert_eq!(template["visibility"], "hide");
}

#[test]
fn codex_model_catalog_uses_provider_models_and_context() {
    let template = json!({
        "slug": "gpt-5.5",
        "display_name": "GPT-5.5",
        "description": "Frontier model",
        "base_instructions": "gpt-5.5 base instructions",
        "model_messages": {
            "instructions_template": "gpt-5.5 instructions template",
            "instructions_variables": {
                "personality_default": "",
                "personality_friendly": "",
                "personality_pragmatic": ""
            }
        },
        "additional_speed_tiers": ["fast"],
        "service_tiers": [
            {
                "id": "priority",
                "name": "Fast",
                "description": "1.5x speed, increased usage"
            }
        ],
        "availability_nux": {
            "message": "GPT-5.5 is now available."
        },
        "upgrade": {
            "target": "gpt-5.5"
        },
        "context_window": 272000,
        "max_context_window": 272000
    });
    let settings = json!({
        "modelCatalog": {
            "models": [
                {
                    "model": "deepseek-v4-flash",
                    "displayName": "DeepSeek V4 Flash",
                    "contextWindow": "64000"
                },
                {
                    "model": "kimi-k2",
                    "display_name": "Kimi K2"
                }
            ]
        }
    });
    let specs = codex_catalog_model_specs(&settings);
    let catalog = codex_model_catalog_from_specs(
        &specs,
        &template,
        CodexCatalogToolProfile::ProxyChat,
        128_000,
    );
    let models = catalog
        .get("models")
        .and_then(|value| value.as_array())
        .expect("models should be an array");

    assert_eq!(models.len(), 2);
    assert_eq!(
        models[0].get("slug").and_then(|value| value.as_str()),
        Some("deepseek-v4-flash")
    );
    assert_eq!(
        models[0]
            .get("context_window")
            .and_then(|value| value.as_u64()),
        Some(64_000)
    );
    assert_eq!(
        models[1]
            .get("context_window")
            .and_then(|value| value.as_u64()),
        Some(128_000)
    );
    assert!(
        models[0].get("model_messages").is_some(),
        "Codex requires model_messages in custom catalogs"
    );
    assert_eq!(
        models[0]
            .get("base_instructions")
            .and_then(|value| value.as_str()),
        Some("gpt-5.5 base instructions")
    );
    assert_eq!(
        models[0].get("model_messages"),
        template.get("model_messages"),
        "custom catalog entries should keep the gpt-5.5 agent template"
    );
    assert_eq!(
        models[0].get("additional_speed_tiers"),
        Some(&json!([])),
        "generated third-party entries should not inherit OpenAI speed tiers"
    );
    assert!(
        models[0]
            .get("availability_nux")
            .is_some_and(|value| value.is_null()),
        "generated third-party entries should not inherit GPT-5.5 launch messaging"
    );
}

#[test]
fn native_responses_profile_suppresses_apply_patch_and_keeps_shell() {
    // Native (direct) /responses providers must NOT emit a freeform
    // apply_patch (type=="custom") tool — gateways like MiMo reject it.
    // The native profile uses the bundled clean template and relies on
    // shell_type="shell_command" for edits, plus per-row overrides.
    let settings = json!({
        "modelCatalog": {
            "models": [
                {
                    "model": "MiniMax-M3",
                    "displayName": "MiniMax-M3",
                    "contextWindow": 1_000_000,
                    "supportsParallelToolCalls": true,
                    "inputModalities": ["text", "image"],
                    "baseInstructions": "You are Codex, a coding agent based on MiniMax-M3."
                }
            ]
        }
    });

    let catalog =
        codex_model_catalog_from_settings(&settings, "", CodexCatalogToolProfile::NativeResponses)
            .expect("native catalog generation should not error")
            .expect("non-empty modelCatalog must yield a catalog");

    let entry = &catalog["models"][0];
    assert_eq!(
        entry.get("slug").and_then(|v| v.as_str()),
        Some("MiniMax-M3")
    );
    assert_eq!(
        entry.get("shell_type").and_then(|v| v.as_str()),
        Some("shell_command"),
        "native entries edit via shell, not the custom apply_patch tool"
    );
    assert!(
        entry.get("apply_patch_tool_type").is_none(),
        "native entries must NOT declare a freeform apply_patch tool"
    );
    // `base_instructions` is REQUIRED by Codex's catalog parser, so it must
    // be present — and the per-row official override must win over the
    // template default.
    assert_eq!(
        entry.get("base_instructions").and_then(|v| v.as_str()),
        Some("You are Codex, a coding agent based on MiniMax-M3."),
        "per-row baseInstructions override must apply (and field must exist)"
    );
    assert!(
        entry.get("model_messages").is_none(),
        "native entries must not carry the gpt-5.5 model_messages persona text"
    );
    assert_eq!(
        entry.get("supports_parallel_tool_calls"),
        Some(&json!(true)),
        "per-row supportsParallelToolCalls override must apply"
    );
    assert_eq!(
        entry.get("input_modalities"),
        Some(&json!(["text", "image"])),
        "per-row inputModalities override must apply"
    );
    assert_eq!(
        entry.get("context_window").and_then(|v| v.as_u64()),
        Some(1_000_000)
    );
}

#[test]
fn catalog_infers_image_input_independently_of_tool_profile() {
    // Start from a deliberately text-only template to prove that every
    // profile overwrites template defaults with shared capability logic.
    let template = json!({
        "input_modalities": ["text"],
        "apply_patch_tool_type": "freeform"
    });
    let specs = vec![
        CodexCatalogModelSpec {
            model: "gpt-5.4".to_string(),
            display_name: Some("GPT 5.4".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: None,
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
        CodexCatalogModelSpec {
            model: "qwen/qwen3-coder-plus".to_string(),
            display_name: Some("Qwen3 Coder Plus".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: None,
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
        CodexCatalogModelSpec {
            model: "deepseek/deepseek-v4-flash-0731".to_string(),
            display_name: Some("DeepSeek V4 Flash 0731".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: None,
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
        CodexCatalogModelSpec {
            model: "glm-5.2v".to_string(),
            display_name: Some("GLM 5.2V".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: None,
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
        CodexCatalogModelSpec {
            model: "deepseek-v4-flash".to_string(),
            display_name: Some("Explicit Visual Override".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: Some(vec!["text".to_string(), "image".to_string()]),
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
        CodexCatalogModelSpec {
            model: "custom-text-alias".to_string(),
            display_name: Some("Explicit Text Override".to_string()),
            context_window: Some(128_000),
            supports_parallel_tool_calls: None,
            input_modalities: Some(vec!["text".to_string()]),
            base_instructions: None,
            reasoning_levels: None,
            default_reasoning_level: None,
        },
    ];

    for profile in [
        CodexCatalogToolProfile::ProxyChat,
        CodexCatalogToolProfile::Copilot,
        CodexCatalogToolProfile::NativeResponses,
        CodexCatalogToolProfile::Anthropic,
    ] {
        let catalog = codex_model_catalog_from_specs(&specs, &template, profile, 128_000);
        let models = catalog["models"].as_array().expect("models array");
        let modalities = |slug: &str| {
            models
                .iter()
                .find(|entry| entry["slug"] == slug)
                .and_then(|entry| entry.get("input_modalities"))
                .cloned()
                .unwrap_or(Value::Null)
        };

        assert_eq!(modalities("gpt-5.4"), json!(["text", "image"]));
        assert_eq!(modalities("qwen/qwen3-coder-plus"), json!(["text"]));
        assert_eq!(
            modalities("deepseek/deepseek-v4-flash-0731"),
            json!(["text"]),
            "OpenRouter's dated DeepSeek Flash alias is text-only"
        );
        assert_eq!(modalities("glm-5.2v"), json!(["text", "image"]));
        assert_eq!(
            modalities("deepseek-v4-flash"),
            json!(["text", "image"]),
            "explicit provider metadata must override the text-only registry"
        );
        assert_eq!(modalities("custom-text-alias"), json!(["text"]));
    }
}

#[test]
fn copilot_catalog_uses_declared_vision_capabilities_and_infers_unknowns() {
    let settings = json!({
        "modelCatalog": {
            "models": [
                { "model": "gpt-5.6-sol", "inputModalities": ["text", "image"] },
                { "model": "gpt-5.6-terra", "inputModalities": ["text"] },
                { "model": "copilot-unknown" },
                { "model": "qwen3-coder-plus", "inputModalities": ["text", "image"] }
            ]
        }
    });
    let template = json!({
        "input_modalities": ["text"],
        "supports_image_detail_original": true
    });
    let specs = codex_catalog_model_specs(&settings);
    let catalog = codex_model_catalog_from_specs(
        &specs,
        &template,
        CodexCatalogToolProfile::Copilot,
        128_000,
    );
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 4);
    for (model, expected) in [
        ("gpt-5.6-sol", json!(["text", "image"])),
        ("gpt-5.6-terra", json!(["text"])),
        ("copilot-unknown", json!(["text", "image"])),
        ("qwen3-coder-plus", json!(["text", "image"])),
    ] {
        let entry = models.iter().find(|entry| entry["slug"] == model).unwrap();
        assert_eq!(entry["input_modalities"], expected, "{model}");
        assert_eq!(entry["supports_image_detail_original"], json!(false));
    }
}

#[test]
fn native_responses_catalog_always_carries_base_instructions() {
    // Regression guard for the "missing field `base_instructions`" parse
    // error: Codex refuses to load a model catalog whose entries lack
    // base_instructions. Synthesized presets carry no per-row override, so
    // the entry MUST inherit the template's neutral default rather than
    // dropping the field entirely.
    let settings = json!({
        "modelCatalog": { "models": [{ "model": "qwen3-coder-plus" }] }
    });

    let catalog =
        codex_model_catalog_from_settings(&settings, "", CodexCatalogToolProfile::NativeResponses)
            .expect("native catalog generation should not error")
            .expect("non-empty modelCatalog must yield a catalog");

    let base = catalog["models"][0]
        .get("base_instructions")
        .and_then(|v| v.as_str());
    assert!(
        base.is_some_and(|s| !s.trim().is_empty()),
        "every native entry must carry a non-empty base_instructions (Codex requires it)"
    );
}

#[test]
fn proxy_catalog_profiles_keep_apply_patch_and_disable_original_image_detail() {
    let template = load_codex_native_responses_template();
    let specs = vec![CodexCatalogModelSpec {
        model: "x".to_string(),
        display_name: Some("x".to_string()),
        context_window: Some(128_000),
        supports_parallel_tool_calls: None,
        input_modalities: None,
        base_instructions: None,
        reasoning_levels: None,
        default_reasoning_level: None,
    }];
    let mut proxy_template = template.clone();
    proxy_template["apply_patch_tool_type"] = json!("freeform");
    proxy_template["supports_image_detail_original"] = json!(true);
    for profile in [
        CodexCatalogToolProfile::ProxyChat,
        CodexCatalogToolProfile::Copilot,
    ] {
        let catalog = codex_model_catalog_from_specs(&specs, &proxy_template, profile, 128_000);
        assert_eq!(
            catalog["models"][0]["apply_patch_tool_type"],
            json!("freeform")
        );
        assert_eq!(
            catalog["models"][0]["supports_image_detail_original"],
            json!(false)
        );
    }
}

#[test]
fn copilot_catalog_preserves_context_and_explicit_parallel_capabilities() {
    let settings = json!({
        "modelCatalog": {
            "models": [
                { "model": "claude-sonnet-5", "contextWindow": 400000 },
                { "model": "parallel-model", "supportsParallelToolCalls": true },
                { "model": "serial-model", "supports_parallel_tool_calls": false }
            ]
        }
    });
    let template = load_codex_classic_tool_template();
    assert_eq!(template["supports_parallel_tool_calls"], json!(true));
    let catalog = codex_model_catalog_from_specs(
        &codex_catalog_model_specs(&settings),
        &template,
        CodexCatalogToolProfile::Copilot,
        128_000,
    );
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 3);
    assert_eq!(models[0]["context_window"], json!(400000));
    assert_eq!(models[0]["max_context_window"], json!(400000));
    for (entry, parallel) in models.iter().zip([false, true, false]) {
        assert_eq!(entry["supports_parallel_tool_calls"], json!(parallel));
        assert!(entry["base_instructions"].is_string());
        for key in CODEX_CATALOG_PARSER_REQUIRED_FIELDS {
            assert!(entry.get(*key).is_some(), "{key} is required by Codex");
        }
    }
}

/// 「打开终端」给没配目录的卡盖掉上一家留下的指针时生成的单模型目录，Lite 同样跟 Codex
/// 的默认走（#9665）；走转换的卡、对不上官方条目的模型仍不用 Lite。
#[test]
fn single_model_catalog_follows_codex_responses_lite_default() {
    let lite = |model: &str, profile| {
        with_official_models(official_gpt_rows(), || {
            codex_single_model_catalog(model, "", profile).unwrap()["models"][0]
                ["use_responses_lite"]
                .clone()
        })
    };
    assert_eq!(
        lite("gpt-6-sol", CodexCatalogToolProfile::NativeResponses),
        json!(true)
    );
    assert_eq!(
        lite("gpt-6-sol", CodexCatalogToolProfile::ProxyChat),
        json!(false)
    );
    assert_ne!(
        lite("kimi-k2", CodexCatalogToolProfile::NativeResponses),
        json!(true)
    );
}

#[test]
fn native_rows_get_the_old_instructions_field_and_missing_required_fields() {
    let rows = normalize_codex_native_rows(vec![
        // 0.158 缓存的形状：只有新的指令字段。
        native_row(
            "gpt-6-sol",
            json!({ "model_messages": { "instructions_template": "You are Codex." } }),
        ),
        // 空串也照抄。
        native_row(
            "gpt-6-luna",
            json!({ "model_messages": { "instructions_template": "" } }),
        ),
        // 缺必填字段就补，已有值不覆盖。
        native_row(
            "gpt-5.5",
            json!({
                "supports_parallel_tool_calls": null,
                "base_instructions": "old",
            }),
        ),
        native_row(
            "both",
            json!({
                "base_instructions": "old",
                "model_messages": { "instructions_template": "new" },
            }),
        ),
    ])
    .expect("valid rows");
    assert_eq!(rows[0]["base_instructions"], "You are Codex.");
    assert_eq!(rows[0]["supports_parallel_tool_calls"], false);
    assert_eq!(rows[0]["comp_hash"], "3000", "native fields stay");
    assert_eq!(rows[1]["base_instructions"], "");
    assert_eq!(rows[2]["base_instructions"], "old");
    assert!(rows[2]["supports_parallel_tool_calls"].is_boolean());
    assert_eq!(rows[3]["base_instructions"], "old");
    assert_eq!(rows[3]["model_messages"]["instructions_template"], "new");
}

#[test]
fn one_bad_native_row_rejects_the_whole_source() {
    let good = native_row("gpt-5.5", json!({ "base_instructions": "x" }));
    for bad in [
        native_row("no-instructions", json!({})),
        native_row("", json!({ "base_instructions": "x" })),
    ] {
        assert!(
            normalize_codex_native_rows(vec![good.clone(), bad.clone()]).is_none(),
            "{bad}"
        );
    }
    assert!(normalize_codex_native_rows(Vec::new()).is_none());
}

#[test]
fn classic_tool_template_keeps_the_classic_tool_contract() {
    let template = load_codex_classic_tool_template();
    assert_eq!(template["slug"], "gpt-5.5");
    // 转换层照着这套工具写：freeform apply_patch、unified_exec，带 Skills / 插件使用说明。
    assert_eq!(template["apply_patch_tool_type"], "freeform");
    assert_eq!(template["shell_type"], "unified_exec");
    assert_eq!(template["include_skills_usage_instructions"], true);
    assert_eq!(template["include_plugin_usage_instructions"], true);
    // 新官方条目才有的 code mode / v2 子代理 / 实验工具，不能被带给第三方模型。
    assert!(template.get("tool_mode").is_none());
    assert!(template.get("multi_agent_version").is_none());
    assert_eq!(template["experimental_supported_tools"], json!([]));
    assert_eq!(template["visibility"], "list");
}

#[test]
#[serial]
fn proxy_chat_catalog_ignores_codex_models_cache() {
    let home = TestHome::new();
    let codex_dir = home.path().join(".codex");
    std::fs::create_dir_all(&codex_dir).expect("create codex dir");
    std::fs::write(
        codex_dir.join("models_cache.json"),
        json!({ "models": [{
            "slug": "gpt-5.5",
            "visibility": "hide",
            "shell_type": "shell_command",
            "tool_mode": "code_mode_only",
            "base_instructions": "cached"
        }] })
        .to_string(),
    )
    .expect("write models cache");

    let settings = json!({ "modelCatalog": { "models": [{ "model": "glm-5.3" }] } });
    let config_text = "model_provider = \"custom\"\nmodel = \"glm-5.3\"\n\n[model_providers.custom]\nname = \"x\"\nbase_url = \"https://open.bigmodel.cn/api/coding/paas/v4\"\nwire_api = \"chat\"\n";
    let catalog = codex_model_catalog_from_settings(
        &settings,
        config_text,
        CodexCatalogToolProfile::ProxyChat,
    )
    .expect("build catalog")
    .expect("catalog");
    let entry = &catalog["models"][0];
    assert_eq!(entry["slug"], "glm-5.3");
    assert_eq!(entry["shell_type"], "unified_exec");
    assert!(entry.get("tool_mode").is_none());
    assert_ne!(entry["base_instructions"], "cached");
}

#[test]
fn static_template_has_required_keys() {
    let template = load_codex_classic_tool_template();
    for key in &[
        "model_messages",
        "base_instructions",
        "context_window",
        "display_name",
    ] {
        assert!(
            template.get(key).is_some(),
            "static template must contain key '{key}'"
        );
    }
}
