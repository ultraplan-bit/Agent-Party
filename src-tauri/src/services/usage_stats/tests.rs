use super::dedup::{
    effective_usage_log_filter, effective_usage_log_filter_for_range, has_matching_proxy_usage_log,
    should_skip_session_insert, DedupKey,
};
use super::filters::{SqlWhere, UsageFilter};
use super::metrics::select_median;
use super::pricing::{
    find_model_pricing_row, lookup_model_pricing, query_model_pricing_exact,
    query_model_pricing_prefix, statistics_model, PricingCatalog, PricingLookup,
};
use super::pricing_aliases::{strip_claude_thinking_suffix, strip_model_date_suffix};
use super::request_logs::LogFilters;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::{INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_TOTAL};
use chrono::{Local, TimeZone};
use rusqlite::{params, Connection};
use std::cell::OnceCell;
use std::collections::HashMap;

fn local_ts(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> i64 {
    match Local.with_ymd_and_hms(year, month, day, hour, minute, second) {
        chrono::LocalResult::Single(dt) => dt.timestamp(),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.timestamp(),
        chrono::LocalResult::None => panic!("valid local datetime"),
    }
}

#[allow(clippy::too_many_arguments)]
fn insert_usage_log(
    conn: &Connection,
    request_id: &str,
    app_type: &str,
    provider_id: &str,
    model: &str,
    data_source: &str,
    created_at: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
    status_code: i64,
    total_cost_usd: &str,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, '0', '0', '0', '0', ?, 100, ?, ?, ?)",
        params![
            request_id,
            provider_id,
            app_type,
            model,
            model,
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_creation_tokens,
            total_cost_usd,
            status_code,
            created_at,
            data_source
        ],
    )?;
    Ok(())
}

mod cost_precision;
mod cost_pricing;
mod cost_token_semantics;
mod dedup_aliases;
mod dedup_prefixes;
mod dedup_ranges;
mod dedup_sources;
mod desktop_usage;
mod flash_pricing;
mod hydrogen_pricing;
mod metrics;
mod model_grouping;
mod orchestrator_pricing;
mod pricing_lookup;
mod request_logs;
mod rollup_bounds;
mod summaries;
mod thinking_pricing;
mod trends;
