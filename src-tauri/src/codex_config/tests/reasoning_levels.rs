//! Reasoning levels regressions.

use super::*;

#[test]
fn native_responses_catalog_honors_per_model_reasoning_levels() {
    // The native template only declares none/high. A per-model
    // reasoningLevels override must replace supported_reasoning_levels and
    // pick a sensible default_reasoning_level.
    let settings = json!({
        "modelCatalog": {
            "models": [
                {
                    "model": "deepseek-v4-flash",
                    "reasoningLevels": ["none", "low", "medium", "high", "xhigh", "max"],
                    "defaultReasoningLevel": "xhigh"
                },
                {
                    "model": "no-default-model",
                    "reasoningLevels": ["low", "medium", "high"]
                },
                {
                    "model": "template-default-model",
                    "reasoningLevels": ["none", "high", "xhigh"]
                },
                {
                    "model": "dirty-levels",
                    "reasoningLevels": ["none", "bogus", "high", ""]
                },
                {
                    "model": "unordered-model",
                    "reasoningLevels": ["xhigh", "low", "bogus", "low"],
                    "defaultReasoningLevel": "bogus"
                },
                {
                    "model": "single-none-model",
                    "reasoningLevels": ["none"]
                },
                {
                    "model": "absent-levels-model"
                }
            ]
        }
    });

    let catalog =
        codex_model_catalog_from_settings(&settings, "", CodexCatalogToolProfile::NativeResponses)
            .expect("catalog generation should not error")
            .expect("non-empty modelCatalog must yield a catalog");

    let models = catalog["models"].as_array().expect("models array");
    let efforts = |index: usize| -> Vec<String> {
        models[index]["supported_reasoning_levels"]
            .as_array()
            .expect("supported_reasoning_levels array")
            .iter()
            .filter_map(|level| level.get("effort").and_then(|v| v.as_str()))
            .map(str::to_string)
            .collect()
    };

    // Explicit default wins.
    assert_eq!(
        efforts(0),
        vec!["none", "low", "medium", "high", "xhigh", "max"]
    );
    assert_eq!(
        models[0]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("xhigh")
    );

    // No explicit default: falls back to the last (highest) declared level.
    assert_eq!(efforts(1), vec!["low", "medium", "high"]);
    assert_eq!(
        models[1]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("high")
    );

    // Template default ("high") is kept when it is still in the list.
    assert_eq!(efforts(2), vec!["none", "high", "xhigh"]);
    assert_eq!(
        models[2]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("high")
    );

    // Unknown / empty efforts are dropped; the default still resolves to
    // a supported level (the template default, "high").
    assert_eq!(efforts(3), vec!["none", "high"]);
    assert_eq!(
        models[3]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("high")
    );

    // Declaration order is normalized to canonical order, duplicates and
    // an unknown explicit default are dropped, and the fallback picks the
    // highest supported level in canonical order (not the last declared
    // one, and never an unknown effort).
    assert_eq!(efforts(4), vec!["low", "xhigh"]);
    assert_eq!(
        models[4]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("xhigh")
    );

    // A single declared level collapses the picker: Codex applies the only
    // level directly instead of offering a choice. The template default
    // ("high") is no longer in the list, so the default falls back to the
    // highest supported level, i.e. "none". This is how a model that
    // ignores reasoning effort must be declared — leaving
    // `reasoningLevels` out inherits the template's none/high pair and
    // re-exposes the very picker we want to avoid.
    assert_eq!(efforts(5), vec!["none"]);
    assert_eq!(
        models[5]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("none")
    );

    // Guards the inheritance the comment above depends on: with no
    // declaration at all the entry keeps the native template's none/high
    // pair and its "high" default.
    assert_eq!(efforts(6), vec!["none", "high"]);
    assert_eq!(
        models[6]
            .get("default_reasoning_level")
            .and_then(|v| v.as_str()),
        Some("high")
    );
}
