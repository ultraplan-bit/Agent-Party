use super::*;

/// 前端「应用」页的工具表（`TOOL_NAMES` / `TOOL_DISPLAY_NAMES`）对照
/// `tests/config/tools.json`，这份文件由这里从 [`TOOLS`] 生成。改了 `TOOLS` 后用
/// `AGENT_PARTY_UPDATE_GOLDEN=1 cargo test tools_match_shared_fixture` 重新生成。
#[test]
fn tools_match_shared_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/config/tools.json");
    let tools: serde_json::Map<String, serde_json::Value> = TOOLS
        .iter()
        .map(|tool| (tool.id.to_string(), tool.display_name.into()))
        .collect();
    let expected = serde_json::to_string_pretty(&tools).unwrap() + "\n";
    if std::env::var_os("AGENT_PARTY_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    let actual = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        actual, expected,
        "tests/config/tools.json 和 TOOLS 不一致；确认改动后用 AGENT_PARTY_UPDATE_GOLDEN=1 重新生成，再同步前端 TOOL_DISPLAY_NAMES"
    );
}

#[test]
fn portable_zip_url_matches_release_asset_names() {
    assert_eq!(
        portable_zip_url("4.0.12", false).as_deref(),
        Some("https://github.com/ultraplan-bit/Agent-Party/releases/download/v4.0.12/Agent-Party-v4.0.12-Windows-Portable.zip")
    );
    assert_eq!(
        portable_zip_url("v4.1.0-beta.1", true).as_deref(),
        Some("https://github.com/ultraplan-bit/Agent-Party/releases/download/v4.1.0-beta.1/Agent-Party-v4.1.0-beta.1-Windows-arm64-Portable.zip")
    );
    for bad in ["", "v", "latest", "4.0/../x", "4.0.0?x=1"] {
        assert!(portable_zip_url(bad, false).is_none(), "{bad}");
    }
}

#[test]
fn external_url_whitelist() {
    assert_eq!(
        validate_external_url("https://example.com/a").unwrap(),
        "https://example.com/a"
    );
    assert!(validate_external_url("http://localhost:3000").is_ok());
    assert!(validate_external_url("mailto:a@example.com").is_ok());
    assert_eq!(
        validate_external_url("example.com/docs").unwrap(),
        "https://example.com/docs"
    );
    for bad in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        " javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,<script>alert(1)</script>",
        "vscode://open",
        "https://",
        "",
    ] {
        assert!(validate_external_url(bad).is_err(), "{bad}");
    }
}
use std::path::{Path, PathBuf};

#[tokio::test]
async fn lifecycle_coordinator_serializes_writes_and_rejects_duplicate_tools() {
    let coordinator = Arc::new(ToolLifecycleCoordinator::default());
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("installed.txt");
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel();
    let first = {
        let coordinator = coordinator.clone();
        let output = output.clone();
        tokio::spawn(async move {
            coordinator
                .run(vec!["codex"], move |_| {
                    started_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    std::fs::write(output, "codex").unwrap();
                    Ok(())
                })
                .await
        })
    };
    started_rx.await.unwrap();

    // 独立调用者（例如重挂后的页面）不能重复启动正在执行的工具。
    assert_eq!(
        coordinator
            .run(vec!["codex"], |_| panic!("duplicate must not execute"))
            .await
            .unwrap_err(),
        "TOOL_ACTION_IN_PROGRESS"
    );
    // 批次部分取锁失败时，已取得的其他工具锁也必须释放。
    assert!(coordinator
        .run(vec!["claude", "codex"], |_| panic!(
            "batch must not execute"
        ))
        .await
        .is_err());

    let second_output = output.clone();
    let second = coordinator.run(vec!["claude"], move |_| {
        assert_eq!(std::fs::read_to_string(&second_output).unwrap(), "codex");
        std::fs::write(second_output, "codex,claude").unwrap();
        Ok(())
    });
    tokio::pin!(second);
    assert!(futures::poll!(second.as_mut()).is_pending());
    assert!(!output.exists(), "first write has not finished yet");
    assert_eq!(
        coordinator
            .run(vec!["claude"], |_| panic!(
                "queued duplicate must not execute"
            ))
            .await
            .unwrap_err(),
        "TOOL_ACTION_IN_PROGRESS"
    );

    finish_tx.send(()).unwrap();
    first.await.unwrap().unwrap();
    second.await.unwrap();
    assert_eq!(std::fs::read_to_string(output).unwrap(), "codex,claude");
}

#[tokio::test]
async fn lifecycle_coordinator_reports_queue_only_while_waiting() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let coordinator = Arc::new(ToolLifecycleCoordinator::default());
    let queued = Arc::new(AtomicUsize::new(0));
    let notice = |count: &Arc<AtomicUsize>| {
        let count = count.clone();
        move || {
            count.fetch_add(1, Ordering::SeqCst);
        }
    };

    // 没有别的写入在跑时直接执行，不显示排队
    coordinator
        .run_with_queue_notice(vec!["codex"], notice(&queued), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(queued.load(Ordering::SeqCst), 0);

    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel::<()>();
    let first = {
        let coordinator = coordinator.clone();
        tokio::spawn(async move {
            coordinator
                .run(vec!["codex"], move |_| {
                    started_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    Ok(())
                })
                .await
        })
    };
    started_rx.await.unwrap();
    let second = coordinator.run_with_queue_notice(vec!["claude"], notice(&queued), |_| Ok(()));
    tokio::pin!(second);
    assert!(futures::poll!(second.as_mut()).is_pending());
    assert_eq!(queued.load(Ordering::SeqCst), 1);

    finish_tx.send(()).unwrap();
    first.await.unwrap().unwrap();
    second.await.unwrap();
    assert_eq!(queued.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn lifecycle_coordinator_cancels_queued_task_immediately() {
    use crate::tool_runtime::cancellation::CancelSignal;
    let coordinator = Arc::new(ToolLifecycleCoordinator::default());
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel::<()>();

    let first = {
        let coordinator = coordinator.clone();
        tokio::spawn(async move {
            coordinator
                .run(vec!["codex"], move |_| {
                    started_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    Ok(())
                })
                .await
        })
    };
    started_rx.await.unwrap();

    let signal = CancelSignal::new();
    let second = coordinator.run_with_queue_notice_cancellable(
        vec!["claude"],
        || {},
        Some(Arc::clone(&signal)),
        |_| panic!("cancelled queued task must not run"),
    );
    tokio::pin!(second);
    assert!(futures::poll!(second.as_mut()).is_pending());

    signal.cancel();
    assert_eq!(second.await, Err(TOOL_ACTION_CANCELLED.to_string()));

    // 取消后 claude 工具锁必须已释放，新的请求不应报 TOOL_ACTION_IN_PROGRESS。
    finish_tx.send(()).unwrap();
    first.await.unwrap().unwrap();
    coordinator.run(vec!["claude"], |_| Ok(())).await.unwrap();
}

#[tokio::test]
async fn lifecycle_coordinator_keeps_running_locks_when_caller_is_cancelled() {
    let coordinator = Arc::new(ToolLifecycleCoordinator::default());
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel();
    let first = {
        let coordinator = coordinator.clone();
        tokio::spawn(async move {
            coordinator
                .run(vec!["codex"], move |_| {
                    started_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    Ok(())
                })
                .await
        })
    };
    started_rx.await.unwrap();
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    assert!(coordinator
        .run(vec!["codex"], |_| panic!(
            "running duplicate must not execute"
        ))
        .await
        .is_err());

    {
        let cancelled = coordinator.run(vec!["claude"], |_| {
            panic!("cancelled queued operation must not execute")
        });
        tokio::pin!(cancelled);
        assert!(futures::poll!(cancelled.as_mut()).is_pending());
    }
    // 尚未开始的排队请求取消后可以重试，但仍须等待正在运行的子任务退出。
    let retry = coordinator.run(vec!["claude"], |_| Ok(()));
    tokio::pin!(retry);
    assert!(futures::poll!(retry.as_mut()).is_pending());
    finish_tx.send(()).unwrap();
    retry.await.unwrap();
    coordinator.run(vec!["codex"], |_| Ok(())).await.unwrap();
}

#[tokio::test]
async fn lifecycle_coordinator_releases_locks_after_error_or_panic() {
    let coordinator = ToolLifecycleCoordinator::default();
    assert_eq!(
        coordinator
            .run(vec!["claude"], |_| Err("installer failed".to_string()))
            .await,
        Err("installer failed".to_string())
    );
    coordinator.run(vec!["claude"], |_| Ok(())).await.unwrap();
    assert!(coordinator
        .run(vec!["claude"], |_| panic!("installer panicked"))
        .await
        .unwrap_err()
        .contains("tool lifecycle task join error"));
    coordinator.run(vec!["claude"], |_| Ok(())).await.unwrap();
}

#[cfg(target_os = "windows")]
#[test]
fn concurrent_lifecycle_runs_use_independent_scripts() {
    let output_dir = tempfile::tempdir().unwrap();
    let outputs = [
        output_dir.path().join("first.txt"),
        output_dir.path().join("second.txt"),
    ];
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for output in &outputs {
            let barrier = &barrier;
            scope.spawn(move || {
                let command = format!("@echo off\r\n>\"{}\" echo %~f0\r\n", output.display());
                barrier.wait();
                let progress = ToolLifecycleProgress::noop();
                run_tool_lifecycle_silently(&command, "tool_update", &progress).unwrap();
            });
        }
    });
    let script_paths =
        outputs.map(|output| PathBuf::from(std::fs::read_to_string(output).unwrap().trim()));
    assert_ne!(script_paths[0], script_paths[1]);
    for script_path in script_paths {
        assert!(!script_path.exists(), "temporary script must be cleaned up");
        assert!(
            !script_path.parent().unwrap().exists(),
            "temporary directory must be cleaned up"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn windows_lifecycle_restores_user_path_for_npm_and_its_child() {
    let root = tempfile::tempdir().unwrap();
    let npm_dir = root.path().join("npm 用户 & tools");
    let node_dir = root.path().join("node 用户 tools");
    std::fs::create_dir_all(&npm_dir).unwrap();
    std::fs::create_dir_all(&node_dir).unwrap();
    std::fs::write(
        npm_dir.join("npm.cmd"),
        "@echo off\r\ncmd /D /C agent_party_lifecycle_test_node.cmd\r\nexit /b %errorlevel%\r\n",
    )
    .unwrap();
    std::fs::write(
        node_dir.join("agent_party_lifecycle_test_node.cmd"),
        "@echo restored-user-path\r\n@exit /b 0\r\n",
    )
    .unwrap();
    let script = root.path().join("update.bat");
    std::fs::write(&script, "@echo off\r\ncall npm --version\r\n").unwrap();

    // Model an MSI-launched process with only the system directory on PATH.
    // Inject the registry contribution without modifying the real registry
    // or the test runner's process environment.
    let system_path = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let inherited = system_path.to_str().unwrap();
    let user_path = format!("{};{}", npm_dir.display(), node_dir.display());
    let effective = merge_path_segments_win(&[inherited, &user_path]);
    let parent_path = std::env::var_os("PATH");

    let missing = windows_lifecycle_command(&script, inherited)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        !missing.status.success(),
        "npm must be absent on the narrow PATH"
    );

    let restored = windows_lifecycle_command(&script, &effective)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(restored.status.success(), "{restored:?}");
    assert_eq!(
        decode_command_output(&restored.stdout).trim(),
        "restored-user-path"
    );
    assert_eq!(std::env::var_os("PATH"), parent_path);
}

#[cfg(target_os = "windows")]
#[test]
fn windows_lifecycle_preserves_process_path_priority_and_failure() {
    let root = tempfile::tempdir().unwrap();
    let preferred = root.path().join("process tools");
    let fallback = root.path().join("registry tools");
    std::fs::create_dir_all(&preferred).unwrap();
    std::fs::create_dir_all(&fallback).unwrap();
    std::fs::write(
        preferred.join("npm.cmd"),
        "@echo process-npm-failed 1>&2\r\n@exit /b 23\r\n",
    )
    .unwrap();
    std::fs::write(
        fallback.join("npm.cmd"),
        "@echo registry-npm\r\n@exit /b 0\r\n",
    )
    .unwrap();
    let script = root.path().join("update.bat");
    std::fs::write(&script, "@echo off\r\ncall npm --version\r\n").unwrap();
    let effective =
        merge_path_segments_win(&[preferred.to_str().unwrap(), fallback.to_str().unwrap()]);

    // 断言整段 stderr：临时目录在 \\wsl.localhost 下时（WSL2 nightly）以它为工作目录，
    // cmd 会先往 stderr 打一段「UNC paths are not supported」，所以换成系统目录
    let output = windows_lifecycle_command(&script, &effective)
        .current_dir(std::env::var_os("SystemRoot").unwrap())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert_eq!(
        finish_lifecycle_output(&output).unwrap_err(),
        "process-npm-failed"
    );
}

/// npm bin 路径冲突（#9173）：EEXIST + File exists 行齐备时，错误详情后
/// 追加指出冲突路径与安全处理方式的提示，且不建议盲目 --force。
#[test]
fn npm_bin_collision_appends_actionable_hint() {
    let raw = "npm error code EEXIST\n\
                   npm error path /home/user/.local/bin/pi\n\
                   npm error EEXIST: file already exists\n\
                   npm error File exists: /home/user/.local/bin/pi\n\
                   npm error Remove the existing file and try again, or run npm\n\
                   npm error with --force to overwrite files recklessly.";
    let detail = append_npm_bin_collision_hint("npm error code EEXIST".to_string(), raw);
    assert!(detail.contains("/home/user/.local/bin/pi"));
    assert!(detail.contains("/home/user/.local/bin/pi.bak"));
    assert!(detail.contains("Do not use npm --force"));
}

/// Windows 的 npm 输出同样带 `File exists:` 行（含盘符路径），应能提取。
#[test]
fn npm_bin_collision_extracts_windows_path() {
    let raw = "npm error code EEXIST\nnpm error File exists: C:\\Users\\me\\AppData\\Roaming\\npm\\pi.cmd";
    assert_eq!(
        npm_bin_collision_path(raw),
        Some("C:\\Users\\me\\AppData\\Roaming\\npm\\pi.cmd")
    );
}

/// 只有 EEXIST 字样、没有 File exists 行的失败不误判，原样返回。
#[test]
fn npm_bin_collision_ignores_other_failures() {
    let raw = "some tool failed with EEXIST while writing its cache";
    let detail = "cache write failed".to_string();
    assert_eq!(append_npm_bin_collision_hint(detail.clone(), raw), detail);
    assert_eq!(npm_bin_collision_path("npm error code E404"), None);
}

#[test]
fn npm_bin_collision_detail_survives_trailing_noise() {
    let raw = [
        "npm error code EEXIST",
        "npm error path /home/me/.local/bin/pi",
        "npm error EEXIST: file already exists",
        "npm error File exists: /home/me/.local/bin/pi",
        "npm error Remove the existing file and try again, or run npm",
        "npm error with --force to overwrite files recklessly.",
        "npm notice",
        "npm notice New major version of npm available! 10.9.2 -> 11.6.0",
        "npm notice Changelog: https://github.com/npm/cli/releases/tag/v11.6.0",
        "npm notice To update run: npm install -g npm@11.6.0",
        "npm notice",
        "npm error A complete log of this run can be found in: /tmp/debug-0.log",
    ]
    .join("\n");
    assert_eq!(
        npm_bin_collision_detail(&raw).as_deref(),
        Some("npm error code EEXIST\nnpm error File exists: /home/me/.local/bin/pi")
    );
    assert_eq!(npm_bin_collision_detail("npm error code E404"), None);
    assert_eq!(npm_bin_collision_detail("EEXIST without a path"), None);
}

/// 在 tempdir 下按 `layout` 搭一个自定义 `MCODE_INSTALL_DIR`（`<tmp>/apps/<root_name>`，
/// 目录名不是 `.minimax-code`）的 installer 布局，返回 `(TempDir, root, 入口路径)`。
fn mcode_custom_install(
    root_name: &str,
    layout: McodeLayout,
) -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("apps").join(root_name);
    let entry = match layout {
        McodeLayout::Posix => root.join("bin").join("mcode"),
        McodeLayout::Windows => root.join("mcode.cmd"),
    };
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(&entry, "").unwrap();
    (
        dir,
        root.to_string_lossy().to_string(),
        entry.to_string_lossy().to_string(),
    )
}

fn write_mcode_receipt(root: &str, product: &str, owner: &str, prefix: &str, bom: bool) {
    let json = serde_json::json!({
        "schemaVersion": 2,
        "product": product,
        "updateOwner": owner,
        "prefix": prefix,
    })
    .to_string();
    let text = if bom { format!("\u{feff}{json}") } else { json };
    std::fs::write(Path::new(root).join("install.json"), text).unwrap();
}

#[test]
fn mcode_receipt_claims_custom_install_dir() {
    for (root_name, layout) in [
        ("mcode", McodeLayout::Posix),
        ("bin", McodeLayout::Posix),
        ("mcode", McodeLayout::Windows),
        // MCODE_INSTALL_DIR=C:\Users\me\bin：入口 `<root>\mcode.cmd` 的父目录名就是 bin。
        ("bin", McodeLayout::Windows),
    ] {
        let (_dir, root, entry) = mcode_custom_install(root_name, layout);
        write_mcode_receipt(&root, "minimax-code", "npm-prefix", &root, false);
        assert_eq!(
            mcode_receipt_install_root(&entry, layout).as_deref(),
            Some(root.as_str()),
            "{root_name} / {layout:?}"
        );
    }

    // 端到端：单处安装也必须原地重跑 installer，不能退到全局 `npm i -g`。
    let (_dir, root, entry) = mcode_custom_install("mcode", McodeLayout::NATIVE);
    write_mcode_receipt(&root, "minimax-code", "npm-prefix", &root, false);
    let installs = vec![ToolInstallation {
        path: entry.clone(),
        version: Some("0.5.3".to_string()),
        runnable: true,
        error: None,
        probe_skipped: false,
        exited_with_error: false,
        source: infer_install_source(Path::new(&entry)).to_string(),
        is_path_default: false,
        real: PathBuf::from(&entry),
    }];
    assert_eq!(
        installs_anchored_command("mcode", &installs),
        Some(mcode_installer_update_command(&root))
    );
}

#[test]
fn mcode_receipt_tolerates_utf8_bom() {
    // install.ps1 在 Windows PowerShell 5.1 下用 `Set-Content -Encoding UTF8` 写回执，带 BOM。
    let (_dir, root, entry) = mcode_custom_install("mcode", McodeLayout::Windows);
    write_mcode_receipt(&root, "minimax-code", "npm-prefix", &root, true);
    assert_eq!(
        mcode_receipt_install_root(&entry, McodeLayout::Windows).as_deref(),
        Some(root.as_str())
    );
}

#[test]
fn mcode_receipt_rejects_foreign_or_mismatched_receipts() {
    let layout = McodeLayout::NATIVE;
    // 没有回执：不认领。
    let (_dir, _root, entry) = mcode_custom_install("mcode", layout);
    assert_eq!(mcode_receipt_install_root(&entry, layout), None);

    // 不是 MiniMax Code 的回执、或不归 npm-prefix 管：不认领。
    for (product, owner) in [
        ("other", "npm-prefix"),
        ("minimax-code", "managed-installer"),
    ] {
        let (_dir, root, entry) = mcode_custom_install("mcode", layout);
        write_mcode_receipt(&root, product, owner, &root, false);
        assert_eq!(
            mcode_receipt_install_root(&entry, layout),
            None,
            "{product}/{owner}"
        );
    }

    // prefix 指向别的目录（拷贝来的回执）：不认领。
    let elsewhere = tempfile::tempdir().unwrap();
    let (_dir, root, entry) = mcode_custom_install("mcode", layout);
    write_mcode_receipt(
        &root,
        "minimax-code",
        "npm-prefix",
        &elsewhere.path().to_string_lossy(),
        false,
    );
    assert_eq!(mcode_receipt_install_root(&entry, layout), None);
}

#[test]
fn apply_lifecycle_proxy_env_sets_proxy_vars_only_when_configured() {
    let mut direct = std::process::Command::new("dummy");
    apply_lifecycle_proxy_env(&mut direct, None);
    apply_lifecycle_proxy_env(&mut direct, Some("   "));
    assert_eq!(direct.get_envs().count(), 0);

    let mut proxied = std::process::Command::new("dummy");
    apply_lifecycle_proxy_env(&mut proxied, Some("http://127.0.0.1:7890"));
    let envs: HashMap<String, Option<String>> = proxied
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|val| val.to_string_lossy().into_owned()),
            )
        })
        .collect();
    #[cfg(target_os = "windows")]
    let expected_keys: &[&str] = &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"];
    #[cfg(not(target_os = "windows"))]
    let expected_keys: &[&str] = &[
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ];
    for key in expected_keys {
        assert_eq!(
            envs.get(*key).and_then(|v| v.as_deref()),
            Some("http://127.0.0.1:7890"),
            "missing proxy env var {key}"
        );
    }
}

#[test]
fn verify_windows_claude_install_entry_rejects_placeholder_and_includes_output() {
    let root = tempfile::tempdir().unwrap();
    let npm_dir = root.path().join("npm");
    let pkg_bin = npm_dir
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin");
    std::fs::create_dir_all(&pkg_bin).unwrap();
    let shim = npm_dir.join("claude.cmd");
    let bin = pkg_bin.join("claude.exe");
    std::fs::write(&shim, "@echo off\r\n").unwrap();
    std::fs::write(
        &bin,
        "echo \"Error: claude native binary not installed.\" >&2\n",
    )
    .unwrap();

    let output = std::process::Output {
        status: std::process::ExitStatus::default(),
        stdout: b"added 1 package\n".to_vec(),
        stderr: b"Claude Code installer returned HTML (region/network unavailable).\n".to_vec(),
    };
    let err = verify_windows_claude_install_entry(Some(&shim), &output)
        .expect_err("placeholder stub should fail verification");
    assert!(err.contains("Claude Code native binary was not installed"));
    assert!(err.contains("region/network unavailable"));

    // Replacing the stub with a PE header passes verification.
    std::fs::write(&bin, b"MZ\x90\x00").unwrap();
    verify_windows_claude_install_entry(Some(&shim), &output)
        .expect("real PE binary should pass verification");
}

#[cfg(target_os = "windows")]
mod wsl_helpers {
    use super::super::*;

    #[test]
    fn test_is_valid_shell() {
        assert!(is_valid_shell("bash"));
        assert!(is_valid_shell("zsh"));
        assert!(is_valid_shell("sh"));
        assert!(is_valid_shell("fish"));
        assert!(is_valid_shell("dash"));
        assert!(is_valid_shell("/usr/bin/bash"));
        assert!(is_valid_shell("/bin/zsh"));
        assert!(!is_valid_shell("powershell"));
        assert!(!is_valid_shell("cmd"));
        assert!(!is_valid_shell(""));
    }

    #[test]
    fn test_is_valid_shell_flag() {
        assert!(is_valid_shell_flag("-c"));
        assert!(is_valid_shell_flag("-lc"));
        assert!(is_valid_shell_flag("-lic"));
        assert!(!is_valid_shell_flag("-x"));
        assert!(!is_valid_shell_flag(""));
        assert!(!is_valid_shell_flag("--login"));
    }

    #[test]
    fn test_default_flag_for_shell() {
        assert_eq!(default_flag_for_shell("sh"), "-c");
        assert_eq!(default_flag_for_shell("dash"), "-c");
        assert_eq!(default_flag_for_shell("/bin/dash"), "-c");
        assert_eq!(default_flag_for_shell("fish"), "-lc");
        assert_eq!(default_flag_for_shell("bash"), "-lic");
        assert_eq!(default_flag_for_shell("zsh"), "-lic");
        assert_eq!(default_flag_for_shell("/usr/bin/zsh"), "-lic");
    }

    #[test]
    fn test_is_valid_wsl_distro_name() {
        assert!(is_valid_wsl_distro_name("Ubuntu"));
        assert!(is_valid_wsl_distro_name("Ubuntu-22.04"));
        assert!(is_valid_wsl_distro_name("my_distro"));
        assert!(!is_valid_wsl_distro_name(""));
        assert!(!is_valid_wsl_distro_name("distro with spaces"));
        assert!(!is_valid_wsl_distro_name(&"a".repeat(65)));
    }
}
