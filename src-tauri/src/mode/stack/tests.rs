use super::*;
use serde_json::{json, Value};

fn provider(id: &str, name: &str, icon: Option<&str>, env: Value) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        name.to_string(),
        json!({ "env": env }),
        None,
    );
    provider.icon = icon.map(str::to_string);
    provider
}

#[test]
fn keys_come_from_the_icon_then_the_name() {
    let mut stack = StackState::default();
    let kimi = provider("a", "Kimi For Coding", Some("kimi"), json!({}));
    let named = provider("b", "My Relay 2.0!", None, json!({}));
    let chinese = provider("c1b2c3d4-e5f6", "智谱", None, json!({}));
    let blank_icon = provider("d", "DeepSeek", Some("  "), json!({}));
    let custom_icon = provider(
        "e",
        "Acme",
        Some("data:image/png;base64,iVBORw0KGgo="),
        json!({}),
    );

    assert_eq!(allocate_key(&mut stack, &kimi), "kimi");
    assert_eq!(allocate_key(&mut stack, &named), "my-relay-2-0");
    assert_eq!(allocate_key(&mut stack, &chinese), "pc1b2c3");
    assert_eq!(allocate_key(&mut stack, &blank_icon), "deepseek");
    assert_eq!(allocate_key(&mut stack, &custom_icon), "acme");
}

#[test]
fn keys_never_contain_the_separators_and_stay_short() {
    for text in ["a--b", "a/b", "--edge--", "UPPER__lower", &"x".repeat(80)] {
        let key = slug(text);
        assert!(!key.contains("--") && !key.contains('/'), "{text} → {key}");
        assert!(
            !key.starts_with('-') && !key.ends_with('-'),
            "{text} → {key}"
        );
        assert!(key.len() <= KEY_MAX_LEN, "{text} → {key}");
    }
    assert_eq!(slug("UPPER__lower"), "upper-lower");
}

#[test]
fn a_key_stays_with_its_provider_forever() {
    let mut stack = StackState::default();
    let a = provider("a", "Kimi", Some("kimi"), json!({}));
    let b = provider("b", "Kimi Coding Plan", Some("kimi"), json!({}));

    assert_eq!(allocate_key(&mut stack, &a), "kimi");
    stack.members.push("a".to_string());
    // A 移除（登记簿保留）后，同图标的 B 拿不到 A 的 key。
    stack.members.clear();
    assert_eq!(allocate_key(&mut stack, &b), "kimi-2");
    // A 重新加入，拿回原来的 key。
    assert_eq!(allocate_key(&mut stack, &a), "kimi");
    assert_eq!(stack.keys.len(), 2);
}

#[test]
fn claude_ids_round_trip() {
    let claude = AppType::Claude;
    for (model, one_m) in [
        ("kimi-k3", false),
        ("glm-5.2", true),
        ("vendor/model", false),
        ("model--with--dashes", true),
    ] {
        let id = encode(&claude, "kimi", model, one_m);
        assert_eq!(
            decode(&claude, &id),
            Decoded::Stack {
                key: "kimi",
                model,
                one_m
            },
            "{id}"
        );
    }
    // 标记大小写不敏感。
    assert_eq!(
        decode(&claude, "ccs-claude-k--m[1m]"),
        Decoded::Stack {
            key: "k",
            model: "m",
            one_m: true
        }
    );
}

#[test]
fn codex_ids_round_trip() {
    let codex = AppType::Codex;
    let id = encode(&codex, "deepseek", "deepseek/deepseek-v4-pro", false);
    assert_eq!(id, "ccs-deepseek/deepseek/deepseek-v4-pro");
    assert_eq!(
        decode(&codex, &id),
        Decoded::Stack {
            key: "deepseek",
            model: "deepseek/deepseek-v4-pro",
            one_m: false
        }
    );
}

#[test]
fn plain_ids_and_other_apps_are_not_decoded() {
    let (claude, codex) = (AppType::Claude, AppType::Codex);
    assert_eq!(decode(&claude, "claude-sonnet-5"), Decoded::Plain);
    assert_eq!(decode(&claude, "kimi-k3"), Decoded::Plain);
    // 路由那家自己的 `deepseek/…` 不被同名的 Stack key 截走。
    assert_eq!(decode(&codex, "deepseek/deepseek-v4-pro"), Decoded::Plain);
    assert_eq!(decode(&codex, "ccs-without-separator"), Decoded::Plain);
    assert_eq!(
        decode(&AppType::ClaudeDesktop, "ccs-claude-k--m"),
        Decoded::Plain
    );
    assert_eq!(decode(&AppType::GrokBuild, "ccs-k/m"), Decoded::Plain);
}

#[test]
fn reserved_ids_that_do_not_split_are_malformed() {
    let (claude, codex) = (AppType::Claude, AppType::Codex);
    assert_eq!(decode(&claude, "ccs-claude-kimi"), Decoded::Malformed);
    assert_eq!(decode(&claude, "ccs-claude---m"), Decoded::Malformed);
    assert_eq!(decode(&claude, "ccs-claude-k--"), Decoded::Malformed);
    assert_eq!(decode(&codex, "ccs-/m"), Decoded::Malformed);
    assert_eq!(decode(&codex, "ccs-k/"), Decoded::Malformed);
}

#[test]
fn claude_rows_publish_each_model_once() {
    let row = provider(
        "p",
        "Zhipu",
        None,
        json!({
            "ANTHROPIC_MODEL": "glm-5.2",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "glm-5.2[1M]",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "GLM 5.2",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "glm-5.2",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "glm-4.7-air",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "128000"
        }),
    );
    let models = claude_models("zhipu", &row);
    assert_eq!(
        models,
        vec![
            StackModel {
                id: "ccs-claude-zhipu--glm-5.2[1m]".to_string(),
                upstream: "glm-5.2[1M]".to_string(),
                name: "GLM 5.2".to_string(),
                display_name: "GLM 5.2（Zhipu）".to_string(),
                description: "Zhipu · glm-5.2 · 1M".to_string(),
                one_m: true,
                window: 128_000,
            },
            StackModel {
                id: "ccs-claude-zhipu--glm-4.7-air".to_string(),
                upstream: "glm-4.7-air".to_string(),
                name: "glm-4.7-air".to_string(),
                display_name: "glm-4.7-air（Zhipu）".to_string(),
                description: "Zhipu · glm-4.7-air · 128K".to_string(),
                one_m: false,
                window: 128_000,
            },
        ]
    );
    let bare = provider("q", "Bare", None, json!({ "ANTHROPIC_AUTH_TOKEN": "sk" }));
    assert!(claude_models("bare", &bare).is_empty());
    let default_window = provider("r", "R", None, json!({ "ANTHROPIC_MODEL": "m" }));
    assert_eq!(
        claude_models("r", &default_window)[0].window,
        CLAUDE_DEFAULT_WINDOW
    );
}

#[test]
fn the_description_names_the_upstream_model_and_its_window() {
    assert_eq!(model_description("kimi-k3", 256_000), "kimi-k3 · 256K");
    assert_eq!(model_description("kimi-k3", 262_144), "kimi-k3 · 262K");
    assert_eq!(model_description("glm-5.2", 1_000_000), "glm-5.2 · 1M");
    assert_eq!(model_description("glm-5.2", 1_050_000), "glm-5.2 · 1050K");
    assert_eq!(model_description("m", 0), "m");
    // Claude Code、Claude Desktop 的说明带供应商名。
    assert_eq!(
        provider_model_description("Kimi", "kimi-k3", 256_000),
        "Kimi · kimi-k3 · 256K"
    );
    assert_eq!(provider_model_description(" ", "m", 0), "m");
}

fn with_stack_models(mut provider: Provider, models: Value) -> Provider {
    provider.meta = Some(crate::provider::ProviderMeta {
        stack_models: serde_json::from_value(models).unwrap(),
        ..Default::default()
    });
    provider
}

#[test]
fn an_emptied_list_publishes_nothing_and_an_unset_one_follows_the_mapping() {
    let mapped = provider("p", "Kimi", None, json!({ "ANTHROPIC_MODEL": "kimi-k3" }));
    let emptied = with_stack_models(mapped.clone(), json!([]));
    assert!(claude_models("kimi", &emptied).is_empty());
    assert_eq!(
        serde_json::to_value(emptied.meta.as_ref().unwrap()).unwrap()["stackModels"],
        json!([])
    );

    let unset = with_stack_models(mapped, Value::Null);
    assert_eq!(unset.meta.as_ref().unwrap().stack_models, None);
    let ids: Vec<String> = claude_models("kimi", &unset)
        .into_iter()
        .map(|model| model.id)
        .collect();
    assert_eq!(ids, vec!["ccs-claude-kimi--kimi-k3"]);
    let meta = serde_json::to_value(unset.meta.as_ref().unwrap()).unwrap();
    assert!(meta.get("stackModels").is_none());
}

#[test]
fn a_stack_model_list_replaces_the_mapping() {
    let row = with_stack_models(
        provider(
            "p",
            "Kimi",
            None,
            json!({
                "ANTHROPIC_MODEL": "kimi-k3",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "kimi-k3-turbo",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "256000"
            }),
        ),
        json!([
            { "model": " kimi-k3 ", "displayName": "Kimi K3" },
            { "model": "kimi-k3-thinking", "displayName": " ", "oneM": true },
            { "model": "  " },
            { "model": "kimi-k3[1m]", "displayName": "ignored" }
        ]),
    );
    let summary: Vec<(String, String, String, bool, u64)> = claude_models("kimi", &row)
        .into_iter()
        .map(|model| {
            (
                model.id,
                model.upstream,
                model.display_name,
                model.one_m,
                model.window,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "ccs-claude-kimi--kimi-k3[1m]".to_string(),
                "kimi-k3[1m]".to_string(),
                "Kimi K3（Kimi）".to_string(),
                true,
                256_000,
            ),
            (
                "ccs-claude-kimi--kimi-k3-thinking[1m]".to_string(),
                "kimi-k3-thinking[1m]".to_string(),
                "kimi-k3-thinking（Kimi）".to_string(),
                true,
                256_000,
            ),
        ]
    );
}

struct Fixture {
    _dir: tempfile::TempDir,
    store: DeviceStore,
    db: Database,
}

/// Claude Code、Codex 都在 Stack 模式。Claude 的 kimi、zhipu 在名单里；gone 登记过但已
/// 移除；deleted 在名单里但行已经删了。Codex 名单为空。
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = DeviceStore::at(dir.path());
    let db = Database::memory().unwrap();
    for row in [
        provider(
            "kimi",
            "Kimi",
            Some("kimi"),
            json!({ "ANTHROPIC_MODEL": "kimi-k3" }),
        ),
        provider(
            "zhipu",
            "Zhipu",
            None,
            json!({ "ANTHROPIC_MODEL": "glm-5.2[1M]" }),
        ),
        provider("gone", "Gone", None, json!({ "ANTHROPIC_MODEL": "g-1" })),
    ] {
        db.save_provider(&AppType::Claude, &row).unwrap();
    }
    state::update(&store, |live| {
        let claude = live.apps.entry("claude".to_string()).or_default();
        claude.mode = Some(state::Mode::Proxy);
        let stack = &mut claude.stack;
        stack.enabled = true;
        stack.members = ["kimi", "zhipu", "deleted"].map(str::to_string).to_vec();
        for id in ["kimi", "zhipu", "gone", "deleted"] {
            stack.keys.insert(id.to_string(), id.to_string());
        }
        let codex = live.apps.entry("codex".to_string()).or_default();
        codex.mode = Some(state::Mode::Proxy);
        codex.stack.enabled = true;
    })
    .unwrap();
    Fixture {
        _dir: dir,
        store,
        db,
    }
}

fn resolve_in(fx: &Fixture, app: AppType, model: &str) -> Resolved {
    resolve(&fx.db, &fx.store, &app, model).unwrap()
}

fn hit(resolved: Resolved) -> (String, String, String) {
    match resolved {
        Resolved::Hit(target) => (
            target.provider.id,
            target.upstream_model,
            target.original_model,
        ),
        other => panic!("expected a hit, got {other:?}"),
    }
}

fn miss(resolved: Resolved) -> StackMiss {
    match resolved {
        Resolved::Miss(miss) => miss,
        other => panic!("expected a miss, got {other:?}"),
    }
}

#[test]
fn a_claude_route_publishes_its_whole_list_and_leads_with_its_default() {
    let fx = fixture();
    let stack = state::stack(&fx.store, "claude").unwrap();
    let members = |route| published_members(&fx.db, &AppType::Claude, &stack, route).unwrap();
    let ids = |route| {
        claude_published(&members(route))
            .into_iter()
            .map(|model| model.id)
            .collect::<Vec<_>>()
    };
    // 路由那家照常发布，和不在代理模式时算出来的一样。
    let all = ids(None);
    assert!(all.contains(&"ccs-claude-kimi--kimi-k3".to_string()));
    assert_eq!(ids(Some("kimi")), all);
    assert_eq!(claude_route_default(&members(None)), None);
    let default = claude_route_default(&members(Some("zhipu"))).unwrap();
    assert_eq!(
        (default.id.as_str(), default.name.as_str()),
        ("ccs-claude-zhipu--glm-5.2[1m]", "glm-5.2")
    );

    // 界面上标出路由那家，它的模型 id 照常列出。
    let views = member_views(
        &AppType::Claude,
        &super::members(&fx.db, &AppType::Claude, &stack, Some("kimi")).unwrap(),
    );
    let route_flags: Vec<(&str, bool, usize)> = views
        .iter()
        .map(|view| (view.provider_id.as_str(), view.route, view.model_ids.len()))
        .collect();
    assert_eq!(route_flags, vec![("kimi", true, 1), ("zhipu", false, 1)]);
}

fn break_row(db: &Database, app: &str, id: &str) {
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE provider_app_bindings SET app_meta = '{' WHERE app_type = ?1 AND provider_id = ?2",
            [app, id],
        )
        .unwrap();
}

#[test]
fn an_unreadable_member_is_left_out_and_the_others_still_publish_and_resolve() {
    let fx = fixture();
    break_row(&fx.db, "claude", "zhipu");
    let stack = state::stack(&fx.store, "claude").unwrap();

    let members = super::members(&fx.db, &AppType::Claude, &stack, None).unwrap();
    let ids: Vec<&str> = members.iter().map(|m| m.provider.id.as_str()).collect();
    assert_eq!(ids, ["kimi"]);
    assert_eq!(
        hit(resolve_in(&fx, AppType::Claude, "ccs-claude-kimi--kimi-k3")).0,
        "kimi"
    );
}

#[test]
fn the_default_is_the_first_model_of_the_routes_list() {
    let fx = fixture();
    let kimi = with_stack_models(
        provider(
            "kimi",
            "Kimi",
            Some("kimi"),
            json!({ "ANTHROPIC_MODEL": "kimi-k3" }),
        ),
        json!([
            { "model": "kimi-k3-mini", "displayName": "K3 Mini" },
            { "model": "kimi-k3" }
        ]),
    );
    fx.db.save_provider(&AppType::Claude, &kimi).unwrap();
    let stack = state::stack(&fx.store, "claude").unwrap();
    let published = published_members(&fx.db, &AppType::Claude, &stack, Some("kimi")).unwrap();
    let default = claude_route_default(&published).unwrap();
    assert_eq!(
        (default.id.as_str(), default.name.as_str()),
        ("ccs-claude-kimi--kimi-k3-mini", "K3 Mini")
    );
    let ids: Vec<String> = claude_published(&published)
        .into_iter()
        .map(|model| model.id)
        .collect();
    assert_eq!(
        ids,
        vec![
            "ccs-claude-kimi--kimi-k3-mini".to_string(),
            "ccs-claude-kimi--kimi-k3".to_string(),
            "ccs-claude-zhipu--glm-5.2[1m]".to_string(),
        ]
    );
}

#[test]
fn stacked_ids_resolve_to_their_provider_and_upstream_model() {
    let fx = fixture();
    assert_eq!(
        hit(resolve_in(&fx, AppType::Claude, "ccs-claude-kimi--kimi-k3")),
        (
            "kimi".to_string(),
            "kimi-k3".to_string(),
            "ccs-claude-kimi--kimi-k3".to_string()
        )
    );
    // 行里带 1M 标记的模型：不管客户端发来的 id 带不带标记，上游都用行里的原值。
    for id in ["ccs-claude-zhipu--glm-5.2", "ccs-claude-zhipu--glm-5.2[1m]"] {
        assert_eq!(
            hit(resolve_in(&fx, AppType::Claude, id)).1,
            "glm-5.2[1M]",
            "{id}"
        );
    }
    // 行里已经没有的模型照原样发。
    assert_eq!(
        hit(resolve_in(&fx, AppType::Claude, "ccs-claude-kimi--kimi-k9")).1,
        "kimi-k9"
    );
}

#[test]
fn stacked_ids_that_cannot_be_resolved_never_fall_back_to_the_route() {
    let fx = fixture();
    let claude = |id| miss(resolve_in(&fx, AppType::Claude, id));
    assert_eq!(claude("ccs-claude-gone--g-1"), StackMiss::Removed);
    assert_eq!(claude("ccs-claude-deleted--d-1"), StackMiss::Deleted);
    assert_eq!(claude("ccs-claude-nobody--m"), StackMiss::Unknown);
    assert_eq!(claude("ccs-claude-kimi"), StackMiss::Unknown);
    // 名单为空（这个应用从没加过 Stack 模型）也一样报错。
    assert_eq!(
        miss(resolve_in(&fx, AppType::Codex, "ccs-kimi/kimi-k3")),
        StackMiss::Unknown
    );
    let message = StackMiss::Removed.message("ccs-claude-gone--g-1");
    assert!(message.contains("ccs-claude-gone--g-1"), "{message}");
}

#[test]
fn stacked_ids_are_rejected_outside_stack_mode() {
    let fx = fixture();
    let id = "ccs-claude-kimi--kimi-k3";
    assert!(matches!(
        resolve_in(&fx, AppType::Claude, id),
        Resolved::Hit(_)
    ));

    // 路由模式：名单和 key 都留着，客户端手里的旧 id 也不能转给名单里的那家。
    state::update(&fx.store, |live| {
        live.apps.get_mut("claude").unwrap().stack.enabled = false;
    })
    .unwrap();
    assert_eq!(
        miss(resolve_in(&fx, AppType::Claude, id)),
        StackMiss::StackOff
    );

    // 退回直连后附加位不动，同样不解析。
    state::update(&fx.store, |live| {
        let claude = live.apps.get_mut("claude").unwrap();
        claude.stack.enabled = true;
        claude.mode = Some(state::Mode::Direct);
    })
    .unwrap();
    assert_eq!(
        miss(resolve_in(&fx, AppType::Claude, id)),
        StackMiss::StackOff
    );
    let message = StackMiss::StackOff.message(id);
    assert!(message.contains(id), "{message}");
}

#[test]
fn codex_ids_resolve_to_the_catalog_model_and_leave_the_routes_names_alone() {
    let fx = fixture();
    let mut deepseek = provider("ds", "DeepSeek", Some("deepseek"), json!({}));
    deepseek.settings_config = json!({
        "auth": {},
        "config": "model = \"deepseek-v4-flash\"\n",
        "modelCatalog": { "models": [{ "model": "deepseek-v4-pro" }] },
    });
    fx.db.save_provider(&AppType::Codex, &deepseek).unwrap();
    state::update(&fx.store, |live| {
        let stack = &mut live.apps.entry("codex".to_string()).or_default().stack;
        stack.members = vec!["ds".to_string()];
        stack.keys.insert("deepseek".to_string(), "ds".to_string());
    })
    .unwrap();

    assert_eq!(
        codex_model_ids("deepseek", &deepseek),
        vec!["ccs-deepseek/deepseek-v4-pro"]
    );
    assert_eq!(
        hit(resolve_in(
            &fx,
            AppType::Codex,
            "ccs-deepseek/deepseek-v4-pro"
        )),
        (
            "ds".to_string(),
            "deepseek-v4-pro".to_string(),
            "ccs-deepseek/deepseek-v4-pro".to_string()
        )
    );
    // 路由那家自己的 `deepseek/...`（OpenRouter 写法）不带保留前缀，照旧走默认路由。
    assert!(matches!(
        resolve_in(&fx, AppType::Codex, "deepseek/deepseek-v4-pro"),
        Resolved::Plain
    ));
}

#[test]
fn plain_models_do_not_read_any_state() {
    let fx = fixture();
    // 状态文件坏了也不影响普通请求：不带保留前缀时根本不读。
    std::fs::write(fx.store.state_path(), "{ not json").unwrap();
    for (app, model) in [
        (AppType::Claude, "claude-sonnet-5"),
        (AppType::Claude, "kimi-k3"),
        (AppType::Codex, "deepseek/deepseek-v4-pro"),
        (AppType::ClaudeDesktop, "ccs-claude-kimi--kimi-k3"),
    ] {
        assert!(
            matches!(resolve_in(&fx, app, model), Resolved::Plain),
            "{model}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(fx.store.state_path()).unwrap(),
        "{ not json"
    );
}

mod claude_desktop {
    use super::*;
    use crate::provider::{ClaudeDesktopMode, ClaudeDesktopModelRoute, ProviderMeta};

    /// Desktop 2.31226.1 选择器的过滤（`bo`）：命中厂商黑名单就丢，否则 id 要是纯档位别名或
    /// 含 claude 等字样。黑名单随 Desktop 版本变长，升级后从 app.asar 里重新抄一遍。
    fn desktop_keeps(id: &str) -> bool {
        let blacklist = regex::Regex::new(
            r"ark-code|astron|command-r|deepseek|doubao|gemini|gemma|glm|gpt|grok|hermes|hy3|kimi|lfm|\bling\b|llama|longcat|mimo|minimax|mistral|mixtral|moonshot|nemotron|openai|phi-|qianfan|qwen|tc-code|\bunic\b|yi-|stepfun|step-3|seed-|bytedance|hunyuan|granite|amazon\.nova|nova-|devstral|ministral|ernie|codex|arcee|trinity|abab|phi\d|\bk2\.|\bm2\.|jamba|arctic|solar|mercury|zamba|kat-coder|\bds-|dpsk",
        )
        .unwrap();
        let id = id.to_lowercase();
        !blacklist.is_match(&id)
            && [
                "claude",
                "sonnet",
                "opus",
                "haiku",
                "fable",
                "mythos",
                "anthropic",
            ]
            .iter()
            .any(|word| id.contains(word))
    }

    /// Desktop 归一化模型身份时剥掉末尾的 `-<8 位数字>`（日期）。
    fn desktop_identity(id: &str) -> String {
        let id = id.to_lowercase();
        regex::Regex::new(r"[-@]\d{8}$")
            .unwrap()
            .replace(&id, "")
            .into_owned()
    }

    fn card(id: &str, name: &str, routes: &[(&str, &str, Option<&str>, bool)]) -> Provider {
        let mut provider = Provider::with_id(
            id.to_string(),
            name.to_string(),
            json!({ "env": {
                "ANTHROPIC_BASE_URL": format!("https://{id}.example"),
                "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}"),
            }}),
            None,
        );
        provider.meta = Some(ProviderMeta {
            claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
            claude_desktop_model_routes: routes
                .iter()
                .map(|(route, model, label, one_m)| {
                    (
                        route.to_string(),
                        ClaudeDesktopModelRoute {
                            model: model.to_string(),
                            label_override: label.map(str::to_string),
                            supports_1m: one_m.then_some(true),
                        },
                    )
                })
                .collect(),
            ..Default::default()
        });
        provider
    }

    /// Desktop 在聚合模式。kimi、zhipu 在名单里；gone 登记过但已移除。
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = DeviceStore::at(dir.path());
        let db = Database::memory().unwrap();
        for row in [
            card(
                "kimi",
                "Kimi",
                &[
                    ("claude-sonnet-5", "kimi-k3", Some("Kimi K3"), true),
                    ("claude-haiku-4-5", "kimi-k3-turbo", None, false),
                ],
            ),
            card(
                "zhipu",
                "Zhipu",
                &[("claude-sonnet-5", "glm-5.2", None, false)],
            ),
            card("gone", "Gone", &[("claude-sonnet-5", "g-1", None, false)]),
        ] {
            db.save_provider(&AppType::ClaudeDesktop, &row).unwrap();
        }
        state::update(&store, |live| {
            let desktop = live.apps.entry("claude-desktop".to_string()).or_default();
            desktop.mode = Some(state::Mode::Proxy);
            desktop.proxy_route = Some("zhipu".to_string());
            let stack = &mut desktop.stack;
            stack.enabled = true;
            stack.members = vec!["zhipu".to_string(), "kimi".to_string()];
            for key in ["kimi", "zhipu", "gone"] {
                stack.keys.insert(key.to_string(), key.to_string());
            }
        })
        .unwrap();
        Fixture {
            _dir: dir,
            store,
            db,
        }
    }

    #[test]
    fn ids_are_digits_only_and_survive_the_desktop_picker() {
        let id = encode(&AppType::ClaudeDesktop, "kimi", "kimi-k3", true);
        assert_eq!(
            id,
            encode(&AppType::ClaudeDesktop, "kimi", "kimi-k3", false)
        );
        assert_ne!(
            id,
            encode(&AppType::ClaudeDesktop, "kimi", "kimi-k3-turbo", false)
        );
        assert_ne!(
            id,
            encode(&AppType::ClaudeDesktop, "kimi-2", "kimi-k3", false)
        );
        // 散列写死，换算法会让客户端手里的 id 失效
        assert_eq!(id, "claude-fable-ccs-473908");

        let keys = [
            "kimi",
            "zhipu",
            "deepseek",
            "seed",
            "my-relay-2-0",
            "p1a2b3",
        ];
        let models = [
            "kimi-k3",
            "glm-5.2",
            "deepseek-v4-pro",
            "seed-oss",
            "gpt-5.5",
            "k2.5",
        ];
        for key in keys {
            for model in models {
                let id = encode(&AppType::ClaudeDesktop, key, model, false);
                let digits = id.strip_prefix(DESKTOP_PREFIX).unwrap();
                assert_eq!(digits.len(), DESKTOP_CODE_DIGITS, "{id}");
                assert!(digits.bytes().all(|b| b.is_ascii_digit()), "{id}");
                assert!(desktop_keeps(&id), "Desktop would drop {id}");
                assert_eq!(desktop_identity(&id), id, "Desktop would trim {id}");
                assert_eq!(decode(&AppType::ClaudeDesktop, &id), Decoded::Code(digits));
            }
        }
        // Claude Code 的写法 Desktop 会丢掉，所以不能照搬
        assert!(!desktop_keeps("ccs-claude-kimi--kimi-k3"));
    }

    #[test]
    fn decoding_takes_the_1m_row_and_rejects_anything_but_six_digits() {
        let app = AppType::ClaudeDesktop;
        assert_eq!(
            decode(&app, "claude-fable-ccs-012345[1m]"),
            Decoded::Code("012345")
        );
        assert_eq!(decode(&app, "claude-fable-ccs-1234"), Decoded::Malformed);
        assert_eq!(
            decode(&app, "claude-fable-ccs-12345678"),
            Decoded::Malformed
        );
        assert_eq!(decode(&app, "claude-fable-ccs-12345a"), Decoded::Malformed);
        assert_eq!(decode(&app, "claude-sonnet-5"), Decoded::Plain);
        assert_eq!(decode(&app, "claude-fable-5"), Decoded::Plain);
        // 别的应用不认这个前缀
        assert_eq!(
            decode(&AppType::Claude, "claude-fable-ccs-123456"),
            Decoded::Plain
        );
    }

    #[test]
    fn members_publish_their_mapped_models_and_the_route_publishes_none() {
        let fx = fixture();
        let stack = state::stack(&fx.store, "claude-desktop").unwrap();
        let members =
            published_members(&fx.db, &AppType::ClaudeDesktop, &stack, Some("zhipu")).unwrap();
        let published = desktop_published(&members);
        assert_eq!(
            published
                .iter()
                .map(|model| (
                    model.upstream.as_str(),
                    model.label.as_str(),
                    model.supports_1m
                ))
                .collect::<Vec<_>>(),
            vec![
                ("kimi-k3", "Kimi / Kimi K3", true),
                ("kimi-k3-turbo", "Kimi / kimi-k3-turbo", false),
            ]
        );
        assert!(published.iter().all(|model| desktop_keeps(&model.id)));
        // 默认那家现在不发布，但换默认的预览要知道它换走后会发布几个
        let views = member_views(
            &AppType::ClaudeDesktop,
            &super::super::members(&fx.db, &AppType::ClaudeDesktop, &stack, Some("zhipu")).unwrap(),
        );
        let counts: Vec<(&str, usize, usize)> = views
            .iter()
            .map(|view| {
                (
                    view.provider_id.as_str(),
                    view.model_ids.len(),
                    view.member_models,
                )
            })
            .collect();
        assert_eq!(counts, vec![("zhipu", 0, 1), ("kimi", 2, 2)]);

        // 默认换成 kimi 后，zhipu 的模型带数字 id 发布，kimi 的不再发布
        let members =
            published_members(&fx.db, &AppType::ClaudeDesktop, &stack, Some("kimi")).unwrap();
        assert_eq!(
            desktop_published(&members)
                .into_iter()
                .map(|model| model.upstream)
                .collect::<Vec<_>>(),
            vec!["glm-5.2"]
        );
    }

    #[test]
    fn unreadable_rows_neither_resolve_nor_break_the_other_ids() {
        let fx = fixture();
        // zhipu 是名单里的路由那家；gone 是移除了的成员，查不到时才会去读它。
        for id in ["zhipu", "gone"] {
            super::break_row(&fx.db, "claude-desktop", id);
        }
        let app = AppType::ClaudeDesktop;
        let kimi = encode(&app, "kimi", "kimi-k3", false);
        assert_eq!(hit(resolve_in(&fx, app.clone(), &kimi)).0, "kimi");
        let gone = encode(&app, "gone", "g-1", false);
        assert_eq!(miss(resolve_in(&fx, app, &gone)), StackMiss::Unknown);
    }

    #[test]
    fn ids_resolve_to_the_member_and_never_fall_back_to_the_route() {
        let fx = fixture();
        let app = AppType::ClaudeDesktop;
        let kimi = encode(&app, "kimi", "kimi-k3", false);
        assert_eq!(
            hit(resolve_in(&fx, app.clone(), &format!("{kimi}[1m]"))),
            (
                "kimi".to_string(),
                "kimi-k3".to_string(),
                format!("{kimi}[1m]")
            )
        );
        // 路由那家自己的数字 id 也认（它做默认前客户端可能选过）
        let zhipu = encode(&app, "zhipu", "glm-5.2", false);
        assert_eq!(hit(resolve_in(&fx, app.clone(), &zhipu)).1, "glm-5.2");

        let gone = encode(&app, "gone", "g-1", false);
        assert_eq!(
            miss(resolve_in(&fx, app.clone(), &gone)),
            StackMiss::Removed
        );
        assert_eq!(
            miss(resolve_in(
                &fx,
                app.clone(),
                &encode(&app, "kimi", "kimi-k9", false)
            )),
            StackMiss::Unknown
        );
        assert_eq!(
            miss(resolve_in(&fx, app.clone(), "claude-fable-ccs-12")),
            StackMiss::Unknown
        );
        // 路由那家的映射表 id 不经过这里
        assert!(matches!(
            resolve_in(&fx, app.clone(), "claude-sonnet-5"),
            Resolved::Plain
        ));

        state::update(&fx.store, |live| {
            live.apps.get_mut("claude-desktop").unwrap().stack.enabled = false;
        })
        .unwrap();
        assert_eq!(miss(resolve_in(&fx, app, &kimi)), StackMiss::StackOff);
    }

    #[test]
    fn a_colliding_id_resolves_to_the_published_member_not_an_earlier_route() {
        let app = AppType::ClaudeDesktop;
        let id = encode(&app, "relay-1944", "kimi-k3", false);
        assert_eq!(id, encode(&app, "relay-484", "kimi-k3", false));

        let dir = tempfile::tempdir().unwrap();
        let fx = Fixture {
            store: DeviceStore::at(dir.path()),
            db: Database::memory().unwrap(),
            _dir: dir,
        };
        for key in ["relay-484", "relay-1944"] {
            let row = card(key, key, &[("claude-sonnet-5", "kimi-k3", None, false)]);
            fx.db.save_provider(&AppType::ClaudeDesktop, &row).unwrap();
        }
        state::update(&fx.store, |live| {
            let desktop = live.apps.entry("claude-desktop".to_string()).or_default();
            desktop.mode = Some(state::Mode::Proxy);
            desktop.proxy_route = Some("relay-484".to_string());
            let stack = &mut desktop.stack;
            stack.enabled = true;
            // 路由那家排在前面
            stack.members = vec!["relay-484".to_string(), "relay-1944".to_string()];
            for key in ["relay-484", "relay-1944"] {
                stack.keys.insert(key.to_string(), key.to_string());
            }
        })
        .unwrap();

        let stack = state::stack(&fx.store, "claude-desktop").unwrap();
        let members = published_members(&fx.db, &app, &stack, Some("relay-484")).unwrap();
        let published = desktop_published(&members);
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].label, "relay-1944 / kimi-k3");
        assert_eq!(hit(resolve_in(&fx, app, &id)).0, "relay-1944");
    }
}
