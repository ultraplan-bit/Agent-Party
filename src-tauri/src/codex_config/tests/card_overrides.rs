//! Card overrides regressions.

use super::*;

fn auto_review_overrides(catalog: &Value) -> Vec<Option<&str>> {
    catalog["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row.get("auto_review_model_override")
                .and_then(Value::as_str)
        })
        .collect()
}

/// 卡上选的自动审批模型写进这张卡目录的每一行（主模型可以是任何一行）；不在模型列表里
/// 就不写，用 Codex 的默认。
#[test]
fn card_auto_review_model_is_written_to_every_catalog_row() {
    let config = "model = \"deepseek-v4-pro\"\n";
    let settings = |auto_review: &str| {
        json!({
            "modelCatalog": {
                "models": [
                    { "model": "deepseek-v4-pro" },
                    { "model": "deepseek-v4-flash" }
                ],
                "autoReviewModel": auto_review
            }
        })
    };
    let profile = CodexCatalogToolProfile::NativeResponses;

    let catalog =
        codex_model_catalog_from_settings(&settings(" deepseek-v4-flash "), config, profile)
            .unwrap()
            .expect("catalog");
    assert_eq!(
        auto_review_overrides(&catalog),
        vec![Some("deepseek-v4-flash"); 2]
    );

    for not_written in ["", "codex-auto-review"] {
        let catalog = codex_model_catalog_from_settings(&settings(not_written), config, profile)
            .unwrap()
            .expect("catalog");
        assert_eq!(
            auto_review_overrides(&catalog),
            vec![None; 2],
            "{not_written:?}"
        );
    }
}

/// 读回 live 目录时还原卡上选的审批模型；聚合设置写的 `ccs-*`、各行不一致的都不还原。
#[test]
fn simplified_catalog_restores_the_card_auto_review_model() {
    let catalog = |overrides: [&str; 2]| {
        json!({ "models": [
            { "slug": "deepseek-v4-pro", "auto_review_model_override": overrides[0] },
            { "slug": "deepseek-v4-flash", "auto_review_model_override": overrides[1] }
        ]})
        .to_string()
    };
    let restored = |overrides| {
        build_simplified_catalog_from_texts("", &catalog(overrides))
            .expect("entries")
            .get("autoReviewModel")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    assert_eq!(
        restored(["deepseek-v4-flash", "deepseek-v4-flash"]).as_deref(),
        Some("deepseek-v4-flash")
    );
    assert_eq!(restored(["ccs-kimi/k3", "ccs-kimi/k3"]), None);
    assert_eq!(restored(["deepseek-v4-flash", "deepseek-v4-pro"]), None);

    let plain = r#"{ "models": [{ "slug": "deepseek-v4-pro" }] }"#;
    assert!(build_simplified_catalog_from_texts("", plain)
        .expect("entries")
        .get("autoReviewModel")
        .is_none());
}

#[test]
fn card_can_keep_official_speed_tiers_on_native_gpt_rows() {
    let catalog = |keep: bool, profile| {
        let settings = json!({ "modelCatalog": {
            "models": [{ "model": "gpt-6-sol" }, { "model": "glm-5" }],
            "officialSpeedTiers": keep
        }});
        with_official_models(official_gpt_rows(), || {
            codex_model_catalog_from_settings(&settings, "", profile)
                .unwrap()
                .unwrap()
        })
    };
    let tiers = |catalog: &Value, row: usize| {
        (
            catalog["models"][row]["additional_speed_tiers"].clone(),
            catalog["models"][row]["service_tiers"].clone(),
        )
    };
    let official = (
        json!(["fast"]),
        json!([{ "id": "priority", "name": "Fast" }]),
    );
    let cleared = (json!([]), json!([]));

    let kept = catalog(true, CodexCatalogToolProfile::NativeResponses);
    assert_eq!(tiers(&kept, 0), official);
    // 模板生成的非 GPT 行没有官方档可还。
    assert_eq!(tiers(&kept, 1), cleared);
    // 默认关；Chat 转换会把 service_tier 转给不认它的上游，开了也不还。
    assert_eq!(
        tiers(&catalog(false, CodexCatalogToolProfile::NativeResponses), 0),
        cleared
    );
    assert_eq!(
        tiers(&catalog(true, CodexCatalogToolProfile::ProxyChat), 0),
        cleared
    );

    // 反向解析把开关还原到卡上，镜像行照旧只还原模型名。
    let restored = |catalog: &Value| {
        with_official_models(official_gpt_rows(), || {
            build_simplified_catalog_from_texts("", &catalog.to_string()).expect("entries")
        })
    };
    let simplified = restored(&kept);
    assert_eq!(simplified["officialSpeedTiers"], true);
    assert_eq!(simplified["models"][0], json!({ "model": "gpt-6-sol" }));
    assert!(
        restored(&catalog(false, CodexCatalogToolProfile::NativeResponses))
            .get("officialSpeedTiers")
            .is_none()
    );
}
