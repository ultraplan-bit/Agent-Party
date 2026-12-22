use super::*;

#[test]
fn claude_listing_merges_and_dedupes() {
    let value = json!({
        "installed": [
            {
                "id": "frontend-design@official",
                "version": "1.1.1",
                "scope": "user",
                "enabled": false,
                "installPath": "/nonexistent",
                "lastUpdated": "2026-11-04T02:24:46.033Z"
            },
            { "id": "proj@official", "scope": "project", "enabled": true }
        ],
        "available": [
            {
                "pluginId": "frontend-design@official",
                "name": "frontend-design",
                "description": "Frontend design skill",
                "marketplaceName": "official",
                "version": "1.1.1"
            },
            {
                "pluginId": "superpowers@official",
                "name": "superpowers",
                "description": "Core skills",
                "marketplaceName": "official"
            }
        ]
    });
    let listing = parse_claude_listing(&value, None);
    assert_eq!(listing.installed.len(), 2);
    let fd = &listing.installed[0];
    assert_eq!(fd.name, "frontend-design");
    assert_eq!(fd.marketplace, "official");
    assert!(fd.installed && !fd.enabled && fd.manageable);
    assert_eq!(fd.description.as_deref(), Some("Frontend design skill"));
    assert_eq!(fd.updated_at.as_deref(), Some("2026-11-04T02:24:46.033Z"));
    assert!(
        !listing.installed[1].manageable,
        "project scope is read-only"
    );
    assert_eq!(listing.available.len(), 1);
    assert_eq!(listing.available[0].id, "superpowers@official");
}

#[test]
fn catalog_includes_installed_entries_as_catalog_items() {
    let listing = PluginListing {
        installed: vec![PluginEntry {
            id: "a@m".into(),
            name: "a".into(),
            installed: true,
            enabled: true,
            scope: Some("project".into()),
            manageable: false,
            install_path: Some("/x".into()),
            description: Some("from manifest".into()),
            ..Default::default()
        }],
        available: vec![PluginEntry {
            id: "b@m".into(),
            name: "b".into(),
            installable: true,
            ..Default::default()
        }],
    };
    let catalog = catalog_from_listing(listing);
    assert_eq!(
        catalog.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["b@m", "a@m"]
    );
    let a = &catalog[1];
    assert!(!a.installed && !a.enabled && a.manageable);
    assert_eq!(a.scope, None);
    assert_eq!(a.install_path, None);
    assert_eq!(a.description.as_deref(), Some("from manifest"));
}

#[test]
fn claude_listing_accepts_plain_array() {
    let listing = parse_claude_listing(&json!([{ "id": "a@b", "enabled": true }]), None);
    assert_eq!(listing.installed.len(), 1);
    assert!(listing.installed[0].enabled);
    assert!(listing.available.is_empty());
}

#[test]
fn codex_listing_reads_policy_and_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let plugin_dir = dir.path().join("game-studio");
    std::fs::create_dir_all(plugin_dir.join(".codex-plugin")).unwrap();
    std::fs::write(
        plugin_dir.join(".codex-plugin/plugin.json"),
        r#"{"name":"game-studio","description":"long","interface":{"displayName":"Game Studio","shortDescription":"Ship games","category":"Coding"}}"#,
    )
    .unwrap();
    let value = json!({
        "installed": [{
            "pluginId": "game-studio@testmkt",
            "name": "game-studio",
            "marketplaceName": "testmkt",
            "version": "0.1.2",
            "installed": true,
            "enabled": false,
            "source": { "source": "local", "path": plugin_dir.to_string_lossy() },
            "installPolicy": "AVAILABLE"
        }],
        "available": [
            {
                "pluginId": "game-studio@testmkt",
                "installed": true,
                "installPolicy": "AVAILABLE"
            },
            {
                "pluginId": "locked@testmkt",
                "name": "locked",
                "installed": false,
                "installPolicy": "NOT_AVAILABLE"
            }
        ]
    });
    let listing = parse_codex_listing(&value, None);
    assert_eq!(listing.installed.len(), 1);
    let gs = &listing.installed[0];
    assert_eq!(gs.display_name.as_deref(), Some("Game Studio"));
    assert_eq!(gs.description.as_deref(), Some("Ship games"));
    assert_eq!(gs.category.as_deref(), Some("Coding"));
    assert!(gs.installed && !gs.enabled && gs.manageable);
    assert_eq!(listing.available.len(), 1);
    assert_eq!(listing.available[0].id, "locked@testmkt");
    assert!(!listing.available[0].installable);
}

#[test]
fn codex_marketplaces_mark_configured_as_removable() {
    let value = json!({ "marketplaces": [
        { "name": "openai-api-curated", "root": "C:\\Users\\me\\.codex\\.tmp\\plugins" },
        { "name": "testmkt", "root": "C:\\mkt" }
    ]});
    let config = "[marketplaces.testmkt]\nsource_type = \"local\"\nsource = '\\\\?\\C:\\mkt'\n";
    let markets = parse_codex_marketplaces(&value, config);
    assert_eq!(markets.len(), 2);
    assert!(!markets[0].removable);
    assert!(markets[1].removable);
    assert_eq!(markets[1].source.as_deref(), Some(r"C:\mkt"));
}

#[test]
fn codex_marketplace_upgrade_only_applies_to_configured_git_sources() {
    let config = r#"
[marketplaces.team]
source_type = "git"
source = "https://github.com/team/plugins.git"

[marketplaces.local]
source_type = "local"
source = "/plugins"
"#;
    assert!(codex_marketplace_needs_upgrade(config, "team").unwrap());
    assert!(!codex_marketplace_needs_upgrade(config, "local").unwrap());
    assert!(!codex_marketplace_needs_upgrade(config, "openai-api-curated").unwrap());
    assert!(!codex_marketplace_needs_upgrade("", "openai-global").unwrap());
    assert!(codex_marketplace_needs_upgrade("not = [valid", "team").is_err());
}

#[test]
fn wsl_paths_resolve_to_unc_root_for_manifest_reads() {
    assert_eq!(
        wsl_unc_root(Path::new(r"\\wsl$\Ubuntu\home\jane\.claude")),
        Some(PathBuf::from(r"\\wsl$\Ubuntu"))
    );
    assert_eq!(
        wsl_unc_root(Path::new(
            r"\\wsl.localhost\Ubuntu-22.04\home\jane\.pi\agent"
        )),
        Some(PathBuf::from(r"\\wsl.localhost\Ubuntu-22.04"))
    );
    assert_eq!(
        wsl_unc_root(Path::new(r"\\?\UNC\wsl.localhost\Ubuntu\home\jane\.codex")),
        Some(PathBuf::from(r"\\wsl.localhost\Ubuntu"))
    );
    for non_wsl in [
        r"C:\Users\jane\.claude",
        r"C:\用户\.codex",
        "/home/jane/.claude",
        r"\\server\share\claude",
        r"\\wsl$\",
        r"\\wsl$\-bad\home\jane",
    ] {
        assert_eq!(wsl_unc_root(Path::new(non_wsl)), None, "{non_wsl}");
    }

    let fake_wsl = tempfile::tempdir().unwrap();
    let claude_dir = fake_wsl.path().join("home/jane/.claude/plugins/hello");
    std::fs::create_dir_all(claude_dir.join(".claude-plugin")).unwrap();
    std::fs::write(
        claude_dir.join(".claude-plugin/plugin.json"),
        r#"{"name":"hello","description":"From WSL Claude"}"#,
    )
    .unwrap();
    let claude_listing = parse_claude_listing(
        &json!([{
            "id": "hello@mkt",
            "version": "1.0.0",
            "scope": "user",
            "enabled": true,
            "installPath": "/home/jane/.claude/plugins/hello"
        }]),
        Some(fake_wsl.path()),
    );
    assert_eq!(
        claude_listing.installed[0].description.as_deref(),
        Some("From WSL Claude")
    );

    let codex_dir = fake_wsl.path().join("home/jane/.codex/plugins/studio");
    std::fs::create_dir_all(codex_dir.join(".codex-plugin")).unwrap();
    std::fs::write(
        codex_dir.join(".codex-plugin/plugin.json"),
        r#"{"interface":{"displayName":"WSL Studio","shortDescription":"From WSL Codex"}}"#,
    )
    .unwrap();
    let codex_listing = parse_codex_listing(
        &json!({
            "installed": [{
                "pluginId": "studio@mkt",
                "name": "studio",
                "installed": true,
                "enabled": true,
                "source": { "source": "local", "path": "/home/jane/.codex/plugins/studio" }
            }]
        }),
        Some(fake_wsl.path()),
    );
    assert_eq!(
        codex_listing.installed[0].display_name.as_deref(),
        Some("WSL Studio")
    );
    assert_eq!(
        codex_listing.installed[0].description.as_deref(),
        Some("From WSL Codex")
    );

    assert_eq!(
        resolve_cli_path("/home/jane/a/../b", Some(fake_wsl.path())),
        Some(fake_wsl.path().join("home").join("jane").join("b"))
    );
    assert_eq!(
        resolve_cli_path("/home/C:/evil", Some(fake_wsl.path())),
        None
    );
}
