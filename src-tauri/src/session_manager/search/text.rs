//! Searchable message text and Unicode-aware snippets with UTF-16 highlights.

use super::super::model::{SessionBlock, SessionMessage};
use super::index::ROW_SHIFT;
use super::ContentHighlight;

const MAX_MESSAGES_PER_SOURCE: usize = 1 << ROW_SHIFT;
/// 单条消息收录的最大字符数
pub(super) const MAX_ROW_CHARS: usize = 20_000;
/// 摘录里命中词前后保留的字符数
const SNIPPET_BEFORE: usize = 30;
const SNIPPET_AFTER: usize = 90;

/// 一条消息的收录文本：用户与 Agent 的 Text 块，跳过注入内容
pub fn message_rows(messages: &[SessionMessage]) -> Vec<(usize, String)> {
    messages
        .iter()
        .enumerate()
        .take(MAX_MESSAGES_PER_SOURCE)
        .filter(|(_, message)| {
            !message.injected && matches!(message.role.as_str(), "user" | "assistant")
        })
        .filter_map(|(index, message)| {
            let text = if message.blocks.is_empty() {
                message.content.clone()
            } else {
                message
                    .blocks
                    .iter()
                    .filter_map(|block| match block {
                        SessionBlock::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            Some((index, truncate_chars(text, MAX_ROW_CHARS)))
        })
        .collect()
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => text[..cut].to_string(),
        None => text.to_string(),
    }
}

/// 取命中词附近的一段原文，并保留完整正文匹配产生的 UTF-16 高亮范围。
/// 裁剪上下文或压缩空白后重新查找会改变结果（例如词尾 Σ 的大小写规则）。
pub(super) fn make_highlighted_snippet(text: &str, query: &str) -> (String, Vec<ContentHighlight>) {
    let hay: Vec<char> = text.chars().collect();
    let normalized = text.to_lowercase();
    let needle = query.to_lowercase();
    // 小写展开（如 İ → i + combining dot）会改变下标。按展开字符数映射回原文；
    // 默认 Unicode 小写唯一的上下文规则 Final_Sigma 不改变字符数。
    let original_positions: Vec<usize> = hay
        .iter()
        .enumerate()
        .flat_map(|(index, c)| std::iter::repeat_n(index, c.to_lowercase().count()))
        .collect();
    let mut matched = vec![false; hay.len()];
    let mut first = None;
    if !needle.is_empty() {
        let needle_chars = needle.chars().count();
        let mut previous_byte = 0;
        let mut normalized_at = 0;
        for (byte, _) in normalized.match_indices(&needle) {
            normalized_at += normalized[previous_byte..byte].chars().count();
            previous_byte = byte;
            let start = original_positions[normalized_at];
            let end = original_positions[normalized_at + needle_chars - 1] + 1;
            first.get_or_insert((start, end));
            matched[start..end].fill(true);
        }
    }
    let (start, end) = match first {
        Some((start, end)) => (
            start.saturating_sub(SNIPPET_BEFORE),
            (end + SNIPPET_AFTER).min(hay.len()),
        ),
        None => (0, (SNIPPET_BEFORE + SNIPPET_AFTER).min(hay.len())),
    };

    let mut snippet = String::new();
    let mut highlights: Vec<ContentHighlight> = Vec::new();
    let mut utf16_at = 0;
    let mut append = |c: char, highlighted: bool| {
        let end = utf16_at + c.len_utf16();
        snippet.push(c);
        if highlighted {
            if let Some(previous) = highlights.last_mut().filter(|range| range.end == utf16_at) {
                previous.end = end;
            } else {
                highlights.push(ContentHighlight {
                    start: utf16_at,
                    end,
                });
            }
        }
        utf16_at = end;
    };
    if start > 0 {
        append('…', false);
    }
    // 连续空白压成一个空格；开头的空白直接丢掉。范围跟随实际输出，
    // 一个压缩空格只要包含命中的原始空白，就保留高亮。
    let mut pending_space = false;
    let mut pending_highlight = false;
    let mut started = false;
    for index in start..end {
        let c = hay[index];
        if c.is_whitespace() {
            pending_space = started;
            pending_highlight |= matched[index];
            continue;
        }
        if pending_space {
            append(' ', pending_highlight);
        }
        pending_space = false;
        pending_highlight = false;
        append(c, matched[index]);
        started = true;
    }
    if end < hay.len() {
        append('…', false);
    }
    (snippet, highlights)
}

#[cfg(test)]
pub(super) fn make_snippet(text: &str, query: &str) -> String {
    make_highlighted_snippet(text, query).0
}
