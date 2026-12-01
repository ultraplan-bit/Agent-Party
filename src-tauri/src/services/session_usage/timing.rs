//! 对话链与请求计时估算：按 JSONL 行之间的 `uuid`/`parentUuid` 关系，从工具结果
//! 或用户消息推到回复结束，估出请求耗时与首字时间。仅 Claude 路径使用。

use super::claude::ParsedAssistantUsage;
use super::common::{
    estimated_first_token_ms, estimated_latency_ms, parse_timestamp_millis, EstimatedTiming,
};
use crate::error::AppError;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};

/// 一行日志在对话链上的位置，只留估算请求耗时用得到的三样。
pub(super) struct ChainNode {
    parent: Option<uuid::Uuid>,
    timestamp_ms: Option<i64>,
    /// `attachment` 行的时间戳不可靠（有的是回复开始后才补记的），找请求起点时跳过。
    is_attachment: bool,
}

pub(super) type ChainNodes = HashMap<uuid::Uuid, ChainNode>;

fn parse_line_uuid(value: &serde_json::Value, key: &str) -> Option<uuid::Uuid> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
}

pub(super) fn record_chain_node(chain: &mut ChainNodes, value: &serde_json::Value) {
    let Some(uuid) = parse_line_uuid(value, "uuid") else {
        return;
    };
    chain.insert(
        uuid,
        ChainNode {
            parent: parse_line_uuid(value, "parentUuid"),
            timestamp_ms: value
                .get("timestamp")
                .and_then(|v| v.as_str())
                .and_then(parse_timestamp_millis),
            is_attachment: value.get("type").and_then(|t| t.as_str()) == Some("attachment"),
        },
    );
}

/// 增量读取时往游标前回看的字节数。回复的第一块常常紧跟在游标后面，而它的
/// 起点行（用户消息、工具结果）在游标前面：工具结果先落盘，回复要等整条
/// 结束才一次写完。起点行比这个窗口还大（比如带图片的工具结果）时，那一条
/// 请求就不估耗时。
const CHAIN_SEED_BYTES: i64 = 256 * 1024;

/// 把游标前一小段里的行记进对话链和回复计时（只取这两样，不导入）。回复的
/// 前几块可能已经被上一轮读走，这一轮要靠它们才知道回复从哪一块开始。返回后
/// 文件位置停在 `offset`。回看读不出来不算错，只是少估几条耗时。
pub(super) fn read_chain_seed(
    file: &mut fs::File,
    offset: i64,
    chain: &mut ChainNodes,
    timings: &mut HashMap<String, MessageTiming>,
) -> Result<(), AppError> {
    let len = offset.clamp(0, CHAIN_SEED_BYTES);
    if len == 0 {
        return Ok(());
    }
    let mut window = vec![0u8; len as usize];
    let read_ok = file
        .seek(SeekFrom::Start((offset - len) as u64))
        .and_then(|_| file.read_exact(&mut window))
        .is_ok();
    file.seek(SeekFrom::Start(offset as u64))
        .map_err(|e| AppError::Config(format!("无法定位文件偏移: {e}")))?;
    if !read_ok {
        return Ok(());
    }

    let mut lines = window.split(|b| *b == b'\n');
    if offset > len {
        // 窗口不是从文件头开始，第一段多半是半行
        lines.next();
    }
    for line in lines {
        if let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) {
            record_chain_node(chain, &value);
            if let Some(msg_id) = assistant_message_id(&value) {
                record_block_timing(timings, &value, msg_id);
            }
        }
    }
    Ok(())
}

/// assistant 行的 `message.id`；别的行返回 None。
fn assistant_message_id(value: &serde_json::Value) -> Option<&str> {
    if value.get("type").and_then(|t| t.as_str()) != Some("assistant") {
        return None;
    }
    value.get("message")?.get("id")?.as_str()
}

/// 一条回复（同一个 message.id 的所有内容块）的计时线索。
pub(super) struct MessageTiming {
    /// 文件里最先出现的那一块的父行，请求起点沿它往上找。
    first_parent: Option<uuid::Uuid>,
    /// 最先出现的那一块是不是这条回复的第一块。不是的话（前面的块在回看窗口
    /// 之外）起点会取晚、速度偏高，宁可不估。旧版日志没有 `apiBlockIndex`，按是处理。
    pub(super) starts_at_first_block: bool,
    /// 回复开始输出的时刻，即首字：第一块是思考块时，用它写完的时刻减去 Claude Code
    /// 记的 `thinkingDurationMs`（从这一块的 content_block_start 计到 content_block_stop）。
    /// 第一块是文字或工具调用时，块的时间戳只是它写完的时刻，推不出首字，为 None。
    first_output_ms: Option<i64>,
    /// 各块时间戳（块写完的时刻）里最晚的一个，即回复结束。
    end_ms: Option<i64>,
}

/// 把一个内容块记进它所属回复的计时：最先出现的块定起点，各块里最晚的定结束。
pub(super) fn record_block_timing(
    timings: &mut HashMap<String, MessageTiming>,
    value: &serde_json::Value,
    msg_id: &str,
) {
    let block_end_ms = value
        .get("timestamp")
        .and_then(|v| v.as_str())
        .and_then(parse_timestamp_millis);
    let timing = timings.entry(msg_id.to_string()).or_insert_with(|| {
        let starts_at_first_block = value
            .get("apiBlockIndex")
            .is_none_or(|index| index.as_u64() == Some(0));
        MessageTiming {
            first_parent: parse_line_uuid(value, "parentUuid"),
            starts_at_first_block,
            first_output_ms: starts_at_first_block
                .then(|| thinking_block_start_ms(value, block_end_ms?))
                .flatten(),
            end_ms: None,
        }
    });
    timing.end_ms = timing.end_ms.max(block_end_ms);
}

/// 思考块开始的时刻：块写完的时刻减去 `thinkingDurationMs`。不是思考块、
/// 没有这个字段（旧版 Claude Code）时返回 None。
fn thinking_block_start_ms(value: &serde_json::Value, block_end_ms: i64) -> Option<i64> {
    let duration_ms = value.get("thinkingDurationMs")?.as_i64()?;
    let first_block_type = value
        .get("message")?
        .get("content")?
        .get(0)?
        .get("type")?
        .as_str()?;
    (first_block_type == "thinking" && duration_ms > 0).then(|| block_end_ms - duration_ms)
}

/// 沿父链往上最多走这么多行。
const MAX_CHAIN_HOPS: usize = 32;

/// 请求起点：从回复第一块的父行往上，跳过 `attachment`，第一个别的行（用户
/// 消息、工具结果、出错重试的 system 行）的时间戳。
fn resolve_request_start_ms(chain: &ChainNodes, first_parent: Option<uuid::Uuid>) -> Option<i64> {
    let mut cursor = first_parent?;
    for _ in 0..MAX_CHAIN_HOPS {
        let node = chain.get(&cursor)?;
        if !node.is_attachment {
            return node.timestamp_ms;
        }
        cursor = node.parent?;
    }
    None
}

/// 把对话链、回复计时与一条带 stop_reason 的回复合成耗时线索。推不出来时为 None，
/// 入库写 0 / NULL。只有写完整了的回复（有 stop_reason）且看得到它第一块时才估。
pub(super) fn estimate_reply_timing(
    chain: &ChainNodes,
    timings: &HashMap<String, MessageTiming>,
    msg: &ParsedAssistantUsage,
) -> Option<EstimatedTiming> {
    timings
        .get(&msg.message_id)
        .filter(|timing| msg.stop_reason.is_some() && timing.starts_at_first_block)
        .and_then(|timing| {
            let start_ms = resolve_request_start_ms(chain, timing.first_parent)?;
            let latency_ms = estimated_latency_ms(start_ms, timing.end_ms?)?;
            let first_token_ms = timing.first_output_ms.and_then(|first_output_ms| {
                estimated_first_token_ms(start_ms, first_output_ms, latency_ms)
            });
            Some(EstimatedTiming {
                latency_ms,
                first_token_ms,
            })
        })
}
