//! Pi 会话格式的共享类型：解析结果、同步状态、请求身份与子会话作用域。
//!
//! 也负责 `last_synced_at` 中编码的 revision（尺寸 + 尾部指纹 + 是否完整），用于
//! 增量识别文件变化。

use rust_decimal::Decimal;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::super::session_usage_pi::Flavor;
use super::{
    COMPAT_REVISION_MARKER, LEGACY_REVISION_MARKER, REVISION_COMPLETE_SHIFT, REVISION_MARKER_SHIFT,
    REVISION_SIZE_MASK, REVISION_SIZE_SHIFT, SUBAGENT_REVISION_MARKER,
};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PiCosts {
    pub(super) input: Decimal,
    pub(super) output: Decimal,
    pub(super) cache_read: Decimal,
    pub(super) cache_write: Decimal,
    pub(super) total: Decimal,
}

impl PiCosts {
    pub(super) fn reported(self) -> Option<(Decimal, Decimal, Decimal, Decimal, Decimal)> {
        let component_total = self.input + self.output + self.cache_read + self.cache_write;
        let total = if self.total > Decimal::ZERO {
            self.total
        } else {
            component_total
        };
        (total > Decimal::ZERO).then_some((
            self.input,
            self.output,
            self.cache_read,
            self.cache_write,
            total,
        ))
    }
}

#[derive(Debug)]
pub(crate) struct PiUsageRecord {
    pub(super) request_id: String,
    pub(super) semantic_id: String,
    pub(super) has_entry_id: bool,
    pub(super) provider_id: String,
    pub(super) model: String,
    pub(super) request_model: String,
    pub(super) input_tokens: u32,
    pub(super) output_tokens: u32,
    pub(super) cache_read_tokens: u32,
    pub(super) cache_write_tokens: u32,
    pub(super) costs: PiCosts,
    pub(super) latency_ms: i64,
    pub(super) status_code: i64,
    pub(super) error_message: Option<String>,
    pub(super) created_at: i64,
    pub(super) session_id: String,
}

#[derive(Debug)]
pub(crate) struct ParsedPiFile {
    pub(super) records: Vec<PiUsageRecord>,
    pub(super) last_complete_line: i64,
    pub(super) incomplete_tail: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PiFileRevision {
    pub(super) modified_nanos: i64,
    pub(super) file_size: u64,
    pub(super) tail_fingerprint: u32,
    pub(super) complete: bool,
}

pub(crate) fn revision_marker(flavor: &Flavor) -> u64 {
    if flavor.subagent_tool_results {
        SUBAGENT_REVISION_MARKER
    } else {
        LEGACY_REVISION_MARKER
    }
}

pub(crate) fn accepts_revision_marker(flavor: &Flavor, marker: u64) -> bool {
    if flavor.subagent_tool_results {
        marker == SUBAGENT_REVISION_MARKER
    } else {
        marker == LEGACY_REVISION_MARKER || marker == COMPAT_REVISION_MARKER
    }
}

impl PiFileRevision {
    pub(super) fn encoded(self, flavor: &Flavor) -> i64 {
        ((revision_marker(flavor) << REVISION_MARKER_SHIFT)
            | (u64::from(self.complete) << REVISION_COMPLETE_SHIFT)
            | (self.file_size.min(REVISION_SIZE_MASK) << REVISION_SIZE_SHIFT)
            | u64::from(self.tail_fingerprint)) as i64
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PiSyncState {
    pub(super) revision: PiFileRevision,
    pub(super) last_line_offset: i64,
}

#[derive(Debug)]
pub(crate) struct PiRequestIdentity {
    pub(super) request_id: String,
    pub(super) semantic_id: String,
    pub(super) has_entry_id: bool,
}

#[derive(Default)]
pub(crate) struct ChildScope {
    /// Canonical paths of every file in this round.
    pub(super) imported: HashSet<PathBuf>,
    /// Extension-less session paths; a file below one of them is a nested subagent or fork session.
    pub(super) stems: HashSet<PathBuf>,
    /// Unix seconds of this build's first import; `i64::MIN` when the flavor has no cutoff.
    pub(super) cutoff: i64,
}

impl ChildScope {
    pub(super) fn new(files: &[PathBuf], cutoff: i64) -> Self {
        Self {
            imported: files
                .iter()
                .filter_map(|file| fs::canonicalize(file).ok())
                .collect(),
            stems: files.iter().map(|file| file.with_extension("")).collect(),
            cutoff,
        }
    }

    pub(super) fn is_nested(&self, file: &Path) -> bool {
        file.ancestors().skip(1).any(|dir| self.stems.contains(dir))
    }
}
