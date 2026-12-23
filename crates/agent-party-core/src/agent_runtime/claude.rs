//! Claude Code 无头结构化协议适配器（`claude -p --input-format stream-json --output-format stream-json`）。
//!
//! 交接正文通过 stdin JSONL 管道直传，零临时文件、零命令行长度限制；
//! 原生会话持久化到 `~/.claude/projects/`，随后随时可用 `claude --resume <uuid>` 在终端接管。

use std::path::Path;
use std::process::Stdio;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{
    build_async_cli_command, resolve_cli_binary, RuntimeEvent, SeedSessionParams, SeedSessionResult,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ClaudeStreamUpdate {
    pub session_id: Option<String>,
    pub text_delta: Option<String>,
    pub assistant_text: Option<String>,
    pub result_text: Option<String>,
    pub error: Option<String>,
    pub is_done: bool,
}

/// 解析 Claude Code `--output-format stream-json` 的单行 JSONL 事件。
pub(crate) fn parse_claude_stream_line(line: &str) -> Option<ClaudeStreamUpdate> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let mut update = ClaudeStreamUpdate::default();

    if let Some(sid) = val.get("session_id").and_then(Value::as_str) {
        if !sid.trim().is_empty() {
            update.session_id = Some(sid.to_string());
        }
    }

    match val.get("type").and_then(Value::as_str) {
        Some("stream_event") => {
            // `--include-partial-messages` 实时文本增量
            if let Some(text) = val
                .pointer("/event/delta/text")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                update.text_delta = Some(text.to_string());
            }
        }
        Some("assistant") => {
            if let Some(content) = val.pointer("/message/content").and_then(Value::as_array) {
                let texts: Vec<&str> = content
                    .iter()
                    .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|item| item.get("text").and_then(Value::as_str))
                    .collect();
                if !texts.is_empty() {
                    update.assistant_text = Some(texts.join(""));
                }
            }
        }
        Some("result") => {
            update.is_done = true;
            let is_error = val
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || val.get("subtype").and_then(Value::as_str) == Some("error_during_execution");
            if is_error {
                let msg = val
                    .get("result")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        val.get("errors")
                            .and_then(Value::as_array)
                            .and_then(|arr| arr.first())
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("Claude Code returned an error during handoff");
                update.error = Some(msg.to_string());
            } else if let Some(res) = val.get("result").and_then(Value::as_str) {
                update.result_text = Some(res.to_string());
            }
        }
        _ => {}
    }

    Some(update)
}

pub(crate) fn build_claude_seed_args(
    session_id: &str,
    session_title: Option<&str>,
    read_only_seed: bool,
    resume_existing: bool,
) -> Vec<String> {
    let mut args = vec!["-p".to_string()];
    if resume_existing {
        args.push("--resume".to_string());
        args.push(session_id.to_string());
    } else {
        args.push("--session-id".to_string());
        args.push(session_id.to_string());
    }
    args.extend([
        "--input-format".to_string(),
        "stream-json".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--include-partial-messages".to_string(),
    ]);

    if !resume_existing {
        if let Some(title) = session_title.map(str::trim).filter(|t| !t.is_empty()) {
            // 避免超长标题影响命令行
            let short: String = title.chars().take(80).collect();
            args.push("--name".to_string());
            args.push(short);
        }
    }

    if read_only_seed {
        // 纯吸收上下文并确认理解：禁用工具调用，快速安全，且不影响后续 `--resume` 正常使用全部工具
        args.push("--tools".to_string());
        args.push(String::new());
    } else {
        // 带用户新指示时默认以 plan 只读护栏首轮执行，避免未经确认直接改文件
        args.push("--permission-mode".to_string());
        args.push("plan".to_string());
    }

    args
}

pub(crate) fn build_claude_user_message_line(prompt: &str) -> Result<String, String> {
    let payload = json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": prompt
        }
    });
    let mut line = serde_json::to_string(&payload)
        .map_err(|e| format!("Failed to encode Claude input: {e}"))?;
    line.push('\n');
    Ok(line)
}

pub async fn seed_session<F>(
    params: &SeedSessionParams,
    on_event: &mut F,
) -> Result<SeedSessionResult, String>
where
    F: FnMut(RuntimeEvent) + Send,
{
    let binary =
        resolve_cli_binary("claude").map_err(|e| format!("Claude Code CLI not found: {e}"))?;

    let (target_id, resume_existing) = match params
        .resume_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(existing) => (existing.to_string(), true),
        None => (uuid::Uuid::new_v4().to_string(), false),
    };
    let args = build_claude_seed_args(
        &target_id,
        params.session_title.as_deref(),
        params.read_only_seed,
        resume_existing,
    );
    let cwd_path = params.cwd.as_deref().map(Path::new);

    on_event(RuntimeEvent::Status {
        message: if resume_existing {
            "Resuming prior Claude Code session with incremental delta…".into()
        } else {
            "Starting Claude Code session via stream-json…".into()
        },
    });

    let mut cmd = build_async_cli_command(&binary, &args, cwd_path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = super::spawn_managed_cli(cmd, "Claude Code CLI")?;

    let mut stdin = child
        .inner_mut()
        .stdin
        .take()
        .ok_or_else(|| "Failed to acquire Claude stdin pipe".to_string())?;
    let stdout = child
        .inner_mut()
        .stdout
        .take()
        .ok_or_else(|| "Failed to acquire Claude stdout pipe".to_string())?;
    let mut stderr = child
        .inner_mut()
        .stderr
        .take()
        .ok_or_else(|| "Failed to acquire Claude stderr pipe".to_string())?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let input_line = build_claude_user_message_line(&params.prompt)?;
    stdin
        .write_all(input_line.as_bytes())
        .await
        .map_err(|e| format!("Failed to send handoff prompt to Claude: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed to flush Claude stdin: {e}"))?;
    drop(stdin);

    let mut effective_session_id = target_id;
    let mut session_announced = false;
    let mut streamed_text = String::new();
    let mut fallback_text = String::new();
    let mut stream_error: Option<String> = None;

    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(update) = parse_claude_stream_line(&line) {
            if let Some(sid) = update.session_id {
                effective_session_id = sid;
                if !session_announced {
                    session_announced = true;
                    on_event(RuntimeEvent::SessionCreated {
                        session_id: effective_session_id.clone(),
                        resume_command: format!("claude --resume {effective_session_id}"),
                    });
                }
            }
            if let Some(delta) = update.text_delta {
                streamed_text.push_str(&delta);
                on_event(RuntimeEvent::TextDelta { text: delta });
            }
            if let Some(text) = update.assistant_text {
                if !text.is_empty() {
                    fallback_text = text;
                }
            }
            if let Some(res) = update.result_text {
                if !res.is_empty() {
                    fallback_text = res;
                }
            }
            if let Some(err) = update.error {
                stream_error = Some(err);
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed while waiting for Claude Code: {e}"))?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = stream_error {
        return Err(err);
    }
    if !status.success() {
        let detail = stderr_text.trim();
        return Err(if detail.is_empty() {
            format!("Claude Code exited with status {status}")
        } else {
            format!("Claude Code failed: {detail}")
        });
    }

    let resume_command = format!("claude --resume {effective_session_id}");
    if !session_announced {
        on_event(RuntimeEvent::SessionCreated {
            session_id: effective_session_id.clone(),
            resume_command: resume_command.clone(),
        });
    }

    let reply_preview = if !streamed_text.trim().is_empty() {
        streamed_text.trim().to_string()
    } else {
        fallback_text.trim().to_string()
    };

    on_event(RuntimeEvent::Completed {
        session_id: effective_session_id.clone(),
        resume_command: resume_command.clone(),
        reply_preview: reply_preview.clone(),
    });

    Ok(SeedSessionResult {
        session_id: effective_session_id,
        resume_command,
        reply_preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stream_delta_assistant_and_result_events() {
        let delta_line = r#"{"type":"stream_event","session_id":"11111111-2222-3333-4444-555555555555","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Ready to continue."}}}"#;
        let parsed = parse_claude_stream_line(delta_line).expect("parse delta");
        assert_eq!(
            parsed.session_id.as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
        assert_eq!(parsed.text_delta.as_deref(), Some("Ready to continue."));

        let result_line = r#"{"type":"result","subtype":"success","is_error":false,"session_id":"11111111-2222-3333-4444-555555555555","result":"Summary confirmed."}"#;
        let res = parse_claude_stream_line(result_line).expect("parse result");
        assert!(res.is_done);
        assert_eq!(res.result_text.as_deref(), Some("Summary confirmed."));
        assert!(res.error.is_none());

        let err_line = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Invalid API key"}"#;
        let err = parse_claude_stream_line(err_line).expect("parse error");
        assert!(err.is_done);
        assert_eq!(err.error.as_deref(), Some("Invalid API key"));
    }

    #[test]
    fn builds_safe_args_for_read_only_vs_custom_instruction_seed() {
        let ro = build_claude_seed_args("abc-uuid", Some("Fix login"), true, false);
        assert!(ro.contains(&"--session-id".to_string()));
        assert!(ro.contains(&"--tools".to_string()));
        assert!(ro.contains(&"".to_string()));
        assert!(ro.contains(&"--name".to_string()));
        assert!(ro.contains(&"Fix login".to_string()));

        let custom = build_claude_seed_args("abc-uuid", None, false, false);
        assert!(custom.contains(&"--permission-mode".to_string()));
        assert!(custom.contains(&"plan".to_string()));

        let switch_back = build_claude_seed_args("prior-uuid", Some("Ignored"), true, true);
        assert!(switch_back.contains(&"--resume".to_string()));
        assert!(switch_back.contains(&"prior-uuid".to_string()));
        assert!(!switch_back.contains(&"--session-id".to_string()));
        assert!(!switch_back.contains(&"--name".to_string()));
    }

    #[test]
    fn encodes_multiline_prompt_as_single_jsonl_line() {
        let line = build_claude_user_message_line("line1\n\"quoted\" %PATH% ^caret").unwrap();
        assert!(line.ends_with('\n'));
        assert_eq!(line.lines().count(), 1);
        let decoded: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            decoded.pointer("/message/content").and_then(Value::as_str),
            Some("line1\n\"quoted\" %PATH% ^caret")
        );
    }
}
