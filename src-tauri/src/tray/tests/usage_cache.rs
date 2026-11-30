//! Usage cache regressions.

use super::*;

#[test]
fn managed_codex_quota_stays_out_of_the_app_wide_tray_cache() {
    let provider = |id| codex_provider(id, Some(true));
    assert!(!provider_uses_official_subscription(&provider(Some(
        "account-1"
    ))));
    assert!(provider_uses_official_subscription(&provider(None)));
}

#[test]
fn managed_codex_tray_refresh_respects_binding_and_usage_toggle() {
    for enabled in [Some(true), None] {
        let provider = codex_provider(Some("account-1"), enabled);
        assert_eq!(
            tray_usage_source(&AppType::Codex, &provider),
            Some(TrayUsageSource::ManagedCodex("account-1".to_string()))
        );
    }
    let disabled = codex_provider(Some("account-1"), Some(false));
    assert_eq!(tray_usage_source(&AppType::Codex, &disabled), None);

    let mut fixed = codex_provider(Some("account-1"), Some(true));
    fixed.id = crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string();
    assert_eq!(
        tray_usage_source(&AppType::Codex, &fixed),
        Some(TrayUsageSource::ManagedCodex("account-1".to_string()))
    );
    assert_eq!(
        tray_usage_source(&AppType::Codex, &codex_provider(None, Some(true))),
        Some(TrayUsageSource::Subscription)
    );
    let mut legacy = codex_provider(Some(" account-1 "), None);
    legacy.category = None;
    assert_eq!(
        tray_usage_source(&AppType::Codex, &legacy),
        Some(TrayUsageSource::ManagedCodex("account-1".to_string()))
    );
}

#[test]
fn claude_bound_card_tray_usage_defaults_on_and_reads_its_account() {
    // 卡片在没保存开关时默认查额度：托盘也要显示，不然两边各说各的
    for enabled in [Some(true), None] {
        assert_eq!(
            tray_usage_source(
                &AppType::Claude,
                &claude_bound_provider(Some(" acct-1 "), enabled)
            ),
            Some(TrayUsageSource::ClaudeAccount("acct-1".to_string()))
        );
    }
    assert_eq!(
        tray_usage_source(
            &AppType::Claude,
            &claude_bound_provider(Some("acct-1"), Some(false))
        ),
        None
    );
    // 没绑账号的官方卡照旧：开了官方订阅模板才查，读默认登录
    assert_eq!(
        tray_usage_source(&AppType::Claude, &claude_bound_provider(None, None)),
        None
    );
    assert_eq!(
        tray_usage_source(&AppType::Claude, &claude_bound_provider(None, Some(true))),
        Some(TrayUsageSource::Subscription)
    );

    // 只读这个号的快照，不回落到默认登录的应用级缓存
    let cache = UsageCache::new();
    let texts = en();
    let provider = claude_bound_provider(Some("acct-1"), None);
    let label = || {
        title(usage_view(
            &cache,
            &texts,
            &AppType::Claude,
            &provider,
            &provider.id,
        ))
        .map(|(text, _)| text)
    };
    cache.put_subscription(
        AppType::Claude,
        make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, 99.0)]),
    );
    assert_eq!(label(), None);
    cache.put_claude_account(
        "acct-1".to_string(),
        make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, 25.0)]),
    );
    assert_eq!(label().as_deref(), Some("5-hour 75% left"));
}

#[test]
fn managed_codex_tray_uses_bound_account_after_switch_or_rebind() {
    let cache = UsageCache::new();
    let texts = en();
    let first = codex_provider(Some("account-1"), Some(true));
    let mut second = codex_provider(Some("account-2"), Some(true));
    second.id = "second-provider".to_string();
    let label = |provider: &Provider| {
        title(usage_view(
            &cache,
            &texts,
            &AppType::Codex,
            provider,
            &provider.id,
        ))
        .map(|(text, _)| text)
    };
    cache.put_subscription(
        AppType::Codex,
        make_quota("codex", true, vec![tier(TIER_FIVE_HOUR, 99.0)]),
    );
    cache.put_script(
        AppType::Codex,
        first.id.clone(),
        usage_result(true, vec![usage_data(Some(TIER_FIVE_HOUR), 99.0)]),
    );
    // Neither CLI nor stale provider-scoped data may fill an account miss.
    assert_eq!(label(&first), None);
    cache.put_codex_oauth(
        "account-1".to_string(),
        make_quota("codex_oauth", true, vec![tier(TIER_FIVE_HOUR, 12.0)]),
    );
    assert_eq!(label(&first).as_deref(), Some("5-hour 88% left"));
    assert_eq!(label(&second), None);
    cache.put_codex_oauth(
        "account-2".to_string(),
        make_quota("codex_oauth", true, vec![tier(TIER_FIVE_HOUR, 25.0)]),
    );
    assert_eq!(label(&second).as_deref(), Some("5-hour 75% left"));
    // Rebinding the same provider must select the new account's snapshot.
    second.id = first.id.clone();
    assert_eq!(label(&second).as_deref(), Some("5-hour 75% left"));
    // A late response for the previous account cannot overwrite this label.
    cache.put_codex_oauth(
        "account-1".to_string(),
        make_quota("codex_oauth", true, vec![tier(TIER_FIVE_HOUR, 40.0)]),
    );
    assert_eq!(label(&second).as_deref(), Some("5-hour 75% left"));
    assert_eq!(label(&first).as_deref(), Some("5-hour 60% left"));

    let disabled = codex_provider(Some("account-2"), Some(false));
    assert_eq!(label(&disabled), None);
    assert_eq!(label(&second).as_deref(), Some("5-hour 75% left"));
    cache.put_codex_oauth(
        "account-2".to_string(),
        SubscriptionQuota::error(
            "codex_oauth",
            CredentialStatus::Expired,
            "expired".to_string(),
        ),
    );
    assert_eq!(label(&second), None);
    assert_eq!(
        usage_view(&cache, &texts, &AppType::Codex, &second, &second.id),
        Some(QuotaView::Failed(QuotaFailure::LoginExpired))
    );
    assert_eq!(label(&first).as_deref(), Some("5-hour 60% left"));
}

#[test]
fn native_codex_tray_still_uses_cli_subscription() {
    let cache = UsageCache::new();
    let mut native = codex_provider(None, Some(true));
    native.id = crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string();
    cache.put_codex_oauth(
        "account-1".to_string(),
        make_quota("codex_oauth", true, vec![tier(TIER_FIVE_HOUR, 12.0)]),
    );
    cache.put_subscription(
        AppType::Codex,
        make_quota("codex", true, vec![tier(TIER_FIVE_HOUR, 25.0)]),
    );
    assert_eq!(
        title(usage_view(
            &cache,
            &en(),
            &AppType::Codex,
            &native,
            &native.id
        ))
        .map(|(text, _)| text)
        .as_deref(),
        Some("5-hour 75% left")
    );
}

#[test]
fn cli_subscription_tray_reads_the_cache_the_card_writes() {
    let cache = UsageCache::new();
    let native = codex_provider(None, Some(true));
    assert_eq!(
        tray_usage_source(&AppType::Claude, &native),
        Some(TrayUsageSource::Subscription)
    );
    let view = || usage_view(&cache, &en(), &AppType::Claude, &native, &native.id);

    // 脚本缓存里的同供应商结果不能盖住订阅缓存。
    cache.put_script(
        AppType::Claude,
        native.id.clone(),
        usage_result(true, vec![usage_data(Some(TIER_FIVE_HOUR), 99.0)]),
    );
    assert_eq!(view(), None);
    cache.put_subscription(
        AppType::Claude,
        SubscriptionQuota::error(
            "claude",
            CredentialStatus::RefreshPending,
            "pending".to_string(),
        ),
    );
    assert_eq!(
        view(),
        Some(QuotaView::Failed(QuotaFailure::TokenRefreshPending))
    );
    cache.put_subscription(
        AppType::Claude,
        make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, 25.0)]),
    );
    assert_eq!(
        title(view()).map(|(text, _)| text).as_deref(),
        Some("5-hour 75% left")
    );

    // xAI OAuth 的额度属于绑定的 SuperGrok 账号：仍走脚本路径，也不沿用应用级订阅缓存。
    let mut xai = codex_provider(None, Some(true));
    xai.meta.as_mut().unwrap().provider_type = Some("xai_oauth".to_string());
    assert_eq!(
        tray_usage_source(&AppType::Claude, &xai),
        Some(TrayUsageSource::Script)
    );
    assert_eq!(
        title(usage_view(&cache, &en(), &AppType::Claude, &xai, "xai")),
        None
    );
}
