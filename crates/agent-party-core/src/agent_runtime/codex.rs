//! Codex CLI 无头结构化协议适配器（`codex app-server` JSON-RPC 2.0 over stdio）。
//!
//! 通过官方 `initialize` → `initialized` → `thread/start` → `turn/start` 协议直传交接上下文：
//! - 零临时文件、零 Windows `codex.cmd` 8191 字节命令行上限；
//! - 精确拿回官方 `thread.sessionId` / `thread.id`，随后可直接 `codex resume <id>` 接管。

use std::path::Path;
use std::process::Stdio;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{
    build_async_cli_command, resolve_cli_binary, RuntimeEvent, SeedSessionParams, SeedSessionResult,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CodexRpcMessage {
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<String>,
    },
    AgentTextDelta(String),
    AgentItemCompleted(String),
    TurnCompleted {
        error: Option<String>,
    },
    Ignored,
}

/// 解析 `codex app-server` 输出的一行 JSON-RPC 消息（响应或通知）。
pub(crate) fn parse_codex_rpc_line(line: &str) -> Option<CodexRpcMessage> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;

    // 1. 响应消息（带 id 且无 method，或带 result/error）
    if let Some(id) = val.get("id").and_then(Value::as_u64) {
        if val.get("method").is_none() {
            let error = val.get("error").map(|err| {
                err.get("message")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| err.to_string())
            });
            return Some(CodexRpcMessage::Response {
                id,
                result: val.get("result").cloned(),
                error,
            });
        }
    }

    // 2. 服务端通知
    let method = val.get("method").and_then(Value::as_str)?;
    let params = val.get("params");

    match method {
        "item/agentMessage/delta" => {
            let delta = params
                .and_then(|p| {
                    p.get("delta")
                        .and_then(Value::as_str)
                        .or_else(|| p.get("text").and_then(Value::as_str))
                })
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Some(delta.map_or(CodexRpcMessage::Ignored, CodexRpcMessage::AgentTextDelta))
        }
        "item/completed" => {
            let text = params.and_then(extract_agent_message_text);
            Some(text.map_or(
                CodexRpcMessage::Ignored,
                CodexRpcMessage::AgentItemCompleted,
            ))
        }
        "turn/completed" => {
            let error = params.and_then(|p| {
                let turn = p.get("turn").unwrap_or(p);
                let status = turn.get("status").and_then(Value::as_str);
                let err_val = turn.get("error").filter(|v| !v.is_null());
                if let Some(ev) = err_val {
                    return Some(
                        ev.get("message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| ev.to_string()),
                    );
                }
                if matches!(status, Some("failed" | "error" | "interrupted")) {
                    return Some(format!(
                        "Codex turn ended with status: {}",
                        status.unwrap_or("failed")
                    ));
                }
                None
            });
            Some(CodexRpcMessage::TurnCompleted { error })
        }
        _ => Some(CodexRpcMessage::Ignored),
    }
}

fn extract_agent_message_text(params: &Value) -> Option<String> {
    let item = params.get("item").unwrap_or(params);
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    if !matches!(item_type, "agentMessage" | "agent_message" | "message") {
        return None;
    }
    if let Some(text) = item.get("text").and_then(Value::as_str) {
        if !text.trim().is_empty() {
            return Some(text.to_string());
        }
    }
    if let Some(parts) = item.get("content").and_then(Value::as_array) {
        let joined: Vec<&str> = parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect();
        if !joined.is_empty() {
            return Some(joined.join(""));
        }
    }
    None
}

/// 从 `thread/start` 响应中提取 `(thread_id, session_id)`。
/// Codex 官方文档指出 `thread.sessionId` 标识会话树根，缺失时回退 `thread.id`。
pub(crate) fn extract_thread_ids(result: &Value) -> Option<(String, String)> {
    let thread = result.get("thread")?;
    let thread_id = thread.get("id").and_then(Value::as_str)?.to_string();
    let session_id = thread
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| thread_id.clone());
    Some((thread_id, session_id))
}

async fn write_rpc_line<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    value: &Value,
) -> Result<(), String> {
    let mut encoded =
        serde_json::to_string(value).map_err(|e| format!("Failed to serialize Codex RPC: {e}"))?;
    encoded.push('\n');
    writer
        .write_all(encoded.as_bytes())
        .await
        .map_err(|e| format!("Failed to write to Codex app-server: {e}"))?;
    writer
        .flush()
        .await
        .map_err(|e| format!("Failed to flush Codex app-server stdin: {e}"))
}

async fn wait_for_response(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    expected_id: u64,
) -> Result<Value, String> {
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(CodexRpcMessage::Response { id, result, error }) = parse_codex_rpc_line(&line) {
            if id == expected_id {
                if let Some(err) = error {
                    return Err(format!("Codex app-server error: {err}"));
                }
                return Ok(result.unwrap_or(Value::Null));
            }
        }
    }
    Err(format!(
        "Codex app-server closed stdout before responding to request #{expected_id}"
    ))
}

pub async fn seed_session<F>(
    params: &SeedSessionParams,
    on_event: &mut F,
) -> Result<SeedSessionResult, String>
where
    F: FnMut(RuntimeEvent) + Send,
{
    let binary = resolve_cli_binary("codex").map_err(|e| format!("Codex CLI not found: {e}"))?;
    let args = vec!["app-server".to_string()];
    let cwd_path = params.cwd.as_deref().map(Path::new);

    on_event(RuntimeEvent::Status {
        message: "Starting Codex app-server via JSON-RPC…".into(),
    });

    let mut cmd = build_async_cli_command(&binary, &args, cwd_path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = super::spawn_managed_cli(cmd, "Codex app-server")?;

    let mut stdin = child
        .inner_mut()
        .stdin
        .take()
        .ok_or_else(|| "Failed to acquire Codex stdin pipe".to_string())?;
    let stdout = child
        .inner_mut()
        .stdout
        .take()
        .ok_or_else(|| "Failed to acquire Codex stdout pipe".to_string())?;
    let mut stderr = child
        .inner_mut()
        .stderr
        .take()
        .ok_or_else(|| "Failed to acquire Codex stderr pipe".to_string())?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();

    // 1. initialize + initialized 握手
    write_rpc_line(
        &mut stdin,
        &json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {
                    "name": "agent-party",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
    )
    .await?;
    if let Err(err) = wait_for_response(&mut lines, 1).await {
        let _ = child.start_kill();
        let _ = child.wait().await;
        let stderr_text = stderr_task.await.unwrap_or_default();
        return Err(append_stderr(err, &stderr_text));
    }
    write_rpc_line(
        &mut stdin,
        &json!({
            "method": "initialized",
            "params": {}
        }),
    )
    .await?;

    // 2. thread/resume（切回原会话增量同步）或 thread/start（新建只读预热会话）
    let resume_id = params
        .resume_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (thread_method, mut thread_params) = if let Some(existing_id) = resume_id {
        let mut map = serde_json::Map::new();
        map.insert("threadId".into(), Value::String(existing_id.to_string()));
        if let Some(dir) = params.cwd.as_deref().filter(|d| !d.trim().is_empty()) {
            map.insert("cwd".into(), Value::String(dir.to_string()));
        }
        map.insert("approvalPolicy".into(), Value::String("never".into()));
        map.insert("sandbox".into(), Value::String("read-only".into()));
        ("thread/resume", map)
    } else {
        let mut map = serde_json::Map::new();
        if let Some(dir) = params.cwd.as_deref().filter(|d| !d.trim().is_empty()) {
            map.insert("cwd".into(), Value::String(dir.to_string()));
        }
        map.insert("approvalPolicy".into(), Value::String("never".into()));
        map.insert("sandbox".into(), Value::String("read-only".into()));
        map.insert("serviceName".into(), Value::String("agent-party".into()));
        ("thread/start", map)
    };
    let _ = &mut thread_params;

    write_rpc_line(
        &mut stdin,
        &json!({
            "id": 2,
            "method": thread_method,
            "params": Value::Object(thread_params),
        }),
    )
    .await?;

    let thread_res = match wait_for_response(&mut lines, 2).await {
        Ok(res) => res,
        Err(err) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let stderr_text = stderr_task.await.unwrap_or_default();
            return Err(append_stderr(err, &stderr_text));
        }
    };
    let (thread_id, session_id) = extract_thread_ids(&thread_res)
        .or_else(|| resume_id.map(|id| (id.to_string(), id.to_string())))
        .ok_or_else(|| "Codex app-server did not return a valid thread id".to_string())?;
    let resume_command = format!("codex resume {session_id}");

    on_event(RuntimeEvent::SessionCreated {
        session_id: session_id.clone(),
        resume_command: resume_command.clone(),
    });

    // 3. turn/start 通过 JSON 管道直传交接上下文
    write_rpc_line(
        &mut stdin,
        &json!({
            "id": 3,
            "method": "turn/start",
            "params": {
                "threadId": thread_id,
                "input": [
                    {
                        "type": "text",
                        "text": params.prompt
                    }
                ]
            }
        }),
    )
    .await?;

    let mut streamed_text = String::new();
    let mut fallback_text = String::new();
    let mut turn_error: Option<String> = None;
    let mut turn_done = false;

    while let Ok(Some(line)) = lines.next_line().await {
        match parse_codex_rpc_line(&line) {
            Some(CodexRpcMessage::Response {
                id: 3,
                error: Some(err),
                ..
            }) => {
                turn_error = Some(format!("Codex turn/start failed: {err}"));
                break;
            }
            Some(CodexRpcMessage::AgentTextDelta(delta)) => {
                streamed_text.push_str(&delta);
                on_event(RuntimeEvent::TextDelta { text: delta });
            }
            Some(CodexRpcMessage::AgentItemCompleted(text)) if !text.trim().is_empty() => {
                fallback_text = text;
            }
            Some(CodexRpcMessage::TurnCompleted { error }) => {
                turn_error = error;
                turn_done = true;
                break;
            }
            _ => {}
        }
    }

    // 优雅关闭 app-server 进程
    drop(stdin);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
    let _ = child.start_kill();
    let _ = child.wait().await;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = turn_error {
        return Err(append_stderr(err, &stderr_text));
    }
    if !turn_done {
        return Err(append_stderr(
            "Codex app-server exited before completing the handoff turn".to_string(),
            &stderr_text,
        ));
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

fn append_stderr(base: String, stderr: &str) -> String {
    let trimmed = stderr.trim();
    if trimmed.is_empty() {
        base
    } else {
        format!("{base} ({trimmed})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codex_app_server_handshake_deltas_and_completion() {
        let start_resp =
            r#"{"id":2,"result":{"thread":{"id":"thr_abc","sessionId":"ses_root_1"}}}"#;
        let parsed = parse_codex_rpc_line(start_resp).expect("response");
        match parsed {
            CodexRpcMessage::Response {
                id: 2,
                result: Some(res),
                error: None,
            } => {
                let (tid, sid) = extract_thread_ids(&res).expect("ids");
                assert_eq!(tid, "thr_abc");
                assert_eq!(sid, "ses_root_1");
            }
            other => panic!("unexpected: {other:?}"),
        }

        let delta = r#"{"method":"item/agentMessage/delta","params":{"delta":"Understood."}}"#;
        assert_eq!(
            parse_codex_rpc_line(delta),
            Some(CodexRpcMessage::AgentTextDelta("Understood.".into()))
        );

        let completed = r#"{"method":"turn/completed","params":{"turn":{"id":"turn_1","status":"completed","error":null}}}"#;
        assert_eq!(
            parse_codex_rpc_line(completed),
            Some(CodexRpcMessage::TurnCompleted { error: None })
        );

        let failed = r#"{"method":"turn/completed","params":{"turn":{"id":"turn_1","status":"failed","error":{"message":"Quota exceeded"}}}}"#;
        assert_eq!(
            parse_codex_rpc_line(failed),
            Some(CodexRpcMessage::TurnCompleted {
                error: Some("Quota exceeded".into())
            })
        );
    }

    #[test]
    fn falls_back_to_thread_id_when_session_id_is_omitted() {
        let val = json!({"thread": {"id": "thr_only"}});
        let (tid, sid) = extract_thread_ids(&val).expect("ids");
        assert_eq!(tid, "thr_only");
        assert_eq!(sid, "thr_only");
    }
}
