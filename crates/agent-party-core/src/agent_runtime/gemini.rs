//! Gemini CLI 无头结构化协议适配器（stdin 管道 + `gemini --output-format stream-json`）。
//!
//! - 全量交接正文通过 stdin 管道直传，零临时文件、零命令行长度限制；
//! - 支持切回原会话增量同步（`--resume <session_id>`）；
//! - 从 `init` JSONL 事件获取精确 `session_id`，随后可直接 `gemini --resume <id>` 接管。

use std::path::Path;
use std::process::Stdio;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{
    build_async_cli_command, resolve_cli_binary, RuntimeEvent, SeedSessionParams, SeedSessionResult,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct GeminiStreamUpdate {
    pub session_id: Option<String>,
    pub text_delta: Option<String>,
    pub assistant_text: Option<String>,
    pub error: Option<String>,
    pub is_done: bool,
}

/// 解析 Gemini CLI `--output-format stream-json` 的单行 JSONL 事件。
pub(crate) fn parse_gemini_stream_line(line: &str) -> Option<GeminiStreamUpdate> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let mut update = GeminiStreamUpdate::default();

    if let Some(sid) = val
        .get("session_id")
        .or_else(|| val.get("sessionId"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        update.session_id = Some(sid.to_string());
    }

    match val.get("type").and_then(Value::as_str) {
        Some("init") => {}
        Some("message") => {
            let role = val.get("role").and_then(Value::as_str).unwrap_or("");
            if matches!(role, "assistant" | "model") {
                let text = val
                    .get("content")
                    .and_then(Value::as_str)
                    .or_else(|| val.get("text").and_then(Value::as_str))
                    .unwrap_or("");
                if !text.is_empty() {
                    if val.get("delta").and_then(Value::as_bool).unwrap_or(false) {
                        update.text_delta = Some(text.to_string());
                    } else {
                        update.assistant_text = Some(text.to_string());
                    }
                }
            }
        }
        Some("error") => {
            let msg = val
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| val.pointer("/error/message").and_then(Value::as_str))
                .unwrap_or("Gemini CLI returned an error");
            update.error = Some(msg.to_string());
        }
        Some("result") => {
            update.is_done = true;
            if let Some(err) = val
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| {
                    (val.get("status").and_then(Value::as_str) == Some("error"))
                        .then_some("Gemini CLI handoff failed")
                })
            {
                update.error = Some(err.to_string());
            } else if let Some(resp) = val.get("response").and_then(Value::as_str) {
                if !resp.trim().is_empty() {
                    update.assistant_text = Some(resp.to_string());
                }
            }
        }
        _ => {}
    }

    Some(update)
}

pub(crate) fn build_gemini_seed_args(resume_session_id: Option<&str>) -> Vec<String> {
    let mut args = vec!["--output-format".to_string(), "stream-json".to_string()];
    if let Some(sid) = resume_session_id.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--resume".to_string());
        args.push(sid.to_string());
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
    let binary = resolve_cli_binary("gemini").map_err(|e| format!("Gemini CLI not found: {e}"))?;
    let args = build_gemini_seed_args(params.resume_session_id.as_deref());
    let cwd_path = params.cwd.as_deref().map(Path::new);

    on_event(RuntimeEvent::Status {
        message: if params.resume_session_id.is_some() {
            "Resuming prior Gemini CLI session with incremental delta…".into()
        } else {
            "Starting Gemini CLI session via stream-json…".into()
        },
    });

    let mut cmd = build_async_cli_command(&binary, &args, cwd_path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = super::spawn_managed_cli(cmd, "Gemini CLI")?;

    let mut stdin = child
        .inner_mut()
        .stdin
        .take()
        .ok_or_else(|| "Failed to acquire Gemini stdin pipe".to_string())?;
    let stdout = child
        .inner_mut()
        .stdout
        .take()
        .ok_or_else(|| "Failed to acquire Gemini stdout pipe".to_string())?;
    let mut stderr = child
        .inner_mut()
        .stderr
        .take()
        .ok_or_else(|| "Failed to acquire Gemini stderr pipe".to_string())?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    stdin
        .write_all(params.prompt.as_bytes())
        .await
        .map_err(|e| format!("Failed to send handoff prompt to Gemini CLI: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed to flush Gemini CLI stdin: {e}"))?;
    drop(stdin);

    let mut effective_session_id = params.resume_session_id.clone();
    let mut session_announced = false;
    let mut streamed_text = String::new();
    let mut fallback_text = String::new();
    let mut stream_error: Option<String> = None;

    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(update) = parse_gemini_stream_line(&line) {
            if let Some(sid) = update.session_id {
                effective_session_id = Some(sid.clone());
                if !session_announced {
                    session_announced = true;
                    on_event(RuntimeEvent::SessionCreated {
                        session_id: sid.clone(),
                        resume_command: format!("gemini --resume {sid}"),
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
            if let Some(err) = update.error {
                stream_error = Some(err);
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed while waiting for Gemini CLI: {e}"))?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = stream_error {
        return Err(err);
    }
    if !status.success() {
        let detail = stderr_text.trim();
        return Err(if detail.is_empty() {
            format!("Gemini CLI exited with status {status}")
        } else {
            format!("Gemini CLI failed: {detail}")
        });
    }

    let session_id = effective_session_id.unwrap_or_else(|| "latest".to_string());
    let resume_command = format!("gemini --resume {session_id}");
    if !session_announced {
        on_event(RuntimeEvent::SessionCreated {
            session_id: session_id.clone(),
            resume_command: resume_command.clone(),
        });
    }

    let reply_preview = if !streamed_text.trim().is_empty() {
        streamed_text.trim().to_string()
    } else {
        fallback_text.trim().to_string()
    };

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
    fn parses_gemini_init_delta_and_result_events() {
        let init = parse_gemini_stream_line(
            r#"{"type":"init","session_id":"gem_123","model":"gemini-2.5-pro"}"#,
        )
        .expect("init");
        assert_eq!(init.session_id.as_deref(), Some("gem_123"));

        let delta = parse_gemini_stream_line(
            r#"{"type":"message","role":"assistant","content":"Ready.","delta":true}"#,
        )
        .expect("delta");
        assert_eq!(delta.text_delta.as_deref(), Some("Ready."));

        let err = parse_gemini_stream_line(
            r#"{"type":"result","status":"error","error":{"message":"Quota limit"}}"#,
        )
        .expect("err");
        assert!(err.is_done);
        assert_eq!(err.error.as_deref(), Some("Quota limit"));
    }

    #[test]
    fn builds_args_with_optional_resume_id() {
        assert_eq!(
            build_gemini_seed_args(None),
            vec!["--output-format", "stream-json"]
        );
        assert_eq!(
            build_gemini_seed_args(Some("gem_42")),
            vec!["--output-format", "stream-json", "--resume", "gem_42"]
        );
    }
}
