//! 借用 rollout 行的字段，避免为分派和未使用字段分配内容。

use crate::session_manager::providers::codex_items::{opt_str, Contents, RawItem, Str};
use serde::Deserialize;
use serde_json::Value;

/// 嗅探行首类型时最多看的字节数。
const SNIFF_BYTES: usize = 512;

// ─── 行结构（只声明用得到的字段，其余跳过不分配）──────────────────────────

#[derive(Deserialize)]
struct Line<'a, P> {
    #[serde(default, borrow)]
    timestamp: Option<Str<'a>>,
    payload: P,
}

#[derive(Deserialize)]
pub(super) struct Head<'a> {
    #[serde(rename = "type", default, borrow)]
    pub(super) ty: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) payload: Option<PayloadHead<'a>>,
}

#[derive(Deserialize)]
pub(super) struct PayloadHead<'a> {
    #[serde(rename = "type", default, borrow)]
    pub(super) ty: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct MessagePayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) role: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) content: Option<Contents<'a>>,
    #[serde(default, borrow)]
    pub(super) phase: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct ReasoningPayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) summary: Option<Contents<'a>>,
    #[serde(default, borrow)]
    pub(super) content: Option<Contents<'a>>,
}

#[derive(Deserialize)]
pub(super) struct FunctionCallPayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) name: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) namespace: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) arguments: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) call_id: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct CustomCallPayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) name: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) input: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) call_id: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct OutputPayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) call_id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) output: Option<Contents<'a>>,
}

#[derive(Deserialize)]
pub(super) struct ActionPayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) call_id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) status: Option<Str<'a>>,
    #[serde(default)]
    pub(super) action: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct AgentMessagePayload<'a> {
    #[serde(default, borrow)]
    pub(super) id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) author: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) content: Option<Contents<'a>>,
}

#[derive(Deserialize)]
pub(super) struct TurnContextPayload<'a> {
    #[serde(default, borrow)]
    pub(super) turn_id: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) model: Option<Str<'a>>,
}

#[derive(Deserialize, Default, Clone, Copy)]
pub(super) struct TokenUsage {
    #[serde(default)]
    pub(super) input_tokens: u64,
    #[serde(default)]
    pub(super) cached_input_tokens: u64,
    #[serde(default)]
    pub(super) cache_write_input_tokens: u64,
    #[serde(default)]
    pub(super) output_tokens: u64,
    #[serde(default)]
    pub(super) reasoning_output_tokens: u64,
}

impl TokenUsage {
    pub(super) fn add(&mut self, other: &TokenUsage) {
        self.input_tokens += other.input_tokens;
        self.cached_input_tokens += other.cached_input_tokens;
        self.cache_write_input_tokens += other.cache_write_input_tokens;
        self.output_tokens += other.output_tokens;
        self.reasoning_output_tokens += other.reasoning_output_tokens;
    }
}

#[derive(Deserialize)]
pub(super) struct UsageRecordPayload<'a> {
    #[serde(default, borrow)]
    pub(super) turn_id: Option<Str<'a>>,
    #[serde(default)]
    pub(super) turn_token_usage: Option<TokenUsage>,
}

/// `thread_goal_updated`：Codex 把 `/goal` 的完整目标记在这里；注入上下文里超过
/// 700 字节的目标会被写成 `[objective omitted; exceeds the evidence limit]`
#[derive(Deserialize)]
pub(super) struct GoalUpdatedPayload<'a> {
    #[serde(borrow)]
    pub(super) goal: GoalPayload<'a>,
}

#[derive(Deserialize)]
pub(super) struct GoalPayload<'a> {
    #[serde(default, borrow)]
    pub(super) objective: Option<Str<'a>>,
    #[serde(default, borrow)]
    pub(super) status: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct CompactedPayload<'a> {
    #[serde(default, borrow)]
    pub(super) message: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct ThreadSettings<'a> {
    #[serde(default, borrow)]
    pub(super) model: Option<Str<'a>>,
}

#[derive(Deserialize)]
pub(super) struct TokenInfo {
    #[serde(default)]
    pub(super) last_token_usage: Option<TokenUsage>,
}

/// item_completed 以外的 event_msg（task_started / task_complete / turn_aborted /
/// thread_settings_applied / token_count）
#[derive(Deserialize)]
pub(super) struct EventPayload<'a> {
    #[serde(default, borrow)]
    pub(super) turn_id: Option<Str<'a>>,
    #[serde(default)]
    pub(super) reason: Option<Value>,
    #[serde(default, borrow)]
    pub(super) thread_settings: Option<ThreadSettings<'a>>,
    #[serde(default)]
    pub(super) info: Option<TokenInfo>,
}

#[derive(Deserialize)]
pub(super) struct ItemCompletedPayload<'a> {
    #[serde(borrow)]
    pub(super) item: RawItem<'a>,
}

pub(super) fn owned(value: &Option<Str<'_>>) -> Option<String> {
    opt_str(value).map(str::to_string)
}

fn parse_ts(raw: Option<&Str<'_>>) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(raw?.as_str())
        .ok()
        .map(|dt| dt.timestamp_millis())
}

/// 解析整行，只取 `timestamp` 与指定形状的 `payload`
pub(super) fn parse_line<'a, P: Deserialize<'a>>(line: &'a [u8]) -> Option<(Option<i64>, P)> {
    let parsed: Line<'a, P> = serde_json::from_slice(line).ok()?;
    Some((parse_ts(parsed.timestamp.as_ref()), parsed.payload))
}

/// 从行首嗅探 `(顶层 type, payload.type)`，避免为分派把大行完整解析两遍。
/// Codex 写出的行形如 `{"timestamp":…,"ordinal":N,"type":"response_item","payload":{"type":"…",…`；
/// 键序不符时返回 `None`，由调用方退回完整解析。
pub(super) fn sniff_types(line: &[u8]) -> Option<(&str, Option<&str>)> {
    let head = &line[..line.len().min(SNIFF_BYTES)];
    let head = match std::str::from_utf8(head) {
        Ok(head) => head,
        Err(e) => std::str::from_utf8(&head[..e.valid_up_to()]).ok()?,
    };
    let payload_at = head.find("\"payload\":")?;
    let top = quoted_value_after(&head[..payload_at], "\"type\":\"")?;
    let sub = head[payload_at + "\"payload\":".len()..]
        .trim_start()
        .strip_prefix('{')
        .map(str::trim_start)
        .and_then(|p| p.strip_prefix("\"type\":\""))
        .and_then(|p| p.split_once('"'))
        .map(|(ty, _)| ty);
    Some((top, sub))
}

fn quoted_value_after<'s>(haystack: &'s str, key: &str) -> Option<&'s str> {
    let start = haystack.find(key)? + key.len();
    haystack[start..].split_once('"').map(|(value, _)| value)
}
