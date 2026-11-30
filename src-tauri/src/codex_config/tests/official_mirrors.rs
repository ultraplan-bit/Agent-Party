//! Official mirrors regressions.

use super::*;

#[test]
fn official_models_match_like_codex() {
    let rows = official_gpt_rows();
    let found = |model: &str| {
        find_codex_official_model(model, &rows)
            .and_then(|row| row["slug"].as_str())
            .map(str::to_string)
    };
    // 最长前缀。
    assert_eq!(found("gpt-6-sol").as_deref(), Some("gpt-6-sol"));
    assert_eq!(found("gpt-6-sol-high").as_deref(), Some("gpt-6-sol"));
    assert_eq!(found("gpt-6-luna").as_deref(), Some("gpt-6"));
    // 去掉一层简单的命名空间。
    assert_eq!(found("openai/gpt-5.5").as_deref(), Some("gpt-5.5"));
    assert_eq!(found("my_relay-1/gpt-6-sol").as_deref(), Some("gpt-6-sol"));
    assert_eq!(found("a/b/gpt-5.5"), None);
    assert_eq!(found("bad ns/gpt-5.5"), None);
    assert_eq!(found("/gpt-5.5"), None);
    // 区分大小写，和 Codex 一样。
    assert_eq!(found("GPT-5.5"), None);
    assert_eq!(found("gpt-5"), None);
    assert_eq!(found("glm-5"), None);
}

#[test]
fn native_gpt_rows_mirror_the_official_entry() {
    let models = with_official_models(official_gpt_rows(), || {
        catalog_for(
            json!([
                // 未声明覆盖时，提示词、工具、思考档位和窗口保持官方值。
                { "model": "gpt-6-sol" },
                { "model": "glm-5" }
            ]),
            "",
            CodexCatalogToolProfile::NativeResponses,
        )
    });

    let gpt = &models[0];
    assert_eq!(gpt["slug"], "gpt-6-sol");
    assert_eq!(gpt["display_name"], "GPT-6-SOL");
    assert_eq!(
        gpt["model_messages"]["instructions_template"],
        "GPT-6 Sol prompt"
    );
    assert_eq!(gpt["apply_patch_tool_type"], "freeform");
    assert_eq!(gpt["web_search_tool_type"], "text_and_image");
    assert_eq!(gpt["tool_mode"], "code_mode_only");
    assert_eq!(gpt["context_window"], 272_000);
    assert_eq!(gpt["max_context_window"], 872_000);
    assert_eq!(gpt["auto_compact_token_limit"], 244_800);
    assert_eq!(gpt["default_reasoning_level"], "low");
    assert_eq!(gpt["supported_reasoning_levels"][1]["effort"], "xhigh");
    assert_eq!(gpt["supports_image_detail_original"], true);
    // 官方账号、官方后端的字段改掉。
    assert_eq!(gpt["use_responses_lite"], false);
    assert_eq!(gpt["visibility"], "list");
    assert_eq!(gpt["service_tiers"], json!([]));
    assert_eq!(gpt["additional_speed_tiers"], json!([]));
    assert_eq!(gpt["upgrade"], Value::Null);
    assert_eq!(gpt["priority"], 1000);

    // 没命中的行照旧：通用模板、去掉 custom 工具。
    let glm = &models[1];
    assert_eq!(glm["slug"], "glm-5");
    assert_eq!(glm["priority"], 1001);
    assert!(glm.get("model_messages").is_none());
    assert!(glm.get("apply_patch_tool_type").is_none());
    assert_eq!(glm["shell_type"], "shell_command");
}

#[test]
fn aliases_keep_their_own_name() {
    let models = with_official_models(official_gpt_rows(), || {
        catalog_for(
            json!([{ "model": "openai/gpt-5.5" }, { "model": "gpt-6-sol-high" }]),
            "",
            CodexCatalogToolProfile::NativeResponses,
        )
    });
    assert_eq!(models[0]["slug"], "openai/gpt-5.5");
    assert_eq!(models[0]["display_name"], "openai/gpt-5.5");
    assert_eq!(
        models[0]["model_messages"]["instructions_template"],
        "GPT-5.5 prompt"
    );
    assert_eq!(models[1]["slug"], "gpt-6-sol-high");
    assert_eq!(models[1]["display_name"], "gpt-6-sol-high");
    assert_eq!(
        models[1]["model_messages"]["instructions_template"],
        "GPT-6 Sol prompt"
    );
}

#[test]
fn proxy_chat_gpt_rows_mirror_but_never_send_original_image_detail() {
    let models = with_official_models(official_gpt_rows(), || {
        catalog_for(
            json!([{ "model": "gpt-6-sol" }]),
            "",
            CodexCatalogToolProfile::ProxyChat,
        )
    });
    assert_eq!(
        models[0]["model_messages"]["instructions_template"],
        "GPT-6 Sol prompt"
    );
    assert_eq!(models[0]["apply_patch_tool_type"], "freeform");
    assert_eq!(models[0]["use_responses_lite"], false);
    assert_eq!(models[0]["supports_image_detail_original"], false);
}

#[test]
fn anthropic_and_deepseek_rows_do_not_mirror_openai() {
    let (anthropic, deepseek) = with_official_models(official_gpt_rows(), || {
        (
            catalog_for(
                json!([{ "model": "gpt-6-sol" }]),
                "",
                CodexCatalogToolProfile::Anthropic,
            ),
            catalog_for(
                json!([{ "model": "gpt-6-sol" }]),
                DEEPSEEK_NATIVE_CONFIG,
                CodexCatalogToolProfile::NativeResponses,
            ),
        )
    });
    // Responses→Anthropic 的转换会丢掉 custom 工具：照旧用通用模板。
    assert!(anthropic[0].get("model_messages").is_none());
    assert!(anthropic[0].get("apply_patch_tool_type").is_none());
    // DeepSeek 官方网关按它自己的目录。
    assert_ne!(
        deepseek[0]["model_messages"]["instructions_template"],
        "GPT-6 Sol prompt"
    );
}
