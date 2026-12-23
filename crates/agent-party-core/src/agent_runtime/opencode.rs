//! OpenCode 无头结构化协议适配器（stdin 管道 + `opencode run --format json`）。
//!
//! - 不传位置消息参数时，`opencode run` 自动完整读取 stdin（无命令行长度限制、零临时文件）；
//! - 支持切回原会话增量同步（`--session <session_id>`）；
//! - 从输出 JSONL 的 `sessionID` 字段精确获取原生会话 ID，随后可直接 `opencode -s <id>` 接管。

use std::path::Path;
use std::process::Stdio;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{
    build_async_cli_command, resolve_cli_binary, RuntimeEvent, SeedSessionParams, SeedSessionResult,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OpenCodeStreamUpdate {
    pub session_id: Option<String>,
    pub text_delta: Option<String>,
    pub error: Option<String>,
}

/// 解析 `opencode run --format json` 的单行 JSONL 事件。
pub(crate) fn parse_opencode_stream_line(line: &str) -> Option<OpenCodeStreamUpdate> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let mut update = OpenCodeStreamUpdate::default();

    if let Some(sid) = val
        .get("sessionID")
        .or_else(|| val.get("sessionId"))
        .or_else(|| val.get("session_id"))
        .or_else(|| val.pointer("/part/sessionID"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        update.session_id = Some(sid.to_string());
    }

    match val.get("type").and_then(Value::as_str) {
        Some("text") => {
            if let Some(text) = val
                .pointer("/part/text")
                .or_else(|| val.get("text"))
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                update.text_delta = Some(text.to_string());
            }
        }
        Some("error") => {
            let msg = val
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| val.get("message").and_then(Value::as_str))
                .unwrap_or("OpenCode returned an error during handoff");
            update.error = Some(msg.to_string());
        }
        _ => {}
    }

    Some(update)
}

pub(crate) fn build_opencode_seed_args(
    session_title: Option<&str>,
    resume_session_id: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "run".to_string(),
        "--format".to_string(),
        "json".to_string(),
    ];
    if let Some(sid) = resume_session_id.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--session".to_string());
        args.push(sid.to_string());
    } else if let Some(title) = session_title.map(str::trim).filter(|t| !t.is_empty()) {
        let short: String = title.chars().take(80).collect();
        args.push("--title".to_string());
        args.push(short);
    }
    args
}

pub async fn seed_session<F>(
    params: &SeedSessionParams,
    on_event: &mut F,
) -> Result<SeedSessionResult, String>
where
    F: FnMut(RuntimeEvent) + Send,
{
    let binary =
        resolve_cli_binary("opencode").map_err(|e| format!("OpenCode CLI not found: {e}"))?;
    let args = build_opencode_seed_args(
        params.session_title.as_deref(),
        params.resume_session_id.as_deref(),
    );
    let cwd_path = params.cwd.as_deref().map(Path::new);

    on_event(RuntimeEvent::Status {
        message: if params.resume_session_id.is_some() {
            "Resuming prior OpenCode session with incremental delta…".into()
        } else {
            "Starting OpenCode session via JSON stream…".into()
        },
    });

    let mut cmd = build_async_cli_command(&binary, &args, cwd_path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = super::spawn_managed_cli(cmd, "OpenCode CLI")?;

    let mut stdin = child
        .inner_mut()
        .stdin
        .take()
        .ok_or_else(|| "Failed to acquire OpenCode stdin pipe".to_string())?;
    let stdout = child
        .inner_mut()
        .stdout
        .take()
        .ok_or_else(|| "Failed to acquire OpenCode stdout pipe".to_string())?;
    let mut stderr = child
        .inner_mut()
        .stderr
        .take()
        .ok_or_else(|| "Failed to acquire OpenCode stderr pipe".to_string())?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    stdin
        .write_all(params.prompt.as_bytes())
        .await
        .map_err(|e| format!("Failed to send handoff prompt to OpenCode: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed to flush OpenCode stdin: {e}"))?;
    drop(stdin);

    let mut effective_session_id = params.resume_session_id.clone();
    let mut session_announced = false;
    let mut streamed_text = String::new();
    let mut stream_error: Option<String> = None;

    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(update) = parse_opencode_stream_line(&line) {
            if let Some(sid) = update.session_id {
                effective_session_id = Some(sid.clone());
                if !session_announced {
                    session_announced = true;
                    on_event(RuntimeEvent::SessionCreated {
                        session_id: sid.clone(),
                        resume_command: format!("opencode -s {sid}"),
                    });
                }
            }
            if let Some(delta) = update.text_delta {
                streamed_text.push_str(&delta);
                on_event(RuntimeEvent::TextDelta { text: delta });
            }
            if let Some(err) = update.error {
                stream_error = Some(err);
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed while waiting for OpenCode: {e}"))?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = stream_error {
        return Err(err);
    }
    if !status.success() {
        let detail = stderr_text.trim();
        return Err(if detail.is_empty() {
            format!("OpenCode exited with status {status}")
        } else {
            format!("OpenCode failed: {detail}")
        });
    }

    let session_id = effective_session_id
        .ok_or_else(|| "OpenCode finished without returning a sessionID".to_string())?;
    let resume_command = format!("opencode -s {session_id}");
    if !session_announced {
        on_event(RuntimeEvent::SessionCreated {
            session_id: session_id.clone(),
            resume_command: resume_command.clone(),
        });
    }

    let reply_preview = streamed_text.trim().to_string();
    on_event(RuntimeEvent::Completed {
        session_id: session_id.clone(),
        resume_command: resume_command.clone(),
        reply_preview: reply_preview.clone(),
    });

    Ok(SeedSessionResult {
        session_id,
        resume_command,
        reply_preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_text_and_error_jsonl_events() {
        let text = parse_opencode_stream_line(
            r#"{"type":"text","timestamp":1730000,"sessionID":"ses_abc123","part":{"type":"text","text":"Context received."}}"#,
        )
        .expect("text");
        assert_eq!(text.session_id.as_deref(), Some("ses_abc123"));
        assert_eq!(text.text_delta.as_deref(), Some("Context received."));

        let err = parse_opencode_stream_line(
            r#"{"type":"error","timestamp":1730001,"sessionID":"ses_abc123","error":{"type":"auth","message":"Missing provider key"}}"#,
        )
        .expect("err");
        assert_eq!(err.error.as_deref(), Some("Missing provider key"));
    }

    #[test]
    fn builds_args_for_fresh_vs_resume_session() {
        assert_eq!(
            build_opencode_seed_args(Some("Fix bug"), None),
            vec!["run", "--format", "json", "--title", "Fix bug"]
        );
        assert_eq!(
            build_opencode_seed_args(Some("Ignored"), Some("ses_99")),
            vec!["run", "--format", "json", "--session", "ses_99"]
        );
    }
}
