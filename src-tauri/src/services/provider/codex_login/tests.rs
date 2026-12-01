use super::*;
use serde_json::json;

/// 一个人一个 workspace 的登录（id_token 是真的 JWT，和 Codex 写出的一样能解出用户）。
fn login(account: &str) -> Value {
    workspace_login(&format!("user-{account}"), account)
}

fn workspace_login(user: &str, account: &str) -> Value {
    json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": crate::codex_config::test_codex_id_token(user),
            "access_token": format!("access-{account}"),
            "refresh_token": format!("refresh-{account}"),
            "account_id": account,
        },
    })
}

fn key(account: &str) -> String {
    format!("sub:user-{account}|account:{account}")
}

fn input<'a>(live: Option<&'a Value>, target: AuthTarget<'a>, stash: LoginStash) -> AuthInput<'a> {
    AuthInput {
        live,
        live_is_managed: false,
        third_party_keys: &[],
        leaving_official: None,
        target,
        stash,
        now: NOW,
    }
}

const NOW: i64 = 1_800_000_000;

/// access_token 换成带 `exp` 的 JWT。
fn with_access_exp(mut auth: Value, exp: i64) -> Value {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#);
    let payload = URL_SAFE_NO_PAD.encode(serde_json::json!({ "exp": exp }).to_string());
    auth["tokens"]["access_token"] = Value::String(format!("{header}.{payload}."));
    auth
}

fn ready() -> LoginStash {
    LoginStash {
        version: STASH_VERSION,
        initialized: true,
        ..LoginStash::default()
    }
}

#[test]
fn preservation_off_stashes_the_login_and_gives_it_back_on_the_way_to_official() {
    let alice = login("alice");
    let empty = json!({});

    let away = plan(input(
        Some(&alice),
        AuthTarget::ThirdParty { preserve: false },
        ready(),
    ));
    assert_eq!(away.auth, Some(None), "auth.json is deleted");
    assert!(!away.login_on_disk);
    let stash = away.stash.expect("login stashed");

    let back = plan(input(
        None,
        AuthTarget::Official { row_auth: &empty },
        stash,
    ));
    assert_eq!(back.auth, Some(Some(alice)), "the same login comes back");
    assert!(back.stash.expect("stash emptied").logins.is_empty());
}

#[test]
fn preservation_on_leaves_the_login_alone() {
    let alice = login("alice");
    let away = plan(input(
        Some(&alice),
        AuthTarget::ThirdParty { preserve: true },
        ready(),
    ));
    assert_eq!(away.auth, None);
    assert!(away.login_on_disk);
    assert_eq!(away.stash, None);
}

#[test]
fn third_party_residue_does_not_invalidate_stashed_oauth_when_leaving_official() {
    let alice = login("alice");

    // 模拟 auth.json 中残留的 DeepSeek API Key。
    let relay_key = "sk-relay";
    let residue = json!({
        "OPENAI_API_KEY": relay_key
    });

    // 模拟数据库中的官方卡也保存了同一个 Key。
    let official_row_auth = residue.clone();

    let third_party_keys = vec![relay_key.to_string()];

    // 原本已经暂存的 ChatGPT OAuth 登录。
    let mut stash = ready();
    stash.put(&alice);
    let stash_before = stash.clone();

    let alice_id = key("alice");

    // 模拟：从官方卡切换到第三方供应商。
    let away = plan(AuthInput {
        third_party_keys: &third_party_keys,
        leaving_official: Some(&official_row_auth),
        ..input(
            Some(&residue),
            AuthTarget::ThirdParty { preserve: true },
            stash,
        )
    });

    // 第三方残留 Key 应当从 auth.json 清除。
    assert_eq!(away.auth, Some(None));
    assert!(!away.login_on_disk);

    // 关键断言：不能因为第三方 Key 残留而删除 Alice 的 OAuth。
    let resulting_stash = away.stash.as_ref().unwrap_or(&stash_before);

    assert_eq!(
        resulting_stash.logins.get(&alice_id),
        Some(&alice),
        "third-party API key residue must not invalidate the stashed OAuth login"
    );

    assert_eq!(
        resulting_stash.last.as_deref(),
        Some(alice_id.as_str()),
        "the last stashed OAuth identity must remain intact"
    );
}

#[test]
fn logging_out_on_the_official_card_sticks() {
    let alice = login("alice");
    let empty = json!({});
    let mut stash = ready();
    stash.put(&alice);

    // 在官方卡上登出后切走：暂存里的登录作废。
    let away = plan(AuthInput {
        leaving_official: Some(&empty),
        ..input(None, AuthTarget::ThirdParty { preserve: false }, stash)
    });
    let stash = away.stash.expect("stash updated");
    assert!(stash.logins.is_empty());

    let back = plan(input(
        None,
        AuthTarget::Official { row_auth: &empty },
        stash,
    ));
    assert_eq!(back.auth, None, "stays logged out");
}

#[test]
fn a_new_stash_uses_the_current_format_without_restoring_row_snapshots() {
    let alice = login("alice");
    let stash = LoginStash::default();
    assert_eq!(stash.version, STASH_VERSION);
    assert!(stash.logins.is_empty());
    assert!(!stash.initialized);

    // 新暂存不拿供应商行里的登录快照补建，第一次切换只写当前格式空暂存。
    let back = plan(input(
        None,
        AuthTarget::Official { row_auth: &alice },
        stash,
    ));
    assert_eq!(back.auth, None);
    let stash = back.stash.expect("stash file created");
    assert!(stash.initialized && stash.logins.is_empty());

    // 之后在 Codex 里登出，再切回这张卡：行里的旧快照不再使用。
    let again = plan(input(
        None,
        AuthTarget::Official { row_auth: &alice },
        stash,
    ));
    assert_eq!(again.auth, None);
}

#[test]
fn switching_between_official_cards_of_different_accounts_swaps_logins() {
    let alice = login("alice");
    let bob = login("bob");
    let mut stash = ready();
    stash.put(&bob);

    let to_bob = plan(input(
        Some(&alice),
        AuthTarget::Official { row_auth: &bob },
        stash,
    ));
    assert_eq!(to_bob.auth, Some(Some(bob.clone())));
    let stash = to_bob.stash.unwrap();
    assert!(stash.logins.contains_key(&key("alice")), "alice stashed");

    // bob 的登录在 live 里被 CLI 轮换过：切回 alice 时存下的是轮换后的那份。
    let mut rotated_bob = bob.clone();
    rotated_bob["tokens"]["refresh_token"] = json!("refresh-bob-2");
    let to_alice = plan(input(
        Some(&rotated_bob),
        AuthTarget::Official { row_auth: &alice },
        stash,
    ));
    assert_eq!(to_alice.auth, Some(Some(alice)));
    assert_eq!(
        to_alice.stash.unwrap().logins[&key("bob")],
        rotated_bob,
        "the rotated login is what gets stashed"
    );
}

/// #8054：同一个邮箱登录的 Plus 和 Team 用户相同、workspace 不同，是两个登录。
#[test]
fn workspaces_of_the_same_person_are_separate_logins() {
    let plus = workspace_login("same-person", "ws-plus");
    let team = workspace_login("same-person", "ws-team");
    let mut stash = ready();
    stash.put(&plus);
    stash.put(&team);
    assert_eq!(stash.logins.len(), 2, "both workspaces are stashed");

    let to_team = plan(input(
        Some(&plus),
        AuthTarget::Official { row_auth: &team },
        stash,
    ));
    assert_eq!(to_team.auth, Some(Some(team.clone())));
    let stash = to_team.stash.unwrap();
    assert_eq!(
        stash.logins["sub:same-person|account:ws-plus"], plus,
        "the Plus login is stashed, not taken for the Team one"
    );

    let back = plan(input(
        Some(&team),
        AuthTarget::Official { row_auth: &plus },
        stash,
    ));
    assert_eq!(back.auth, Some(Some(plus)));
}

/// 在官方卡上登出、切到别人再切回来：行里的旧快照不拿来用，登出不复活。
#[test]
fn a_logged_out_login_is_not_revived_from_the_row() {
    let alice = login("alice");
    let bob = login("bob");
    let mut stash = ready();
    stash.put(&bob);

    let to_bob = plan(AuthInput {
        leaving_official: Some(&alice),
        ..input(None, AuthTarget::Official { row_auth: &bob }, stash)
    });
    assert_eq!(to_bob.auth, Some(Some(bob.clone())));

    let back = plan(input(
        Some(&bob),
        AuthTarget::Official { row_auth: &alice },
        to_bob.stash.unwrap(),
    ));
    assert_eq!(back.auth, None, "alice stays logged out");
}

#[test]
fn current_stash_round_trip_preserves_workspaces_and_last_login() {
    let plus = workspace_login("same-person", "ws-plus");
    let team = workspace_login("same-person", "ws-team");
    let mut stash = ready();
    stash.put(&plus);
    stash.put(&team);
    let bytes = serde_json::to_vec(&stash).unwrap();
    let loaded = serde_json::from_slice::<LoginStash>(&bytes)
        .unwrap()
        .validate()
        .unwrap();
    assert_eq!(loaded, stash);
}

#[test]
fn stash_versions_other_than_current_are_rejected() {
    for version in [0, STASH_VERSION + 1] {
        let stash = serde_json::from_value::<LoginStash>(json!({
            "version": version,
            "logins": { "account:alice": login("alice") }
        }))
        .unwrap();
        let error = stash.validate().expect_err("unsupported version");
        assert!(error.contains(&format!("version {version}")), "{error}");
    }
}

#[test]
fn a_stash_without_required_fields_is_rejected() {
    for (document, field) in [
        (json!({ "logins": {} }), "version"),
        (json!({ "version": STASH_VERSION }), "logins"),
    ] {
        let error =
            serde_json::from_value::<LoginStash>(document).expect_err("missing required field");
        assert!(error.to_string().contains(field), "{error}");
    }
}

#[test]
fn a_card_without_its_own_login_follows_the_live_one() {
    let alice = login("alice");
    let empty = json!({});
    let plan = plan(input(
        Some(&alice),
        AuthTarget::Official { row_auth: &empty },
        ready(),
    ));
    assert_eq!(plan.auth, None);
}

#[test]
fn an_api_key_official_card_always_writes_its_key_and_stashes_the_login() {
    let alice = login("alice");
    let api = json!({ "OPENAI_API_KEY": "sk-openai" });
    let plan = plan(input(
        Some(&alice),
        AuthTarget::Official { row_auth: &api },
        ready(),
    ));
    assert_eq!(plan.auth, Some(Some(api)));
    assert!(plan.stash.unwrap().logins.contains_key(&key("alice")));
}

#[test]
fn only_provable_residue_is_deleted() {
    let empty = json!({});
    let keys = vec!["sk-relay".to_string()];
    let residue = json!({ "OPENAI_API_KEY": "sk-relay" });
    let own = json!({ "OPENAI_API_KEY": "sk-my-own-openai-key" });

    let cleared = plan(AuthInput {
        third_party_keys: &keys,
        ..input(
            Some(&residue),
            AuthTarget::Official { row_auth: &empty },
            ready(),
        )
    });
    assert_eq!(cleared.auth, Some(None), "old third-party key is removed");

    let kept = plan(AuthInput {
        third_party_keys: &keys,
        ..input(
            Some(&own),
            AuthTarget::Official { row_auth: &empty },
            ready(),
        )
    });
    assert_eq!(kept.auth, None, "the user's own API key login stays");
}

#[test]
fn managed_logins_are_cleared_and_never_stashed() {
    let managed = login("managed");
    let empty = json!({});
    for target in [
        AuthTarget::ThirdParty { preserve: true },
        AuthTarget::ProxyThirdParty {
            restore_last: false,
        },
        AuthTarget::Official { row_auth: &empty },
    ] {
        let plan = plan(AuthInput {
            live_is_managed: true,
            ..input(Some(&managed), target, ready())
        });
        assert_eq!(plan.auth, Some(None), "{target:?}");
        assert_eq!(plan.stash, None, "{target:?}");
    }
}

#[test]
fn the_proxy_never_touches_the_native_login() {
    let alice = login("alice");
    let bob = login("bob");
    let mut stash = ready();
    stash.put(&bob);
    for restore_last in [false, true] {
        let plan = plan(input(
            Some(&alice),
            AuthTarget::ProxyThirdParty { restore_last },
            stash.clone(),
        ));
        assert_eq!(plan.auth, None, "restore_last={restore_last}");
        assert_eq!(plan.stash, None, "restore_last={restore_last}");
        assert!(plan.login_on_disk);
    }
}

/// 旧版退出时分离把登录暂存走了：进入、接上代理时还回去，只还一次（#8431）。
#[test]
fn attaching_the_proxy_gives_back_the_last_stashed_login() {
    let alice = login("alice");
    let mut stash = ready();
    stash.put(&alice);

    let attach = plan(input(
        None,
        AuthTarget::ProxyThirdParty { restore_last: true },
        stash.clone(),
    ));
    assert_eq!(attach.auth, Some(Some(alice.clone())));
    assert!(attach.login_on_disk);
    let after = attach.stash.expect("stash emptied");
    assert!(after.logins.is_empty() && after.last.is_none());

    // 换路由等其它代理写入照旧不动 auth.json。
    let route = plan(input(
        None,
        AuthTarget::ProxyThirdParty {
            restore_last: false,
        },
        stash,
    ));
    assert_eq!(route.auth, None);
    assert!(!route.login_on_disk);

    // 暂存里没有最近一次的登录：什么都不写。
    let nothing = plan(input(
        None,
        AuthTarget::ProxyThirdParty { restore_last: true },
        ready(),
    ));
    assert_eq!(nothing.auth, None);
}

#[test]
fn an_expired_stashed_login_is_not_given_back_to_the_proxy() {
    let stale = with_access_exp(login("alice"), NOW - 60);
    let mut stash = ready();
    stash.put(&stale);

    let attach = plan(input(
        None,
        AuthTarget::ProxyThirdParty { restore_last: true },
        stash.clone(),
    ));
    assert_eq!(attach.auth, None, "auth.json stays absent");
    assert!(!attach.login_on_disk);
    assert_eq!(attach.stash, None, "the login stays in the stash");

    // 切回官方卡照常还回去（Codex 自己会提示重新登录）。
    let empty = json!({});
    let back = plan(input(
        None,
        AuthTarget::Official { row_auth: &empty },
        stash,
    ));
    assert_eq!(back.auth, Some(Some(stale)));

    // 还没过期的照还。
    let fresh = with_access_exp(login("bob"), NOW + 3600);
    let mut stash = ready();
    stash.put(&fresh);
    let attach = plan(input(
        None,
        AuthTarget::ProxyThirdParty { restore_last: true },
        stash,
    ));
    assert_eq!(attach.auth, Some(Some(fresh)));
}
