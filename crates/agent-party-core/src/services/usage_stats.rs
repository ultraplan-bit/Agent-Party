//! 使用统计的聚合、请求明细、跨来源去重与计价。

mod breakdown;
mod costs;
mod dedup;
mod filters;
mod metrics;
mod pricing;
mod pricing_aliases;
mod request_logs;
mod summary;
mod trends;

pub use breakdown::{ModelStats, ProviderStats, UsageOptionCount};
pub(crate) use dedup::{
    effective_usage_log_filter, has_matching_proxy_usage_log, has_recent_grokbuild_proxy_activity,
    has_suspected_codex_session_duplicate, should_skip_session_insert, DedupKey,
    SESSION_PROXY_DEDUP_WINDOW_SECONDS,
};
pub(crate) use pricing::{find_model_pricing, find_model_pricing_row};
pub(crate) use request_logs::LogCountCache;
pub use request_logs::{LogFilters, PaginatedLogs, RequestLogDetail};
pub use summary::{UsageSummary, UsageSummaryByApp};
pub use trends::DailyStats;

#[cfg(test)]
mod tests;
