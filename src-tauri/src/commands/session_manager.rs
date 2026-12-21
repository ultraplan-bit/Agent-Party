#![allow(non_snake_case)]

use tauri::ipc::{Channel, InvokeResponseBody, IpcResponse, Response};
use tauri::Emitter;
use tauri_plugin_dialog::DialogExt;

use crate::session_manager;
use crate::session_manager::cache::chunk_ranges;
use crate::session_manager::content::{self, BlockContent};
use crate::session_manager::model::{ContentRef, ImageRef, TranscriptChunk};

#[cfg(test)]
#[path = "session_manager_tests.rs"]
mod tests;

#[tauri::command]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, String> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

/// 在后台把会话正文索引同步到当前会话列表；进度通过 `session-index-status` 事件推送。
/// 已在同步时只排一次重跑，立即返回当前进度。
#[tauri::command]
pub async fn sync_session_index<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<session_manager::search::IndexStatus, String> {
    Ok(session_manager::search::start_sync(move |status| {
        let _ = app.emit("session-index-status", status);
    }))
}

/// 在消息正文里搜索，按会话聚合；`providerIds` 为空时不按应用过滤
#[tauri::command]
pub async fn search_session_content(
    query: String,
    providerIds: Option<Vec<String>>,
    limit: Option<usize>,
) -> Result<session_manager::search::ContentSearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::search::search(
            &query,
            providerIds,
            limit.unwrap_or(session_manager::search::DEFAULT_LIMIT),
        )
    })
    .await
    .map_err(|e| format!("Failed to search session content: {e}"))?
}

/// 删除会话正文索引文件（关闭「搜索消息正文」时调用）
#[tauri::command]
pub async fn clear_session_index() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(session_manager::search::clear)
        .await
        .map_err(|e| format!("Failed to clear session index: {e}"))??;
    Ok(true)
}

/// 一次性返回全部消息（兼容旧前端；「复制整段」等一次性场景也用它）。走解析缓存。
#[tauri::command]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
) -> Result<InvokeResponseBody, String> {
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::load_transcript(&providerId, &sourcePath).and_then(|loaded| {
            (&loaded.transcript.messages)
                .body()
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// 分块流式读取会话（§5.1，决策 D1）：依次发送 `Header` → 若干 `Messages` → `Done`。
///
/// 读取失败时先发一个 `Error` 包，再以同样的文案返回 `Err`，前端任选一处处理。
#[tauri::command]
pub async fn stream_session_messages(
    providerId: String,
    sourcePath: String,
    onChunk: Channel,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        // Channel owns the serialized body; the cached messages only need to be
        // borrowed until serialization completes, not cloned for each IPC chunk.
        let send = |chunk: TranscriptChunk<'_>| {
            let body = chunk
                .body()
                .map_err(|e| format!("Failed to serialize session chunk: {e}"))?;
            onChunk
                .send(body)
                .map_err(|e| format!("Failed to send session chunk: {e}"))
        };
        let loaded = match session_manager::load_transcript(&providerId, &sourcePath) {
            Ok(loaded) => loaded,
            Err(message) => {
                let _ = send(TranscriptChunk::Error { message: &message });
                return Err(message);
            }
        };
        let transcript = loaded.transcript;

        send(TranscriptChunk::Header {
            total: transcript.messages.len(),
            turns: &transcript.turns,
            cached: loaded.cached,
            parse_ms: loaded.parse_ms,
        })?;
        for (start, end) in chunk_ranges(&transcript.message_bytes) {
            send(TranscriptChunk::Messages {
                start,
                messages: &transcript.messages[start..end],
            })?;
        }
        send(TranscriptChunk::Done {
            payload_bytes: transcript.approx_bytes as u64,
        })
    })
    .await
    .map_err(|e| format!("Failed to stream session messages: {e}"))?
}

/// 按 [`ContentRef`] 取工具输出 / 参数 / 思考 / diff 全文，按字符分页（默认且最多 512K 字符一页）。
#[tauri::command]
pub async fn get_session_block_content(
    providerId: String,
    sourcePath: String,
    contentRef: ContentRef,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<BlockContent, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = content::validate_source(&providerId, &sourcePath)?;
        let full = content::resolve_content_ref(&source, &contentRef)?;
        Ok(content::paginate(&full, offset, limit))
    })
    .await
    .map_err(|e| format!("Failed to load block content: {e}"))?
}

/// 读取会话图片的原始字节（决策 D2）；前端按 `ImageRef.mediaType` 生成 Blob URL。
#[tauri::command]
pub async fn get_session_image(
    providerId: String,
    sourcePath: String,
    image: ImageRef,
) -> Result<Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = content::validate_source(&providerId, &sourcePath)?;
        content::load_image(&source, &image).map(Response::new)
    })
    .await
    .map_err(|e| format!("Failed to load session image: {e}"))?
}

/// 在文件管理器中显示某个已存在的文件或目录（决策 D3）；不提供「用默认程序打开」。
#[tauri::command]
pub async fn reveal_session_path(path: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = content::resolve_reveal_path(&path)?;
        tauri_plugin_opener::reveal_item_in_dir(&path)
            .map_err(|_| "无法在文件管理器中显示该路径".to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("Failed to reveal path: {e}"))?
}

/// 在用户选定的终端里恢复一个会话。
///
/// # 安全边界：`command` 是刻意不加校验的
///
/// 本命令接受 renderer 传来的任意字符串并最终交给 shell。多份外部审计把这一点
/// 报成"IPC 任意命令执行"，这里明确记录为**已知并接受的风险**，而不是待修缺陷。
///
/// 依据是本应用把 renderer 当作可信边界。支撑这一判断的是以下事实，全部逐条
/// 核实过（2026-07）：
///
/// 1. 全库仅一处 `dangerouslySetInnerHTML`（`ProviderIcon.tsx`），其入参是图标
///    **名字**，经 `hasIcon()` 把关后从手工维护的构建期注册表取 SVG——用户与
///    深链接都只能给名字，给不了标记内容
/// 2. 前端无 `eval` / `new Function`
/// 3. `tauri.conf.json` 的 `frontendDist` 指向打包产物，webview 不加载任何远程
///    源；界面里也没有 `<iframe>` / `<webview>`
/// 4. CSP 为 `script-src 'self'`——既不允许内联脚本，也不允许外部脚本
///
/// 因此"攻击者能调用本 IPC"这一前提，成立时已意味着他能以当前用户身份执行代码；
/// 那种情况下绕道本命令并不会让他多拿到任何东西。
///
/// # 什么会推翻这个结论
///
/// 上面四条任意一条不再成立，本命令就必须改成**只接收 session / provider 标识、
/// 由后端从会话记录重建命令**。具体触发条件：
///
/// - 渲染任何来自网络或配置文件的富文本 / HTML / SVG 内容
/// - 引入 `<iframe>`、`<webview>`，或让 webview 导航到远程 origin
/// - 放宽 CSP 的 `script-src`（例如为了加载第三方脚本或统计 SDK）
/// - 引入任何在 renderer 内执行外部代码的机制
///
/// 相比之下 `cwd` 的处理**不属于**这条豁免：它是磁盘上扫来的项目路径，正常使用
/// 就可能含 `$(...)`，与 renderer 是否可信无关，因此在
/// `session_manager::terminal::shell_escape` 里做了完整的单引号转义。
#[tauri::command]
pub async fn launch_session_terminal(
    state: tauri::State<'_, crate::store::AppState>,
    command: String,
    cwd: Option<String>,
    custom_config: Option<String>,
) -> Result<bool, String> {
    // Antigravity 第三方 Key 的会话：命令里只有私有目录、没有 Key，按「打开终端」的方式补上
    // 那张卡的 Key 再恢复。
    if let Some((provider, conversation)) =
        crate::services::provider::agy_direct::key_resume_target(&state.db, &command)?
    {
        crate::commands::terminal_launch::open_agy_resume_terminal(&provider, &conversation, cwd)?;
        return Ok(true);
    }
    let command = command.clone();
    let cwd = cwd.clone();
    let custom_config = custom_config.clone();

    // Read preferred terminal from global settings
    let preferred = crate::settings::get_preferred_terminal();
    // Map global setting terminal names to session terminal names
    // Global uses "iterm2", session terminal uses "iterm"
    let target = match preferred.as_deref() {
        Some("iterm2") => "iterm".to_string(),
        Some(t) => t.to_string(),
        None => "terminal".to_string(), // Default to Terminal.app on macOS
    };

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::terminal::launch_terminal(
            &target,
            &command,
            cwd.as_deref(),
            custom_config.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Failed to launch terminal: {e}"))??;

    Ok(true)
}

#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, String> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?
}

#[tauri::command]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| format!("Failed to delete sessions: {e}"))
}

/// 把会话导出为 Markdown 文件：由后端弹出保存对话框并写入。写入路径只能是用户在
/// 对话框里选的位置，前端不能指定任意路径。用户取消时返回 `None`，否则返回保存路径。
#[tauri::command]
pub async fn export_session_markdown<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
    content: String,
) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name(&defaultName)
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("打开保存对话框失败: {e}"))?;

    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| format!("无效的保存路径: {e}"))?;
    crate::config::write_text_file(&path, &content)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

// ─── 跨 Agent 会话转移（无文件结构化协议直连 + 逻辑任务链） ─────────────────

/// 探测支持的跨 Agent 交接目标及其本机 CLI 就绪状态（V1: Claude Code / Codex）。
#[tauri::command]
pub async fn get_handoff_targets(
) -> Result<Vec<crate::agent_runtime::TargetHandoffCapability>, String> {
    tauri::async_runtime::spawn_blocking(crate::agent_runtime::supported_handoff_targets)
        .await
        .map_err(|e| format!("Failed to probe handoff targets: {e}"))
}

/// 预览交接上下文（纯内存预算裁剪 + 可选 600ms 只读 Git 快照，不发模型请求）。
#[tauri::command]
pub async fn preview_session_handoff(
    request: session_manager::handoff::HandoffPreviewRequest,
) -> Result<session_manager::handoff::HandoffPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::handoff::preview_handoff(&request)
    })
    .await
    .map_err(|e| format!("Failed to build handoff preview: {e}"))?
}

/// 读取指定会话的上下游交接互链。
#[tauri::command]
pub async fn get_session_handoff_lineage(
    providerId: String,
    sessionId: String,
) -> Result<session_manager::handoff::SessionLineage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::handoff::get_session_lineage(&providerId, &sessionId)
    })
    .await
    .map_err(|e| format!("Failed to load handoff lineage: {e}"))?
}

/// 取消正在进行中的跨 Agent 会话交接，立即终止子进程。
#[tauri::command]
pub async fn cancel_session_handoff(handoffId: String) -> Result<bool, String> {
    Ok(crate::agent_runtime::cancel_handoff(&handoffId))
}

/// 原生同 Agent 派生分支会话（Paradev Fork：复制对话不复制文件），并在用户首选终端启动。
#[tauri::command]
pub async fn fork_session_in_terminal(
    providerId: String,
    sessionId: String,
    sourcePath: Option<String>,
    cwd: Option<String>,
) -> Result<session_manager::handoff::ForkSessionResult, String> {
    let command = crate::agent_runtime::native_fork_command(
        &providerId,
        &sessionId,
        sourcePath.as_deref(),
    )
    .ok_or_else(|| format!("Native session fork is not supported for {providerId}"))?;

    let target = resolve_preferred_session_terminal();
    let launch_cmd = command.clone();
    let launch_cwd = cwd.clone();
    let (terminal_launched, terminal_error) = match tauri::async_runtime::spawn_blocking(move || {
        session_manager::terminal::launch_terminal(&target, &launch_cmd, launch_cwd.as_deref(), None)
    })
    .await
    {
        Ok(Ok(())) => (true, None),
        Ok(Err(e)) => (false, Some(e)),
        Err(e) => (false, Some(format!("Failed to launch terminal: {e}"))),
    };

    Ok(session_manager::handoff::ForkSessionResult {
        command,
        terminal_launched,
        terminal_error,
    })
}

fn resolve_preferred_session_terminal() -> String {
    let preferred = crate::settings::get_preferred_terminal();
    match preferred.as_deref() {
        Some("iterm2") => "iterm".to_string(),
        Some(t) => t.to_string(),
        None => {
            if cfg!(target_os = "windows") {
                "cmd".to_string()
            } else if cfg!(target_os = "linux") {
                "gnome-terminal".to_string()
            } else {
                "terminal".to_string()
            }
        }
    }
}

/// 执行无文件跨 Agent 会话交接：
/// 1. 内存构建（或采用用户在预览窗编辑后的）交接上下文；
/// 2. 若目标 Agent 已在同一任务链中存在原生会话且开启了切回增量同步，优先走协议增量续接，失败自动回退新建会话；
/// 3. 通过官方结构化协议（Claude `stream-json` / Codex `app-server` / Gemini `stream-json` / OpenCode `run --format json`）直传管道；
/// 4. 支持通过 `cancel_session_handoff(handoffId)` 即时取消；
/// 5. 写入逻辑任务链与交接记录（`session-handoffs.db`），按需拉起终端执行极短 `--resume <id>`；
/// 6. 任何失败都保留 `promptText` 返回给前端做复制回退，绝不丢失上下文。
#[tauri::command]
pub async fn execute_session_handoff(
    request: session_manager::handoff::HandoffExecuteRequest,
    onEvent: Channel,
) -> Result<session_manager::handoff::HandoffExecuteResult, String> {
    use crate::agent_runtime::{
        register_cancellable_handoff, seed_session_cancellable, unregister_cancellable_handoff,
        RuntimeEvent, SeedSessionParams, TargetDeliverySupport, DEFAULT_SEED_TIMEOUT_SECS,
    };
    use session_manager::handoff::{
        estimate_tokens, preview_handoff, HandoffExecuteResult, HandoffPreviewRequest,
        HandoffStore, NewHandoffRecord,
    };

    let build_preview = |prefer_switch_back: bool| {
        let preview_req = HandoffPreviewRequest {
            source_provider: request.source_provider.clone(),
            source_session_id: request.source_session_id.clone(),
            source_path: request.source_path.clone(),
            target_provider: request.target_provider.clone(),
            title: request.title.clone(),
            project_dir: request.project_dir.clone(),
            budget_preset: request.budget_preset,
            include_git_snapshot: request.include_git_snapshot,
            redact_secrets: request.redact_secrets,
            prefer_switch_back,
            user_instruction: request.user_instruction.clone(),
        };
        tauri::async_runtime::spawn_blocking(move || preview_handoff(&preview_req))
    };

    let preview = build_preview(request.prefer_switch_back)
        .await
        .map_err(|e| format!("Failed to prepare handoff context: {e}"))??;

    let mut final_prompt = request
        .edited_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(preview.prompt_text);

    let mut stats = preview.stats;
    stats.payload_bytes = final_prompt.len();
    stats.estimated_tokens = estimate_tokens(&final_prompt);

    let handoff_id = format!("ho_{}", uuid::Uuid::new_v4().simple());
    let capability = preview.target_capability;

    let emit = |event: &RuntimeEvent| {
        if let Ok(body) = event.body() {
            let _ = onEvent.send(body);
        }
    };
    emit(&RuntimeEvent::Started {
        handoff_id: handoff_id.clone(),
    });

    if capability.support != TargetDeliverySupport::ProtocolDirect || !capability.installed {
        let reason = capability.reason.unwrap_or_else(|| {
            format!(
                "Target agent {} is not ready for direct protocol handoff",
                request.target_provider
            )
        });
        emit(&RuntimeEvent::Failed {
            error: reason.clone(),
        });
        return Ok(HandoffExecuteResult {
            success: false,
            handoff_id,
            thread_id: None,
            target_provider: request.target_provider,
            target_session_id: None,
            resume_command: None,
            reply_preview: None,
            prompt_text: final_prompt,
            stats,
            delivery_mode: "clipboard_fallback".into(),
            used_switch_back: false,
            cancelled: false,
            terminal_launched: false,
            terminal_error: None,
            error: Some(reason),
        });
    }

    let read_only_seed = request
        .user_instruction
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
        && request
            .edited_prompt
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);

    let mut switch_back_resume_id = preview
        .switch_back
        .as_ref()
        .filter(|info| info.active)
        .map(|info| info.prior_session_id.clone());

    let cancel_rx = register_cancellable_handoff(&handoff_id);

    let first_params = SeedSessionParams {
        target_provider: request.target_provider.clone(),
        cwd: request.project_dir.clone(),
        prompt: final_prompt.clone(),
        session_title: request.title.clone(),
        resume_session_id: switch_back_resume_id.clone(),
        read_only_seed,
        timeout_secs: DEFAULT_SEED_TIMEOUT_SECS,
    };

    let mut used_switch_back = switch_back_resume_id.is_some();
    let mut seed_outcome = seed_session_cancellable(first_params, Some(cancel_rx), |ev| emit(&ev)).await;

    // 切回原会话增量续接失败（非用户主动取消）时，自动回退为全量上下文新建目标会话
    if let Err(ref err) = seed_outcome {
        let was_cancelled = err.contains("cancelled by user");
        if used_switch_back && !was_cancelled {
            emit(&RuntimeEvent::Status {
                message: "Prior target session could not be resumed; falling back to a fresh session with full context…".into(),
            });
            switch_back_resume_id = None;
            used_switch_back = false;

            if request
                .edited_prompt
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            {
                if let Ok(Ok(full_preview)) = build_preview(false).await {
                    final_prompt = full_preview.prompt_text;
                    stats = full_preview.stats;
                }
            }

            let fallback_cancel_rx = register_cancellable_handoff(&handoff_id);
            let fallback_params = SeedSessionParams {
                target_provider: request.target_provider.clone(),
                cwd: request.project_dir.clone(),
                prompt: final_prompt.clone(),
                session_title: request.title.clone(),
                resume_session_id: None,
                read_only_seed,
                timeout_secs: DEFAULT_SEED_TIMEOUT_SECS,
            };
            seed_outcome =
                seed_session_cancellable(fallback_params, Some(fallback_cancel_rx), |ev| emit(&ev))
                    .await;
        }
    }
    let _ = switch_back_resume_id;
    unregister_cancellable_handoff(&handoff_id);

    match seed_outcome {
        Ok(seeded) => {
            let delivery_mode = if used_switch_back {
                "switch_back_delta"
            } else {
                "protocol_seed"
            };
            let title_str = request
                .title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| format!("Handoff {}", request.source_session_id));

            let record_result = {
                let handoff_id = handoff_id.clone();
                let source_provider = request.source_provider.clone();
                let source_session_id = request.source_session_id.clone();
                let source_path = request.source_path.clone();
                let target_provider = request.target_provider.clone();
                let target_session_id = seeded.session_id.clone();
                let project_dir = request.project_dir.clone();
                let budget_preset = request.budget_preset.as_str().to_string();
                let omitted = stats.omitted_ranges.clone();
                let est_tokens = stats.estimated_tokens;
                let payload_bytes = stats.payload_bytes;
                let last_turn = preview.source_last_turn_index;
                let mode = delivery_mode.to_string();
                tauri::async_runtime::spawn_blocking(move || {
                    let store = HandoffStore::open_default()?;
                    store.record_handoff(NewHandoffRecord {
                        id: &handoff_id,
                        title: &title_str,
                        source_provider: &source_provider,
                        source_session_id: &source_session_id,
                        source_source_path: Some(&source_path),
                        source_last_turn_index: last_turn,
                        target_provider: &target_provider,
                        target_session_id: Some(&target_session_id),
                        project_dir: project_dir.as_deref(),
                        budget_preset: &budget_preset,
                        estimated_tokens: est_tokens,
                        payload_bytes,
                        omitted_turns: &omitted,
                        delivery_mode: &mode,
                        status: "completed",
                        error_message: None,
                    })
                })
                .await
            };

            let thread_id = match record_result {
                Ok(Ok(rec)) => Some(rec.thread_id),
                Ok(Err(e)) => {
                    log::warn!("记录会话交接互链失败: {e}");
                    None
                }
                Err(e) => {
                    log::warn!("记录会话交接互链任务异常: {e}");
                    None
                }
            };

            let (terminal_launched, terminal_error) = if request.open_terminal {
                let target = resolve_preferred_session_terminal();
                let cmd = seeded.resume_command.clone();
                let cwd = request.project_dir.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    session_manager::terminal::launch_terminal(&target, &cmd, cwd.as_deref(), None)
                })
                .await
                {
                    Ok(Ok(())) => (true, None),
                    Ok(Err(e)) => (false, Some(e)),
                    Err(e) => (false, Some(format!("Failed to launch terminal: {e}"))),
                }
            } else {
                (false, None)
            };

            Ok(HandoffExecuteResult {
                success: true,
                handoff_id,
                thread_id,
                target_provider: request.target_provider,
                target_session_id: Some(seeded.session_id),
                resume_command: Some(seeded.resume_command),
                reply_preview: Some(seeded.reply_preview),
                prompt_text: final_prompt,
                stats,
                delivery_mode: delivery_mode.into(),
                used_switch_back,
                cancelled: false,
                terminal_launched,
                terminal_error,
                error: None,
            })
        }
        Err(err) => {
            let cancelled = err.contains("cancelled by user");
            emit(&RuntimeEvent::Failed { error: err.clone() });
            Ok(HandoffExecuteResult {
                success: false,
                handoff_id,
                thread_id: None,
                target_provider: request.target_provider,
                target_session_id: None,
                resume_command: None,
                reply_preview: None,
                prompt_text: final_prompt,
                stats,
                delivery_mode: "clipboard_fallback".into(),
                used_switch_back: false,
                cancelled,
                terminal_launched: false,
                terminal_error: None,
                error: Some(err),
            })
        }
    }
}
