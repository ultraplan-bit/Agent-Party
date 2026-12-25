use super::*;

#[test]
fn codebuddy_launch_uses_its_dedicated_config_dir_and_cli_permission_flag() {
    let mut launch = codebuddy_terminal_launch().unwrap();
    assert_eq!(launch.program, "codebuddy");
    assert!(launch.args.is_empty());
    assert_eq!(launch.batch_command, "call codebuddy");
    assert_eq!(
        launch.env,
        vec![(
            "CODEBUDDY_CONFIG_DIR",
            Some(
                crate::codebuddy_config::data_dir()
                    .to_string_lossy()
                    .into_owned()
            )
        )]
    );
    launch.skip_permissions();
    assert_eq!(launch.args, vec!["--dangerously-skip-permissions"]);
    assert_eq!(
        launch.batch_command,
        "call codebuddy --dangerously-skip-permissions"
    );
}

#[test]
fn grok_launch_runs_plain_grok_against_the_managed_home() {
    let mut launch = grok_launch("/home/me/.grok".to_string());
    launch.skip_permissions();
    launch
        .append_user_args(vec!["--model".to_string(), "grok-4.6".to_string()])
        .unwrap();
    assert_eq!(launch.program, "grok");
    assert_eq!(launch.args, vec!["--always-approve", "--model", "grok-4.6"]);
    assert_eq!(
        launch.batch_command,
        "call grok --always-approve \"%AGENT_PARTY_ARG0%\" \"%AGENT_PARTY_ARG1%\""
    );
    assert_eq!(
        launch.env,
        vec![("GROK_HOME", Some("/home/me/.grok".to_string()))]
    );
    assert!(unix_launch_command(&launch).starts_with(
        "env -u AGENT_PARTY_LAUNCH_ENV_0 GROK_HOME=\"$AGENT_PARTY_LAUNCH_ENV_0\" grok "
    ));
}

#[test]
fn codex_launch_passes_overrides_as_separate_arguments() {
    let mut launch = codex_launch(
        "Kimi",
        vec![
            "model_provider='custom'".to_string(),
            "model_providers.custom={name='K',base_url='https://k.example/v1?a=1&b=2'}".to_string(),
        ],
        vec![("AGENT_PARTY_CODEX_API_KEY", Some("sk-kimi".to_string()))],
        Vec::new(),
    )
    .unwrap();
    launch.skip_permissions();
    assert_eq!(
        launch.args,
        vec![
            "-c",
            "model_provider='custom'",
            "-c",
            "model_providers.custom={name='K',base_url='https://k.example/v1?a=1&b=2'}",
            "--dangerously-bypass-approvals-and-sandbox",
        ]
    );
    assert!(!unix_launch_command(&launch).contains("sk-kimi"));
    assert_eq!(
        launch.batch_command,
        "call codex -c \"%AGENT_PARTY_CODEX_C0%\" -c \"%AGENT_PARTY_CODEX_C1%\" --dangerously-bypass-approvals-and-sandbox"
    );
    assert_eq!(launch.batch_vars[1].0, "AGENT_PARTY_CODEX_C1");

    let plain = codex_launch("Kimi", Vec::new(), Vec::new(), Vec::new()).unwrap();
    assert_eq!(plain.batch_command, "call codex");
    assert!(plain.args.is_empty());
}

#[test]
fn agy_login_launch_picks_the_model_for_this_session_only() {
    let mut row = crate::provider::Provider::with_id(
        "login".into(),
        "Google".into(),
        serde_json::json!({"env":{},"config":{"model":{"name":"Gemini 3.1 Pro (High)"}}}),
        None,
    );
    row.category = Some("official".into());
    let launch = agy_terminal_launch(&row).unwrap();
    assert!(launch.env.is_empty());
    assert_eq!(launch.detail, None);
    assert_eq!(
        unix_launch_command(&launch),
        "agy '--model=Gemini 3.1 Pro (High)'"
    );
    assert_eq!(
        launch.batch_command,
        format!("agy \"--model=%{AGY_MODEL_BATCH_VAR}%\"")
    );
    assert_eq!(
        launch.batch_vars,
        vec![(AGY_MODEL_BATCH_VAR, "Gemini 3.1 Pro (High)".to_string())]
    );
    // 带了 `--model` 的官方卡也没有私有目录，会话恢复不会把它当成 Key 卡（在开终端前就报错）。
    assert!(open_agy_resume_terminal(&row, "abc", None).is_err());

    row.settings_config = serde_json::json!({"env":{},"config":{}});
    let launch = agy_terminal_launch(&row).unwrap();
    assert_eq!(unix_launch_command(&launch), "agy");
    assert_eq!(launch.batch_command, "agy");
}

fn copilot_byok_launch(settings: serde_json::Value) -> crate::copilot_config::CopilotLaunch {
    crate::copilot_config::prepare_launch("relay", &settings).unwrap()
}

#[test]
fn copilot_byok_launch_selects_the_card_model_and_clears_byok_variables() {
    let launch = copilot_byok_launch(serde_json::json!({
        "provider": {"baseUrl":"https://relay.test/v1","apiKey":"fixture-key","wireApi":"responses"},
        "models": [{"id":"gpt-5.4"}]
    }));
    let launch = copilot_launch_command("Relay", launch).unwrap();
    let command = unix_launch_command(&launch);
    assert!(
        command.ends_with(" copilot --model=relay/gpt-5.4"),
        "{command}"
    );
    assert!(!command.contains("fixture-key"), "{command}");
    // providers.json is ignored while any COPILOT_PROVIDER_* is set, so all are cleared.
    for key in crate::copilot_config::BYOK_ENV_KEYS {
        assert!(command.contains(&format!("-u {key}")), "{key}: {command}");
    }
    assert!(command.contains("-u COPILOT_MODEL"), "{command}");
    let env_file = unix_launch_env_file(&launch);
    assert!(!env_file.contains("fixture-key"));
    assert_eq!(
        launch.batch_command,
        format!("call copilot \"--model=%{COPILOT_MODEL_BATCH_VAR}%\"")
    );
    assert_eq!(
        launch.batch_vars,
        vec![(COPILOT_MODEL_BATCH_VAR, "relay/gpt-5.4".to_string())]
    );
}

#[test]
fn copilot_launch_passes_the_card_reasoning_effort() {
    let launch = copilot_byok_launch(serde_json::json!({
        "provider": {"baseUrl":"https://relay.test/v1","apiKey":"fixture-key","wireApi":"responses"},
        "models": [{"id":"deepseek-v4-flash"}],
        "reasoningEffort":"none"
    }));
    let mut launch = copilot_launch_command("Relay", launch).unwrap();
    assert!(
        unix_launch_command(&launch)
            .ends_with(" copilot --model=relay/deepseek-v4-flash --reasoning-effort=none"),
        "{}",
        unix_launch_command(&launch)
    );
    assert_eq!(
        launch.batch_command,
        format!("call copilot \"--model=%{COPILOT_MODEL_BATCH_VAR}%\" --reasoning-effort=none")
    );

    launch.skip_permissions();
    assert!(
        unix_launch_command(&launch).ends_with(" --reasoning-effort=none --allow-all"),
        "{}",
        unix_launch_command(&launch)
    );
    assert!(launch
        .batch_command
        .ends_with(" --reasoning-effort=none --allow-all"));

    // 「打开终端」里的附加参数接在 `--allow-all` 后面
    launch
        .append_user_args(vec!["--add-dir".into(), "/tmp/a b".into()])
        .unwrap();
    assert!(
        unix_launch_command(&launch)
            .ends_with(" --reasoning-effort=none --allow-all --add-dir '/tmp/a b'"),
        "{}",
        unix_launch_command(&launch)
    );
    assert!(launch.batch_command.ends_with(
        " --reasoning-effort=none --allow-all \"%AGENT_PARTY_ARG0%\" \"%AGENT_PARTY_ARG1%\""
    ));
}

#[test]
fn copilot_login_launch_uses_the_model_flag() {
    let mut row = crate::provider::Provider::with_id(
        "login".into(),
        "GitHub".into(),
        serde_json::json!({"env":{"COPILOT_MODEL":"claude-sonnet-4.6"}}),
        None,
    );
    row.category = Some("official".into());
    let launch = copilot_terminal_launch(&row).unwrap();
    let command = unix_launch_command(&launch);
    assert!(
        command.ends_with(" copilot --model=claude-sonnet-4.6"),
        "{command}"
    );
    assert!(
        command.contains("-u COPILOT_PROVIDER_BASE_URL"),
        "{command}"
    );
    assert_eq!(
        launch.batch_command,
        format!("call copilot \"--model=%{COPILOT_MODEL_BATCH_VAR}%\"")
    );

    row.settings_config = serde_json::json!({"env":{}});
    let launch = copilot_terminal_launch(&row).unwrap();
    assert!(unix_launch_command(&launch).ends_with(" copilot"));
}
