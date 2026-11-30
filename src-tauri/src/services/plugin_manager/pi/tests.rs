use super::*;
use serde_json::json;

#[test]
fn source_kinds_follow_pi() {
    assert_eq!(source_kind("npm:@a/b"), SourceKind::Npm);
    assert_eq!(source_kind("git:github.com/o/r@v1"), SourceKind::Git);
    assert_eq!(source_kind("https://github.com/o/r"), SourceKind::Git);
    assert_eq!(source_kind("ssh://git@host/o/r"), SourceKind::Git);
    assert_eq!(source_kind("./pkg"), SourceKind::Local);
    assert_eq!(source_kind("~/dev/pkg"), SourceKind::Local);
    assert_eq!(source_kind(r"C:\dev\pkg"), SourceKind::Local);
}

#[test]
fn names_from_sources() {
    assert_eq!(
        npm_package_name("npm:@scope/tools@1.2.3"),
        Some("@scope/tools")
    );
    assert_eq!(npm_package_name("npm:tools@^1"), Some("tools"));
    assert_eq!(npm_package_name("npm:tools"), Some("tools"));
    assert_eq!(npm_package_name("git:github.com/o/r"), None);
    assert_eq!(name_from_source("git:github.com/o/pi-tools@v1"), "pi-tools");
    assert_eq!(
        name_from_source("https://github.com/o/pi-tools.git"),
        "pi-tools"
    );
    assert_eq!(name_from_source(r"C:\dev\my-pkg\"), "my-pkg");
    assert_eq!(name_from_source("./my-pkg"), "my-pkg");
}

#[test]
fn cli_arguments_exclude_self_update_and_unsafe_paths() {
    assert!(can_pass_to_cli("npm:@scope/tools"));
    assert!(can_pass_to_cli("git:github.com/o/r@v1"));
    assert!(can_pass_to_cli("./pkg"));
    for bad in [
        "pi",
        "self",
        "--force",
        "~/pkg",
        r"C:\pkg",
        "npm:x@^1.0",
        "a b",
    ] {
        assert!(!can_pass_to_cli(bad), "{bad}");
    }
    assert!(validate_source("~/my pkg").is_ok());
    for bad in ["", " npm:x", "a\nb"] {
        assert!(validate_source(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn list_output_reads_user_section_only() {
    let stdout = "\u{1b}[1mUser packages:\u{1b}[22m\n  npm:@scope/tools\n\u{1b}[2m    /home/me/.pi/agent/npm/node_modules/@scope/tools\u{1b}[22m\n  ./local-pkg (filtered)\n  git:github.com/o/missing\n\nProject packages:\n  npm:project-only\n    /work/.pi/npm/node_modules/project-only\n";
    assert_eq!(
        parse_list_output(stdout),
        vec![
            (
                "npm:@scope/tools".to_string(),
                Some("/home/me/.pi/agent/npm/node_modules/@scope/tools".to_string())
            ),
            ("./local-pkg".to_string(), None),
            ("git:github.com/o/missing".to_string(), None),
        ]
    );
    assert!(parse_list_output("No packages installed.\n").is_empty());
}

#[test]
fn installed_entries_read_manifest_and_toggle_state() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name":"@scope/tools","version":"1.4.0","description":"Handy tools"}"#,
    )
    .unwrap();
    let settings = vec![
        json!("npm:@scope/tools"),
        json!({"source": "~/dev/off", "extensions": [], "skills": [], "prompts": [], "themes": []}),
        json!({"source": "npm:x@^1", "skills": []}),
    ];
    let entries = installed_entries(
        vec![
            (
                "npm:@scope/tools".into(),
                Some(dir.path().to_string_lossy().into_owned()),
            ),
            ("~/dev/off".into(), None),
            ("npm:x@^1".into(), None),
        ],
        &settings,
        None,
    );
    let tools = &entries[0];
    assert_eq!(tools.name, "@scope/tools");
    assert_eq!(tools.version.as_deref(), Some("1.4.0"));
    assert_eq!(tools.description.as_deref(), Some("Handy tools"));
    assert_eq!(tools.catalog_id, None, "unpinned npm matches catalog id");
    assert!(tools.enabled && tools.removable && tools.manageable);
    let off = &entries[1];
    assert_eq!(off.name, "off");
    assert_eq!(off.catalog_id, None);
    assert!(!off.enabled, "all resources filtered out");
    let ranged = &entries[2];
    assert_eq!(ranged.catalog_id.as_deref(), Some("npm:x"));
    assert!(ranged.enabled, "a partial filter still loads the package");
    assert!(ranged.removable);
}

#[test]
fn installed_entries_read_package_manifest_under_wsl_root() {
    let fake_wsl = tempfile::tempdir().unwrap();
    let pkg_dir = fake_wsl
        .path()
        .join("home/me/.pi/agent/npm/node_modules/@scope/tools");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::write(
        pkg_dir.join("package.json"),
        r#"{"name":"@scope/tools","version":"2.3.4","description":"WSL Pi package"}"#,
    )
    .unwrap();
    let entries = installed_entries(
        vec![(
            "npm:@scope/tools".into(),
            Some("/home/me/.pi/agent/npm/node_modules/@scope/tools".into()),
        )],
        &[json!("npm:@scope/tools")],
        Some(fake_wsl.path()),
    );
    assert_eq!(entries[0].name, "@scope/tools");
    assert_eq!(entries[0].version.as_deref(), Some("2.3.4"));
    assert_eq!(entries[0].description.as_deref(), Some("WSL Pi package"));
}

#[test]
fn disable_and_enable_round_trip_filters() {
    let plain = json!("npm:tools");
    let off = disabled_entry(&plain).unwrap();
    assert_eq!(
        off,
        json!({"source": "npm:tools", "extensions": [], "skills": [], "prompts": [], "themes": []})
    );
    assert!(is_disabled(&off));
    assert_eq!(disabled_entry(&off), None, "already disabled");
    assert_eq!(enabled_entry(&off).unwrap(), plain);
    assert_eq!(enabled_entry(&plain), None, "already enabled");

    let filtered =
        json!({"source": "npm:tools", "autoload": false, "skills": ["skills/a"], "prompts": []});
    let off = disabled_entry(&filtered).unwrap();
    assert!(is_disabled(&off));
    assert_eq!(
        off["agentPartyFilters"],
        json!({"skills": ["skills/a"], "prompts": []})
    );
    assert_eq!(off["autoload"], json!(false));
    let back = enabled_entry(&off).unwrap();
    assert_eq!(back, filtered);
    assert_eq!(
        back.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["source", "autoload", "skills", "prompts"],
        "key order preserved"
    );
}

#[test]
fn package_patch_edits_only_the_matching_entry() {
    let path = Path::new("settings.json");
    let before =
        "{\n  \"defaultModel\": \"m\",\n  \"packages\": [\n    \"npm:a\",\n    \"npm:b\"\n  ]\n}\n";
    let apply = |source: &str, edit: PackageEdit, pre: &str| -> Value {
        let bytes = PackagePatch { source, edit }
            .apply(path, Some(pre.as_bytes()))
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    let off = apply("npm:b", PackageEdit::SetEnabled(false), before);
    assert_eq!(off["defaultModel"], json!("m"));
    assert_eq!(off["packages"][0], json!("npm:a"));
    assert!(is_disabled(&off["packages"][1]));

    let removed = apply("npm:a", PackageEdit::Remove, before);
    assert_eq!(removed["packages"], json!(["npm:b"]));

    let untouched = apply("npm:zzz", PackageEdit::Remove, before);
    assert_eq!(untouched["packages"], json!(["npm:a", "npm:b"]));

    assert!(PackagePatch {
        source: "npm:a",
        edit: PackageEdit::Remove
    }
    .apply(path, Some(b"{\"packages\": 1}"))
    .is_err());
}

#[test]
fn update_detection() {
    assert!(update_changed("Updating npm:tools...\nUpdated npm:tools\n"));
    assert!(!update_changed("Updated npm:tools\n"));
}

#[test]
fn search_page_is_stateless_and_pinned_installed_entries_link_to_catalog() {
    let value = json!({
        "total": 3,
        "objects": [
            {"package": {"name": "@scope/tools", "version": "1.4.0", "description": "Tools", "date": "2026-10-01T00:00:00.000Z"}},
            {"package": {"name": "pinned", "version": "2.0.0"}},
            {"package": {}}
        ]
    });
    let (page, total) = parse_search_page(&value);
    assert_eq!(total, 3);
    let catalog: Vec<PluginEntry> = page.into_iter().map(|(_, e)| e).collect();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].id, "npm:@scope/tools");
    assert_eq!(catalog[0].installed_id, None);
    assert_eq!(catalog[1].installed_id, None);
    assert!(catalog[0].installable && !catalog[0].installed);

    let installed = installed_entries(
        vec![
            ("npm:@scope/tools".into(), None),
            ("npm:pinned@1.0.0".into(), None),
            ("git:github.com/o/pinned".into(), None),
        ],
        &[],
        None,
    );
    assert_eq!(installed[0].catalog_id, None, "same source");
    assert_eq!(installed[1].catalog_id.as_deref(), Some("npm:pinned"));
    assert_eq!(installed[2].catalog_id, None, "git does not link to npm");
}

#[test]
fn settings_packages_tolerate_missing_and_bom() {
    assert!(packages_in_settings_text("").unwrap().is_empty());
    assert_eq!(
        packages_in_settings_text("\u{feff}{\"packages\":[\"npm:a\"]}").unwrap(),
        vec![json!("npm:a")]
    );
    assert!(packages_in_settings_text("{ bad").is_err());
}
