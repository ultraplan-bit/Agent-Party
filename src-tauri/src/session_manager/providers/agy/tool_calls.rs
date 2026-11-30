//! 原生工具参数映射、输出类型匹配和 shell 退出状态识别。

use crate::session_manager::model::{DiffOp, SessionBlock, ToolKind};
use crate::session_manager::providers::blocks::{self, ToolSource};
use crate::session_manager::providers::utils::JsonlSpan;
use serde_json::Value;

pub(super) fn is_typed_tool_result(step: &Value, raw_name: &str) -> bool {
    let Some(kind) = step["type"].as_str() else {
        return false;
    };
    if kind == "GENERIC" {
        return true;
    }
    if kind == "ERROR_MESSAGE"
        && step["source"]
            .as_str()
            .is_none_or(|source| source == "SYSTEM")
    {
        return true;
    }
    if step["source"].as_str() != Some("MODEL") || kind == "PLANNER_RESPONSE" {
        return false;
    }
    match raw_name {
        "replace_file_content"
        | "edit_file"
        | "multi_replace_file_content"
        | "write_to_file"
        | "write_file" => kind == "CODE_ACTION",
        "list_dir" => kind == "LIST_DIRECTORY",
        "run_command" | "run_shell_command" => matches!(kind, "RUN_COMMAND" | "RUN_SHELL_COMMAND"),
        _ => kind.eq_ignore_ascii_case(raw_name),
    }
}

/// `DONE` describes the tool step, not the process's exit status. Only inspect shell
/// metadata before `Output:` / `Command output:`, never arbitrary stdout or file contents.
pub(super) fn antigravity_command_exit_code(step: &Value, output: &str) -> Option<i32> {
    if let Some(code) = step
        .get("exit_code")
        .and_then(Value::as_i64)
        .and_then(|code| i32::try_from(code).ok())
    {
        return Some(code);
    }
    if !output.trim_start().starts_with("Created At:") {
        return None;
    }
    for line in output.lines().take(12).map(str::trim) {
        if matches!(line, "Output:" | "Command Output:" | "Command output:") {
            break;
        }
        if let Some(code) = line.strip_prefix("The command failed with exit code:") {
            return code.trim().parse().ok();
        }
        if let Some(code) = line
            .strip_prefix("Command exited with code ")
            .map(|s| s.trim_end_matches('.'))
        {
            return code.trim().parse().ok();
        }
        if line == "The command completed successfully." {
            return Some(0);
        }
    }
    None
}

fn raw_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v[*k].as_str())
}

pub(super) fn agy_tool_call(
    call_id: &str,
    raw_name: &str,
    args: &Value,
    span: JsonlSpan,
    idx: usize,
) -> SessionBlock {
    let args_pointer = format!("/tool_calls/{idx}/args");
    let str_in = |keys: &[&str]| blocks::str_field(args, keys);
    let line_in = |keys: &[&str]| str_in(keys).map(blocks::one_line_title);
    let title_in = |keys: &[&str]| line_in(keys).unwrap_or_default();
    let u64_in = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            let v = args.get(*k)?;
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
    };
    let path = str_in(&[
        "AbsolutePath",
        "TargetFile",
        "File",
        "Path",
        "file_path",
        "filePath",
        "path",
    ])
    .unwrap_or("");

    let mut server = None;
    let mut diff = None;
    let mapped = match raw_name {
        "invoke_subagent" | "send_message" | "manage_subagents" | "define_subagent" => Some((
            ToolKind::Agent,
            title_in(&[
                "Role",
                "role",
                "Recipient",
                "recipient",
                "Action",
                "action",
                "Name",
                "name",
                "Prompt",
                "prompt",
            ]),
            line_in(&[
                "TypeName",
                "type_name",
                "Message",
                "message",
                "ConversationId",
                "conversation_id",
                "Target",
                "Description",
            ]),
        )),
        "read_board" | "swarm" | "swarm_wait" | "post_message" => {
            let title = line_in(&["action", "Action"]).unwrap_or_else(|| raw_name.to_string());
            let detail = line_in(&["text", "message", "Message", "name", "target"])
                .or_else(|| u64_in(&["since"]).map(|n| format!("since {n}")))
                .filter(|d| d != &title);
            Some((ToolKind::Agent, title, detail))
        }
        "run_command" | "run_shell_command" => {
            let cmd = str_in(&["CommandLine", "command", "cmd"]).unwrap_or_default();
            Some((
                blocks::refine_shell_kind(cmd),
                blocks::title_shell(cmd),
                line_in(&["toolSummary", "Cwd", "cwd", "description"]),
            ))
        }
        "command_status" | "manage_task" | "send_command_input" => {
            let title = title_in(&["CommandId", "TaskId", "Action", "action"]);
            let detail = line_in(&["Input", "Status", "Action", "action"]).filter(|d| d != &title);
            Some((ToolKind::Shell, title, detail))
        }
        "view_file" | "read_file" | "view_file_outline" | "view_code_item" => {
            let detail = match (
                u64_in(&["StartLine", "start_line", "offset"]),
                u64_in(&["EndLine", "end_line"]),
            ) {
                (Some(s), Some(e)) => Some(format!(":{s}-{e}")),
                (Some(s), None) => Some(format!(":{s}")),
                (None, Some(e)) => Some(format!(":1-{e}")),
                (None, None) => line_in(&["NodePath"]).or_else(|| {
                    let items: Vec<&str> = args["NodePaths"]
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    (!items.is_empty()).then(|| blocks::title_web(&items))
                }),
            };
            Some((ToolKind::Read, blocks::title_path(path), detail))
        }
        "replace_file_content" | "edit_file" | "multi_replace_file_content" => {
            let pair_counts = |item: &Value| {
                Some(blocks::line_change_counts(
                    raw_str(item, &["TargetContent", "Target", "old_string"])?,
                    raw_str(item, &["ReplacementContent", "Replacement", "new_string"])?,
                ))
            };
            let counts = match args["ReplacementChunks"].as_array() {
                Some(chunks) if !chunks.is_empty() => {
                    chunks
                        .iter()
                        .map(pair_counts)
                        .try_fold((0u32, 0u32), |(a, r), counts| {
                            let (x, y) = counts?;
                            Some((a.saturating_add(x), r.saturating_add(y)))
                        })
                }
                Some(_) => None,
                None => pair_counts(args),
            };
            diff = counts.filter(|_| !path.is_empty()).map(|(added, removed)| {
                blocks::single_file_diff(path, DiffOp::Update, added, removed)
            });
            Some((
                ToolKind::Edit,
                blocks::title_path(path),
                line_in(&["Instruction", "Description"]),
            ))
        }
        "write_to_file" | "write_file" => {
            diff = raw_str(args, &["CodeContent", "Content", "content"])
                .filter(|_| !path.is_empty())
                .map(|code| {
                    let added = u32::try_from(code.lines().count()).unwrap_or(u32::MAX);
                    let op = if args["Append"].as_bool() == Some(true) {
                        DiffOp::Update
                    } else {
                        DiffOp::Add
                    };
                    blocks::single_file_diff(path, op, added, 0)
                });
            Some((
                ToolKind::Write,
                blocks::title_path(path),
                line_in(&["Description"]),
            ))
        }
        "grep_search" | "find_by_name" | "list_dir" => {
            let pattern = line_in(&["Query", "Pattern", "query", "pattern"]);
            let dir = line_in(&[
                "SearchPath",
                "SearchDirectory",
                "DirectoryPath",
                "path",
                "dir_path",
            ]);
            let (title, detail) = match (pattern, dir) {
                (Some(p), d) => (p, d),
                (None, Some(d)) => (d, None),
                (None, None) => (String::new(), None),
            };
            Some((ToolKind::Search, title, detail))
        }
        "search_marketplace" => {
            let queries: Vec<&str> = args["queries"]
                .as_array()
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let title = if queries.is_empty() {
                title_in(&["query", "Query"])
            } else {
                blocks::title_web(&queries)
            };
            Some((ToolKind::Search, title, line_in(&["kind", "Kind"])))
        }
        "search_web" | "read_url_content" => Some((
            ToolKind::Web,
            title_in(&["query", "Query", "Url", "url"]),
            line_in(&["domain", "Domain"]),
        )),
        "webview_browser" | "browser_subagent" => Some((
            ToolKind::Web,
            title_in(&[
                "intention",
                "Intention",
                "Task",
                "task",
                "url",
                "Url",
                "script",
            ]),
            line_in(&["observation", "Observation", "RecordingName"]),
        )),
        "ask_question" | "ask_permission" => {
            let question = args
                .pointer("/questions/0/question")
                .and_then(Value::as_str)
                .or_else(|| str_in(&["Action", "question", "prompt"]));
            Some((
                ToolKind::Ask,
                question.map(blocks::title_ask).unwrap_or_default(),
                line_in(&["Target", "Reason"]),
            ))
        }
        "generate_image" => Some((
            ToolKind::Other,
            raw_name.to_string(),
            line_in(&["ImageName", "toolSummary", "Prompt"]),
        )),
        "call_mcp_tool" | "list_resources" | "read_resource" => {
            let srv = str_in(&["ServerName", "server_name", "server"]);
            server = srv.map(str::to_string);
            let tool = str_in(&["ToolName", "tool_name", "tool"]).unwrap_or(raw_name);
            let title = match srv {
                Some(srv) => blocks::title_mcp(srv, tool),
                None => blocks::one_line_title(tool),
            };
            let detail = if raw_name == "call_mcp_tool" {
                args.get("Arguments")
                    .and_then(blocks::first_string_field)
                    .or_else(|| line_in(&["Arguments"]))
            } else {
                line_in(&["Uri", "uri"])
            };
            Some((ToolKind::Mcp, title, detail))
        }
        name if name.starts_with("mcp_") && !name.starts_with("mcp__") => {
            let rest = &name["mcp_".len()..];
            let (srv, tool) = rest.split_once('_').unwrap_or((rest, rest));
            server = Some(srv.to_string());
            let detail = line_in(&["toolSummary", "query", "chunk_id", "uri"])
                .or_else(|| blocks::first_string_field(args));
            Some((ToolKind::Mcp, blocks::title_mcp(srv, tool), detail))
        }
        _ => None,
    };

    if let Some((kind, title, detail)) = mapped {
        let preview = blocks::input_preview(args);
        SessionBlock::ToolCall {
            id: call_id.to_string(),
            raw_name: raw_name.to_string(),
            kind,
            title,
            detail,
            server,
            input_preview: preview.text,
            input_total_len: preview.total_len,
            input_full: preview.truncated.then(|| span.content_ref(args_pointer)),
            diff,
            by_user: false,
        }
    } else {
        blocks::tool_call_block(ToolSource::Generic, call_id, raw_name, args, || {
            Some(span.content_ref(args_pointer))
        })
    }
}
