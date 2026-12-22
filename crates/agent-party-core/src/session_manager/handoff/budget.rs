//! 跨 Agent 交接上下文预算裁剪器（参考 T3 Code Portable Handoffs & Paseo Ferry）。
//!
//! 核心约束：
//! - 严禁改写源会话，只消费解析后的 `SessionMessage` 序列；
//! - 默认剥离 `injected`、思维轨迹（`Thinking`）、`Step`、附件本体与冗长工具载荷；
//! - 先脱敏再裁剪，绝不因截断留下半截密钥；
//! - 优先保留首轮用户原始需求、最近关键轮次及高信号活动（文件变更汇总、失败/中断命令、目标/PR 事件）；
//! - 同时控制估算 Token 与硬 UTF-8 字节上限；用户新指示永不被截断；
//! - 显式区分“实时工作区现状”与“历史会话观察”，且对省略区间明确标注（不暗示自动回读）。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::redact::redact_secrets;
use super::workspace::WorkspaceGitSnapshot;
use crate::session_manager::model::{
    DiffOp, EventKind, SessionBlock, SessionMessage, ToolKind, ToolStatus,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffBudgetPreset {
    Compact,
    #[default]
    Standard,
    Extended,
}

impl HandoffBudgetPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Extended => "extended",
        }
    }

    /// 历史部分硬字节上限（不含用户额外附加的新指令）。
    pub fn max_history_bytes(self) -> usize {
        match self {
            Self::Compact => 12 * 1024,
            Self::Standard => 32 * 1024,
            Self::Extended => 64 * 1024,
        }
    }

    /// 单条用户/助手消息在极端超长时的单段上限，避免一轮吃光全部预算。
    fn max_turn_text_bytes(self) -> usize {
        match self {
            Self::Compact => 3 * 1024,
            Self::Standard => 6 * 1024,
            Self::Extended => 12 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OmittedRange {
    /// 1-indexed 起始轮次（含）
    pub start_turn: u32,
    /// 1-indexed 结束轮次（含）
    pub end_turn: u32,
    pub omitted_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffStats {
    pub estimated_tokens: usize,
    pub payload_bytes: usize,
    pub total_turns: u32,
    pub included_turns: u32,
    pub omitted_ranges: Vec<OmittedRange>,
    pub redaction_count: usize,
    pub has_git_snapshot: bool,
    pub file_change_count: usize,
    pub command_highlight_count: usize,
}

pub struct BudgetBuildInput<'a> {
    pub source_provider: &'a str,
    pub source_session_id: &'a str,
    pub target_provider: &'a str,
    pub title: Option<&'a str>,
    pub project_dir: Option<&'a str>,
    pub messages: &'a [SessionMessage],
    pub git_snapshot: Option<&'a WorkspaceGitSnapshot>,
    pub budget_preset: HandoffBudgetPreset,
    pub redact_secrets: bool,
    pub user_instruction: Option<&'a str>,
    /// 切回原 Agent 增量模式：仅打包 `turn >= start_turn` 的新增轮次（1-indexed）
    pub switch_back_from_turn: Option<u32>,
}

pub struct BudgetBuildOutput {
    pub prompt_text: String,
    pub stats: HandoffStats,
    pub source_last_turn_index: Option<u32>,
}

#[derive(Debug, Clone)]
struct ExtractedTurn {
    number: u32,
    user_text: String,
    assistant_text: String,
    notable_commands: Vec<String>,
    notable_events: Vec<String>,
    had_failure_or_abort: bool,
}

#[derive(Debug, Clone)]
struct FileChangeAgg {
    op: DiffOp,
    added: u32,
    removed: u32,
    touches: u32,
}

#[derive(Debug, Clone)]
struct CallSummary {
    kind: ToolKind,
    raw_name: String,
    title: String,
}

/// 保守 Token 估算：每 3 个 UTF-8 字节估算 1 个 token（兼顾英文与中文）。
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.len().div_ceil(3)
}

/// 按 UTF-8 字符边界安全截断文本，保留首尾上下文（超长单条消息用）。
fn truncate_middle_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    if max_bytes < 64 {
        return truncate_end_utf8(text, max_bytes);
    }
    let marker = "\n...[truncated]...\n";
    let avail = max_bytes.saturating_sub(marker.len());
    let head_budget = (avail * 2) / 3;
    let tail_budget = avail - head_budget;

    let mut head_end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > head_budget {
            break;
        }
        head_end = next;
    }

    let tail_min_start = text.len().saturating_sub(tail_budget);
    let mut tail_start = text.len();
    for (idx, _) in text.char_indices().rev() {
        if idx < tail_min_start {
            break;
        }
        tail_start = idx;
    }

    if tail_start <= head_end {
        return truncate_end_utf8(text, max_bytes);
    }

    format!("{}{}{}", &text[..head_end], marker, &text[tail_start..])
}

fn truncate_end_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let suffix = "…";
    let target = max_bytes.saturating_sub(suffix.len());
    let mut end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > target {
            break;
        }
        end = next;
    }
    format!("{}{}", &text[..end], suffix)
}

fn maybe_redact(input: &str, enabled: bool, counter: &mut usize) -> String {
    if !enabled {
        return input.to_string();
    }
    let (out, count) = redact_secrets(input);
    *counter += count;
    out
}

fn compact_preview_lines(preview: &str, max_bytes: usize) -> String {
    let lines: Vec<&str> = preview
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let joined = if lines.len() <= 4 {
        lines.join(" | ")
    } else {
        format!(
            "{} | {} | ... | {}",
            lines[0],
            lines[1],
            lines[lines.len() - 1]
        )
    };
    truncate_end_utf8(&joined, max_bytes)
}

fn extract_visible_text(msg: &SessionMessage) -> (String, usize) {
    if msg.blocks.is_empty() {
        return (msg.content.trim().to_string(), 0);
    }
    let mut parts = Vec::new();
    let mut images = 0usize;
    for block in &msg.blocks {
        match block {
            SessionBlock::Text { text, .. } => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed.to_string());
                }
            }
            SessionBlock::Image { .. } => {
                images += 1;
            }
            SessionBlock::Thinking { .. }
            | SessionBlock::Step { .. }
            | SessionBlock::ToolCall { .. }
            | SessionBlock::ToolResult { .. }
            | SessionBlock::Event { .. } => {}
        }
    }
    if images > 0 {
        parts.push(if images == 1 {
            "[1 image attachment omitted]".to_string()
        } else {
            format!("[{images} image attachments omitted]")
        });
    }
    (parts.join("\n\n"), images)
}

/// 将源会话消息提取为按轮次组织的紧凑结构 + 全局活动摘要（文件改动、关键命令）。
fn extract_turns_and_activity(
    messages: &[SessionMessage],
    redact_enabled: bool,
    max_turn_text_bytes: usize,
) -> (
    Vec<ExtractedTurn>,
    BTreeMap<String, FileChangeAgg>,
    usize,
    usize,
) {
    let mut turns: Vec<ExtractedTurn> = Vec::new();
    let mut file_changes: BTreeMap<String, FileChangeAgg> = BTreeMap::new();
    let mut calls: HashMap<String, CallSummary> = HashMap::new();
    let mut redaction_count = 0usize;
    let mut command_highlights_total = 0usize;

    fn ensure_turn(turns: &mut Vec<ExtractedTurn>) -> &mut ExtractedTurn {
        if turns.is_empty() {
            turns.push(ExtractedTurn {
                number: 1,
                user_text: String::new(),
                assistant_text: String::new(),
                notable_commands: Vec::new(),
                notable_events: Vec::new(),
                had_failure_or_abort: false,
            });
        }
        turns.last_mut().expect("non-empty turns")
    }

    for msg in messages {
        if msg.injected {
            continue;
        }

        let role = msg.role.as_str();
        let (raw_text, _images) = extract_visible_text(msg);
        let cleaned_text = if raw_text.is_empty() {
            String::new()
        } else {
            let redacted = maybe_redact(&raw_text, redact_enabled, &mut redaction_count);
            truncate_middle_utf8(&redacted, max_turn_text_bytes)
        };

        if role == "user" && !cleaned_text.is_empty() {
            let next_num = (turns.len() + 1) as u32;
            turns.push(ExtractedTurn {
                number: next_num,
                user_text: cleaned_text,
                assistant_text: String::new(),
                notable_commands: Vec::new(),
                notable_events: Vec::new(),
                had_failure_or_abort: false,
            });
        } else if role == "assistant" && !cleaned_text.is_empty() {
            let turn = ensure_turn(&mut turns);
            // 同一轮可能有多段 assistant 文本（中间进度 + 最终回答），优先合并但保留最新答复为主
            if turn.assistant_text.is_empty() {
                turn.assistant_text = cleaned_text;
            } else {
                let merged = format!("{}\n\n{}", turn.assistant_text, cleaned_text);
                turn.assistant_text = truncate_middle_utf8(&merged, max_turn_text_bytes);
            }
        }

        // 从结构化 blocks 中提取文件改动、关键命令结果和重要事件
        for block in &msg.blocks {
            match block {
                SessionBlock::ToolCall {
                    id,
                    raw_name,
                    kind,
                    title,
                    diff,
                    ..
                } => {
                    let safe_title = maybe_redact(title, redact_enabled, &mut redaction_count);
                    if !id.is_empty() {
                        calls.insert(
                            id.clone(),
                            CallSummary {
                                kind: *kind,
                                raw_name: raw_name.clone(),
                                title: truncate_end_utf8(&safe_title, 140),
                            },
                        );
                    }
                    if let Some(diff_summary) = diff {
                        for file in &diff_summary.files {
                            let entry =
                                file_changes
                                    .entry(file.path.clone())
                                    .or_insert(FileChangeAgg {
                                        op: file.op,
                                        added: 0,
                                        removed: 0,
                                        touches: 0,
                                    });
                            entry.added = entry.added.saturating_add(file.added);
                            entry.removed = entry.removed.saturating_add(file.removed);
                            entry.touches = entry.touches.saturating_add(1);
                            entry.op = file.op;
                        }
                    }
                }
                SessionBlock::ToolResult {
                    call_id,
                    status,
                    preview,
                    exit_code,
                    ..
                } => {
                    let call = calls.get(call_id);
                    let is_failure = matches!(status, ToolStatus::Error | ToolStatus::Interrupted);
                    let is_shell = call.is_some_and(|c| c.kind == ToolKind::Shell);
                    if is_failure || is_shell {
                        let turn = ensure_turn(&mut turns);
                        if is_failure {
                            turn.had_failure_or_abort = true;
                        }
                        if turn.notable_commands.len() < 4 || is_failure {
                            let label = match call {
                                Some(c) if !c.title.is_empty() => {
                                    format!("`{}`", c.title)
                                }
                                Some(c) => format!("`{}`", c.raw_name),
                                None => "command".to_string(),
                            };
                            let status_tag = match status {
                                ToolStatus::Error => "error",
                                ToolStatus::Interrupted => "interrupted",
                                ToolStatus::Success => "ok",
                                ToolStatus::Pending => "pending",
                                ToolStatus::Unknown => "unknown",
                            };
                            let exit_str = exit_code
                                .map(|code| format!(" (exit {code})"))
                                .unwrap_or_default();
                            let snippet = if is_failure && !preview.trim().is_empty() {
                                let redacted =
                                    maybe_redact(preview, redact_enabled, &mut redaction_count);
                                let compact = compact_preview_lines(&redacted, 220);
                                if compact.is_empty() {
                                    String::new()
                                } else {
                                    format!(": {compact}")
                                }
                            } else {
                                String::new()
                            };
                            let entry = format!("{label} -> {status_tag}{exit_str}{snippet}");
                            if turn.notable_commands.len() < 6 {
                                turn.notable_commands.push(entry);
                                command_highlights_total += 1;
                            }
                        }
                    }
                }
                SessionBlock::Event {
                    kind, text, url, ..
                } => {
                    let keep = matches!(
                        kind,
                        EventKind::Aborted
                            | EventKind::Compaction
                            | EventKind::PrLink
                            | EventKind::Goal
                            | EventKind::Error
                    );
                    if keep {
                        let turn = ensure_turn(&mut turns);
                        if matches!(kind, EventKind::Aborted | EventKind::Error) {
                            turn.had_failure_or_abort = true;
                        }
                        let kind_label = match kind {
                            EventKind::Aborted => "Turn aborted",
                            EventKind::Compaction => "Context compacted",
                            EventKind::PrLink => "PR link",
                            EventKind::Goal => "Goal updated",
                            EventKind::Error => "Session error",
                            _ => "Event",
                        };
                        let detail = text
                            .as_deref()
                            .map(|t| maybe_redact(t, redact_enabled, &mut redaction_count))
                            .map(|t| truncate_end_utf8(t.trim(), 220))
                            .filter(|t| !t.is_empty());
                        let line = match (detail, url) {
                            (Some(d), Some(u)) => format!("{kind_label}: {d} ({u})"),
                            (Some(d), None) => format!("{kind_label}: {d}"),
                            (None, Some(u)) => format!("{kind_label}: {u}"),
                            (None, None) => kind_label.to_string(),
                        };
                        if turn.notable_events.len() < 4 {
                            turn.notable_events.push(line);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // 过滤掉完全空壳的轮次，再重新编号保持连续
    let filtered: Vec<ExtractedTurn> = turns
        .into_iter()
        .filter(|t| {
            !t.user_text.is_empty()
                || !t.assistant_text.is_empty()
                || !t.notable_commands.is_empty()
                || !t.notable_events.is_empty()
        })
        .enumerate()
        .map(|(i, mut t)| {
            t.number = (i + 1) as u32;
            t
        })
        .collect();

    (
        filtered,
        file_changes,
        redaction_count,
        command_highlights_total,
    )
}

fn render_turn(turn: &ExtractedTurn) -> String {
    let mut out = Vec::new();
    out.push(format!("### Turn {}", turn.number));
    if !turn.user_text.is_empty() {
        out.push(format!("**User:**\n{}", turn.user_text));
    }
    if !turn.notable_events.is_empty() {
        let events = turn
            .notable_events
            .iter()
            .map(|e| format!("- [Event] {e}"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push(events);
    }
    if !turn.notable_commands.is_empty() {
        let cmds = turn
            .notable_commands
            .iter()
            .map(|c| format!("- [Activity] {c}"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push(cmds);
    }
    if !turn.assistant_text.is_empty() {
        out.push(format!("**Previous Agent:**\n{}", turn.assistant_text));
    }
    out.join("\n\n")
}

fn compute_omitted_ranges(total_turns: u32, selected: &BTreeSet<usize>) -> Vec<OmittedRange> {
    if total_turns == 0 {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut range_start: Option<u32> = None;
    for idx in 0..(total_turns as usize) {
        let turn_num = (idx + 1) as u32;
        if !selected.contains(&idx) {
            if range_start.is_none() {
                range_start = Some(turn_num);
            }
        } else if let Some(start) = range_start.take() {
            let end = turn_num - 1;
            ranges.push(OmittedRange {
                start_turn: start,
                end_turn: end,
                omitted_count: end - start + 1,
            });
        }
    }
    if let Some(start) = range_start {
        let end = total_turns;
        ranges.push(OmittedRange {
            start_turn: start,
            end_turn: end,
            omitted_count: end - start + 1,
        });
    }
    ranges
}

/// 构建带预算裁剪的跨 Agent 交接上下文（纯内存，不落盘）。
pub fn build_handoff_packet(input: BudgetBuildInput<'_>) -> BudgetBuildOutput {
    let max_history_bytes = input.budget_preset.max_history_bytes();
    let max_turn_text_bytes = input.budget_preset.max_turn_text_bytes();

    let (all_turns, file_changes, redaction_count, command_highlight_count) =
        extract_turns_and_activity(input.messages, input.redact_secrets, max_turn_text_bytes);
    let full_total_turns = all_turns.len() as u32;
    let source_last_turn_index = (full_total_turns > 0).then_some(full_total_turns);

    // 切回增量模式：只截取目标 Agent 离开期间新增的轮次；若尚无新增轮次则保底带入最后一轮
    let is_switch_back = input.switch_back_from_turn.is_some();
    let turns: Vec<ExtractedTurn> = match input.switch_back_from_turn {
        Some(start_turn) if start_turn > 1 => {
            let delta: Vec<ExtractedTurn> = all_turns
                .iter()
                .filter(|t| t.number >= start_turn)
                .cloned()
                .collect();
            if delta.is_empty() {
                all_turns.into_iter().rev().take(1).collect()
            } else {
                delta
            }
        }
        _ => all_turns,
    };
    let total_turns = turns.len() as u32;

    // 1. 头部元信息与隔离声明
    let mut header_lines = if is_switch_back {
        vec![
            format!(
                "# Cross-Agent Switch-Back Update ({} -> existing {} session)",
                input.source_provider, input.target_provider
            ),
            String::new(),
            "Welcome back to this task. You already hold the earlier conversation in your native session context.".to_string(),
            "Below is ONLY the incremental progress that happened while another coding agent worked in this workspace.".to_string(),
            "Important grounding rules:".to_string(),
            "- Treat the updates below as **historical observations** from the interim agent, NOT guaranteed current disk state.".to_string(),
            "- Verify actual files and workspace state before making further edits.".to_string(),
            String::new(),
            format!("- Interim Agent: `{}`", input.source_provider),
            format!("- Interim Session ID: `{}`", input.source_session_id),
        ]
    } else {
        vec![
            format!(
                "# Cross-Agent Session Handoff ({} -> {})",
                input.source_provider, input.target_provider
            ),
            String::new(),
            "You are continuing a software engineering task previously worked on by another coding agent."
                .to_string(),
            "Important grounding rules:".to_string(),
            "- Treat the prior conversation history below as **historical observations**, NOT guaranteed current disk state.".to_string(),
            "- Verify actual files and workspace state before making assumptions or edits.".to_string(),
            "- If turns were omitted due to context budget, this environment does NOT provide automatic access to the omitted source transcript.".to_string(),
            String::new(),
            format!("- Source Agent: `{}`", input.source_provider),
            format!("- Source Session ID: `{}`", input.source_session_id),
        ]
    };
    if let Some(title) = input.title.filter(|t| !t.trim().is_empty()) {
        header_lines.push(format!("- Session Title: {}", title.trim()));
    }
    if let Some(dir) = input.project_dir.filter(|d| !d.trim().is_empty()) {
        header_lines.push(format!("- Workspace Directory: `{}`", dir.trim()));
    }
    let header_block = header_lines.join("\n");

    // 2. 实时工作区快照（独立区块，优先级高于旧对话）
    let git_block = input
        .git_snapshot
        .map(|snap| format!("## Current Workspace Snapshot (Live)\n\n{}", snap.render()));

    // 3. 历史文件改动汇总（最多 25 个文件，按改动行数降序）
    let activity_block = if file_changes.is_empty() {
        None
    } else {
        let mut items: Vec<(&String, &FileChangeAgg)> = file_changes.iter().collect();
        items.sort_by(|a, b| {
            (b.1.added + b.1.removed)
                .cmp(&(a.1.added + a.1.removed))
                .then_with(|| a.0.cmp(b.0))
        });
        let shown = items.iter().take(25);
        let mut lines = vec![
            "## Files Modified in Prior Session (Observed from transcript — verify on disk)"
                .to_string(),
            String::new(),
        ];
        for (path, agg) in shown {
            let op = match agg.op {
                DiffOp::Add => "add",
                DiffOp::Update => "edit",
                DiffOp::Delete => "delete",
                DiffOp::Rename => "rename",
            };
            lines.push(format!(
                "- `{path}` ({op}, +{} -{}, {} edits)",
                agg.added, agg.removed, agg.touches
            ));
        }
        if items.len() > 25 {
            lines.push(format!("- ... ({} more files omitted)", items.len() - 25));
        }
        Some(lines.join("\n"))
    };

    // 4. 计算可用于历史轮次的剩余字节预算
    let fixed_bytes = header_block.len()
        + git_block.as_ref().map_or(0, |b| b.len() + 2)
        + activity_block.as_ref().map_or(0, |b| b.len() + 2)
        + 512; // 预留标题与省略提示开销
    let history_budget = max_history_bytes.saturating_sub(fixed_bytes).max(1024);

    // 预先渲染每轮并按优先级挑选
    let rendered_turns: Vec<String> = turns.iter().map(render_turn).collect();
    let mut selected: BTreeSet<usize> = BTreeSet::new();
    let mut used_bytes = 0usize;

    if !turns.is_empty() {
        // 锚点 1：首轮（任务原始需求）
        let first_idx = 0;
        // 锚点 2：最后一轮（最新进展/失败现场）
        let last_idx = turns.len() - 1;

        // 优先确保最后一轮和首轮都尽量入选（若单轮过大则按需再压缩）
        let mut priority_order: Vec<usize> = Vec::new();
        priority_order.push(last_idx);
        if first_idx != last_idx {
            priority_order.push(first_idx);
        }
        // 倒数第二轮
        if turns.len() >= 3 {
            priority_order.push(turns.len() - 2);
        }
        // 带失败/中断的高信号轮次（从近到远）
        for idx in (0..turns.len()).rev() {
            if turns[idx].had_failure_or_abort && !priority_order.contains(&idx) {
                priority_order.push(idx);
            }
        }
        // 其余轮次从近到远补入
        for idx in (0..turns.len()).rev() {
            if !priority_order.contains(&idx) {
                priority_order.push(idx);
            }
        }

        for idx in priority_order {
            let cost = rendered_turns[idx].len() + 2;
            if selected.is_empty() && cost > history_budget {
                // 即使单轮超预算，也保证至少带入最后一轮的截断版本
                selected.insert(idx);
                used_bytes = history_budget;
                continue;
            }
            if used_bytes + cost <= history_budget {
                selected.insert(idx);
                used_bytes += cost;
            }
        }
    }

    let omitted_ranges = compute_omitted_ranges(total_turns, &selected);

    // 5. 按原始时间顺序拼装对话历史，在省略区间插入明确提示
    let mut history_sections: Vec<String> = Vec::new();
    if turns.is_empty() {
        history_sections.push(
            "## Prior Conversation History (Observed)\n\n_(No visible conversation turns were extracted from the source session.)_"
                .to_string(),
        );
    } else {
        let mut chunks: Vec<String> = vec![format!(
            "## Prior Conversation History (Observed — {} of {} turns included)",
            selected.len(),
            total_turns
        )];

        let mut omitted_by_start: HashMap<u32, &OmittedRange> = HashMap::new();
        for range in &omitted_ranges {
            omitted_by_start.insert(range.start_turn, range);
        }

        let mut idx = 0usize;
        while idx < turns.len() {
            let turn_num = (idx + 1) as u32;
            if let Some(range) = omitted_by_start.get(&turn_num) {
                let label = if range.start_turn == range.end_turn {
                    format!("turn {}", range.start_turn)
                } else {
                    format!("turns {}–{}", range.start_turn, range.end_turn)
                };
                chunks.push(format!(
                    "> [Omitted {label} ({} turn(s)) due to handoff context budget. Omitted messages are not auto-readable from this session.]",
                    range.omitted_count
                ));
                idx = range.end_turn as usize;
                continue;
            }

            if selected.contains(&idx) {
                let block = if selected.len() == 1 && rendered_turns[idx].len() > history_budget {
                    truncate_middle_utf8(&rendered_turns[idx], history_budget)
                } else {
                    rendered_turns[idx].clone()
                };
                chunks.push(block);
            }
            idx += 1;
        }
        history_sections.push(chunks.join("\n\n"));
    }

    // 6. 下一步指令（用户自定义新指令永不截断；未提供时使用安全只读确认指令）
    let trimmed_instruction = input
        .user_instruction
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let next_step_block = match trimmed_instruction {
        Some(custom) => format!("## Next Step (User Instruction)\n\n{custom}"),
        None => "## Next Step\n\n\
                 Please absorb this handoff context without modifying any files yet. \
                 Reply concisely (3–6 bullet points) confirming:\n\
                 1. Your understanding of the current goal and what was already done.\n\
                 2. Any discrepancies or pending issues you notice.\n\
                 3. Your recommended immediate next step, then wait for my confirmation."
            .to_string(),
    };

    let mut sections = vec![header_block];
    if let Some(git) = git_block {
        sections.push(git);
    }
    if let Some(act) = activity_block {
        sections.push(act);
    }
    sections.extend(history_sections);
    sections.push(next_step_block);

    let prompt_text = sections.join("\n\n");
    let payload_bytes = prompt_text.len();
    let estimated_tokens = estimate_tokens(&prompt_text);

    BudgetBuildOutput {
        prompt_text,
        stats: HandoffStats {
            estimated_tokens,
            payload_bytes,
            total_turns,
            included_turns: selected.len() as u32,
            omitted_ranges,
            redaction_count,
            has_git_snapshot: input.git_snapshot.is_some(),
            file_change_count: file_changes.len(),
            command_highlight_count,
        },
        source_last_turn_index,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_manager::model::{DiffFile, DiffSummary, ImageRef, ImageSource};

    fn make_turn_messages(count: usize, body_pad: usize) -> Vec<SessionMessage> {
        let mut msgs = Vec::new();
        for i in 1..=count {
            let pad = "x".repeat(body_pad);
            msgs.push(SessionMessage::from_blocks(
                "user",
                Some(i as i64 * 1000),
                vec![SessionBlock::text(format!("User task turn {i}: {pad}"))],
            ));
            msgs.push(SessionMessage::from_blocks(
                "assistant",
                Some(i as i64 * 1000 + 500),
                vec![
                    SessionBlock::Thinking {
                        text: format!("SECRET_THINKING_TURN_{i}"),
                        summary: None,
                        redacted: false,
                        duration_ms: None,
                        full: None,
                    },
                    SessionBlock::text(format!("Assistant reply turn {i}: {pad}")),
                ],
            ));
        }
        msgs
    }

    #[test]
    fn strips_injected_thinking_and_images_while_preserving_original_and_latest_turns() {
        let mut msgs = vec![SessionMessage {
            role: "user".into(),
            injected: true,
            blocks: vec![SessionBlock::text("SHOULD_NOT_APPEAR_INJECTED_SYSTEM")],
            ..SessionMessage::default()
        }];
        msgs.extend(make_turn_messages(10, 1200));
        msgs.push(SessionMessage::from_blocks(
            "user",
            Some(99_000),
            vec![
                SessionBlock::text("Final question with image"),
                SessionBlock::Image {
                    image: ImageRef {
                        source: ImageSource::LocalFile {
                            path: "/tmp/shot.png".into(),
                        },
                        media_type: "image/png".into(),
                        size: 4096,
                        alt: None,
                    },
                },
            ],
        ));

        let custom_instruction = "KEEP_THIS_CUSTOM_USER_INSTRUCTION_INTACT_12345".repeat(20);
        let out = build_handoff_packet(BudgetBuildInput {
            source_provider: "claude",
            source_session_id: "c-1",
            target_provider: "codex",
            title: Some("Fix handoff"),
            project_dir: Some("/repo"),
            messages: &msgs,
            git_snapshot: None,
            budget_preset: HandoffBudgetPreset::Compact,
            redact_secrets: true,
            user_instruction: Some(&custom_instruction),
            switch_back_from_turn: None,
        });

        assert!(!out
            .prompt_text
            .contains("SHOULD_NOT_APPEAR_INJECTED_SYSTEM"));
        assert!(!out.prompt_text.contains("SECRET_THINKING_TURN"));
        assert!(out.prompt_text.contains("User task turn 1:"));
        assert!(out.prompt_text.contains("Final question with image"));
        assert!(out.prompt_text.contains("[1 image attachment omitted]"));
        assert!(out.prompt_text.contains(&custom_instruction));
        assert!(!out.stats.omitted_ranges.is_empty());
        assert!(out
            .prompt_text
            .contains("not auto-readable from this session"));
    }

    #[test]
    fn summarizes_diffs_command_failures_and_redacts_secrets_before_truncation() {
        let msgs = vec![
            SessionMessage::from_blocks(
                "user",
                Some(1000),
                vec![SessionBlock::text(
                    "Debug auth with key sk-ant-api03-1234567890abcdefghijklmnop",
                )],
            ),
            SessionMessage::from_blocks(
                "assistant",
                Some(2000),
                vec![
                    SessionBlock::ToolCall {
                        id: "c1".into(),
                        raw_name: "Edit".into(),
                        kind: ToolKind::Edit,
                        title: "src/auth.rs".into(),
                        detail: None,
                        server: None,
                        input_preview: "{}".into(),
                        input_total_len: 2,
                        input_full: None,
                        diff: Some(DiffSummary {
                            files: vec![DiffFile {
                                path: "src/auth.rs".into(),
                                op: DiffOp::Update,
                                added: 10,
                                removed: 3,
                            }],
                            added: 10,
                            removed: 3,
                            full: None,
                        }),
                        by_user: false,
                    },
                    SessionBlock::ToolCall {
                        id: "c2".into(),
                        raw_name: "Bash".into(),
                        kind: ToolKind::Shell,
                        title: "cargo test".into(),
                        detail: None,
                        server: None,
                        input_preview: "{}".into(),
                        input_total_len: 2,
                        input_full: None,
                        diff: None,
                        by_user: false,
                    },
                    SessionBlock::ToolResult {
                        call_id: "c2".into(),
                        status: ToolStatus::Error,
                        preview: "error[E0433]: failed to resolve".into(),
                        total_len: 31,
                        line_count: 1,
                        truncated: false,
                        full: None,
                        exit_code: Some(101),
                        duration_ms: Some(1200),
                        images: vec![],
                        saved_path: None,
                    },
                    SessionBlock::text("Hit compile error E0433 in auth.rs."),
                ],
            ),
        ];

        let out = build_handoff_packet(BudgetBuildInput {
            source_provider: "claude",
            source_session_id: "c-2",
            target_provider: "codex",
            title: None,
            project_dir: None,
            messages: &msgs,
            git_snapshot: None,
            budget_preset: HandoffBudgetPreset::Standard,
            redact_secrets: true,
            user_instruction: None,
            switch_back_from_turn: None,
        });

        assert!(!out.prompt_text.contains("1234567890abcdefghijklmnop"));
        assert!(out.prompt_text.contains("[REDACTED_API_KEY]"));
        assert_eq!(out.stats.redaction_count, 1);
        assert_eq!(out.stats.file_change_count, 1);
        assert_eq!(out.stats.command_highlight_count, 1);
        assert!(out.prompt_text.contains("`src/auth.rs` (edit, +10 -3"));
        assert!(out.prompt_text.contains("`cargo test` -> error (exit 101)"));
    }

    #[test]
    fn works_with_shared_claude_and_codex_fixtures() {
        let fixtures = [
            (
                "claude",
                "codex",
                include_str!("../../../../../tests/fixtures/sessions/claude.messages.json"),
            ),
            (
                "codex",
                "claude",
                include_str!("../../../../../tests/fixtures/sessions/codex.messages.json"),
            ),
        ];
        for (src, dst, raw) in fixtures {
            let messages: Vec<SessionMessage> =
                serde_json::from_str(raw).expect("parse session fixture");
            let out = build_handoff_packet(BudgetBuildInput {
                source_provider: src,
                source_session_id: "fixture-id",
                target_provider: dst,
                title: Some("Fixture session"),
                project_dir: None,
                messages: &messages,
                git_snapshot: None,
                budget_preset: HandoffBudgetPreset::Standard,
                redact_secrets: true,
                user_instruction: None,
                switch_back_from_turn: None,
            });
            assert!(!out.prompt_text.is_empty());
            assert!(
                out.stats.payload_bytes <= HandoffBudgetPreset::Standard.max_history_bytes() + 2048
            );
            assert!(out.stats.included_turns >= 1);
        }
    }

    #[test]
    fn switch_back_delta_only_includes_turns_since_away() {
        let msgs = make_turn_messages(4, 30);
        let out = build_handoff_packet(BudgetBuildInput {
            source_provider: "codex",
            source_session_id: "codex-1",
            target_provider: "claude",
            title: Some("Return to Claude"),
            project_dir: None,
            messages: &msgs,
            git_snapshot: None,
            budget_preset: HandoffBudgetPreset::Standard,
            redact_secrets: true,
            user_instruction: None,
            switch_back_from_turn: Some(3),
        });

        assert!(out.prompt_text.contains("Cross-Agent Switch-Back Update"));
        assert!(!out.prompt_text.contains("User task turn 1:"));
        assert!(!out.prompt_text.contains("User task turn 2:"));
        assert!(out.prompt_text.contains("User task turn 3:"));
        assert!(out.prompt_text.contains("User task turn 4:"));
        assert_eq!(out.stats.total_turns, 2);
        assert_eq!(out.source_last_turn_index, Some(4));
    }
}
