//! Quota regressions.

use super::*;

#[test]
fn subscription_quota_is_written_as_what_is_left() {
    let quota = make_quota(
        "claude",
        true,
        vec![tier(TIER_FIVE_HOUR, 31.0), tier(TIER_SEVEN_DAY, 95.0)],
    );
    assert_eq!(
        title(format_subscription_quota(&zh(), &quota)),
        Some(("5 小时剩余 69% · 每周剩余 5%".to_string(), true))
    );
    assert_eq!(
        title(format_subscription_quota(&en(), &quota)),
        Some(("5-hour 69% left · Weekly 5% left".to_string(), true))
    );
    let tw = TrayTexts::from_language("zh-TW");
    assert_eq!(
        sub_title(&tw, &quota).as_deref(),
        Some("5 小時剩餘 69% · 每週剩餘 5%")
    );
}

#[test]
fn subscription_quota_is_written_as_what_is_used_when_chosen() {
    let used = |texts: TrayTexts| TrayTexts {
        quota_used: true,
        ..texts
    };
    let quota = make_quota(
        "claude",
        true,
        vec![tier(TIER_FIVE_HOUR, 31.0), tier(TIER_SEVEN_DAY, 95.0)],
    );
    // 「快用完」仍按剩余判断
    assert_eq!(
        title(format_subscription_quota(&used(zh()), &quota)),
        Some(("5 小时已用 31% · 每周已用 95%".to_string(), true))
    );
    // 用完照旧写「已用完」
    assert_eq!(
        sub_title(
            &used(zh()),
            &make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, 100.0)])
        )
        .as_deref(),
        Some("5 小时已用完")
    );
    assert_eq!(
        sub_title(
            &used(en()),
            &make_quota("gemini", true, vec![tier(TIER_GEMINI_PRO, 15.4)])
        )
        .as_deref(),
        Some("Pro 15% used")
    );
}

#[test]
fn almost_out_only_below_twenty_percent_left_and_not_when_used_up() {
    let at = |used: f64| {
        title(format_subscription_quota(
            &zh(),
            &make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, used)]),
        ))
        .unwrap()
    };
    assert_eq!(at(80.0), ("5 小时剩余 20%".to_string(), false));
    assert_eq!(at(85.0), ("5 小时剩余 15%".to_string(), true));
    // 用完时额度本身写「已用完」，不再加「快用完」。
    assert_eq!(at(100.0), ("5 小时已用完".to_string(), false));
}

#[test]
fn latin_labels_get_a_space_before_the_chinese_word() {
    let quota = make_quota(
        "gemini",
        true,
        vec![tier(TIER_GEMINI_PRO, 15.0), tier(TIER_GEMINI_FLASH, 42.0)],
    );
    assert_eq!(
        sub_title(&zh(), &quota).as_deref(),
        Some("Pro 剩余 85% · Flash 剩余 58%")
    );
}

#[test]
fn title_writes_every_tier_in_original_order() {
    let quota = make_quota(
        "gemini",
        true,
        vec![
            tier(TIER_GEMINI_PRO, 5.0),
            tier(TIER_GEMINI_FLASH, 42.0),
            tier(TIER_GEMINI_FLASH_LITE, 80.0),
        ],
    );
    assert_eq!(
        sub_title(&en(), &quota).as_deref(),
        Some("Pro 95% left · Flash 58% left · Flash Lite 20% left")
    );
}

#[test]
fn fable_stays_separate_and_weekly_aliases_use_the_highest() {
    let quota = make_quota(
        "claude",
        true,
        vec![
            tier(TIER_FIVE_HOUR, 12.0),
            tier(TIER_SEVEN_DAY_OPUS, 20.0),
            tier(TIER_SEVEN_DAY_SONNET, 95.0),
            tier(TIER_SEVEN_DAY_FABLE, 30.0),
        ],
    );
    let Some(QuotaView::Lines(lines)) = format_subscription_quota(&en(), &quota) else {
        panic!("expected lines");
    };
    let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        texts,
        ["5-hour 88% left", "Weekly 5% left", "Fable 70% left"]
    );
}

#[test]
fn monthly_and_thirty_day_windows_keep_their_own_words() {
    let codex_free = make_quota("codex", true, vec![tier(TIER_THIRTY_DAY, 85.0)]);
    assert_eq!(
        sub_title(&zh(), &codex_free).as_deref(),
        Some("30 天剩余 15%")
    );
    let volcengine = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 25.0),
            usage_data(Some(TIER_WEEKLY_LIMIT), 30.0),
            usage_data(Some(TIER_MONTHLY), 42.0),
        ],
    );
    let Some(QuotaView::Lines(lines)) = format_script_result(&zh(), &volcengine) else {
        panic!("expected lines");
    };
    assert_eq!(lines[2].text, "每月剩余 58%");
    assert!(!lines.iter().any(|line| line.text.contains("monthly")));
}

#[test]
fn flattened_subscription_tiers_match_the_subscription_text() {
    let quota = make_quota(
        "claude",
        true,
        vec![tier(TIER_FIVE_HOUR, 12.0), tier(TIER_SEVEN_DAY, 25.0)],
    );
    let result = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 12.0),
            usage_data(Some(TIER_SEVEN_DAY), 25.0),
        ],
    );
    assert_eq!(
        format_script_result(&en(), &result),
        format_subscription_quota(&en(), &quota)
    );
}

#[test]
fn balance_is_shown_and_never_warns_before_running_out() {
    let balance = |remaining: f64, total: Option<f64>| UsageData {
        plan_name: Some("CNY".to_string()),
        extra: None,
        is_valid: Some(true),
        invalid_message: None,
        total,
        used: None,
        remaining: Some(remaining),
        unit: Some("CNY".to_string()),
    };
    let one = |data| title(format_script_result(&zh(), &usage_result(true, vec![data])));
    assert_eq!(
        one(balance(82.1, None)),
        Some(("余额 82.10 CNY".to_string(), false))
    );
    assert_eq!(
        one(balance(5.0, Some(100.0))),
        Some(("余额 5.00 CNY".to_string(), false))
    );
    assert_eq!(
        one(balance(0.0, Some(100.0))),
        Some(("余额 0.00 CNY".to_string(), false))
    );
    // 欠费照写负数；-0.0 和舍入到 0 的小负数不写成 -0.00（#8812）
    assert_eq!(
        one(balance(-24.96, None)),
        Some(("余额 -24.96 CNY".to_string(), false))
    );
    assert_eq!(
        one(balance(-0.0, None)),
        Some(("余额 0.00 CNY".to_string(), false))
    );
    assert_eq!(
        one(balance(-0.004, None)),
        Some(("余额 0.00 CNY".to_string(), false))
    );

    // 面板只给还有的余额金额上绿色；用完的那行整行变色，金额不另上色
    let emphasis = |data| match format_script_result(&zh(), &usage_result(true, vec![data])) {
        Some(QuotaView::Lines(lines)) => lines[0].emphasis.clone(),
        _ => panic!("expected quota lines"),
    };
    assert_eq!(emphasis(balance(82.1, None)), Some("82.10 CNY".to_string()));
    assert_eq!(emphasis(balance(0.0, Some(100.0))), None);
}

#[test]
fn copilot_premium_requests_use_the_card_word() {
    let copilot = |total: f64, remaining: f64| UsageData {
        plan_name: Some("copilot_pro".to_string()),
        extra: Some("Reset: 2026-11-01".to_string()),
        is_valid: Some(true),
        invalid_message: None,
        total: Some(total),
        used: Some(total - remaining),
        remaining: Some(remaining),
        unit: Some(COPILOT_UNIT_PREMIUM.to_string()),
    };
    assert_eq!(
        title(format_script_result(
            &zh(),
            &usage_result(true, vec![copilot(300.0, 180.0)])
        )),
        Some(("Credits 剩余 60%".to_string(), false))
    );
    // Free 计划不含 Credits（总额 0）：不显示，不能写成「余额 0」
    assert_eq!(
        format_script_result(&zh(), &usage_result(true, vec![copilot(0.0, 0.0)])),
        None
    );
}

#[test]
fn expired_plan_and_failed_queries() {
    let mut expired = usage_data(None, 10.0);
    expired.is_valid = Some(false);
    assert_eq!(
        title(format_script_result(
            &zh(),
            &usage_result(true, vec![expired])
        )),
        Some(("套餐已过期".to_string(), false))
    );

    let failed = format_script_result(&zh(), &usage_result(false, vec![]));
    assert_eq!(failed, Some(QuotaView::Failed(QuotaFailure::Other)));
    // 查询失败时标题不写额度，原因写在子菜单里。
    assert_eq!(title(failed.clone()), None);
    assert_eq!(
        quota_note(&zh(), &failed.unwrap(), now()).as_deref(),
        Some("额度查询失败")
    );

    let login =
        SubscriptionQuota::error("claude", CredentialStatus::Expired, "expired".to_string());
    let view = format_subscription_quota(&zh(), &login).unwrap();
    assert_eq!(
        quota_note(&zh(), &view, now()).as_deref(),
        Some("额度查询失败：登录已过期")
    );
    let pending = SubscriptionQuota::error(
        "claude",
        CredentialStatus::RefreshPending,
        "pending".to_string(),
    );
    let view = format_subscription_quota(&zh(), &pending).unwrap();
    assert_eq!(
        quota_note(&zh(), &view, now()).as_deref(),
        Some("额度查询失败：令牌待刷新")
    );
    // 没有凭据时不说话。
    let missing =
        SubscriptionQuota::error("claude", CredentialStatus::NotFound, "missing".to_string());
    assert_eq!(format_subscription_quota(&zh(), &missing), None);
}

#[test]
fn unknown_tiers_alone_show_nothing() {
    let quota = make_quota("claude", true, vec![tier("one_hour", 80.0)]);
    assert_eq!(format_subscription_quota(&en(), &quota), None);
}

#[test]
fn reset_note_appears_only_when_running_out() {
    let later = (now() + chrono::Duration::days(3)).to_rfc3339();
    let mut weekly = tier(TIER_SEVEN_DAY, 95.0);
    weekly.resets_at = Some(later.clone());
    let quota = make_quota("claude", true, vec![tier(TIER_FIVE_HOUR, 10.0), weekly]);
    let view = format_subscription_quota(&zh(), &quota).unwrap();
    let note = quota_note(&zh(), &view, now()).expect("note");
    assert!(note.starts_with("每周额度 "), "{note}");
    assert!(note.ends_with("日重置"), "{note}");
    let en_view = format_subscription_quota(&en(), &quota).unwrap();
    let en_note = quota_note(&en(), &en_view, now()).unwrap();
    assert!(en_note.starts_with("Weekly quota resets "), "{en_note}");

    let mut calm = tier(TIER_SEVEN_DAY, 50.0);
    calm.resets_at = Some(later);
    let calm = format_subscription_quota(&zh(), &make_quota("claude", true, vec![calm]));
    assert_eq!(quota_note(&zh(), &calm.unwrap(), now()), None);
}
