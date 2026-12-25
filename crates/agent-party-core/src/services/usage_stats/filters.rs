//! 统计筛选、SQL 参数顺序与完整本地日 rollup 边界。

use super::dedup::effective_usage_log_filter_for_range;
use super::pricing::{merged_reasoning_suffixes_for_filter, PricingCatalog};
use crate::error::AppError;
use chrono::{Local, NaiveDate, TimeZone, Timelike};
use rusqlite::Connection;
use std::cell::OnceCell;

/// SQL fragment: resolve provider_name with fallback for session-based entries.
/// Session logs use placeholder provider_ids (e.g., `_session`, `_<app>_session`)
/// that don't exist in the providers table — the CASE expression below is the
/// authoritative mapping from placeholder to readable name.
pub(super) fn provider_name_coalesce(log_alias: &str, provider_alias: &str) -> String {
    format!(
        "COALESCE({provider_alias}.name, CASE {log_alias}.provider_id \
         WHEN '_session' THEN 'Claude (Session)' \
         WHEN '_codex_session' THEN 'Codex (Session)' \
         WHEN '_gemini_session' THEN 'Gemini (Session)' \
         WHEN '_opencode_session' THEN 'OpenCode (Session)' \
         WHEN '_grok_session' THEN 'Grok Build (Session)' \
         WHEN '_agy_session' THEN 'Antigravity (Session)' \
         WHEN '_kimi_session' THEN 'Kimi Code (Session)' \
         WHEN '_copilot_session' THEN 'Copilot CLI (Session)' \
         WHEN '_workbuddy_session' THEN 'WorkBuddy (Session)' \
         WHEN '_codebuddy_session' THEN 'WorkBuddy Code (Session)' \
         WHEN '_dsh_session' THEN 'DeepSeek Harness (Session)' \
         WHEN '_dsh_account_session' THEN 'DeepSeek Harness (OAuth)' \
         WHEN '_mcode_session' THEN 'MiniMax Code (Session)' \
         WHEN '_pi_session' THEN 'Pi (Session)' \
         WHEN '_omp_session' THEN 'Oh My Pi (Session)' \
         ELSE {log_alias}.provider_id END)"
    )
}

/// SQL 标量表达式：把 Claude Desktop 网关的 `claude-desktop` app_type 在“展示口径”
/// 上折叠进 `claude`，其余 app_type 原样返回。
///
/// 背景：Desktop 网关流量在记账层按各自入口写为 `app_type='claude-desktop'`，
/// 以保留路由接管的账单审计精度（不要回退这一点）。但 Dashboard 把它当作
/// Claude Code 呈现——它本质就是跑在 Desktop 壳里的内嵌 Claude Code 运行时，
/// 且 Desktop 聊天用量永远不经过本软件，单列只会让用户误以为是“桌面版全部用量”。
///
/// 用法：把任一参与“按应用筛选/分组”的 `app_type` 列包进此表达式即可，
/// 这样 `= 'claude'` 过滤会同时命中 `claude-desktop`、`GROUP BY` 会把两者合并，
/// 而不改动任何已存储的行（详情面板仍读原始 `app_type`）。
///
/// 注意：包裹后该列上的索引在此比较中失效，但这些都是已带时间过滤的聚合扫描，
/// app_type 本就不是主访问路径，可接受。仅用于读侧；跨源去重使用更窄的
/// [`dedup_app_type_match_sql`]。
pub(super) fn folded_app_type_sql(column: &str) -> String {
    format!("CASE WHEN {column} = 'claude-desktop' THEN 'claude' ELSE {column} END")
}

/// SQL 片段：把日志/汇总行 LEFT JOIN 到统一 providers 表以取得供应商名称。
/// `providers` 主键即 `id`，连接至多 1:1，不会放大行数。
fn providers_join(log_alias: &str, provider_alias: &str) -> String {
    format!(
        "LEFT JOIN providers {provider_alias} \
         ON {log_alias}.provider_id = {provider_alias}.id"
    )
}

/// SQL 标量表达式：行的「有效计价模型」—— pricing_model 非空优先，NULL/'' 回落
/// model。统计展示可合并同价的推理档位，原始请求仍保留此计价基准。
pub(super) fn effective_model_sql(alias: &str) -> String {
    format!("COALESCE(NULLIF({alias}.pricing_model, ''), {alias}.model)")
}

/// 一条查询的 `WHERE` 条件和按 `?` 出现顺序绑定的参数，两者一起追加，顺序不会错开。
#[derive(Default)]
pub(super) struct SqlWhere {
    conditions: Vec<String>,
    params: Vec<Box<dyn rusqlite::ToSql>>,
}

impl SqlWhere {
    pub(super) fn push_condition(&mut self, condition: impl Into<String>) {
        self.conditions.push(condition.into());
    }

    pub(super) fn push(
        &mut self,
        condition: impl Into<String>,
        param: impl rusqlite::ToSql + 'static,
    ) {
        self.conditions.push(condition.into());
        self.params.push(Box::new(param));
    }

    pub(super) fn push_many(
        &mut self,
        condition: impl Into<String>,
        params: Vec<Box<dyn rusqlite::ToSql>>,
    ) {
        self.conditions.push(condition.into());
        self.params.extend(params);
    }

    /// `WHERE a AND b`；没有条件时是空串。
    pub(super) fn into_where(self) -> (String, Vec<Box<dyn rusqlite::ToSql>>) {
        let clause = if self.conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", self.conditions.join(" AND "))
        };
        (clause, self.params)
    }

    /// 接在已有 `WHERE` 后面的 `AND a AND b`；没有条件时是空串。
    pub(super) fn into_and(self) -> (String, Vec<Box<dyn rusqlite::ToSql>>) {
        let clause = self
            .conditions
            .iter()
            .map(|c| format!("AND {c}"))
            .collect::<Vec<_>>()
            .join(" ");
        (clause, self.params)
    }
}

/// Dashboard 顶部的筛选：应用、Provider、模型。
///
/// 应用按 [`folded_app_type_sql`] 匹配（claude-desktop 算 claude）；Provider 按展示名
/// 精确匹配（复用 [`provider_name_coalesce`]，会话占位行的可读名如 "Claude (Session)"
/// 也能选中）；模型按 [`effective_model_sql`] 匹配。
pub(super) struct UsageFilter<'a> {
    pub(super) app_type: Option<&'a str>,
    pub(super) provider_name: Option<&'a str>,
    pub(super) model: Option<&'a str>,
    pub(super) pricing: OnceCell<PricingCatalog>,
}

impl UsageFilter<'_> {
    pub(super) fn pricing(&self, conn: &Connection) -> Result<&PricingCatalog, AppError> {
        if self.pricing.get().is_none() {
            let _ = self.pricing.set(PricingCatalog::load(conn)?);
        }
        Ok(self.pricing.get().expect("loaded above"))
    }

    /// 追加筛选条件。传了 `provider_name` 时 FROM 里必须有 [`Self::join`]（或同样的
    /// `LEFT JOIN providers`），否则 `{provider_alias}.name` 无法解析。
    pub(super) fn push_to(
        &self,
        conn: &Connection,
        conditions: &mut SqlWhere,
        log_alias: &str,
        provider_alias: &str,
    ) -> Result<(), AppError> {
        if let Some(app_type) = self.app_type {
            let column = format!("{log_alias}.app_type");
            // Keep the indexed column bare; CASE remains only in grouping.
            if app_type == "claude" {
                conditions.push_condition(format!("{column} IN ('claude', 'claude-desktop')"));
            } else if app_type == "claude-desktop" {
                // This UI filter names folded apps; Desktop is part of Claude.
                conditions.push_condition("0");
            } else {
                conditions.push(format!("{column} = ?"), app_type.to_string());
            }
        }
        if let Some(name) = self.provider_name {
            conditions.push(
                format!("{} = ?", provider_name_coalesce(log_alias, provider_alias)),
                name.to_string(),
            );
        }
        if let Some(model) = self.model {
            let expr = effective_model_sql(log_alias);
            let suffixes = merged_reasoning_suffixes_for_filter(self.pricing(conn)?, model)?;
            if suffixes.is_empty() {
                conditions.push(format!("{expr} = ?"), model.to_string());
            } else {
                let char_len = i64::try_from(model.chars().count()).unwrap_or(i64::MAX);
                let placeholders = vec!["?"; suffixes.len()].join(", ");
                conditions.push_condition(format!(
                    "({expr} = ? OR (SUBSTR({expr}, 1, ?) = ? AND LOWER(SUBSTR({expr}, ?)) IN ({placeholders})))"
                ));
                conditions.params.push(Box::new(model.to_string()));
                conditions.params.push(Box::new(char_len));
                conditions.params.push(Box::new(model.to_string()));
                conditions.params.push(Box::new(char_len.saturating_add(1)));
                for suffix in suffixes {
                    conditions.params.push(Box::new(suffix));
                }
            }
        }
        Ok(())
    }

    /// 只有按 Provider 筛选时才需要连 providers 表。
    pub(super) fn join(&self, log_alias: &str, provider_alias: &str) -> String {
        if self.provider_name.is_some() {
            providers_join(log_alias, provider_alias)
        } else {
            String::new()
        }
    }

    /// 明细表 `l`（providers 别名 `p`）：跨源去重、时间范围、筛选。
    pub(super) fn detail_where(
        &self,
        conn: &Connection,
        start_date: Option<i64>,
        end_date: Option<i64>,
    ) -> Result<SqlWhere, AppError> {
        let mut conditions = SqlWhere::default();
        conditions.push_condition(effective_usage_log_filter_for_range(
            conn, "l", start_date, end_date,
        )?);
        if let Some(start) = start_date {
            conditions.push("l.created_at >= ?", start);
        }
        if let Some(end) = end_date {
            conditions.push("l.created_at <= ?", end);
        }
        self.push_to(conn, &mut conditions, "l", "p")?;
        Ok(conditions)
    }

    /// 汇总表 `r`（providers 别名 `p2`）：只算被范围完整覆盖的本地自然日，再加筛选。
    pub(super) fn rollup_where(
        &self,
        conn: &Connection,
        bounds: &RollupDateBounds,
    ) -> Result<SqlWhere, AppError> {
        let mut conditions = SqlWhere::default();
        push_rollup_date_filters(&mut conditions, "r.date", bounds);
        self.push_to(conn, &mut conditions, "r", "p2")?;
        Ok(conditions)
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct RollupDateBounds {
    start: Option<String>,
    end: Option<String>,
    is_empty: bool,
}

pub(super) fn local_datetime_from_timestamp(ts: i64) -> Result<chrono::DateTime<Local>, AppError> {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .ok_or_else(|| AppError::Database(format!("无法解析本地时间戳: {ts}")))
}

pub(super) fn compute_rollup_date_bounds(
    start_ts: Option<i64>,
    end_ts: Option<i64>,
) -> Result<RollupDateBounds, AppError> {
    let start = match start_ts {
        Some(ts) => {
            let local = local_datetime_from_timestamp(ts)?;
            let day = local.date_naive();
            if local.time().num_seconds_from_midnight() == 0 {
                Some(day.format("%Y-%m-%d").to_string())
            } else {
                day.succ_opt()
                    .map(|next| next.format("%Y-%m-%d").to_string())
            }
        }
        None => None,
    };

    let end = match end_ts {
        Some(ts) => {
            let local = local_datetime_from_timestamp(ts)?;
            let day = local.date_naive();
            if local.time().hour() == 23 && local.time().minute() == 59 {
                Some(day.format("%Y-%m-%d").to_string())
            } else {
                day.pred_opt()
                    .map(|prev| prev.format("%Y-%m-%d").to_string())
            }
        }
        None => None,
    };

    let is_empty = matches!((&start, &end), (Some(start), Some(end)) if start > end);

    Ok(RollupDateBounds {
        start,
        end,
        is_empty,
    })
}

fn push_rollup_date_filters(conditions: &mut SqlWhere, column: &str, bounds: &RollupDateBounds) {
    if bounds.is_empty {
        conditions.push_condition("1 = 0");
        return;
    }

    if let Some(start) = &bounds.start {
        conditions.push(format!("{column} >= ?"), start.clone());
    }

    if let Some(end) = &bounds.end {
        conditions.push(format!("{column} <= ?"), end.clone());
    }
}

pub(super) fn local_day_start_rfc3339(day: NaiveDate) -> String {
    let local_midnight = day
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| match Local.from_local_datetime(&naive) {
            chrono::LocalResult::Single(dt) => Some(dt),
            chrono::LocalResult::Ambiguous(earliest, _) => Some(earliest),
            chrono::LocalResult::None => None,
        })
        .unwrap_or_else(Local::now);

    local_midnight.to_rfc3339()
}
