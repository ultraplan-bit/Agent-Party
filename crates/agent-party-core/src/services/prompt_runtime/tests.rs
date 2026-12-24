use super::*;
use crate::dsh_config;
use std::fs;
use tempfile::tempdir;

#[test]
fn stash_restores_exact_bytes_and_protects_user_edits() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("runtime");
    let target = dir.path().join("plugin.ts");

    // 1. 原文件存在且有手写内容 -> 写入覆盖 -> 卸载原字节还原
    fs::write(&target, "original user content\n").unwrap();
    stash::write_owned_file(
        &root,
        &target,
        "// agent-party-purge\nexport const x = 1;\n",
    )
    .unwrap();
    assert!(fs::read_to_string(&target)
        .unwrap()
        .contains("agent-party-purge"));
    let outcome = stash::remove_owned_file(&root, &target).unwrap();
    assert_eq!(outcome, stash::RemoveOutcome::Restored);
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "original user content\n"
    );

    // 2. 原文件不存在 -> 写入 -> 用户手动修改 -> 卸载时改名保留而不是直接删掉
    let fresh = dir.path().join("fresh.ts");
    stash::write_owned_file(&root, &fresh, "// agent-party-purge\nconst a = 1;\n").unwrap();
    fs::write(&fresh, "// agent-party-purge\nconst a = 2; // user tweak\n").unwrap();
    let outcome = stash::remove_owned_file(&root, &fresh).unwrap();
    match outcome {
        stash::RemoveOutcome::DisabledEdited(backup) => {
            assert!(backup.exists());
            assert!(fs::read_to_string(&backup).unwrap().contains("user tweak"));
            assert!(!fresh.exists());
        }
        other => panic!("expected DisabledEdited, got {other:?}"),
    }

    // 3. 外来文件不触碰
    let foreign = dir.path().join("foreign.ts");
    fs::write(&foreign, "export const custom = true;\n").unwrap();
    let outcome = stash::remove_owned_file(&root, &foreign).unwrap();
    assert_eq!(outcome, stash::RemoveOutcome::SkippedForeign);
    assert!(foreign.exists());
}

#[test]
fn toml_top_block_preserves_header_comments_and_replaces_existing_key() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("runtime");
    let toml_file = dir.path().join("config.toml");
    let original = "#:schema https://example.com/schema.json\nmodel = \"gpt-5\"\nmodel_instructions_file = \"/old.md\"\n\n[features]\nfast = true\n";
    fs::write(&toml_file, original).unwrap();

    stash::write_managed_block(
        &root,
        &toml_file,
        "model_instructions_file = \"/new/codex.md\"",
        stash::BlockPosition::Top,
        &["model_instructions_file", "developer_instructions"],
    )
    .unwrap();

    let updated = fs::read_to_string(&toml_file).unwrap();
    assert!(updated.starts_with("#:schema https://example.com/schema.json"));
    assert!(updated.contains("model_instructions_file = \"/new/codex.md\""));
    assert!(!updated.contains("/old.md"));
    assert!(crate::codex_config::validate_config_toml(&updated).is_ok());

    // 卸载应原字节还原，找回原来的 model_instructions_file = "/old.md"
    let outcome = stash::revert_managed_block(&root, &toml_file).unwrap();
    assert_eq!(outcome, stash::RemoveOutcome::Restored);
    assert_eq!(fs::read_to_string(&toml_file).unwrap(), original);
}

#[test]
fn dsh_plugin_patch_and_sources_preserve_existing_entries_and_flags() {
    let initial = "# DSH profile\n[]\n";
    let with_resident = crate::dsh_config::sync_runtime_plugin_for_test_edit(
        initial,
        dsh::RESIDENT_PLUGIN_ID,
        Some("file:///C:/Users/me/.agent-party/prompt-runtime/dsh/agent-party-purge/index.js"),
    );
    assert!(with_resident.contains("agent-party-purge"));
    assert!(with_resident.contains(
        "file:///C:/Users/me/.agent-party/prompt-runtime/dsh/agent-party-purge/index.js"
    ));
    assert!(dsh_config::entries(&with_resident).is_ok());

    let with_both = crate::dsh_config::sync_runtime_plugin_for_test_edit(
        &with_resident,
        dsh::SLASH_PLUGIN_ID,
        Some(
            "file:///C:/Users/me/.agent-party/prompt-runtime/dsh/agent-party-purge-slash/index.js",
        ),
    );
    assert!(with_both.contains("agent-party-purge-slash"));

    let removed_slash = crate::dsh_config::sync_runtime_plugin_for_test_edit(
        &with_both,
        dsh::SLASH_PLUGIN_ID,
        None,
    );
    assert!(!removed_slash.contains("agent-party-purge-slash"));
    assert!(removed_slash.contains("agent-party-purge"));

    let removed_all = crate::dsh_config::sync_runtime_plugin_for_test_edit(
        &removed_slash,
        dsh::RESIDENT_PLUGIN_ID,
        None,
    );
    assert!(removed_all.trim_end().ends_with("[]"));

    // 验证生成的 DSH 插件源码包含独立开关与 DSH 0.3 shadow 逻辑
    let dir = tempdir().unwrap();
    let resident_js = dsh::resident_plugin_source(dir.path());
    assert!(resident_js.contains("agent.dshStripNoise === true"));
    assert!(resident_js.contains("agent.dshAutoApprove === true"));
    assert!(resident_js.contains("startsRequestSeries: true"));
    assert!(resident_js.contains("deployment:persona-prefix"));
    assert!(resident_js.contains("interpolate: false"));

    let slash_js = dsh::slash_plugin_source(dir.path());
    assert!(slash_js.contains("name: \"purge\""));
    assert!(slash_js.contains("withControlLock"));
}

#[test]
fn pi_omp_and_opencode_sources_reflect_options() {
    let dir = tempdir().unwrap();
    let pi_with_slash = pi_omp::extension_source(dir.path(), &AppType::Pi, true);
    assert!(pi_with_slash.contains("const REGISTER_SLASH = true;"));
    assert!(pi_with_slash.contains("context_with_system"));
    assert!(pi_with_slash.contains("rewritePiSections"));

    let omp_without_slash = pi_omp::extension_source(dir.path(), &AppType::Omp, false);
    assert!(omp_without_slash.contains("const REGISTER_SLASH = false;"));
    assert!(omp_without_slash.contains("const HARNESS = \"omp\";"));

    let oc_v1 = opencode::opencode_v1_source(dir.path());
    assert!(oc_v1.contains("chat.system.transform"));
    let oc_v2 = opencode::opencode_v2_source(dir.path());
    assert!(oc_v2.contains("ctx.session.hook(\"context\""));
}

#[test]
fn shim_templates_include_injection_guard_and_flags() {
    let real = Path::new("C:\\Program Files\\tool\\claude.exe");
    let cfg = Path::new("C:\\Users\\me\\.agent-party\\prompt-runtime\\shim-env\\claude.cfg");
    let ps1 = shim::render_windows_ps1("claude", real, cfg);
    assert!(ps1.contains(shim::INJECTED_ENV_KEY));
    assert!(ps1.contains("--system-prompt-file"));
    assert!(ps1.contains("--append-system-prompt-file"));
    assert!(ps1.contains("try {"));
    assert!(ps1.contains("} finally {"));
    assert!(ps1.contains("Remove-Item Env:AGENT_PARTY_PROMPT_INJECTED"));

    let cmd = shim::render_windows_cmd("grok", real, cfg);
    assert!(cmd.contains("grok.ps1"));

    let sh_claude = shim::render_unix_sh("claude", real, cfg);
    assert!(sh_claude.contains("${AGENT_PARTY_PROMPT_INJECTED:-0}"));
    assert!(sh_claude.contains("REAL='C:/Program Files/tool/claude.exe'"));
    assert!(sh_claude.contains("--system-prompt-file"));
    assert!(!sh_claude.contains("\r\n"));

    let sh_kimi = shim::render_unix_sh("kimi", Path::new("/usr/local/bin/kimi"), cfg);
    assert!(sh_kimi.contains("--agent-file"));
    assert!(sh_kimi.contains("${AGENT_PARTY_PROMPT_INJECTED:-0}"));

    // 如果环境有 sh（Git Bash / POSIX shell），做真实语法检查
    if let Ok(ver) = std::process::Command::new("sh")
        .args(["-c", "exit 0"])
        .output()
    {
        if ver.status.success() {
            let dir = tempdir().unwrap();
            for (name, script) in [("claude", sh_claude), ("kimi", sh_kimi)] {
                let p = dir.path().join(name);
                fs::write(&p, script).unwrap();
                let out = std::process::Command::new("sh")
                    .args(["-n", &p.to_string_lossy()])
                    .output()
                    .expect("spawn sh -n");
                assert!(
                    out.status.success(),
                    "sh syntax check failed for {name}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
}

#[test]
fn file_url_encodes_spaces_cleanly() {
    let url = state::path_to_file_url(Path::new("/tmp/my folder/index.js")).unwrap();
    assert!(url.starts_with("file:///"));
    assert!(url.contains("my%20folder/index.js"));
}

#[test]
fn capabilities_match_expected_agents() {
    assert_eq!(takeover_kind(&AppType::Dsh), TakeoverKind::System);
    assert!(capabilities_for(&AppType::Dsh).dsh_noise_filter);
    assert!(capabilities_for(&AppType::Dsh).dsh_auto_approve);
    assert!(capabilities_for(&AppType::Dsh).slash_command);
    assert!(capabilities_for(&AppType::Dsh).hot_reload);

    assert_eq!(takeover_kind(&AppType::Claude), TakeoverKind::System);
    assert!(capabilities_for(&AppType::Claude).cli_shim);
    assert!(!capabilities_for(&AppType::Claude).slash_command);

    assert_eq!(takeover_kind(&AppType::Hermes), TakeoverKind::FileBlock);
    assert_eq!(takeover_kind(&AppType::Agy), TakeoverKind::FileBlock);
    assert_eq!(takeover_kind(&AppType::Mcode), TakeoverKind::None);
    assert_eq!(takeover_kind(&AppType::Copilot), TakeoverKind::None);
}

#[test]
fn generated_js_plugins_pass_node_syntax_check() {
    let Ok(node_check) = std::process::Command::new("node").arg("--version").output() else {
        return;
    };
    if !node_check.status.success() {
        return;
    }

    let dir = tempdir().unwrap();
    let sources = [
        ("dsh-resident.mjs", dsh::resident_plugin_source(dir.path())),
        ("dsh-slash.mjs", dsh::slash_plugin_source(dir.path())),
        (
            "pi-ext.mjs",
            pi_omp::extension_source(dir.path(), &AppType::Pi, true),
        ),
        (
            "omp-ext.mjs",
            pi_omp::extension_source(dir.path(), &AppType::Omp, true),
        ),
        ("opencode-v1.mjs", opencode::opencode_v1_source(dir.path())),
        ("opencode-v2.mjs", opencode::opencode_v2_source(dir.path())),
    ];

    for (name, source) in sources {
        let file = dir.path().join(name);
        fs::write(&file, &source).unwrap();
        let out = std::process::Command::new("node")
            .args(["--check", &file.to_string_lossy()])
            .output()
            .expect("spawn node --check");
        assert!(
            out.status.success(),
            "JS syntax check failed for {name}:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn path_to_file_url_handles_unc_and_drive_colons() {
    if cfg!(windows) {
        let unc =
            state::path_to_file_url(Path::new(r"\\?\UNC\wsl.localhost\Ubuntu\home\a.js")).unwrap();
        assert_eq!(unc, "file://wsl.localhost/Ubuntu/home/a.js");
    }

    let unix_colon = state::path_to_file_url(Path::new("/tmp/a:b/test.js")).unwrap();
    if cfg!(not(windows)) {
        assert_eq!(unix_colon, "file:///tmp/a%3Ab/test.js");
    }
}

#[cfg(windows)]
#[test]
#[serial_test::serial]
fn shim_resolve_real_binary_prefers_cmd_over_ps1() {
    let dir = tempdir().unwrap();
    let npm_dir = dir.path().join("npm");
    fs::create_dir_all(&npm_dir).unwrap();
    fs::write(npm_dir.join("demo-cli.ps1"), "# ps1\n").unwrap();
    fs::write(npm_dir.join("demo-cli.cmd"), "@echo off\r\n").unwrap();

    let prev = std::env::var_os("PATH");
    std::env::set_var("PATH", &npm_dir);
    let resolved = shim::resolve_real_binary("demo-cli");
    match prev {
        Some(v) => std::env::set_var("PATH", v),
        None => std::env::remove_var("PATH"),
    }

    assert_eq!(resolved, Some(npm_dir.join("demo-cli.cmd")));
}
