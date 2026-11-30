use super::super::models::{
    extract_copilot_parallel_tool_calls, extract_copilot_prompt_limit,
    extract_copilot_reasoning_effort, extract_copilot_vision,
};
use super::*;

#[test]
fn extracts_model_capabilities_and_supported_endpoints() {
    let item: CopilotModelsResponseItem = serde_json::from_value(serde_json::json!({
        "id": "gpt-5.6",
        "name": "GPT-5.6",
        "vendor": "OpenAI",
        "model_picker_enabled": true,
        "supported_endpoints": ["/responses", "/chat/completions"],
        "capabilities": {
            "limits": {
                "max_prompt_tokens": 922000,
                "max_context_window_tokens": 400000
            },
            "supports": {
                "parallel_tool_calls": true,
                "vision": true,
                "reasoning_effort": ["none", "low", "turbo", "max", 7]
            }
        }
    }))
    .unwrap();

    assert_eq!(
        extract_copilot_prompt_limit(item.capabilities.as_ref()),
        Some(922_000)
    );
    assert_eq!(
        extract_copilot_parallel_tool_calls(item.capabilities.as_ref()),
        Some(true)
    );
    assert_eq!(
        extract_copilot_vision(item.capabilities.as_ref()),
        Some(true)
    );
    assert_eq!(
        extract_copilot_reasoning_effort(item.capabilities.as_ref()),
        Some(vec![
            CopilotReasoningEffort::None,
            CopilotReasoningEffort::Low,
            CopilotReasoningEffort::Max,
        ])
    );
    assert_eq!(
        item.supported_endpoints,
        vec!["/responses", "/chat/completions"]
    );
}

#[test]
fn vision_capability_preserves_false_and_unknown() {
    assert_eq!(extract_copilot_vision(None), None);
    for (capabilities, expected) in [
        (serde_json::json!({}), None),
        (serde_json::json!({ "supports": {} }), None),
        (
            serde_json::json!({ "supports": { "vision": true } }),
            Some(true),
        ),
        (
            serde_json::json!({ "supports": { "vision": false } }),
            Some(false),
        ),
        (serde_json::json!({ "supports": { "vision": null } }), None),
        (
            serde_json::json!({ "supports": { "vision": "true" } }),
            None,
        ),
        (serde_json::json!({ "supports": { "vision": 1 } }), None),
        (serde_json::json!({ "supports": { "vision": [] } }), None),
    ] {
        assert_eq!(
            extract_copilot_vision(Some(&capabilities)),
            expected,
            "{capabilities}"
        );
    }
}

#[test]
fn prompt_limit_falls_back_to_positive_context_window() {
    let capabilities = serde_json::json!({
        "limits": {
            "max_prompt_tokens": 0,
            "max_context_window_tokens": 400000
        }
    });

    assert_eq!(
        extract_copilot_prompt_limit(Some(&capabilities)),
        Some(400_000)
    );
}

#[test]
fn reasoning_effort_preserves_absent_and_explicit_empty_capabilities() {
    assert_eq!(extract_copilot_reasoning_effort(None), None);
    assert_eq!(
        extract_copilot_reasoning_effort(Some(&serde_json::json!({
            "supports": { "reasoning_effort": [] }
        }))),
        Some(Vec::new())
    );
}

#[test]
fn serializes_optional_live_model_capabilities() {
    let model = CopilotModel {
        id: "gpt-5.6-sol".to_string(),
        name: "GPT-5.6 Sol".to_string(),
        vendor: "OpenAI".to_string(),
        model_picker_enabled: true,
        context_window: Some(922_000),
        supported_endpoints: vec!["/responses".to_string()],
        supports_parallel_tool_calls: Some(true),
        supports_vision: Some(true),
        reasoning_effort: Some(vec![
            CopilotReasoningEffort::None,
            CopilotReasoningEffort::Xhigh,
            CopilotReasoningEffort::Max,
        ]),
    };

    assert_eq!(
        serde_json::to_value(model).unwrap(),
        serde_json::json!({
            "id": "gpt-5.6-sol",
            "name": "GPT-5.6 Sol",
            "vendor": "OpenAI",
            "model_picker_enabled": true,
            "context_window": 922000,
            "supported_endpoints": ["/responses"],
            "supports_parallel_tool_calls": true,
            "supports_vision": true,
            "reasoning_effort": ["none", "xhigh", "max"]
        })
    );
}

#[test]
fn vision_capability_serialization_preserves_false_and_unknown() {
    let mut model: CopilotModel = serde_json::from_value(serde_json::json!({
        "id": "copilot-model",
        "name": "Copilot Model",
        "vendor": "OpenAI",
        "model_picker_enabled": true
    }))
    .unwrap();
    assert_eq!(model.supports_vision, None);
    assert!(serde_json::to_value(&model)
        .unwrap()
        .get("supports_vision")
        .is_none());

    model.supports_vision = Some(false);
    let serialized = serde_json::to_value(model).unwrap();
    assert_eq!(serialized["supports_vision"], serde_json::json!(false));
    assert_eq!(
        serde_json::from_value::<CopilotModel>(serialized)
            .unwrap()
            .supports_vision,
        Some(false)
    );
}
