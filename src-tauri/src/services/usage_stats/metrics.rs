//! 速度样本条件与精确/估算首字中位数。

use super::dedup::data_source_expr;
use crate::error::AppError;
use rusqlite::Connection;
use std::collections::HashMap;

/// 计速度的门槛：输出少于这个数的请求（工具调用这类）不算速度，避免 0.1 秒回 15 个 token 算出离谱的数。
const SPEED_MIN_OUTPUT_TOKENS: i64 = 100;

/// 生成窗口（耗时 − 首字）短于这个毫秒数时不算速度：中转站缓冲后一次性吐出、
/// 或短回复整段落在同一个网络包里，算出来的是传输突发而不是生成速度。
const SPEED_MIN_GENERATION_MS: i64 = 100;

/// 明细行能不能计速度的 SQL 条件（和前端 `isSpeedEligible` 同口径）。会话日志导入的行
/// 也可能有首字（按时间戳推出来的），所以先按来源分开，不能只看有没有首字。
pub(super) fn speed_eligible_sql(alias: &str) -> String {
    let data_source = data_source_expr(alias);
    format!(
        "{data_source} = 'proxy' AND {alias}.first_token_ms IS NOT NULL \
         AND {alias}.output_tokens >= {SPEED_MIN_OUTPUT_TOKENS} \
         AND {alias}.latency_ms - {alias}.first_token_ms >= {SPEED_MIN_GENERATION_MS}"
    )
}

/// 估算速度的输出门槛：估算的耗时含首字等待，输出越少首字占比越大、算出来越偏低，
/// 所以比精确口径的门槛高。实测 200–300 token 的请求比长请求低约四分之一，
/// 100–200 的低约四成；而 Codex 的请求只有四分之一超过 500，门槛再高大半行都是空的。
const SPEED_ESTIMATE_MIN_OUTPUT_TOKENS: i64 = 200;

/// 估算耗时短于这个毫秒数时不估速度：输出 200 token 以上却不到 1 秒，多半是起点取晚了。
const SPEED_ESTIMATE_MIN_DURATION_MS: i64 = 1000;

/// 明细行能不能估速度的 SQL 条件（和前端 `isSpeedEstimateEligible` 同口径）：
/// 会话日志导入的行，耗时是导入时按日志时间戳估的。估算速度仍按整段耗时算（含首字
/// 等待），不减推出来的首字：只有部分请求推得出首字，减了会让同一行里两种算法混在一起。
pub(super) fn speed_estimate_eligible_sql(alias: &str) -> String {
    let data_source = data_source_expr(alias);
    format!(
        "{data_source} <> 'proxy' \
         AND {alias}.output_tokens >= {SPEED_ESTIMATE_MIN_OUTPUT_TOKENS} \
         AND {alias}.latency_ms >= {SPEED_ESTIMATE_MIN_DURATION_MS}"
    )
}

/// 明细行能不能计首字时间的 SQL 条件：经路由服务、成功、有首字计时（流式请求）。
fn first_token_eligible_sql(alias: &str) -> String {
    let data_source = data_source_expr(alias);
    format!(
        "{data_source} = 'proxy' AND {alias}.first_token_ms IS NOT NULL \
         AND {alias}.status_code >= 200 AND {alias}.status_code < 300"
    )
}

/// 估算首字的 SQL 条件：会话日志导入、导入时按时间戳推出了首字的行。
/// 和路由的精确首字分开取中位数：估算的起点是上一条日志写盘的时刻，含客户端
/// 组装请求的时间，系统性偏高。
fn est_first_token_eligible_sql(alias: &str) -> String {
    let data_source = data_source_expr(alias);
    format!("{data_source} <> 'proxy' AND {alias}.first_token_ms IS NOT NULL")
}

/// Read exact and estimated samples together, then select each median in O(n).
/// SQL need not sort either population or scan the same detail rows twice.
type MedianGroups = HashMap<String, u64>;

pub(super) fn first_token_medians(
    conn: &Connection,
    key_sql: &str,
    from_sql: &str,
    detail_where: &str,
    params: &[&dyn rusqlite::ToSql],
) -> Result<(MedianGroups, MedianGroups), AppError> {
    let connector = if detail_where.is_empty() {
        "WHERE"
    } else {
        "AND"
    };
    let exact = first_token_eligible_sql("l");
    let estimated = est_first_token_eligible_sql("l");
    let sql = format!(
        "SELECT {key_sql}, l.first_token_ms, ({exact}) {from_sql} {detail_where}
         {connector} (({exact}) OR ({estimated}))"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?.max(0) as u64,
            row.get::<_, bool>(2)?,
        ))
    })?;
    let mut exact_groups: HashMap<String, Vec<u64>> = HashMap::new();
    let mut estimated_groups: HashMap<String, Vec<u64>> = HashMap::new();
    for row in rows {
        let (key, ms, exact) = row?;
        let groups = if exact {
            &mut exact_groups
        } else {
            &mut estimated_groups
        };
        groups.entry(key).or_default().push(ms);
    }
    let medians = |groups: HashMap<String, Vec<u64>>| {
        groups
            .into_iter()
            .map(|(key, mut values)| (key, select_median(&mut values)))
            .collect()
    };
    Ok((medians(exact_groups), medians(estimated_groups)))
}

pub(super) fn select_median(values: &mut [u64]) -> u64 {
    let mid = values.len() / 2;
    let even = values.len() % 2 == 0;
    let (lower, middle, _) = values.select_nth_unstable(mid);
    if even {
        let low = *lower.iter().max().expect("nonempty lower half");
        low + (*middle - low) / 2
    } else {
        *middle
    }
}
