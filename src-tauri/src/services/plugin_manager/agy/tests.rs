use super::*;
use serde_json::json;

#[test]
fn install_and_installed_ids_are_validated_separately() {
    assert!(validate_install_id("gcalendar@antigravity-plugins-official").is_ok());
    assert!(validate_install_id("arize-skills@antigravity-plugins-partners").is_ok());
    for bad in ["gcalendar", "--help", "@official", "a b@m", "a@m;rm"] {
        assert!(validate_install_id(bad).is_err(), "{bad}");
    }

    for ok in [
        "gcalendar",
        "arize-skills",
        "google_maps_platform",
        "a.b",
        "-1870732469773246571",
    ] {
        assert!(validate_installed_id(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "-",
        "--help",
        "-v",
        "-123abc",
        "gcalendar@antigravity-plugins-official",
        "../evil",
        "a b",
        "a/b",
    ] {
        assert!(validate_installed_id(bad).is_err(), "{bad}");
    }
}

#[test]
fn installed_list_reads_jsonc_and_nested_manifests_and_handles_local_sources() {
    let dir = tempfile::tempdir().unwrap();

    let official_dir = dir.path().join("gcalendar");
    std::fs::create_dir_all(&official_dir).unwrap();
    std::fs::write(
        official_dir.join("plugin.json"),
        "// JSONC comment\n{\"name\":\"gcalendar\",\"displayName\":\"Google Calendar\",\"version\":\"0.0.8\",\"description\":\"Check availability.\",}",
    )
    .unwrap();

    let nested_dir = dir.path().join("nested-plug");
    std::fs::create_dir_all(nested_dir.join(".antigravity-plugin")).unwrap();
    std::fs::write(
        nested_dir.join(".antigravity-plugin/plugin.json"),
        r#"{"name":"nested-plug","displayName":"Nested Plugin","description":"From nested manifest","category":"Developer Tools"}"#,
    )
    .unwrap();

    let legacy_dir = dir.path().join("-1870732469773246571");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::write(
        legacy_dir.join("plugin.json"),
        r#"{"name":"firebase","displayName":"Firebase","version":"1.0.3","description":"Legacy dir install"}"#,
    )
    .unwrap();

    let value = json!([
        {
            "name": "gcalendar",
            "enabled": true,
            "version": "0.0.8",
            "source": "antigravity-plugins-official",
            "path": official_dir.to_string_lossy(),
            "skills": ["gcalendar"]
        },
        {
            "name": "nested-plug",
            "enabled": false,
            "version": "2.0.0",
            "source": "antigravity",
            "path": nested_dir.to_string_lossy()
        },
        {
            "name": "-1870732469773246571",
            "enabled": true,
            "version": "1.0.3",
            "source": "antigravity-plugins-official",
            "path": legacy_dir.to_string_lossy()
        },
        {
            "name": "builtin-sample",
            "enabled": true,
            "path": r"C:\Users\me\.gemini\antigravity\builtin\plugins\builtin-sample"
        }
    ]);

    let entries = parse_installed(&value, None);
    assert_eq!(entries.len(), 4);

    let gc = &entries[0];
    assert_eq!(gc.id, "gcalendar");
    assert_eq!(gc.marketplace, "antigravity-plugins-official");
    assert_eq!(gc.display_name.as_deref(), Some("Google Calendar"));
    assert_eq!(gc.description.as_deref(), Some("Check availability."));
    assert_eq!(gc.catalog_id, None);
    assert!(gc.installed && gc.enabled && gc.manageable && gc.removable);

    let nested = &entries[1];
    assert_eq!(nested.id, "nested-plug");
    assert_eq!(nested.marketplace, "", "local source is not a marketplace");
    assert_eq!(nested.display_name.as_deref(), Some("Nested Plugin"));
    assert_eq!(nested.category.as_deref(), Some("Developer Tools"));
    assert!(nested.installed && !nested.enabled && nested.removable);

    let legacy = &entries[2];
    assert_eq!(legacy.id, "-1870732469773246571");
    assert_eq!(legacy.display_name.as_deref(), Some("Firebase"));
    assert_eq!(legacy.catalog_id.as_deref(), Some("firebase"));
    assert!(legacy.removable);

    let builtin = &entries[3];
    assert!(builtin.manageable && !builtin.removable);
}

#[test]
fn catalog_document_maps_marketplace_ids_to_installed_dir_names() {
    let doc = json!({
        "name": "antigravity-plugins-partners",
        "description": "Antigravity partner plugins marketplace catalog.",
        "plugins": [
            {
                "name": "arize-skills",
                "displayName": "Arize AX",
                "version": "1.4.0",
                "description": "Query Arize AX projects.",
                "category": "Developer Tools"
            },
            {
                "name": "plain",
                "displayName": "plain",
                "version": "0.1.0"
            },
            {
                "name": "--bad-name",
                "version": "1.0.0"
            }
        ]
    });

    let entries = parse_catalog_document(&doc, PARTNERS_MARKETPLACE);
    assert_eq!(entries.len(), 2);

    let arize = &entries[0];
    assert_eq!(arize.id, "arize-skills@antigravity-plugins-partners");
    assert_eq!(arize.name, "arize-skills");
    assert_eq!(arize.installed_id.as_deref(), Some("arize-skills"));
    assert_eq!(arize.marketplace, "antigravity-plugins-partners");
    assert_eq!(arize.display_name.as_deref(), Some("Arize AX"));
    assert_eq!(arize.version.as_deref(), Some("1.4.0"));
    assert_eq!(
        arize.description.as_deref(),
        Some("Query Arize AX projects.")
    );
    assert_eq!(arize.category.as_deref(), Some("Developer Tools"));
    assert!(!arize.installed && !arize.enabled && arize.installable);

    assert_eq!(entries[1].display_name, None, "same as name");
}

#[test]
fn update_target_only_includes_marketplace_entries_with_safe_names() {
    let mkt = PluginEntry {
        id: "gcalendar".into(),
        marketplace: "antigravity-plugins-official".into(),
        ..Default::default()
    };
    assert_eq!(
        update_target(&mkt).as_deref(),
        Some("gcalendar@antigravity-plugins-official")
    );

    let local = PluginEntry {
        id: "demo".into(),
        marketplace: String::new(),
        ..Default::default()
    };
    assert_eq!(update_target(&local), None);

    let legacy = PluginEntry {
        id: "-1870732469773246571".into(),
        marketplace: "antigravity-plugins-official".into(),
        ..Default::default()
    };
    assert_eq!(update_target(&legacy), None);
    assert!(needs_reinstall_to_update(&legacy));
    assert!(!needs_reinstall_to_update(&mkt));
    assert!(!needs_reinstall_to_update(&local));
    let legacy_local = PluginEntry {
        id: "-42".into(),
        marketplace: String::new(),
        ..Default::default()
    };
    assert!(!needs_reinstall_to_update(&legacy_local));

    assert!(!version_changed(Some("0.0.8"), Some("0.0.8")));
    assert!(version_changed(Some("0.0.7"), Some("0.0.8")));
    assert!(version_changed(None, Some("0.0.8")));
    assert!(version_changed(Some("0.0.8"), None));
}

#[test]
fn install_stdout_detects_plugins_disabled_until_configured() {
    assert!(install_needs_configuration(
        "Installed plugin \"arize-skills\" from antigravity-plugins-partners. It is disabled until its MCP servers are configured: open /plugin and turn it on to fill them in.\n\nGoogle disclaimer..."
    ));
    assert!(!install_needs_configuration(
        "Installed plugin \"gcalendar\" from antigravity-plugins-official\n"
    ));
    assert!(!install_needs_configuration(
        "Installed plugin \"context7\" from antigravity-plugins-partners. If the context7 MCP server needs you to sign in, open /plugin, expand context7 under Installed, and choose Sign in.\n"
    ));
    assert!(!install_needs_configuration(""));
}

#[test]
fn merge_catalog_degrades_gracefully_when_one_marketplace_fails() {
    let entry = |id: &str| PluginEntry {
        id: id.into(),
        ..Default::default()
    };

    let merged = merge_catalog_results(
        Ok(vec![entry("a@official"), entry("b@official")]),
        Ok(vec![entry("b@official"), entry("c@partners")]),
    )
    .unwrap();
    assert_eq!(
        merged.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["a@official", "b@official", "c@partners"]
    );

    let official_only =
        merge_catalog_results(Ok(vec![entry("a@official")]), Err("partners 503".into())).unwrap();
    assert_eq!(official_only.len(), 1);
    assert_eq!(official_only[0].id, "a@official");

    let partners_only =
        merge_catalog_results(Err("official 503".into()), Ok(vec![entry("c@partners")])).unwrap();
    assert_eq!(partners_only.len(), 1);
    assert_eq!(partners_only[0].id, "c@partners");

    // 成功侧为空时不要伪装成“无新插件”，而是暴露另一侧的失败错误
    assert_eq!(
        merge_catalog_results(Ok(vec![]), Err("partners 503".into())).unwrap_err(),
        "partners 503"
    );
    assert_eq!(
        merge_catalog_results(Err("official 503".into()), Ok(vec![])).unwrap_err(),
        "official 503"
    );

    let both_err = merge_catalog_results(
        Err("official timeout".into()),
        Err("partners timeout".into()),
    )
    .unwrap_err();
    assert!(both_err.contains("official timeout") && both_err.contains("partners timeout"));
}

#[test]
fn update_skips_reinstall_when_remote_version_matches_local() {
    let installed = vec![PluginEntry {
        id: "gmail".into(),
        name: "gmail".into(),
        marketplace: OFFICIAL_MARKETPLACE.into(),
        version: Some("0.0.7".into()),
        installed: true,
        enabled: true,
        ..Default::default()
    }];
    let mut install_called = false;
    let outcome = update_plugin_with(
        "gmail",
        || Ok(installed.clone()),
        |marketplace, name| {
            assert_eq!(marketplace, OFFICIAL_MARKETPLACE);
            assert_eq!(name, "gmail");
            Some("0.0.7".into())
        },
        |_| {
            install_called = true;
            Ok(())
        },
    )
    .unwrap();
    assert!(
        !install_called,
        "should skip install when already up to date"
    );
    assert!(!outcome.changed);
}

#[test]
fn update_reinstalls_when_newer_or_remote_unknown_and_surfaces_in_use_error() {
    let before = vec![PluginEntry {
        id: "gmail".into(),
        name: "gmail".into(),
        marketplace: OFFICIAL_MARKETPLACE.into(),
        version: Some("0.0.7".into()),
        installed: true,
        enabled: true,
        ..Default::default()
    }];
    let after = vec![PluginEntry {
        version: Some("0.0.8".into()),
        ..before[0].clone()
    }];

    // 有新版本时执行重装并返回 changed = true
    let calls = std::cell::Cell::new(0);
    let mut target_seen = String::new();
    let outcome = update_plugin_with(
        "gmail",
        || {
            let n = calls.get();
            calls.set(n + 1);
            Ok(if n == 0 {
                before.clone()
            } else {
                after.clone()
            })
        },
        |_, _| Some("0.0.8".into()),
        |target| {
            target_seen = target.to_string();
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(target_seen, "gmail@antigravity-plugins-official");
    assert!(outcome.changed);

    // 远端版本拉取失败（None）时退回执行 agy plugin install，遇到占用报错返回 PLUGIN_IN_USE
    let err = update_plugin_with(
        "gmail",
        || Ok(before.clone()),
        |_, _| None,
        |_| {
            let out = CliOutput {
                success: false,
                stdout: String::new(),
                stderr: "Error: plugin is in use by another process: another Antigravity process is running it; close it and retry: Access is denied.".into(),
            };
            Err(map_cli_error(&out))
        },
    )
    .unwrap_err();
    assert_eq!(err, PLUGIN_IN_USE);

    // 其它 CLI 错误保持原样透传
    let other_err = map_cli_error(&CliOutput {
        success: false,
        stdout: String::new(),
        stderr: "Error: network unreachable".into(),
    });
    assert_eq!(other_err, "network unreachable");

    assert_eq!(
        catalog_url_for_marketplace(OFFICIAL_MARKETPLACE),
        Some(OFFICIAL_CATALOG_URL)
    );
    assert_eq!(
        catalog_url_for_marketplace(PARTNERS_MARKETPLACE),
        Some(PARTNERS_CATALOG_URL)
    );
    assert_eq!(catalog_url_for_marketplace("custom"), None);
}
