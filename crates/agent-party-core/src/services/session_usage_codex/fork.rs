use super::files::{thread_id_from_filename, ParentFileStamp, RolloutIndex};
use super::parser::{ParentResolution, ParsedCodexFile};
use super::tokens::{
    parse_signature_counters, ParsedTokenEvent, TokenCountersSignature, TokenUsageSignature,
};
use crate::codex_rollout_file;
use chrono::{DateTime, Utc};
use std::fs;
use std::io::BufRead;
use std::path::PathBuf;

/// Metadata-only dependency snapshot; opening a file checks accessibility and
/// gives the same identity stamp used by the parent timeline cache. Include all
/// candidates so archive moves, replacements and duplicate candidates retry.
/// This must be called without holding the replay-cache mutex.
pub(super) fn parent_dependency_stamp(
    parent_id: &str,
    rollout_index: &RolloutIndex,
) -> Option<Vec<(PathBuf, ParentFileStamp)>> {
    let candidates = rollout_index.get(parent_id)?;
    let mut files = Vec::with_capacity(candidates.len());
    for path in candidates {
        let file = fs::File::open(path).ok()?;
        files.push((path.clone(), ParentFileStamp::from_file(&file)?));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Some(files)
}

pub(super) fn matching_replay_prefix(
    child: &[ParsedTokenEvent],
    parent: &[TokenUsageSignature],
) -> usize {
    let mut parent_offset = 0usize;
    let mut matched = 0usize;
    for event in child {
        let Some(relative_match) = parent[parent_offset..]
            .iter()
            .position(|signature| signature == &event.signature)
        else {
            break;
        };
        parent_offset += relative_match + 1;
        matched += 1;
    }
    matched
}

/// Every billable event is the child's own request: exact `last_token_usage`
/// and a timestamp after the fork. Copied parent history fails the time check.
pub(super) fn child_events_after_fork(parsed: &ParsedCodexFile) -> Option<()> {
    let cutoff = parsed.root_timestamp?;
    for event in parsed
        .token_events
        .iter()
        .chain(&parsed.usage_record_events)
    {
        let last = event.signature.last.as_ref()?;
        if last.input.is_none()
            || last.output.is_none()
            || DateTime::parse_from_rfc3339(event.timestamp.as_deref()?)
                .ok()?
                .with_timezone(&Utc)
                <= cutoff
        {
            return None;
        }
    }
    Some(())
}

// Codex 0.167+ forks/resumes of a finished thread number the child's records
// from the parent's cutoff (`ordinal == forked_from_ordinal_exclusive`) and do
// not copy the parent history, so there is nothing to replay. Accept them
// without waiting for the parent to reach the fork time, which an idle parent
// never does.
pub(super) fn verified_ordinal_fork(parsed: &ParsedCodexFile) -> bool {
    matches!(parsed.parent, ParentResolution::Parent(_))
        && parsed.starts_at_fork_ordinal
        && !parsed.token_events.is_empty()
        && child_events_after_fork(parsed).is_some()
}

// A bounded-reference fork stores only its own requests. Accept this narrow case
// only with a complete physical prefix and an exact inherited counter baseline.
// Otherwise retain the existing replay/deferred path. Never rewrite rollout data.
pub(super) fn verified_bounded_fork(parsed: &ParsedCodexFile, index: &RolloutIndex) -> bool {
    use std::io::Read;

    (|| {
        let ParentResolution::Parent(parent_id) = &parsed.parent else {
            return None;
        };
        let hb = parsed.bounded_history.as_ref()?;
        if hb.get("thread_id")?.as_str()? != parent_id {
            return None;
        }
        let end = hb.get("end_byte_offset")?.as_u64()?;
        let count = hb.get("end_ordinal_exclusive")?.as_u64()?;
        if end == 0 || end > 64 * 1024 * 1024 || count == 0 {
            return None;
        }
        let first = parsed.token_events.first()?;
        // Reject copied/replayed history, cumulative-only accounting and invalid timestamps.
        // Fallback usage records also belong to this child only when their own
        // timestamps are after the fork. Keep their native response-based IDs.
        child_events_after_fork(parsed)?;
        let total = first.signature.total.as_ref()?;
        let last = first.signature.last.as_ref()?;
        let baseline = TokenCountersSignature {
            input: Some(total.input?.checked_sub(last.input?)?),
            cached_input: Some(total.cached_input?.checked_sub(last.cached_input?)?),
            output: Some(total.output?.checked_sub(last.output?)?),
            reasoning_output: Some(
                total
                    .reasoning_output?
                    .checked_sub(last.reasoning_output?)?,
            ),
            total: Some(total.total?.checked_sub(last.total?)?),
        };
        let mut found = false;
        for path in index.get(parent_id)? {
            // The reference identifies one physical rollout, not all logical pages.
            if thread_id_from_filename(path).as_deref() != Some(parent_id) {
                continue;
            }
            let file = fs::File::open(path).ok()?;
            let stamp = ParentFileStamp::from_file(&file)?;
            let mut reader = codex_rollout_file::reader_from_file(path, file).ok()?;
            let mut used = 0u64;
            let mut ordinal = 0u64;
            let mut first_record = true;
            let mut parent_total = None;
            while used < end {
                let mut bytes = Vec::new();
                let n = reader
                    .by_ref()
                    .take(end - used)
                    .read_until(b'\n', &mut bytes)
                    .ok()?;
                if n == 0 || bytes.last() != Some(&b'\n') {
                    return None;
                }
                used += n as u64;
                let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                if first_record {
                    ordinal = value.get("ordinal")?.as_u64()?;
                    let inherited = value
                        .pointer("/payload/history_base/end_ordinal_exclusive")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    if ordinal != inherited
                        || value.get("type")?.as_str()? != "session_meta"
                        || value.pointer("/payload/id")?.as_str()? != parent_id
                    {
                        return None;
                    }
                    first_record = false;
                }
                if value.get("ordinal")?.as_u64()? != ordinal {
                    return None;
                }
                ordinal = ordinal.checked_add(1)?;
                if value.get("type").and_then(|v| v.as_str()) == Some("event_msg")
                    && value.pointer("/payload/type").and_then(|v| v.as_str())
                        == Some("token_count")
                {
                    if let Some(v) = value.pointer("/payload/info/total_token_usage") {
                        parent_total = parse_signature_counters(Some(v));
                    }
                }
            }
            let after = fs::File::open(path).ok()?;
            if ParentFileStamp::from_file(&after)? != stamp {
                return None;
            }
            if used != end || ordinal != count || parent_total.as_ref() != Some(&baseline) {
                return None;
            }
            found = true;
        }
        found.then_some(())
    })()
    .is_some()
}
