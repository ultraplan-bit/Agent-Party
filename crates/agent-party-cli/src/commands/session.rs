//! `ap session` commands: list, show, resume, handoff (direct protocol + dry-run + clipboard + resume).

use std::io::{self, Read, Write};
use std::process::Command;

use agent_party_core::agent_runtime::{
    register_cancellable_handoff, seed_session_cancellable, unregister_cancellable_handoff,
    RuntimeEvent, SeedSessionParams, TargetDeliverySupport, DEFAULT_SEED_TIMEOUT_SECS,
};
use agent_party_core::session_manager::handoff::{
    estimate_tokens, preview_handoff, HandoffBudgetPreset, HandoffExecuteResult,
    HandoffPreviewRequest, HandoffStore, NewHandoffRecord,
};
use agent_party_core::session_manager::{self, SessionMeta};
use serde_json::json;

use crate::output::{
    basename, fmt_relative_ts, parse_app_type, print_json, tilde_path, truncate_chars, Style,
};

fn normalize_provider_filter(raw: &str) -> String {
    parse_app_type(raw)
        .map(|a| a.as_str().to_string())
        .unwrap_or_else(|_| raw.trim().to_ascii_lowercase())
}

fn find_session(query: &str, agent_filter: Option<&str>) -> Result<SessionMeta, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("请提供会话 ID 或前缀".into());
    }
    let filter = agent_filter.map(normalize_provider_filter);
    let sessions: Vec<SessionMeta> = session_manager::scan_sessions()
        .into_iter()
        .filter(|s| {
            filter
                .as_deref()
                .is_none_or(|f| s.provider_id.eq_ignore_ascii_case(f))
        })
        .collect();

    if let Some(exact) = sessions.iter().find(|s| s.session_id == q) {
        return Ok(exact.clone());
    }

    let q_lower = q.to_ascii_lowercase();
    let prefix: Vec<&SessionMeta> = sessions
        .iter()
        .filter(|s| s.session_id.to_ascii_lowercase().starts_with(&q_lower))
        .collect();
    if prefix.len() == 1 {
        return Ok(prefix[0].clone());
    }
    if prefix.len() > 1 {
        let ids: Vec<String> = prefix
            .iter()
            .take(6)
            .map(|s| format!("{} ({})", s.session_id, s.provider_id))
            .collect();
        return Err(format!(
            "会话前缀 '{q}' 匹配到多个会话，请提供更长前缀或加 -a <agent>: {}",
            ids.join(", ")
        ));
    }

    let substr: Vec<&SessionMeta> = sessions
        .iter()
        .filter(|s| {
            s.session_id.to_ascii_lowercase().contains(&q_lower)
                || s.title
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().contains(&q_lower))
        })
        .collect();
    if substr.len() == 1 {
        return Ok(substr[0].clone());
    }
    if substr.len() > 1 {
        let ids: Vec<String> = substr
            .iter()
            .take(6)
            .map(|s| format!("{} ({})", s.session_id, s.provider_id))
            .collect();
        return Err(format!("'{q}' 匹配到多个会话: {}", ids.join(", ")));
    }

    Err(format!("未找到会话 '{q}'（可用 `ap session list` 查看）"))
}

pub fn run_session_list(
    agent_filter: Option<&str>,
    dir_filter: Option<&str>,
    limit: usize,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let filter_provider = agent_filter.map(normalize_provider_filter);
    let dir_needle = dir_filter.map(|d| d.trim().to_ascii_lowercase());

    let mut sessions = session_manager::scan_sessions();
    sessions.retain(|s| {
        let ok_agent = filter_provider
            .as_deref()
            .is_none_or(|p| s.provider_id.eq_ignore_ascii_case(p));
        let ok_dir = dir_needle.as_deref().is_none_or(|needle| {
            s.project_dir
                .as_deref()
                .is_some_and(|d| d.to_ascii_lowercase().contains(needle))
        });
        ok_agent && ok_dir
    });

    let total = sessions.len();
    sessions.truncate(limit);

    if json_out {
        return print_json(&sessions);
    }

    if sessions.is_empty() {
        println!("{}", style.dim("未找到匹配的本地会话"));
        return Ok(());
    }

    for s in &sessions {
        let when = s
            .last_active_at
            .or(s.created_at)
            .map(fmt_relative_ts)
            .unwrap_or_else(|| "-".into());
        let project = s
            .project_dir
            .as_deref()
            .map(basename)
            .unwrap_or_else(|| "-".into());
        let title = s
            .title
            .as_deref()
            .or(s.summary.as_deref())
            .unwrap_or("(untitled)");
        let short_id: String = s.session_id.chars().take(12).collect();
        println!(
            "  {:<8}  {:<10}  {:<12}  {:<18}  {}",
            style.dim(&when),
            style.cyan(&s.provider_id),
            style.dim(&short_id),
            style.dim(&truncate_chars(&project, 18)),
            truncate_chars(title, 52),
        );
    }

    if total > sessions.len() {
        println!(
            "\n{}",
            style.dim(&format!(
                "  显示最新 {} 条（共 {total} 条，加 --limit N 查看更多；--json 输出完整 sessionId 与 resumeCommand）",
                sessions.len()
            ))
        );
    }
    Ok(())
}

pub fn run_session_show(
    session_query: &str,
    agent_filter: Option<&str>,
    json_out: bool,
    style: Style,
) -> Result<(), String> {
    let meta = find_session(session_query, agent_filter)?;
    let lineage =
        session_manager::handoff::get_session_lineage(&meta.provider_id, &meta.session_id).ok();

    if json_out {
        return print_json(&json!({
            "session": meta,
            "lineage": lineage,
        }));
    }

    println!(
        "{} {}",
        style.bold(meta.title.as_deref().unwrap_or("(untitled)")),
        style.cyan(&format!("[{}]", meta.provider_id))
    );
    println!("  {}  {}", style.dim("id     "), meta.session_id);
    if let Some(dir) = &meta.project_dir {
        println!("  {}  {}", style.dim("dir    "), tilde_path(dir));
    }
    if let Some(ts) = meta.last_active_at.or(meta.created_at) {
        println!("  {}  {}", style.dim("active "), fmt_relative_ts(ts));
    }
    if let Some(cmd) = &meta.resume_command {
        println!("  {}  {}", style.dim("resume "), cmd);
    }
    if let Some(src) = &meta.source_path {
        println!("  {}  {}", style.dim("source "), tilde_path(src));
    }
    if let Some(lin) = lineage {
        if let Some(parent) = lin.continued_from {
            println!(
                "  {}  {} · {}",
                style.dim("from   "),
                parent.source_provider,
                parent.source_session_id
            );
        }
        if !lin.handed_off_to.is_empty() {
            println!(
                "  {}  {} 次下游交接",
                style.dim("handoff"),
                lin.handed_off_to.len()
            );
        }
    }
    Ok(())
}

pub fn run_session_resume(
    session_query: &str,
    agent_filter: Option<&str>,
    style: Style,
) -> Result<(), String> {
    let meta = find_session(session_query, agent_filter)?;
    let cmd = meta.resume_command.as_deref().ok_or_else(|| {
        format!(
            "会话 {} ({}) 没有可用的 resume 命令",
            meta.session_id, meta.provider_id
        )
    })?;

    eprintln!(
        "{} 恢复 {} 会话 {} ...",
        style.cyan("→"),
        meta.provider_id,
        meta.session_id
    );
    exec_shell_command(cmd, meta.project_dir.as_deref())
}

#[derive(Debug, Clone)]
pub struct HandoffCliArgs {
    pub session_query: String,
    pub from_agent: Option<String>,
    pub to_agent: String,
    pub budget: String,
    pub prompt: Option<String>,
    pub no_git: bool,
    pub no_redact: bool,
    pub fresh: bool,
    pub dry_run: bool,
    pub clipboard: bool,
    pub resume: bool,
    pub json: bool,
}

fn parse_budget(raw: &str) -> Result<HandoffBudgetPreset, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "compact" => Ok(HandoffBudgetPreset::Compact),
        "standard" | "default" => Ok(HandoffBudgetPreset::Standard),
        "extended" | "large" => Ok(HandoffBudgetPreset::Extended),
        other => Err(format!(
            "不支持的预算档位 '{other}'，可选: compact, standard, extended"
        )),
    }
}

fn resolve_prompt_input(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(val) = raw else {
        return Ok(None);
    };
    if val.trim() == "-" {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("从 stdin 读取指令失败: {e}"))?;
        let trimmed = buf.trim().to_string();
        return Ok((!trimmed.is_empty()).then_some(trimmed));
    }
    let trimmed = val.trim().to_string();
    Ok((!trimmed.is_empty()).then_some(trimmed))
}

pub async fn run_session_handoff(args: HandoffCliArgs, style: Style) -> Result<(), String> {
    let meta = find_session(&args.session_query, args.from_agent.as_deref())?;
    let source_path = meta.source_path.clone().ok_or_else(|| {
        format!(
            "会话 {} 缺少 source_path，无法构建交接上下文",
            meta.session_id
        )
    })?;
    let target_provider = normalize_provider_filter(&args.to_agent);
    let budget_preset = parse_budget(&args.budget)?;
    let user_instruction = resolve_prompt_input(args.prompt.as_deref())?;

    let preview_req = HandoffPreviewRequest {
        source_provider: meta.provider_id.clone(),
        source_session_id: meta.session_id.clone(),
        source_path: source_path.clone(),
        target_provider: target_provider.clone(),
        title: meta.title.clone(),
        project_dir: meta.project_dir.clone(),
        budget_preset,
        include_git_snapshot: !args.no_git,
        redact_secrets: !args.no_redact,
        prefer_switch_back: !args.fresh,
        user_instruction: user_instruction.clone(),
    };

    let req_clone = preview_req.clone();
    let preview = tokio::task::spawn_blocking(move || preview_handoff(&req_clone))
        .await
        .map_err(|e| format!("构建交接上下文失败: {e}"))??;

    // 1. Dry-run: print the assembled in-memory HandoffPacket and stats without invoking any model.
    if args.dry_run {
        if args.json {
            return print_json(&preview);
        }
        println!(
            "{} {} → {}  (budget: {}, ~{} tokens, {} bytes, git: {}, redacted: {})",
            style.bold("Handoff Preview"),
            style.cyan(&meta.provider_id),
            style.cyan(&target_provider),
            args.budget,
            preview.stats.estimated_tokens,
            preview.stats.payload_bytes,
            preview.stats.has_git_snapshot,
            preview.stats.redaction_count,
        );
        if let Some(sb) = &preview.switch_back {
            if sb.active {
                println!(
                    "  {} 命中切回增量模式：仅发送新增轮次至 {}",
                    style.green("↻"),
                    sb.prior_session_id
                );
            }
        }
        println!("\n{}", preview.prompt_text);
        return Ok(());
    }

    // 2. Clipboard-only mode.
    if args.clipboard {
        copy_to_clipboard(&preview.prompt_text)?;
        if args.json {
            return print_json(&json!({
                "mode": "clipboard",
                "targetProvider": target_provider,
                "stats": preview.stats,
            }));
        }
        println!(
            "{} 已将交接上下文复制到剪贴板 (~{} tokens, {} bytes)",
            style.green("✓"),
            preview.stats.estimated_tokens,
            preview.stats.payload_bytes
        );
        return Ok(());
    }

    // 3. Protocol-direct execution via headless `agent_runtime`.
    let capability = preview.target_capability;
    if capability.support != TargetDeliverySupport::ProtocolDirect || !capability.installed {
        let reason = capability
            .reason
            .unwrap_or_else(|| format!("目标 Agent '{target_provider}' 未就绪，无法直连协议交接"));
        return Err(format!(
            "{reason}\n提示: 可加 `--clipboard` 将交接上下文复制到剪贴板，或 `--dry-run` 查看正文"
        ));
    }

    let handoff_id = format!("ho_{}", uuid::Uuid::new_v4().simple());
    let read_only_seed = user_instruction.is_none();
    let mut final_prompt = preview.prompt_text;
    let mut stats = preview.stats;
    stats.payload_bytes = final_prompt.len();
    stats.estimated_tokens = estimate_tokens(&final_prompt);

    let switch_back_resume_id = preview
        .switch_back
        .as_ref()
        .filter(|info| info.active)
        .map(|info| info.prior_session_id.clone());

    let cancel_rx = register_cancellable_handoff(&handoff_id);
    // Forward Ctrl+C to cancel the child agent process cleanly.
    let cancel_id = handoff_id.clone();
    let ctrl_c_task = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            agent_party_core::agent_runtime::cancel_handoff(&cancel_id);
        }
    });

    let stream_text = !args.json;
    let mut used_switch_back = switch_back_resume_id.is_some();

    let first_params = SeedSessionParams {
        target_provider: target_provider.clone(),
        cwd: meta.project_dir.clone(),
        prompt: final_prompt.clone(),
        session_title: meta.title.clone(),
        resume_session_id: switch_back_resume_id.clone(),
        read_only_seed,
        timeout_secs: DEFAULT_SEED_TIMEOUT_SECS,
    };

    let mut seed_outcome = seed_session_cancellable(first_params, Some(cancel_rx), |ev| {
        if stream_text {
            match &ev {
                RuntimeEvent::Status { message } => {
                    eprintln!("{} {message}", style.dim("·"));
                }
                RuntimeEvent::TextDelta { text } => {
                    print!("{text}");
                    let _ = io::stdout().flush();
                }
                _ => {}
            }
        }
    })
    .await;

    // Fallback from switch-back incremental resume to fresh session if resume failed.
    if let Err(ref err) = seed_outcome {
        let was_cancelled = err.contains("cancelled by user");
        if used_switch_back && !was_cancelled {
            if stream_text {
                eprintln!(
                    "{} 原目标会话无法增量恢复，自动回退为全量上下文新建会话…",
                    style.amber("!")
                );
            }
            used_switch_back = false;
            let mut full_req = preview_req.clone();
            full_req.prefer_switch_back = false;
            if let Ok(Ok(full_preview)) =
                tokio::task::spawn_blocking(move || preview_handoff(&full_req)).await
            {
                final_prompt = full_preview.prompt_text;
                stats = full_preview.stats;
            }
            let fallback_rx = register_cancellable_handoff(&handoff_id);
            let fallback_params = SeedSessionParams {
                target_provider: target_provider.clone(),
                cwd: meta.project_dir.clone(),
                prompt: final_prompt.clone(),
                session_title: meta.title.clone(),
                resume_session_id: None,
                read_only_seed,
                timeout_secs: DEFAULT_SEED_TIMEOUT_SECS,
            };
            seed_outcome = seed_session_cancellable(fallback_params, Some(fallback_rx), |ev| {
                if stream_text {
                    if let RuntimeEvent::TextDelta { text } = &ev {
                        print!("{text}");
                        let _ = io::stdout().flush();
                    }
                }
            })
            .await;
        }
    }

    ctrl_c_task.abort();
    unregister_cancellable_handoff(&handoff_id);

    let seed = seed_outcome?;
    if stream_text {
        println!();
    }

    // Record lineage in SQLite (`session-handoffs.db`), matching desktop behavior.
    let record_title = meta
        .title
        .clone()
        .unwrap_or_else(|| format!("{} → {}", meta.provider_id, target_provider));
    let delivery_mode = if used_switch_back {
        "switch_back_delta"
    } else {
        "protocol_seed"
    };
    let thread_id = {
        let handoff_id_clone = handoff_id.clone();
        let source_provider = meta.provider_id.clone();
        let source_session_id = meta.session_id.clone();
        let source_path_clone = source_path.clone();
        let target_provider_clone = target_provider.clone();
        let target_session_id = seed.session_id.clone();
        let project_dir = meta.project_dir.clone();
        let budget_preset_str = budget_preset.as_str().to_string();
        let omitted = stats.omitted_ranges.clone();
        let est_tokens = stats.estimated_tokens;
        let payload_bytes = stats.payload_bytes;
        let last_turn = preview.source_last_turn_index;
        let mode_str = delivery_mode.to_string();
        tokio::task::spawn_blocking(move || {
            let store = HandoffStore::open_default()?;
            store
                .record_handoff(NewHandoffRecord {
                    id: &handoff_id_clone,
                    title: &record_title,
                    source_provider: &source_provider,
                    source_session_id: &source_session_id,
                    source_source_path: Some(&source_path_clone),
                    source_last_turn_index: last_turn,
                    target_provider: &target_provider_clone,
                    target_session_id: Some(&target_session_id),
                    project_dir: project_dir.as_deref(),
                    budget_preset: &budget_preset_str,
                    estimated_tokens: est_tokens,
                    payload_bytes,
                    omitted_turns: &omitted,
                    delivery_mode: &mode_str,
                    status: "completed",
                    error_message: None,
                })
                .map(|rec| rec.thread_id)
        })
        .await
        .ok()
        .and_then(|r| r.ok())
    };

    let result = HandoffExecuteResult {
        success: true,
        handoff_id,
        thread_id,
        target_provider: target_provider.clone(),
        target_session_id: Some(seed.session_id.clone()),
        resume_command: Some(seed.resume_command.clone()),
        reply_preview: (!seed.reply_preview.is_empty()).then_some(seed.reply_preview),
        prompt_text: final_prompt,
        stats,
        delivery_mode: delivery_mode.to_string(),
        used_switch_back,
        cancelled: false,
        terminal_launched: false,
        terminal_error: None,
        error: None,
    };

    if args.json {
        return print_json(&result);
    }

    println!(
        "\n{} 已转移到 {} · session {}",
        style.green("✓"),
        style.bold(&target_provider),
        style.cyan(&seed.session_id)
    );
    println!("  {}  {}", style.dim("resume"), seed.resume_command);

    if args.resume {
        eprintln!("{} 启动交互式接管…", style.cyan("→"));
        return exec_shell_command(&seed.resume_command, meta.project_dir.as_deref());
    }

    Ok(())
}

/// Write text to the system clipboard. On Linux, prefer system helpers (`wl-copy`,
/// `xclip`, `xsel`) which fork to retain clipboard ownership after `ap` exits,
/// falling back to `arboard` when none are installed.
fn copy_to_clipboard(text: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::Stdio;

        let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let candidates: &[(&str, &[&str])] = if is_wayland {
            &[
                ("wl-copy", &[]),
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
            ]
        } else {
            &[
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
                ("wl-copy", &[]),
            ]
        };

        for (program, args) in candidates {
            let Ok(mut child) = Command::new(program)
                .args(*args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                if stdin.write_all(text.as_bytes()).is_ok() {
                    drop(stdin);
                    if let Ok(status) = child.wait() {
                        if status.success() {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("访问剪贴板失败: {e}"))?;
    cb.set_text(text.to_string())
        .map_err(|e| format!("写入剪贴板失败: {e}"))
}

/// Execute a resume command in the current terminal (replacing the process on Unix).
pub fn exec_shell_command(command_line: &str, cwd: Option<&str>) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(command_line);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        let err = cmd.exec();
        Err(format!("执行命令失败: {err}"))
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(command_line);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        let status = cmd.status().map_err(|e| format!("执行命令失败: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            std::process::exit(status.code().unwrap_or(1));
        }
    }
}
