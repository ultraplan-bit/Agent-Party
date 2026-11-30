use super::*;

/// 审查 #7825：Codex 0.119–0.128 的写入顺序是「调用 → 输出 → item_completed」，
/// 迟到的 CommandExecution 不能再单独成一个步骤，只回填退出码和耗时
/// 模型写坏的补丁被 `apply_patch verification failed` 拒绝：显示失败、不报增删行数；
/// 正文里漏了前缀、以 `- ` 开头的 Markdown 列表行不算删除
#[test]
fn rejected_apply_patch_is_an_error_without_line_counts() {
    use serde_json::json;
    let patch = "*** Begin Patch\n*** Update File: notes.md\n@@\n## Todo\n- old item\n+- new item\n*** Add File: list.md\n+# List\n- forgot the plus\n*** End Patch\n- trailing";
    let lines = vec![
        line(0, "session_meta", json!({ "id": "s1", "cwd": "/p" })),
        line(
            0,
            "event_msg",
            json!({ "type": "task_started", "turn_id": T1 }),
        ),
        line(
            0,
            "response_item",
            json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "edit notes" }] }),
        ),
        line(
            1,
            "response_item",
            json!({ "type": "custom_tool_call", "id": "ctc_1", "call_id": "call_bad", "name": "apply_patch", "input": patch }),
        ),
        line(
            2,
            "response_item",
            json!({ "type": "custom_tool_call_output", "call_id": "call_bad",
            "output": "apply_patch verification failed: Failed to find expected lines in /p/notes.md:\n## Todo\n- old item" }),
        ),
    ];
    let (_tmp, _path, msgs) = load_fixture(&lines);

    let SessionBlock::ToolCall { diff, .. } = find_call(&msgs, "call_bad") else {
        unreachable!()
    };
    let diff = diff.as_ref().unwrap();
    assert_eq!(diff.files.len(), 2);
    assert_eq!((diff.added, diff.removed), (0, 0));
    assert!(diff.files.iter().all(|f| f.added == 0 && f.removed == 0));
    let SessionBlock::ToolResult { status, .. } = find_result(&msgs, "call_bad") else {
        unreachable!()
    };
    assert_eq!(*status, ToolStatus::Error);
}

#[test]
fn late_item_completed_after_output_does_not_duplicate_the_command() {
    use serde_json::json;
    let lines = vec![
        line(0, "session_meta", json!({ "id": "s1", "cwd": "/p" })),
        line(
            0,
            "event_msg",
            json!({ "type": "task_started", "turn_id": T1 }),
        ),
        line(
            0,
            "response_item",
            json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "list files" }] }),
        ),
        line(
            1,
            "response_item",
            json!({ "type": "function_call", "id": "fc_1", "name": "exec_command",
            "arguments": "{\"cmd\":\"ls -la\",\"workdir\":\"/p\"}", "call_id": "call_ls" }),
        ),
        line(
            2,
            "response_item",
            json!({ "type": "function_call_output", "call_id": "call_ls", "output": "total 0\nREADME.md\n" }),
        ),
        item(
            3,
            json!({ "type": "CommandExecution", "id": "call_ls", "command": ["/bin/zsh", "-lc", "ls -la"], "cwd": "file:///p",
            "parsed_cmd": [{ "type": "unknown", "cmd": "ls -la" }], "status": "failed", "exit_code": 2,
            "duration": { "secs": 1, "nanos": 500_000_000 }, "aggregated_output": "total 0\nREADME.md\n" }),
        ),
    ];
    let (_temp, _path, msgs) = load_fixture(&lines);

    assert_eq!(calls(&msgs).len(), 1, "同一条命令只能有一个步骤");
    let results: Vec<_> = msgs
        .iter()
        .flat_map(|m| &m.blocks)
        .filter(|b| matches!(b, SessionBlock::ToolResult { .. }))
        .collect();
    assert_eq!(results.len(), 1);
    match find_result(&msgs, "call_ls") {
        SessionBlock::ToolResult {
            status,
            exit_code,
            duration_ms,
            ..
        } => {
            assert_eq!(*exit_code, Some(2), "退出码从迟到的 item_completed 回填");
            assert_eq!(*duration_ms, Some(1500));
            assert_eq!(
                *status,
                ToolStatus::Error,
                "失败状态从迟到的 item_completed 回填"
            );
        }
        other => panic!("unexpected block {other:?}"),
    }
}

#[test]
fn load_messages_pairs_exec_with_command_execution() {
    let (_tmp, path, msgs) = load_fixture(&rollout_fixture());

    let SessionBlock::ToolCall {
        raw_name,
        kind,
        title,
        detail,
        input_preview,
        ..
    } = find_call(&msgs, "call_read")
    else {
        unreachable!()
    };
    assert_eq!(raw_name, "exec");
    assert_eq!(*kind, ToolKind::Read, "parsed_cmd=read");
    assert_eq!(
        title, "sed -n '1,80p' README.md",
        "取 CommandExecution 命令并去掉 zsh -lc"
    );
    assert_eq!(detail.as_deref(), Some("/p"));
    assert!(input_preview.starts_with("const r = await tools.exec_command"));

    let SessionBlock::ToolResult {
        status,
        preview,
        exit_code,
        duration_ms,
        full,
        truncated,
        ..
    } = find_result(&msgs, "call_read")
    else {
        unreachable!()
    };
    assert_eq!(*status, ToolStatus::Success);
    assert_eq!(
        preview, "# demo\n\n## Install",
        "去掉 Script completed 输出头"
    );
    assert_eq!((*exit_code, *duration_ms), (Some(0), Some(118)));
    assert!(!truncated && full.is_none());

    // 结果消息独立成 tool 角色
    let result_msg = msgs
        .iter()
        .find(|m| {
            m.blocks.iter().any(
                |b| matches!(b, SessionBlock::ToolResult { call_id, .. } if call_id == "call_read"),
            )
        })
        .unwrap();
    assert_eq!(result_msg.role, "tool");
    assert_eq!(result_msg.id.as_deref(), Some("ctco_1"));
    let _ = path;
}

#[test]
fn load_messages_exec_falls_back_to_regex_and_splits_multi_commands() {
    let (_tmp, _path, msgs) = load_fixture(&rollout_fixture());

    // 正则兜底（D12）：rg 开头 → search
    let SessionBlock::ToolCall { kind, title, .. } = find_call(&msgs, "call_rg") else {
        unreachable!()
    };
    assert_eq!(
        (*kind, title.as_str()),
        (ToolKind::Search, "rg -n \"--legacy\" docs")
    );
    let SessionBlock::ToolResult {
        status,
        preview,
        duration_ms,
        ..
    } = find_result(&msgs, "call_rg")
    else {
        unreachable!()
    };
    assert_eq!(
        (*status, preview.as_str(), *duration_ms),
        (ToolStatus::Success, "", Some(42))
    );

    // 两条 CommandExecution → call_multi#1 / #2
    assert!(calls(&msgs)
        .iter()
        .all(|b| !matches!(b, SessionBlock::ToolCall { id, .. } if id == "call_multi")));
    let SessionBlock::ToolCall { title, .. } = find_call(&msgs, "call_multi#1") else {
        unreachable!()
    };
    assert_eq!(title, "git status");
    let SessionBlock::ToolCall { title, .. } = find_call(&msgs, "call_multi#2") else {
        unreachable!()
    };
    assert_eq!(title, "cargo test");
    let SessionBlock::ToolResult {
        status, preview, ..
    } = find_result(&msgs, "call_multi#1")
    else {
        unreachable!()
    };
    assert_eq!(
        (*status, preview.as_str()),
        (ToolStatus::Success, "On branch main")
    );
    let SessionBlock::ToolResult {
        status,
        exit_code,
        duration_ms,
        ..
    } = find_result(&msgs, "call_multi#2")
    else {
        unreachable!()
    };
    assert_eq!(
        (*status, *exit_code, *duration_ms),
        (ToolStatus::Error, Some(101), Some(3000))
    );

    // 没有调用可归属的 CommandExecution 单独成块；ImageView 成图片消息
    let SessionBlock::ToolCall {
        raw_name, title, ..
    } = find_call(&msgs, "exec-bg")
    else {
        unreachable!()
    };
    assert_eq!(
        (raw_name.as_str(), title.as_str()),
        ("CommandExecution", "pnpm install")
    );
    assert!(matches!(
        find_result(&msgs, "exec-bg"),
        SessionBlock::ToolResult {
            status: ToolStatus::Success,
            ..
        }
    ));
    assert!(msgs.iter().flat_map(|m| &m.blocks).any(|b| matches!(
        b,
        SessionBlock::Image { image } if matches!(&image.source, ImageSource::LocalFile { path } if path == "/p/shot.png")
    )));
}

#[test]
fn load_messages_apply_patch_uses_file_change_diff() {
    let (_tmp, path, msgs) = load_fixture(&rollout_fixture());

    // 两条加密思考合并为一个 redacted 块，并入 apply_patch 调用消息
    let patch_msg = msgs
        .iter()
        .find(|m| {
            m.blocks
                .iter()
                .any(|b| matches!(b, SessionBlock::ToolCall { id, .. } if id == "call_patch"))
        })
        .unwrap();
    assert_eq!(patch_msg.blocks.len(), 2);
    assert!(
        matches!(&patch_msg.blocks[0], SessionBlock::Thinking { redacted: true, text, .. } if text.is_empty())
    );
    assert_eq!(patch_msg.content, "[Tool: apply_patch] README.md");

    let SessionBlock::ToolCall {
        kind, title, diff, ..
    } = find_call(&msgs, "call_patch")
    else {
        unreachable!()
    };
    assert_eq!((*kind, title.as_str()), (ToolKind::Edit, "README.md"));
    let diff = diff.as_ref().unwrap();
    assert_eq!((diff.added, diff.removed), (3, 2));
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "/p/README.md");
    assert_eq!(diff.files[0].op, DiffOp::Update);
    let full = resolve(&path, diff.full.as_ref().unwrap());
    assert!(full.as_str().unwrap().starts_with("@@ -1,4 +1,5 @@"));

    let SessionBlock::ToolResult {
        status,
        preview,
        exit_code,
        duration_ms,
        ..
    } = find_result(&msgs, "call_patch")
    else {
        unreachable!()
    };
    assert_eq!(*status, ToolStatus::Success);
    assert_eq!(
        preview,
        "Success. Updated the following files:\nM README.md"
    );
    assert_eq!((*exit_code, *duration_ms), (Some(0), Some(64)));
}

#[test]
fn load_messages_handles_legacy_shell_output_and_truncation() {
    use serde_json::json;
    let long: String = (1..=40).map(|i| format!("line {i}\n")).collect();
    let legacy = json!({ "output": long, "metadata": { "exit_code": 2, "duration_seconds": 1.5 } })
        .to_string();
    let lines = vec![
        line(1, "response_item", json!({ "type": "message", "role": "user", "content": "run it" })),
        line(2, "response_item", json!({ "type": "function_call", "name": "shell",
            "arguments": "{\"command\":[\"bash\",\"-lc\",\"make\"]}", "call_id": "c1" })),
        line(3, "response_item", json!({ "type": "function_call_output", "call_id": "c1", "output": legacy })),
        // 键序不同的行：嗅探失败后走完整解析
        json!({ "payload": { "role": "assistant", "type": "message", "content": [{ "type": "output_text", "text": "ok" }] },
            "type": "response_item", "timestamp": ts(4) }).to_string(),
        "not json".to_string(),
    ];
    let (_tmp, path, msgs) = load_fixture(&lines);
    assert_eq!(msgs.len(), 4);
    let SessionBlock::ToolCall { title, .. } = find_call(&msgs, "c1") else {
        unreachable!()
    };
    assert_eq!(title, "make");
    let SessionBlock::ToolResult {
        status,
        exit_code,
        duration_ms,
        truncated,
        line_count,
        full,
        preview,
        ..
    } = find_result(&msgs, "c1")
    else {
        unreachable!()
    };
    assert_eq!(
        (*status, *exit_code, *duration_ms),
        (ToolStatus::Error, Some(2), Some(1500))
    );
    assert!(*truncated);
    assert_eq!(*line_count, 40);
    assert_eq!(preview.lines().count(), 12);
    assert!(resolve(&path, full.as_ref().unwrap())
        .as_str()
        .unwrap()
        .contains("line 40"));
    assert_eq!(msgs[3].content, "ok");
}
