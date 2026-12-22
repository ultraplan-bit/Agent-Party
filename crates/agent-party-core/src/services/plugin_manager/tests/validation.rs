use super::*;

#[test]
fn plugin_id_requires_name_and_marketplace() {
    assert!(validate_plugin_id("frontend-design@claude-plugins-official").is_ok());
    assert!(validate_plugin_id("a.b_c@d-1").is_ok());
    for bad in [
        "frontend-design",
        "@market",
        "name@",
        "-x@m",
        "a@b@c",
        "a b@m",
        "a@m;rm",
        "--scope@user",
    ] {
        assert!(validate_plugin_id(bad).is_err(), "{bad}");
    }
}

#[test]
fn app_ids_match_the_frontend() {
    for (app, id) in [
        (PluginApp::Claude, "claude"),
        (PluginApp::Codex, "codex"),
        (PluginApp::Grok, "grokbuild"),
        (PluginApp::Mcode, "mcode"),
        (PluginApp::Openclaw, "openclaw"),
        (PluginApp::Pi, "pi"),
        (PluginApp::Agy, "agy"),
    ] {
        assert_eq!(serde_json::to_value(app).unwrap(), json!(id));
        assert_eq!(serde_json::from_value::<PluginApp>(json!(id)).unwrap(), app);
    }
}

#[test]
fn plugin_ids_are_validated_per_app() {
    assert!(validate_app_plugin_id(PluginApp::Mcode, "computer-use@official").is_ok());
    assert!(validate_app_plugin_id(PluginApp::Mcode, "computer-use").is_err());
    assert!(validate_app_plugin_id(PluginApp::Grok, "hello").is_ok());
    assert!(validate_app_plugin_id(PluginApp::Grok, "hello@mkt").is_err());
    assert!(
        validate_install_plugin_id(PluginApp::Agy, "gcalendar@antigravity-plugins-official")
            .is_ok()
    );
    assert!(validate_install_plugin_id(PluginApp::Agy, "gcalendar").is_err());
    assert!(validate_app_plugin_id(PluginApp::Agy, "gcalendar").is_ok());
    assert!(validate_app_plugin_id(PluginApp::Agy, "-1870732469773246571").is_ok());
    assert!(
        validate_app_plugin_id(PluginApp::Agy, "gcalendar@antigravity-plugins-official").is_err()
    );
    for ok in ["memory-lancedb", "@openclaw/memory-lancedb", "a2a"] {
        assert!(
            validate_app_plugin_id(PluginApp::Openclaw, ok).is_ok(),
            "{ok}"
        );
    }
    for bad in [
        "@scope",
        "@/x",
        "@a/b/c",
        "a/b",
        "--force",
        "clawhub:x",
        "x y",
        "",
    ] {
        assert!(
            validate_app_plugin_id(PluginApp::Openclaw, bad).is_err(),
            "{bad}"
        );
        assert!(
            validate_app_plugin_id(PluginApp::Grok, bad).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn marketplace_source_rejects_options_and_shell_syntax() {
    assert_eq!(
        validate_marketplace_source("  anthropics/claude-plugins-official ").unwrap(),
        "anthropics/claude-plugins-official"
    );
    assert!(validate_marketplace_source("https://github.com/o/r.git").is_ok());
    assert!(validate_marketplace_source("git@github.com:o/r.git").is_ok());
    assert!(validate_marketplace_source("owner/repo@main").is_ok());
    for bad in ["", "--sparse", "a b", "o/r&calc", r"C:\x", "$(id)"] {
        assert!(validate_marketplace_source(bad).is_err(), "{bad}");
    }
}
