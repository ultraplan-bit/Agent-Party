use super::*;

/// 保存当前供应商要等进入代理写完契约，之后按代理模式处理，不能拿进入前读到的直连
/// 模式把关键字段写回 live。
#[tokio::test(flavor = "multi_thread")]
#[serial]
async fn saving_the_current_provider_waits_for_entering_proxy_mode() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state: &'static AppState = Box::leak(Box::new(
        state_with(
            AppType::Claude,
            &[claude("a", "https://a.example", json!({}))],
            "a",
        )
        .await,
    ));

    let guard = lock_settled(state, &AppType::Claude).await.unwrap();
    let updater = std::thread::spawn(move || {
        ProviderService::update(
            state,
            AppType::Claude,
            None,
            claude("a", "https://a2.example", json!({})),
        )
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!updater.is_finished(), "the save waits for the switch lock");
    assert_eq!(settings()["env"]["ANTHROPIC_BASE_URL"], "https://a.example");

    enter_locked(state, &AppType::Claude, op::ENTER, None)
        .await
        .expect("enter");
    drop(guard);
    tokio::task::spawn_blocking(move || updater.join())
        .await
        .unwrap()
        .unwrap()
        .expect("save");

    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    let live = settings();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], proxy_url.as_str());
    assert!(live["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|v| v.starts_with("sk-ap-claude-")));

    exit(state, &AppType::Claude).await.expect("exit");
    assert_eq!(
        settings()["env"]["ANTHROPIC_BASE_URL"],
        "https://a2.example",
        "the saved row is what leaving proxy mode writes back"
    );

    // 同步当前供应商（导入、云同步、统一供应商）同样等进入代理写完。
    let guard = lock_settled(state, &AppType::Claude).await.unwrap();
    let syncer = std::thread::spawn(move || {
        ProviderService::sync_current_provider_for_app(state, AppType::Claude)
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!syncer.is_finished(), "the sync waits for the switch lock");
    enter_locked(state, &AppType::Claude, op::ENTER, None)
        .await
        .expect("enter");
    drop(guard);
    tokio::task::spawn_blocking(move || syncer.join())
        .await
        .unwrap()
        .unwrap()
        .expect("sync");
    assert!(settings()["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|v| v.starts_with("sk-ap-claude-")));
    exit(state, &AppType::Claude).await.expect("exit");
}

/// 上一次的操作补不完（这里是落定状态失败）时，保存编辑器直接拒绝、行不动。否则按补完
/// 之前的指针判断「b 不是当前供应商」只存了行，等那次操作补完 b 成了当前供应商，live
/// 里却是它的旧 Key。
#[tokio::test]
#[serial]
async fn nothing_is_saved_while_the_previous_write_cannot_be_finished() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            claude("b", "https://b.example", json!({})),
        ],
        "a",
    )
    .await;
    failpoint::crash_at(Some("published:0"));
    let interrupted = ProviderService::switch(&state, AppType::Claude, "b");
    failpoint::crash_at(None);
    assert!(interrupted.is_err());

    let mut row = state
        .db
        .get_provider_by_id("b", &AppType::Claude)
        .unwrap()
        .unwrap();
    let base = ProviderService::editor_view(&state, AppType::Claude, &row.settings_config, None)
        .expect("view")
        .settings;
    let mut edited = base.clone();
    edited["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-b-new");
    row.settings_config = edited;
    failpoint::crash_at(Some("recover:target"));
    let refused = ProviderService::update_from_editor(
        &state,
        AppType::Claude,
        None,
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base,
            draft: None,
            on_conflict: Default::default(),
        }),
    );
    failpoint::crash_at(None);
    let error = refused.expect_err("refused while unsettled");
    assert!(error.to_string().contains("补不完"), "{error}");
    let b_token = |state: &AppState| {
        state
            .db
            .get_provider_by_id("b", &AppType::Claude)
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"]
            .clone()
    };
    assert_eq!(b_token(&state), "sk-b", "the row is untouched");

    crate::mode::operation::recover_on_startup(&state.db);
    assert_eq!(direct(&state, &AppType::Claude).as_deref(), Some("b"));
    assert_eq!(settings()["env"]["ANTHROPIC_AUTH_TOKEN"], b_token(&state));
}

#[tokio::test]
#[serial]
async fn a_crash_at_any_step_is_finished_or_discarded_on_startup() {
    for (point, expect_proxy) in [("pending", false), ("published:0", true), ("target", true)] {
        let _home = Home::new();
        seed_settings(USER_SETTINGS);
        let state = state_with(
            AppType::Claude,
            &[claude("a", "https://a.example", json!({}))],
            "a",
        )
        .await;
        failpoint::crash_at(Some(point));
        let result = enter(&state, &AppType::Claude).await;
        failpoint::crash_at(None);
        assert!(result.is_err(), "{point}");

        crate::mode::operation::recover_on_startup(&state.db);
        let recovered = mode(&AppType::Claude);
        let live = settings();
        let live_is_proxy = live["env"]["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .is_some_and(|v| v.starts_with("sk-ap-claude-"));
        assert_eq!(recovered.is_proxy(), expect_proxy, "{point}");
        assert_eq!(recovered.attached, expect_proxy, "{point}");
        assert_eq!(live_is_proxy, expect_proxy, "{point}: file and state agree");
        assert_eq!(
            state.db.get_proxy_flags_sync(&AppType::Claude).0,
            expect_proxy,
            "{point}"
        );
        assert!(state::pending(&DeviceStore::for_device(), "claude")
            .unwrap()
            .is_none());
        if !expect_proxy {
            assert_eq!(settled_string(), USER_SETTINGS);
        }
        if state.proxy_service.is_running().await {
            state.proxy_service.stop().await.unwrap();
        }
    }
}

#[tokio::test]
#[serial]
async fn a_crash_while_leaving_proxy_mode_is_finished_on_startup() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    failpoint::crash_at(Some("published:0"));
    let result = exit(&state, &AppType::Claude).await;
    failpoint::crash_at(None);
    assert!(result.is_err());

    crate::mode::operation::recover_on_startup(&state.db);
    assert_eq!(mode(&AppType::Claude).mode, Some(Mode::Direct));
    // 补完的是崩溃前备好的文件，带着给开着的会话看的空值墓碑：写之前记下了，启动时接着删
    crate::services::provider::claude_direct::resume_tombstone_sweep();
    assert_back_to_user_settings();
    if state.proxy_service.is_running().await {
        state.proxy_service.stop().await.unwrap();
    }
}
