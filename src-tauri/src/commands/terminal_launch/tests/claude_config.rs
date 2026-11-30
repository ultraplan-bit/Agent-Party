use super::*;

#[cfg(unix)]
#[test]
fn claude_terminal_config_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let launch = claude_terminal_launch(
        &[("ANTHROPIC_AUTH_TOKEN".into(), "t".into())],
        "p",
        "P",
        &Default::default(),
    )
    .unwrap();
    let file = &launch.cleanup[0];
    assert_eq!(
        std::fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        launch.args,
        vec![
            "--settings".to_string(),
            file.to_string_lossy().into_owned()
        ]
    );
    std::fs::remove_file(file).unwrap();
}

#[test]
fn claude_terminal_config_writes_the_cards_own_model_picker() {
    let read = |env: &[(&str, &str)]| {
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let launch = claude_terminal_launch(&env, "p", "DeepSeek", &Default::default()).unwrap();
        let file = &launch.cleanup[0];
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        std::fs::remove_file(file).unwrap();
        value["modelPicker"].clone()
    };

    // 卡上显式配了档位：只列这几档，`model` 写档位别名。
    let picker = read(&[
        ("ANTHROPIC_MODEL", "deepseek-v4-pro"),
        ("ANTHROPIC_DEFAULT_OPUS_MODEL", "deepseek-v4-pro[1M]"),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "deepseek-v4-flash"),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME", "Flash"),
    ]);
    assert_eq!(
        picker,
        serde_json::json!({
            "replaceBuiltInOptions": true,
            "options": [
                {
                    "model": "opus",
                    "label": "Opus · deepseek-v4-pro",
                    "description": "DeepSeek · deepseek-v4-pro · 1M",
                },
                {
                    "model": "haiku",
                    "label": "Haiku · Flash",
                    "description": "DeepSeek · deepseek-v4-flash",
                },
            ],
        })
    );

    // 一档都没配：空菜单，挡住用户级菜单，显示内置的。
    let picker = read(&[("ANTHROPIC_MODEL", "deepseek-v4-pro")]);
    assert_eq!(
        picker,
        serde_json::json!({ "replaceBuiltInOptions": false, "options": [] })
    );
}

#[test]
fn claude_terminal_config_shadows_what_the_switch_clears() {
    let drops = crate::services::provider::SwitchDrops {
        env: serde_json::json!({
            "ANTHROPIC_AUTH_TOKEN": "PROXY_MANAGED",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "ccs-claude-kimi--k3[1M]",
        })
        .as_object()
        .unwrap()
        .clone(),
        top: serde_json::json!({
            "model": "ccs-claude-kimi--k3[1M]",
            "modelOverrides": { "a": "b" },
            "modelPicker": { "replaceBuiltInOptions": true, "options": [] },
        })
        .as_object()
        .unwrap()
        .clone(),
    };
    let launch = claude_terminal_launch(
        &[
            ("ANTHROPIC_API_KEY".into(), "sk".into()),
            (
                "ANTHROPIC_DEFAULT_OPUS_MODEL".into(),
                "deepseek-v4-pro".into(),
            ),
        ],
        "p",
        "DeepSeek",
        &drops,
    )
    .unwrap();
    let file = &launch.cleanup[0];
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    std::fs::remove_file(file).unwrap();

    // 卡上有的照写，没有的写空值挡住用户级的。
    assert_eq!(value["env"]["ANTHROPIC_API_KEY"], "sk");
    assert_eq!(
        value["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL"],
        "deepseek-v4-pro"
    );
    assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "");
    assert_eq!(value["model"], "");
    assert_eq!(value["modelOverrides"], serde_json::json!({}));
    // 菜单写卡自己的，不是空对象。
    assert_eq!(value["modelPicker"]["options"][0]["model"], "opus");
}

#[test]
fn claude_terminal_config_without_drops_writes_only_the_card() {
    let launch = claude_terminal_launch(
        &[("ANTHROPIC_MODEL".into(), "deepseek-v4-pro".into())],
        "p",
        "DeepSeek",
        &Default::default(),
    )
    .unwrap();
    let file = &launch.cleanup[0];
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    std::fs::remove_file(file).unwrap();
    let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["env", "modelPicker"]);
    assert_eq!(
        value["modelPicker"],
        serde_json::json!({ "replaceBuiltInOptions": false, "options": [] })
    );
}
