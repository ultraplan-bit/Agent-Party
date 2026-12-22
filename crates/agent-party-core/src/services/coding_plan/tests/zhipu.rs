use super::*;

#[test]
fn zhipu_new_plan_two_tiers_sorted_by_reset_time() {
    // 新套餐：两条 TOKENS_LIMIT，nextResetTime 较近的归 five_hour、较远的归 weekly_limit。
    // 故意把"周限"放数组前面，验证不依赖输入顺序。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "percentage": 53.0, "nextResetTime": 2_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": 44.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TIME_LIMIT",   "percentage":  7.0 },
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 44.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 53.0);
}

#[test]
fn zhipu_old_plan_single_tier_falls_back_to_five_hour() {
    // 老套餐（2026-02-12 前订阅）：仅一条 TOKENS_LIMIT，无周限。
    let data = json!({
        "limits": [
            {
                "type": "TOKENS_LIMIT",
                "percentage": 2.0,
                "nextResetTime": 1_774_967_594_803_i64
            },
            { "type": "TIME_LIMIT", "percentage": 0.0 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 2.0);
}

#[test]
fn zhipu_no_token_limits_returns_empty() {
    let data = json!({ "limits": [{ "type": "TIME_LIMIT", "percentage": 5.0 }] });
    assert!(parse_zhipu_token_tiers(&data).is_empty());
}

#[test]
fn zhipu_missing_reset_time_is_five_hour_when_weekly_has_reset() {
    // 真实反馈：5 小时桶为 0% 时可能没有 nextResetTime；每周桶带 reset。
    // 这种形态不能按 reset 升序把每周桶误判为 five_hour。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "percentage": 25.0, "nextResetTime": 2_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": 0.0 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 0.0);
    assert!(tiers[0].resets_at.is_none());
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 25.0);
    assert!(tiers[1].resets_at.is_some());
}

#[test]
fn zhipu_type_is_case_insensitive() {
    // 防御性：上游若把 "TOKENS_LIMIT" 改成 "tokens_limit"（仅大小写变化）仍能识别。
    // 注意：分隔符差异（如 "TokensLimit" 去掉下划线）不在兼容范围。
    let data = json!({
        "limits": [
            { "type": "tokens_limit", "percentage": 12.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "Tokens_Limit", "percentage": 34.0, "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 12.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 34.0);
}

#[test]
fn zhipu_invalid_percentage_falls_back_to_zero() {
    // percentage 为字符串或 null 时不应崩溃，按 0 处理（仍展示 tier，但用量为 0）。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "percentage": "invalid", "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": null,      "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].utilization, 0.0);
    assert_eq!(tiers[1].utilization, 0.0);
}

#[test]
fn zhipu_unit_field_overrides_reset_order_when_weekly_resets_sooner() {
    // 真实案例（issue #3036，2026-06-10 再次复现）：每周周期末尾，周桶比
    // 5 小时桶更早重置。官网真实值：5h 用 1%（约 5h 后重置）、每周用 42%
    // （约 1h 后重置）。旧逻辑按 reset 升序必然标反，unit 字段须优先。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "unit": 6, "number": 7, "percentage": 42.0, "nextResetTime": 1_000_003_600_000_i64 },
            { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 1.0,  "nextResetTime": 1_000_018_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 1.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 42.0);
}

#[test]
fn zhipu_weekly_unit_six_number_one_variant() {
    // z.ai 也观测过 (unit:6, number:1) 表示每周窗口（按"1 周"计），
    // 分类只看 unit，number 取值不影响。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "unit": 6, "number": 1, "percentage": 30.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 10.0, "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 10.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 30.0);
}

#[test]
fn zhipu_partial_unit_fields_fill_remaining_slot() {
    // 只有周桶带 unit 时，缺 unit 的另一条应填入剩下的 five_hour 槽位，
    // 即便它的 reset 更晚——显式分类结果不受时间排序干扰。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "unit": 6, "number": 7, "percentage": 42.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": 1.0, "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 1.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 42.0);
}

#[test]
fn zhipu_unknown_unit_values_fall_back_to_reset_order() {
    // 未识别的 unit 枚举值不猜语义，整体回落旧的重置时间启发式。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "unit": 9, "percentage": 44.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "unit": 9, "percentage": 53.0, "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 44.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 53.0);
}

#[test]
fn zhipu_duplicate_unit_classification_fills_other_slot() {
    // 防御性：两条都标成 5 小时窗（上游异常）时，第一条占 five_hour，
    // 第二条降级走兜底填入 weekly，保证不丢数据也不 panic。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 10.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 20.0, "nextResetTime": 2_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 10.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 20.0);
}

#[test]
fn zhipu_more_than_two_token_limits_keeps_first_two() {
    // 防御性：智谱当前最多两条 TOKENS_LIMIT，若上游意外增加第三条应被丢弃，避免命名空缺。
    let data = json!({
        "limits": [
            { "type": "TOKENS_LIMIT", "percentage": 1.0, "nextResetTime": 1_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": 2.0, "nextResetTime": 2_000_000_000_000_i64 },
            { "type": "TOKENS_LIMIT", "percentage": 3.0, "nextResetTime": 3_000_000_000_000_i64 }
        ]
    });
    let tiers = parse_zhipu_token_tiers(&data);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
}

#[test]
fn zhipu_quota_base_picks_endpoint_by_url() {
    for (case, base_url, expected) in [
        (
            "zhipu_quota_base_routes_bigmodel_url_to_cn_endpoint",
            "https://open.bigmodel.cn/api/paas/v4",
            "https://open.bigmodel.cn",
        ),
        (
            "zhipu_quota_base_routes_z_ai_url_to_en_endpoint",
            "https://api.z.ai/api/paas/v4",
            "https://api.z.ai",
        ),
        // 没有明显 Zhipu 域名特征时,默认走国际站(更通用的入口)
        (
            "zhipu_quota_base_defaults_to_en_for_unknown_url",
            "https://example.com/zhipu",
            "https://api.z.ai",
        ),
    ] {
        assert_eq!(zhipu_quota_base(base_url), expected, "{case}");
    }
}

#[test]
fn zhipu_quota_base_routes_uppercase_cn_url_to_cn_endpoint() {
    // 大小写不敏感:与 detect_provider 保持一致的约定,避免大写 preset URL 静默路由到国际站
    assert_eq!(
        zhipu_quota_base("HTTPS://OPEN.BIGMODEL.CN/api/paas/v4"),
        "https://open.bigmodel.cn"
    );
    assert_eq!(
        zhipu_quota_base("https://Open.BigModel.cn/api/paas/v4"),
        "https://open.bigmodel.cn"
    );
}

#[tokio::test]
async fn zhipu_team_missing_creds_returns_not_found() {
    // 团队版必需 api_key + 组织 ID + 项目 ID，缺任一在触网前返回 NotFound（不联网）。
    let cases: [(&str, Option<&str>, Option<&str>); 3] = [
        ("key", Some("org"), None),        // 缺 project
        ("key", None, Some("proj")),       // 缺 organization
        ("  ", Some("org"), Some("proj")), // 空 api_key
    ];
    for (api_key, org, project) in cases {
        let q = get_coding_plan_quota(
            "https://open.bigmodel.cn/api/coding",
            api_key,
            None,
            None,
            Some("zhipu_team"),
            org,
            project,
        )
        .await
        .expect("凭据缺失是确定性失败，保持 Ok(success:false)");
        assert!(!q.success, "应失败: api_key={api_key:?}");
        assert!(
            matches!(q.credential_status, CredentialStatus::NotFound),
            "应为 NotFound: api_key={api_key:?}"
        );
    }

    // 标识大小写不敏感（eq_ignore_ascii_case），大写仍命中 team 分支并返回引导文案。
    let msg = get_coding_plan_quota(
        "https://open.bigmodel.cn/api/coding",
        "key",
        None,
        None,
        Some("Zhipu_Team"),
        None,
        None,
    )
    .await
    .expect("ok")
    .error
    .expect("应有错误文案");
    assert!(
        msg.contains("API key + organization ID + project ID"),
        "err={msg}"
    );
}

#[tokio::test]
async fn zhipu_team_request_carries_type2_and_org_project_headers() {
    ensure_no_proxy_for_loopback();
    // 响应 shape 与个人版一致：两条 TOKENS_LIMIT（unit 3/6）→ five_hour + weekly。
    let body = serde_json::json!({
        "success": true,
        "data": {
            "level": "max",
            "limits": [
                { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 26.0 },
                { "type": "TOKENS_LIMIT", "unit": 6, "number": 1, "percentage": 5.0 }
            ]
        }
    });
    let body_str = body.to_string();
    let resp = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body_str}",
        body_str.len()
    );
    let (base, captured, handle) = spawn_request_capturing_server(Some(resp));

    let quota = query_zhipu_team_at(&base, "team-key", "org-xxx", "proj_xxx")
        .await
        .expect("2xx + 合法 body 应成功");
    handle.join().expect("server thread");

    // 请求形状契约（与 token-monitor zaiTeamLimits 对齐）：
    // 同路径加 ?type=2 + bigmodel-organization / bigmodel-project 头 + 鉴权头。
    // reqwest/hyper 发头会小写化，故整体转小写做包含匹配。
    let raw = captured.lock().unwrap().clone().expect("应捕获到请求");
    let raw_lc = raw.to_lowercase();
    assert!(raw_lc.contains("/team?type=2"), "缺 ?type=2: {raw}");
    assert!(
        raw_lc.contains("bigmodel-organization: org-xxx"),
        "缺组织头: {raw}"
    );
    assert!(
        raw_lc.contains("bigmodel-project: proj_xxx"),
        "缺项目头: {raw}"
    );
    assert!(
        raw_lc.contains("authorization: team-key"),
        "缺鉴权头: {raw}"
    );

    // 解析复用个人版 zhipu_quota_from_body / parse_zhipu_token_tiers。
    assert!(quota.success);
    assert_eq!(quota.tiers.len(), 2);
    assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(quota.tiers[0].utilization, 26.0);
    assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(quota.tiers[1].utilization, 5.0);
}

#[test]
fn zhipu_no_plan_body_is_told_apart_from_other_errors() {
    let no_plan: serde_json::Value = serde_json::from_str(ZHIPU_NO_PLAN_BODY).unwrap();
    match zhipu_outcome_from_body(&no_plan) {
        CodingPlanOutcome::ZhipuNoPlan(quota) => {
            // 不回落的调用方（弹窗测试）拿到的仍是原来的失败文案
            assert!(!quota.success);
            assert!(quota.error.unwrap().contains("coding plan"));
        }
        CodingPlanOutcome::Quota(_) => panic!("无套餐应单独返回"),
    }

    for body in [
        json!({ "code": 500, "msg": "The current user does not have a coding plan", "success": false }),
        json!({ "code": 500, "msg": "Coding Plan not exist", "success": false }),
    ] {
        assert!(
            matches!(
                zhipu_outcome_from_body(&body),
                CodingPlanOutcome::ZhipuNoPlan(_)
            ),
            "{body}"
        );
    }

    // 其他业务错误、提到套餐但不是「没有」、success 不是 false 都不算没套餐
    for body in [
        json!({ "code": 1001, "msg": "令牌已过期或验证不正确", "success": false }),
        json!({ "code": 500, "msg": "coding plan 查询超时", "success": false }),
        json!({ "code": 500, "msg": "当前用户不存在coding plan" }),
        json!({ "success": true, "data": { "limits": [] } }),
    ] {
        assert!(
            matches!(zhipu_outcome_from_body(&body), CodingPlanOutcome::Quota(_)),
            "{body}"
        );
    }
}

#[tokio::test]
async fn zhipu_personal_query_routes_plan_no_plan_and_auth_failure() {
    ensure_no_proxy_for_loopback();

    // 有套餐 → 套餐档位
    let plan_body = json!({
        "success": true,
        "data": {
            "level": "pro",
            "limits": [{ "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 12.0 }]
        }
    })
    .to_string();
    let (base, handle) = spawn_once_server(Some(http_response("200 OK", &plan_body)));
    let outcome = query_zhipu_at(&base, "key").await.expect("ok");
    handle.join().unwrap();
    let CodingPlanOutcome::Quota(quota) = outcome else {
        panic!("有套餐不应回落余额");
    };
    assert!(quota.success);
    assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(quota.tiers[0].utilization, 12.0);

    // 没有套餐（HTTP 200 + 业务错误）→ ZhipuNoPlan
    let (base, handle) = spawn_once_server(Some(http_response("200 OK", ZHIPU_NO_PLAN_BODY)));
    let outcome = query_zhipu_at(&base, "key").await.expect("ok");
    handle.join().unwrap();
    assert!(matches!(outcome, CodingPlanOutcome::ZhipuNoPlan(_)));

    // Key 无效 → 仍报鉴权失败，不回落余额
    let (base, handle) = spawn_once_server(Some(http_response(
        "401 Unauthorized",
        r#"{"error":{"code":"1000","message":"身份验证失败。"}}"#,
    )));
    let outcome = query_zhipu_at(&base, "bad").await.expect("ok");
    handle.join().unwrap();
    let CodingPlanOutcome::Quota(quota) = outcome else {
        panic!("鉴权失败不应回落余额");
    };
    assert!(!quota.success);
    assert!(matches!(quota.credential_status, CredentialStatus::Expired));
    assert!(quota.error.unwrap().contains("Authentication failed"));
}
