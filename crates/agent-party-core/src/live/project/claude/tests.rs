use super::*;
use serde_json::json;

fn project(live: &Value, prev: Option<&Value>, target: &Value) -> Value {
    let prev = prev.map(ClaudeProjection::of);
    project_onto(
        Path::new("settings.json"),
        live,
        prev.as_ref(),
        &ClaudeProjection::of(target),
    )
    .expect("project")
}

fn qwen() -> Value {
    json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://qwen.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-qwen",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "983616",
        "API_TIMEOUT_MS": "300000"
    }})
}

fn kimi() -> Value {
    json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://kimi.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-kimi",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "262144",
        "CLAUDE_CODE_DISABLE_ARTIFACT": "1"
    }})
}

#[test]
fn projection_takes_key_and_exclusive_fields_only() {
    let row = json!({
        "model": "picked",
        "hooks": { "Stop": [] },
        "env": {
            "ANTHROPIC_BASE_URL": "https://a.example",
            "CLAUDE_CODE_USE_POWERSHELL_TOOL": "1",
            "ENABLE_TOOL_SEARCH": "true",
            "API_TIMEOUT_MS": "300000"
        }
    });
    let projection = ClaudeProjection::of(&row);
    assert_eq!(
        projection.top,
        json!({ "model": "picked" }).as_object().unwrap().clone()
    );
    assert_eq!(
        Value::Object(projection.env),
        json!({ "ANTHROPIC_BASE_URL": "https://a.example" })
    );
    assert_eq!(
        Value::Object(projection.exclusive),
        json!({ "ENABLE_TOOL_SEARCH": "true" })
    );
}

#[test]
fn switching_replaces_key_fields_and_keeps_everything_else_in_place() {
    let live = json!({
        "model": "qwen-picked",
        "env": {
            "ANTHROPIC_BASE_URL": "https://qwen.example",
            "CLAUDE_CODE_USE_POWERSHELL_TOOL": "1",
            "ANTHROPIC_AUTH_TOKEN": "sk-qwen",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "983616",
            "API_TIMEOUT_MS": "300000"
        },
        "hooks": { "Stop": [] }
    });
    let out = project(&live, Some(&qwen()), &kimi());
    assert_eq!(
        serde_json::to_string(&out).unwrap(),
        serde_json::to_string(&json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://kimi.example",
                "CLAUDE_CODE_USE_POWERSHELL_TOOL": "1",
                "ANTHROPIC_AUTH_TOKEN": "sk-kimi",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "262144",
                "API_TIMEOUT_MS": "300000",
                "CLAUDE_CODE_DISABLE_ARTIFACT": "1"
            },
            "hooks": { "Stop": [] }
        }))
        .unwrap()
    );
}

#[test]
fn exclusive_fields_leave_only_when_unchanged() {
    let official = json!({ "env": {} });
    let live = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://kimi.example",
        "CLAUDE_CODE_DISABLE_ARTIFACT": "1",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "262144"
    }});
    assert_eq!(
        project(&live, Some(&kimi()), &official),
        json!({ "env": {} })
    );

    // 用户在 live 里把它改成了 0：不是 Agent Party 写的，保留。
    let edited = json!({ "env": { "CLAUDE_CODE_DISABLE_ARTIFACT": "0" } });
    assert_eq!(
        project(&edited, Some(&kimi()), &official),
        json!({ "env": { "CLAUDE_CODE_DISABLE_ARTIFACT": "0" } })
    );
}

#[test]
fn gateway_compat_switches_reach_settings_json() {
    // 回归：auto mode 的服务端分类器只有官方端点支持，网关场景的供应商行要带
    // `CLAUDE_CODE_AUTO_MODE_SERVER=0`（官方文档给代理、网关的兼容选项）。
    // 它此前不在独有字段清单里，行里写了也到不了 settings.json。
    let gateway = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://gw.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-gw",
        "CLAUDE_CODE_AUTO_MODE_SERVER": "0"
    }});
    let live = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://kimi.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-kimi"
    }});
    let out = project(&live, Some(&kimi()), &gateway);
    assert_eq!(out["env"]["CLAUDE_CODE_AUTO_MODE_SERVER"], json!("0"));

    // 切回不带它的官方端点：值没被改过，跟着上一家走。
    let live = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://gw.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-gw",
        "CLAUDE_CODE_AUTO_MODE_SERVER": "0"
    }});
    let official = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-official" } });
    assert_eq!(
        project(&live, Some(&gateway), &official)["env"].get("CLAUDE_CODE_AUTO_MODE_SERVER"),
        None
    );
}

#[test]
fn unowned_window_values_are_kept() {
    for value in ["262144", "372000", "500000", "983616"] {
        let live = json!({ "env": { "CLAUDE_CODE_MAX_CONTEXT_TOKENS": value } });
        assert_eq!(project(&live, None, &json!({})), live);
    }
}

#[test]
fn storing_into_a_row_keeps_its_other_content() {
    let row = json!({
        "hooks": { "Stop": [] },
        "apiKey": "legacy",
        "env": {
            "ANTHROPIC_BASE_URL": "https://old.example",
            "API_TIMEOUT_MS": "300000",
            "CLAUDE_CODE_DISABLE_ARTIFACT": "1"
        }
    });
    let edited = ClaudeProjection::of(&json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://new.example",
        "ENABLE_TOOL_SEARCH": "true"
    }}));
    assert_eq!(
        store_into_row(&row, &edited),
        json!({
            "hooks": { "Stop": [] },
            "env": {
                "ANTHROPIC_BASE_URL": "https://new.example",
                "API_TIMEOUT_MS": "300000",
                "ENABLE_TOOL_SEARCH": "true"
            }
        })
    );
    assert_eq!(
        store_into_row(&json!({ "env": "oops" }), &edited)["env"],
        json!({ "ANTHROPIC_BASE_URL": "https://new.example", "ENABLE_TOOL_SEARCH": "true" })
    );
}

#[test]
fn stack_mode_points_every_alias_at_the_default_model() {
    let row = json!({ "env": {
        "ANTHROPIC_AUTH_TOKEN": "sk",
        "ANTHROPIC_MODEL": "glm-5.2[1M]",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL": "glm-4.7-air",
        "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "ignored",
        "CLAUDE_CODE_SUBAGENT_MODEL": "glm-4.7-air"
    }});
    let route = ClaudeProjection::of(&row);
    let routed = proxy_projection(
        &route,
        "Route",
        "http://127.0.0.1:8317",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    assert_eq!(
        routed.env["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "claude-sonnet-5[1m]"
    );
    assert_eq!(routed.env["CLAUDE_CODE_SUBAGENT_MODEL"], "glm-4.7-air");
    assert_eq!(
        routed.env["ANTHROPIC_DEFAULT_SONNET_MODEL_DESCRIPTION"],
        "Route · glm-5.2 · 1M"
    );
    assert_eq!(
        routed.env["ANTHROPIC_DEFAULT_HAIKU_MODEL_DESCRIPTION"],
        "Route · glm-4.7-air"
    );
    assert!(
        routed
            .env
            .get("ANTHROPIC_DEFAULT_FABLE_MODEL_DESCRIPTION")
            .is_none()
    );
    assert!(routed.top.is_empty());
    // 行里自己写的说明优先。
    let mut own = row.clone();
    own["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL_DESCRIPTION"] = json!("mine");
    let routed = proxy_projection(
        &ClaudeProjection::of(&own),
        "Route",
        "http://127.0.0.1:8317",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    assert_eq!(
        routed.env["ANTHROPIC_DEFAULT_OPUS_MODEL_DESCRIPTION"],
        "mine"
    );
}

#[test]
fn route_mode_always_places_the_placeholder_in_auth_token() {
    // #8104：行里只有 `ANTHROPIC_API_KEY`（如 OpenCode Go 预设，供上游跳用
    // x-api-key）时，本地占位符也不能落在这个键上——Claude Code 会把它当成
    // 用户自定义 API key 弹确认框，默认拒绝后就是未登录会话。上游跳用哪种
    // 头由路由按行内凭据注入，与占位符键名无关。
    let api_key_only = ClaudeProjection::of(&json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go",
        "ANTHROPIC_API_KEY": "sk-go"
    }}));
    let projected = proxy_projection(
        &api_key_only,
        "Route",
        "http://127.0.0.1:15721",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    assert_eq!(
        projected.env["ANTHROPIC_AUTH_TOKEN"],
        PROXY_TOKEN_PLACEHOLDER
    );
    assert!(
        !projected.env.contains_key("ANTHROPIC_API_KEY"),
        "route mode must not present the placeholder as a custom API key"
    );

    // 两个键都在也不写 API_KEY：避开 Claude Code 的
    // 「Both ANTHROPIC_AUTH_TOKEN and ANTHROPIC_API_KEY set」警告（#4919）。
    let both = ClaudeProjection::of(&json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://relay.example",
        "ANTHROPIC_AUTH_TOKEN": "sk-bearer",
        "ANTHROPIC_API_KEY": "sk-x-api"
    }}));
    let projected = proxy_projection(
        &both,
        "Route",
        "http://127.0.0.1:15721",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    assert_eq!(
        projected.env["ANTHROPIC_AUTH_TOKEN"],
        PROXY_TOKEN_PLACEHOLDER
    );
    assert!(!projected.env.contains_key("ANTHROPIC_API_KEY"));
}

#[test]
fn point_release_upstream_uses_catalog_ids() {
    let row = json!({ "env": {
        "ANTHROPIC_AUTH_TOKEN": "sk",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL": "claude-sonnet-5.5[1M]",
        "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-5.5[1M]",
        "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-opus-5.5[1M]",
        "ANTHROPIC_DEFAULT_FABLE_MODEL": "claude-opus-5.5[1M]",
        "CLAUDE_CODE_SUBAGENT_MODEL": "claude-opus-5.5[1M]"
    }});
    let routed = proxy_projection(
        &ClaudeProjection::of(&row),
        "Route",
        "http://127.0.0.1:15721",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    let env = |key: &str| routed.env.get(key).and_then(Value::as_str);
    assert_eq!(
        env("ANTHROPIC_DEFAULT_HAIKU_MODEL"),
        Some("claude-haiku-5-5")
    );
    assert_eq!(
        env("ANTHROPIC_DEFAULT_SONNET_MODEL"),
        Some("claude-sonnet-5-5[1m]")
    );
    assert_eq!(
        env("ANTHROPIC_DEFAULT_OPUS_MODEL"),
        Some("claude-opus-5-5[1m]")
    );
    assert_eq!(
        env("ANTHROPIC_DEFAULT_FABLE_MODEL"),
        Some("claude-fable-5[1m]")
    );
    assert_eq!(
        env("CLAUDE_CODE_SUBAGENT_MODEL"),
        Some("claude-opus-5-5[1m]")
    );
}

#[test]
fn fable_point_release_upstream_uses_catalog_id() {
    let row = json!({ "env": {
        "ANTHROPIC_AUTH_TOKEN": "sk",
        "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-5.5[1M]",
        "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-opus-5.5[1M]",
        "ANTHROPIC_DEFAULT_FABLE_MODEL": "claude-fable-5.2[1M]"
    }});
    let routed = proxy_projection(
        &ClaudeProjection::of(&row),
        "Route",
        "http://127.0.0.1:15721",
        ProxyAuth::AuthToken,
        PROXY_TOKEN_PLACEHOLDER,
    );
    assert_eq!(
        routed
            .env
            .get("ANTHROPIC_DEFAULT_FABLE_MODEL")
            .and_then(Value::as_str),
        Some("claude-fable-5-2[1m]")
    );
}

#[test]
fn point_release_client_id_matches_version_not_spelling() {
    for upstream in [
        "claude-opus-5.5",
        "claude-opus-5-5",
        "CLAUDE-OPUS-5.5[1m]",
        "anthropic/claude-opus-5.5",
        "claude-opus-5-5-20261001",
    ] {
        assert_eq!(
            client_alias_for_upstream(PROXY_OPUS_ALIAS, upstream),
            "claude-opus-5-5",
            "{upstream}"
        );
    }
    for upstream in [
        "claude-opus-5",
        "claude-opus-5[1M]",
        "claude-opus-5.55",
        "claude-opus-4.5",
        "glm-5.2",
    ] {
        assert_eq!(
            client_alias_for_upstream(PROXY_OPUS_ALIAS, upstream),
            PROXY_OPUS_ALIAS,
            "{upstream}"
        );
    }
    // 档位不串：opus 上游不会把 sonnet 档改名。
    assert_eq!(
        client_alias_for_upstream(PROXY_SONNET_ALIAS, "claude-opus-5.5"),
        PROXY_SONNET_ALIAS
    );
    // Fable 的小版本是 5.1 / 5.2（#9608）；代际 Fable 5（含带日期的）照旧写别名。
    for (upstream, client) in [
        ("claude-fable-5.2[1M]", "claude-fable-5-2"),
        ("claude-fable-5-2", "claude-fable-5-2"),
        ("anthropic/claude-fable-5.2", "claude-fable-5-2"),
        ("claude-fable-5-2-20261101", "claude-fable-5-2"),
        ("claude-fable-5.1", "claude-fable-5-1"),
        ("claude-fable-5", PROXY_FABLE_ALIAS),
        ("claude-fable-5-20260609", PROXY_FABLE_ALIAS),
        ("claude-fable-5.25", PROXY_FABLE_ALIAS),
        ("claude-fable-5.5", PROXY_FABLE_ALIAS),
        ("claude-opus-5.5", PROXY_FABLE_ALIAS),
    ] {
        assert_eq!(
            client_alias_for_upstream(PROXY_FABLE_ALIAS, upstream),
            client,
            "{upstream}"
        );
    }
    // 只有 5.5 的家族不会把 5.1 / 5.2 换成目录 id。
    assert_eq!(
        client_alias_for_upstream(PROXY_OPUS_ALIAS, "claude-opus-5.2"),
        PROXY_OPUS_ALIAS
    );
    assert_eq!(client_model_for_subagent("glm-4.7-air"), "glm-4.7-air");
    assert_eq!(
        client_model_for_subagent("claude-sonnet-5.5"),
        "claude-sonnet-5-5"
    );
    assert_eq!(
        client_model_for_subagent("claude-fable-5.2[1M]"),
        "claude-fable-5-2[1m]"
    );
}

/// 接管写出的子代理 id 必须还能被代理映射回上游模型，包括 opus/sonnet 档没配行里
/// 没有对应档位、只能靠 `CLAUDE_CODE_SUBAGENT_MODEL` 兜底的情况。
#[test]
fn projected_subagent_id_round_trips_through_model_mapping() {
    use crate::proxy::model_mapper::ModelMapping;

    for env in [
        json!({
            "ANTHROPIC_MODEL": "glm-5",
            "CLAUDE_CODE_SUBAGENT_MODEL": "claude-opus-5.5[1M]"
        }),
        json!({
            "ANTHROPIC_MODEL": "glm-5",
            "CLAUDE_CODE_SUBAGENT_MODEL": "anthropic/claude-opus-5.5"
        }),
        json!({
            "ANTHROPIC_MODEL": "glm-5",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-opus-5.5[1M]",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-5.5[1M]",
            "CLAUDE_CODE_SUBAGENT_MODEL": "claude-opus-5.5[1M]"
        }),
    ] {
        let row = json!({ "env": env });
        let routed = proxy_projection(
            &ClaudeProjection::of(&row),
            "Route",
            "http://127.0.0.1:8317",
            ProxyAuth::AuthToken,
            PROXY_TOKEN_PLACEHOLDER,
        );
        let client_id = routed.env["CLAUDE_CODE_SUBAGENT_MODEL"]
            .as_str()
            .expect("subagent id written");
        assert_eq!(
            crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(client_id),
            "claude-opus-5-5",
            "{env}"
        );

        let provider: crate::provider::Provider = serde_json::from_value(
            json!({ "id": "p", "name": "P", "settingsConfig": { "env": env } }),
        )
        .expect("provider");
        let sent = ModelMapping::from_provider(&provider).map_model(client_id);
        let configured = env["CLAUDE_CODE_SUBAGENT_MODEL"].as_str().unwrap();
        assert_eq!(
            crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(&sent),
            crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(configured),
            "{env}"
        );
    }
}
#[test]
fn tombstone_keys_are_floor_keys() {
    // 墓碑挂在 `clear` 上：不是关键字段的键切换时根本不删，列进来也没用
    for key in CLAUDE_HOT_UNSET_ENV
        .iter()
        .chain(floor::CLAUDE_PROTOCOL_SELECTORS)
    {
        assert!(floor::claude_floor_env(key), "{key}");
    }
}

#[test]
fn tombstones_only_on_live_writes_and_sweep_skips_target_keys() {
    let gateway = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://gateway.example",
        "ANTHROPIC_AUTH_TOKEN": "sk",
        "CLAUDE_CODE_USE_BEDROCK": "1"
    }});
    let live = gateway.clone();
    let official = ClaudeProjection::of(&json!({ "env": {} }));

    // 编辑器显示、打开终端用的投影：不带墓碑
    let view = project_onto(Path::new("settings.json"), &live, None, &official).unwrap();
    assert_eq!(view["env"], json!({}));
    assert!(tombstone_keys(&direct_patch(None, &official), &live).is_empty());

    let patch = with_tombstones(direct_patch(None, &official));
    // 只记这次真写成空串的键
    let keys = tombstone_keys(&patch, &live);
    assert_eq!(
        keys,
        [
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK"
        ]
    );
    let mut doc = live.clone();
    patch
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    assert_eq!(
        doc["env"],
        json!({
            "ANTHROPIC_BASE_URL": "",
            "ANTHROPIC_AUTH_TOKEN": "",
            "CLAUDE_CODE_USE_BEDROCK": ""
        })
    );
    tombstone_sweep(&keys)
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    assert_eq!(doc, view);

    // 已经是官方（没有要撤的值）：再写一次也不记墓碑
    assert!(tombstone_keys(&patch, &view).is_empty());

    // 目标卡自己把某个键设成空串：删墓碑时不碰它
    let blanked = ClaudeProjection::of(&json!({ "env": { "ANTHROPIC_BASE_URL": "" } }));
    let patch = with_tombstones(direct_patch(None, &blanked));
    let keys = tombstone_keys(&patch, &live);
    assert!(!keys.contains(&"ANTHROPIC_BASE_URL".to_string()));
    let mut doc = live;
    patch
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    tombstone_sweep(&keys)
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    assert_eq!(doc["env"], json!({ "ANTHROPIC_BASE_URL": "" }));
}

#[test]
fn exclusive_tombstones_only_cover_what_the_previous_card_brought() {
    let prev = ClaudeProjection::of(&json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://gateway.example",
        "CLAUDE_CODE_DISABLE_THINKING": "1",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "128000"
    }}));
    // 用户后来把窗口改成了自己的值：它归用户了，切走不删，也不写墓碑
    let live = json!({ "env": {
        "ANTHROPIC_BASE_URL": "https://gateway.example",
        "CLAUDE_CODE_DISABLE_THINKING": "1",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "64000"
    }});
    let official = ClaudeProjection::of(&json!({ "env": {} }));
    let patch = with_tombstones(direct_patch(Some(&prev), &official));
    let keys = tombstone_keys(&patch, &live);
    let mut doc = live;
    patch
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    assert_eq!(
        doc["env"],
        json!({
            "ANTHROPIC_BASE_URL": "",
            "CLAUDE_CODE_DISABLE_THINKING": "",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "64000"
        })
    );
    assert_eq!(keys, ["ANTHROPIC_BASE_URL", "CLAUDE_CODE_DISABLE_THINKING"]);
    tombstone_sweep(&keys)
        .apply_to(Path::new("settings.json"), &mut doc)
        .unwrap();
    assert_eq!(
        doc["env"],
        json!({ "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "64000" })
    );
}

#[test]
fn exclusive_tombstone_keys_are_exclusive_keys() {
    for key in CLAUDE_HOT_UNSET_EXCLUSIVE_ENV {
        assert!(floor::claude_exclusive_env(key), "{key}");
    }
}

#[test]
fn provider_preferences_layer_over_global_defaults_and_switch_with_the_provider() {
    let global = json!({
        "includeGitInstructions": false,
        "effortLevel": "medium",
        "env": { "DISABLE_AUTOUPDATER": "1" }
    });
    let provider = json!({
        "effortLevel": "high",
        "attribution": { "commit": "", "pr": "", "sessionUrl": false }
    });
    let effective = ClaudeProjection::provider_settings(&provider, &global);
    assert_eq!(effective["includeGitInstructions"], json!(false));
    assert_eq!(effective["effortLevel"], json!("high"));
    assert_eq!(effective["env"]["DISABLE_AUTOUPDATER"], json!("1"));

    let first = ClaudeProjection::of(&effective);
    let next = ClaudeProjection::of(&ClaudeProjection::provider_settings(
        &json!({}),
        &json!({ "effortLevel": "low" }),
    ));
    let live = json!({
        "attribution": { "commit": "", "pr": "", "sessionUrl": false },
        "includeGitInstructions": false,
        "effortLevel": "high",
        "env": { "DISABLE_AUTOUPDATER": "1" }
    });
    let switched = project_onto(Path::new("settings.json"), &live, Some(&first), &next).unwrap();
    assert_eq!(switched["effortLevel"], json!("low"));
    assert!(switched.get("attribution").is_none());
    assert!(switched.get("includeGitInstructions").is_none());
    assert!(switched["env"].get("DISABLE_AUTOUPDATER").is_none());
}

#[test]
fn clearing_provider_owned_top_preferences_removes_only_unchanged_values() {
    let previous = ClaudeProjection::of(&json!({
        "attribution": { "commit": "", "pr": "", "sessionUrl": false }
    }));
    let target = ClaudeProjection::of(&json!({}));
    let mut live = json!({
        "attribution": { "commit": "", "pr": "", "sessionUrl": false },
        "includeGitInstructions": false
    });
    let patch = direct_patch(Some(&previous), &target);
    patch
        .apply_to(Path::new("settings.json"), &mut live)
        .unwrap();
    assert!(live.get("attribution").is_none());
    assert_eq!(live["includeGitInstructions"], json!(false));
}
