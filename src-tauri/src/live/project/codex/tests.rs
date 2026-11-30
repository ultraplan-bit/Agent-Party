use super::*;
use serde_json::json;

fn row(auth: Value, config: &str) -> Value {
    json!({ "auth": auth, "config": config })
}

fn project(settings: &Value) -> Result<CodexProjection, AppError> {
    CodexProjection::of(&RowInput {
        settings,
        official: false,
        proxy_injected_oauth: false,
    })
}

fn custom(projection: &CodexProjection) -> (&Table, RouteAuth) {
    match &projection.route {
        Route::Custom { table, auth } => (table, *auth),
        other => panic!("expected custom route, got {other:?}"),
    }
}

const RELAY: &str = "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nname = \"Relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n";

#[test]
fn requires_openai_auth_follows_the_login_only_for_own_credentials() {
    for (auth, login, expected) in [
        (RouteAuth::Bearer, true, true),
        (RouteAuth::Bearer, false, false),
        (RouteAuth::EnvKey, true, true),
        (RouteAuth::EnvKey, false, false),
        (RouteAuth::Headers, true, false),
        (RouteAuth::Headers, false, false),
        (RouteAuth::None, true, false),
        (RouteAuth::None, false, false),
    ] {
        assert_eq!(
            requires_openai_auth(auth, login),
            expected,
            "{auth:?} {login}"
        );
    }
}

#[test]
fn a_third_party_row_is_normalized_into_the_custom_route_with_its_key() {
    let settings = row(json!({ "OPENAI_API_KEY": "sk-relay" }), RELAY);
    let projection = project(&settings).unwrap();
    let (table, auth) = custom(&projection);
    assert_eq!(auth, RouteAuth::Bearer);
    assert_eq!(
        table
            .get("experimental_bearer_token")
            .and_then(Item::as_str),
        Some("sk-relay")
    );
    assert_eq!(table.get("name").and_then(Item::as_str), Some("Relay"));
    assert_eq!(projection.top[0].0, "model");
}

#[test]
fn disable_response_storage_from_old_rows_is_not_projected_and_is_cleared_from_live() {
    // Codex 0.167 删了这个键，旧预设写进行里的那一行不再投影；它仍是关键字段，写入时
    // live 里旧版留下的同名行会被清掉。
    let settings = row(
        json!({ "OPENAI_API_KEY": "sk" }),
        &format!("disable_response_storage = true\n{RELAY}"),
    );
    let projection = project(&settings).unwrap();
    assert!(projection
        .top
        .iter()
        .all(|(key, _)| key != "disable_response_storage"));
    assert!(floor::CODEX_FLOOR_TOP.contains(&"disable_response_storage"));
}

#[test]
fn a_table_with_its_own_credentials_gets_no_key() {
    for extra in [
        "env_key = \"RELAY_KEY\"",
        "http_headers = { Authorization = \"Bearer x\" }",
    ] {
        let config = format!(
            "model_provider = \"relay\"\n[model_providers.relay]\nname = \"R\"\nbase_url = \"https://r.example\"\n{extra}\n"
        );
        let settings = row(json!({ "OPENAI_API_KEY": "sk" }), &config);
        let projection = project(&settings).unwrap();
        let (table, _) = custom(&projection);
        assert!(table.get("experimental_bearer_token").is_none(), "{extra}");
    }
}

#[test]
fn requires_openai_auth_does_not_stop_the_key_injection() {
    let config = "model_provider = \"relay\"\n[model_providers.relay]\nname = \"R\"\nbase_url = \"https://r.example\"\nrequires_openai_auth = true\nhttp_headers = { Authorization = \"Bearer x\" }\n";
    let settings = row(json!({ "OPENAI_API_KEY": "sk" }), config);
    let projection = project(&settings).unwrap();
    let (table, auth) = custom(&projection);
    assert_eq!(auth, RouteAuth::Bearer);
    assert!(table.get("experimental_bearer_token").is_some());
}

#[test]
fn unsupported_connection_shapes_are_rejected_without_conversion() {
    for config in [
        "openai_base_url = \"https://relay.example/v1\"\n",
        "base_url = \"https://relay.example/v1\"\n",
        "model_provider = \"openai\"\n[model_providers.openai]\nbase_url = \"https://relay.example/v1\"\n",
    ] {
        config.parse::<DocumentMut>().expect("valid TOML fixture");
        assert!(project(&row(json!({"OPENAI_API_KEY": "sk"}), config)).is_err());
    }
}

fn apply(route: RouteWrite, live: &str) -> DocumentMut {
    let patch = CodexConfigPatch {
        top: Vec::new(),
        nested: Vec::new(),
        exclusive: Vec::new(),
        outgoing: Vec::new(),
        route,
        catalog: false,
    };
    let mut doc = live.parse::<DocumentMut>().unwrap();
    patch
        .apply_to(Path::new("config.toml"), &mut doc)
        .expect("apply");
    doc
}

fn apply_catalog(live: &str, config_path: &Path) -> DocumentMut {
    let patch = CodexConfigPatch {
        top: Vec::new(),
        nested: Vec::new(),
        exclusive: Vec::new(),
        outgoing: Vec::new(),
        route: RouteWrite::Default,
        catalog: true,
    };
    let mut doc = live.parse::<DocumentMut>().unwrap();
    patch.apply_to(config_path, &mut doc).expect("apply");
    doc
}

fn catalog_pointer(doc: &DocumentMut) -> &str {
    doc.get(MODEL_CATALOG_JSON)
        .and_then(Item::as_str)
        .expect("model_catalog_json must be set")
}

#[test]
#[cfg(unix)]
fn catalog_pointer_is_absolute_for_a_native_config_dir() {
    // 新版 Codex 解析自定义权限档位时重读 config.toml，把 model_catalog_json
    // 按绝对路径反序列化；裸文件名在那里被拒（#7294）。
    let doc = apply_catalog("", Path::new("/home/user/.codex/config.toml"));
    assert_eq!(
        catalog_pointer(&doc),
        "/home/user/.codex/agent-party-model-catalog.json"
    );
}

#[test]
fn catalog_pointer_keeps_the_bare_filename_for_a_relative_config_path() {
    // 占位路径不是绝对路径：保裸文件名，与 #3614 的解析语义一致。
    let doc = apply_catalog("", Path::new("config.toml"));
    assert_eq!(catalog_pointer(&doc), CATALOG_FILENAME);
}

#[test]
fn catalog_pointer_keeps_the_bare_filename_for_a_unc_config_dir() {
    // 只有 WSL 侧的 Codex 会读 UNC 目录里的配置；绝对指针对它无意义（#3614）。
    let doc = apply_catalog(
        "",
        Path::new(r"\\wsl.localhost\Ubuntu\home\user\.codex\config.toml"),
    );
    assert_eq!(catalog_pointer(&doc), CATALOG_FILENAME);
}

#[test]
#[cfg(target_os = "windows")]
fn catalog_pointer_is_absolute_for_a_windows_config_dir() {
    let doc = apply_catalog("", Path::new(r"C:\Users\user\.codex\config.toml"));
    assert_eq!(
        catalog_pointer(&doc),
        r"C:\Users\user\.codex\agent-party-model-catalog.json"
    );
}

#[test]
#[cfg(target_os = "windows")]
fn catalog_pointer_keeps_the_bare_filename_when_the_desktop_runs_codex_in_wsl() {
    // #9375：Windows 目录里的配置由 WSL 里的 Codex 读，`C:\...` 在那边是相对路径，
    // 桌面端启动即报 os error 2。目录本身是原生绝对路径也要保裸文件名。
    let live = "[desktop]\nrunCodexInWindowsSubsystemForLinux = true\n";
    let doc = apply_catalog(live, Path::new(r"C:\Users\user\.codex\config.toml"));
    assert_eq!(catalog_pointer(&doc), CATALOG_FILENAME);
    assert_eq!(
        doc["desktop"]["runCodexInWindowsSubsystemForLinux"].as_bool(),
        Some(true),
        "开关本身不动"
    );
}

#[test]
#[cfg(target_os = "windows")]
fn catalog_pointer_rewrites_an_absolute_pointer_to_the_bare_filename_in_wsl_mode() {
    // 4.0.27/4.0.28 已写下的绝对指针，下次写入时改回裸文件名。
    let live = "model_catalog_json = 'C:\\Users\\user\\.codex\\agent-party-model-catalog.json'\n\n[desktop]\nrunCodexInWindowsSubsystemForLinux = true\n";
    let doc = apply_catalog(live, Path::new(r"C:\Users\user\.codex\config.toml"));
    assert_eq!(catalog_pointer(&doc), CATALOG_FILENAME);
}

#[test]
#[cfg(target_os = "windows")]
fn catalog_pointer_stays_absolute_on_windows_when_the_wsl_switch_is_off() {
    let live = "[desktop]\nrunCodexInWindowsSubsystemForLinux = false\n";
    let doc = apply_catalog(live, Path::new(r"C:\Users\user\.codex\config.toml"));
    assert_eq!(
        catalog_pointer(&doc),
        r"C:\Users\user\.codex\agent-party-model-catalog.json"
    );
}

#[test]
#[cfg(unix)]
fn catalog_pointer_ignores_the_wsl_switch_on_a_non_windows_host() {
    // 从 Windows 同步来的配置可能带着这个开关；本机没有 WSL 侧读取方，仍写绝对指针，
    // 否则配了自定义权限档位的用户会重新撞上 #7294。
    let live = "[desktop]\nrunCodexInWindowsSubsystemForLinux = true\n";
    let doc = apply_catalog(live, Path::new("/home/user/.codex/config.toml"));
    assert_eq!(
        catalog_pointer(&doc),
        "/home/user/.codex/agent-party-model-catalog.json"
    );
}

#[test]
#[cfg(target_os = "windows")]
fn catalog_pointer_keeps_the_bare_filename_for_a_wsl_style_config_dir() {
    // Linux 形态目录对 Windows 宿主不是绝对路径；WSL 侧 Codex 需要裸文件名。
    let doc = apply_catalog("", Path::new("/home/user/.codex/config.toml"));
    assert_eq!(catalog_pointer(&doc), CATALOG_FILENAME);
}

#[test]
#[cfg(unix)]
fn switching_away_removes_an_absolute_catalog_pointer() {
    // 归属判定按文件名比较：绝对形态的指针同样被认成 agent-party 的，
    // 切到没有目录的供应商时照删（live 里两种形态都可能留下）。
    let live = "model_catalog_json = \"/home/user/.codex/agent-party-model-catalog.json\"\n";
    let doc = apply(RouteWrite::Default, live);
    assert!(doc.get(MODEL_CATALOG_JSON).is_none());
}

const PROXY: &str = "http://127.0.0.1:15721/v1";

fn official_proxy(unified: bool) -> RouteWrite {
    RouteWrite::OfficialProxy {
        base_url: PROXY.to_string(),
        unified,
    }
}

#[test]
fn the_official_proxy_route_stays_in_the_built_in_openai_bucket() {
    // 未管理的路由表原样保留；当前 custom 表改成休眠形态。
    let live = "model_provider = \"agent-party-official\"\nopenai_base_url = \"https://stale.example/v1\"\nmodel = \"gpt-5.5\"\n\n[model_providers.agent-party-official]\nname = \"OpenAI\"\nbase_url = \"http://127.0.0.1:15721/v1\"\nrequires_openai_auth = true\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://relay.example/v1\"\nexperimental_bearer_token = \"sk-relay\"\n";
    let doc = apply(official_proxy(false), live);
    assert!(doc.get("model_provider").is_none(), "{doc}");
    assert_eq!(doc["openai_base_url"].as_str(), Some(PROXY));
    let providers = doc["model_providers"].as_table().unwrap();
    assert!(providers.contains_key("agent-party-official"), "{doc}");
    let dormant = providers[ROUTE_ID].as_table().unwrap();
    assert_eq!(dormant["base_url"].as_str(), Some(PROXY));
    assert_eq!(
        dormant["experimental_bearer_token"].as_str(),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
    assert!(!doc.to_string().contains("sk-relay"));

    // 已有的改道原位改值，重写不挪位置。
    let settled = "openai_base_url = \"http://127.0.0.1:15721/v1\"\napproval_policy = \"never\"\n";
    assert_eq!(apply(official_proxy(false), settled).to_string(), settled);

    // 没有 model_providers 时不建表。
    let bare = apply(official_proxy(false), "model = \"gpt-5.5\"\n");
    assert!(bare.get("model_providers").is_none(), "{bare}");
    assert_eq!(bare["openai_base_url"].as_str(), Some(PROXY));
}

#[test]
fn the_unified_official_proxy_route_is_a_custom_mirror_of_the_proxy() {
    for live in [
        "model = \"gpt-5.5\"\n",
        "openai_base_url = \"http://127.0.0.1:15721/v1\"\n",
    ] {
        let doc = apply(official_proxy(true), live);
        assert_eq!(doc["model_provider"].as_str(), Some(ROUTE_ID), "{doc}");
        assert!(doc.get("openai_base_url").is_none(), "{doc}");
        let mirror = doc["model_providers"][ROUTE_ID].as_table().unwrap();
        assert_eq!(mirror["name"].as_str(), Some("OpenAI"));
        assert_eq!(mirror["base_url"].as_str(), Some(PROXY));
        assert_eq!(mirror["requires_openai_auth"].as_bool(), Some(true));
        assert_eq!(mirror["supports_websockets"].as_bool(), Some(false));
        assert!(mirror.get("experimental_bearer_token").is_none());
    }
}

#[test]
fn leaving_the_official_proxy_route_drops_the_reroute() {
    let proxied = apply(official_proxy(false), "model = \"gpt-5.5\"\n").to_string();
    let direct = apply(
        RouteWrite::Official {
            dormant_base_url: PROXY.to_string(),
        },
        &proxied,
    );
    assert!(direct.get("openai_base_url").is_none(), "{direct}");
    assert!(direct.get("model_provider").is_none(), "{direct}");

    let mut relay = Table::new();
    relay.insert("name", toml_edit::value("relay"));
    relay.insert("base_url", toml_edit::value("https://relay.example/v1"));
    let third_party = apply(RouteWrite::Custom(relay), &proxied);
    assert!(
        third_party.get("openai_base_url").is_none(),
        "{third_party}"
    );
    assert_eq!(third_party["model_provider"].as_str(), Some(ROUTE_ID));
}

#[test]
fn rows_that_would_send_the_official_login_to_a_third_party_are_refused() {
    let keyless = row(json!({}), RELAY);
    assert!(project(&keyless).is_err());
    let reroute = row(
        json!({}),
        "openai_base_url = \"https://legacy.example/v1\"\n",
    );
    assert!(project(&reroute).is_err());
    let key_without_slot = row(
        json!({ "OPENAI_API_KEY": "sk" }),
        "model_provider = \"relay\"\nmodel = \"m\"\n",
    );
    assert!(project(&key_without_slot).is_err());

    // 代理注入凭据的 OAuth 卡本来就没有 Key：放行，且不带 requires_openai_auth。
    let oauth = CodexProjection::of(&RowInput {
        settings: &keyless,
        official: false,
        proxy_injected_oauth: true,
    })
    .unwrap();
    let (table, auth) = custom(&oauth);
    assert_eq!(auth, RouteAuth::None);
    assert!(table.get("requires_openai_auth").is_none());

    // 只有 model、没有路由的卡：有意放行（带 Key 也一样，Key 没有第三方地址可发）。
    for auth in [json!({}), json!({ "OPENAI_API_KEY": "sk" })] {
        let model_only = row(auth, "model = \"m\"\n");
        assert!(matches!(
            project(&model_only).unwrap().route,
            Route::Default
        ));
    }
}
