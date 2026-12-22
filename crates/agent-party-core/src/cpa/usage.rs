//! Minimal CPA `/v8/management/observability/usage/queue` consumer.
//!
//! Trusts CPA-reported metrics (`provider`, `auth_index`, `model`, `response_model`, `alias`,
//! `latency_ms`, `ttft_ms`, `stream`, `failed`, `token_breakdown`, `tokens`).
//! Resolves `record["api_key"]` in memory against `~/.agent-party/cpa/client-keys.json`
//! to determine attribution (`claude` / `codex` / `gemini` / `grokbuild` / `claude-desktop` /
//! `project:<id>` / `external`) and immediately strips the plaintext `api_key` so it never
//! enters logs or SQLite. Unmatched model pricing records cost as 0 and never stalls the queue.

use serde_json::Value;

use super::resident::{ClientKeyAttribution, ClientKeyStore};
use super::runtime::{scrub_log_secrets, CpaManagementClient};
use crate::database::Database;
use crate::proxy::usage::{
    calculator::CostCalculator,
    logger::{RequestLog, UsageLogger},
    parser::TokenUsage,
};
use crate::services::sql_helpers::{
    is_cache_inclusive_app, INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_TOTAL,
};

const USAGE_DRAIN_BATCH: usize = 100;
const USAGE_DRAIN_MAX_ROUNDS: usize = 20;

fn map_attribution_to_app_type(attr: Option<ClientKeyAttribution>) -> String {
    match attr {
        Some(ClientKeyAttribution::Agent(slot)) => {
            if slot == "claude_desktop" {
                "claude-desktop".to_string()
            } else {
                slot
            }
        }
        Some(ClientKeyAttribution::Project(profile_id)) => format!("project:{profile_id}"),
        Some(ClientKeyAttribution::External { .. }) | None => "external".to_string(),
    }
}

fn as_u32(value: Option<&Value>) -> u32 {
    value
        .and_then(|v| v.as_u64())
        .map(|n| n.min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn as_u64(value: Option<&Value>) -> u64 {
    value.and_then(|v| v.as_u64()).unwrap_or(0)
}

fn non_empty_str<'a>(value: Option<&'a Value>) -> Option<&'a str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_failure_message(record: &Value) -> String {
    let fail_code = non_empty_str(record.pointer("/fail/code"));
    let detail = non_empty_str(record.pointer("/fail/reason"))
        .or_else(|| non_empty_str(record.pointer("/fail/message")))
        .or_else(|| non_empty_str(record.pointer("/fail/error/message")))
        .or_else(|| non_empty_str(record.pointer("/fail/error")))
        .or_else(|| non_empty_str(record.pointer("/error/message")))
        .or_else(|| non_empty_str(record.get("error")))
        .or_else(|| non_empty_str(record.get("error_message")));

    let raw = match (fail_code, detail) {
        (Some(code), Some(msg))
            if !msg
                .to_ascii_lowercase()
                .contains(&code.to_ascii_lowercase()) =>
        {
            format!("[{code}] {msg}")
        }
        (_, Some(msg)) => msg.to_string(),
        (Some(code), None) => code.to_string(),
        (None, None) => return "CPA request failed".to_string(),
    };

    let sanitized = scrub_log_secrets(&raw);
    let compact: String = sanitized
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if compact.is_empty() {
        return "CPA request failed".to_string();
    }
    const MAX_LEN: usize = 512;
    if compact.chars().count() > MAX_LEN {
        let truncated: String = compact.chars().take(MAX_LEN).collect();
        format!("{truncated}…")
    } else {
        compact
    }
}

fn extract_token_usage(record: &Value, app_type: &str) -> TokenUsage {
    let cache_1h = as_u32(record.pointer("/tokens/cache_creation_1h_tokens"));

    if let Some(tb) = record.get("token_breakdown").filter(|v| v.is_object()) {
        let input_total = as_u32(tb.pointer("/input/total_tokens"));
        let input_uncached = as_u32(tb.pointer("/input/uncached_tokens"));
        let cache_read = as_u32(tb.pointer("/input/cache_read_tokens"));
        let cache_write = as_u32(tb.pointer("/input/cache_write_tokens"));
        let output_total = as_u32(tb.pointer("/output/total_tokens"));

        let input_tokens = if is_cache_inclusive_app(app_type) {
            if input_total > 0 {
                input_total
            } else {
                input_uncached
                    .saturating_add(cache_read)
                    .saturating_add(cache_write)
            }
        } else if input_uncached > 0 || (cache_read == 0 && cache_write == 0) {
            input_uncached
        } else {
            input_total
                .saturating_sub(cache_read)
                .saturating_sub(cache_write)
        };

        return TokenUsage {
            input_tokens,
            output_tokens: output_total,
            cache_read_tokens: cache_read,
            cache_creation_tokens: cache_write,
            cache_creation_1h_tokens: cache_1h.min(cache_write),
            ..Default::default()
        };
    }

    // Fallback to flat `tokens` summary if `token_breakdown` is absent.
    let input_tokens = as_u32(record.pointer("/tokens/input_tokens"))
        .max(as_u32(record.pointer("/tokens/prompt_tokens")));
    let output_tokens = as_u32(record.pointer("/tokens/output_tokens"))
        .max(as_u32(record.pointer("/tokens/completion_tokens")));
    let cache_read = as_u32(record.pointer("/tokens/cached_tokens"))
        .max(as_u32(record.pointer("/tokens/cache_read_tokens")));
    let cache_write = as_u32(record.pointer("/tokens/cache_creation_tokens"));

    TokenUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens: cache_read,
        cache_creation_tokens: cache_write,
        cache_creation_1h_tokens: cache_1h.min(cache_write),
        ..Default::default()
    }
}

fn parse_record(
    mut record: Value,
    key_store: &ClientKeyStore,
    logger: &UsageLogger<'_>,
) -> Option<(i64, RequestLog)> {
    // 1. Resolve attribution from `api_key` in memory, then immediately strip plaintext secrets.
    let app_type = {
        let key_opt = record
            .get("api_key")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(obj) = record.as_object_mut() {
            obj.remove("api_key");
            obj.remove("source");
        }
        let attribution = key_opt.as_deref().and_then(|k| key_store.resolve_slot(k));
        map_attribution_to_app_type(attribution)
    };

    let execution_id = record
        .get("execution_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            record
                .get("request_id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let provider_name = record
        .get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("cpa")
        .to_string();
    let auth_index = record
        .get("auth_index")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let provider_id = match auth_index {
        Some(idx) => format!("cpa:{provider_name}:{idx}"),
        None => format!("cpa:{provider_name}"),
    };

    let upstream_model = record
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let alias = record
        .get("alias")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| upstream_model.clone());
    let response_model = record
        .get("response_model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if !upstream_model.is_empty() {
                upstream_model.clone()
            } else {
                alias.clone()
            }
        });

    let created_at = record
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| dt.timestamp())
        .filter(|&ts| ts >= 0)
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    let latency_ms = as_u64(record.get("latency_ms")).min(i64::MAX as u64);
    let ttft_ms = as_u64(record.get("ttft_ms")).min(i64::MAX as u64);
    let stream = record
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let failed = record
        .get("failed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_status = as_u32(record.pointer("/fail/status_code")) as u16;
    let status_code = if failed {
        if (400..=599).contains(&raw_status) {
            raw_status
        } else {
            502
        }
    } else if (100..=599).contains(&raw_status) {
        raw_status
    } else {
        200
    };

    let session_id = record
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        .map(str::to_string);

    let usage = extract_token_usage(&record, &app_type);
    let pricing_model = if !response_model.is_empty() {
        response_model.clone()
    } else {
        alias.clone()
    };

    let pricing = if !pricing_model.is_empty() {
        logger.get_model_pricing(&pricing_model).ok().flatten()
    } else {
        None
    };
    let cost = CostCalculator::try_calculate_for_app(
        &app_type,
        &usage,
        pricing.as_ref(),
        rust_decimal::Decimal::ONE,
    );

    Some((
        created_at,
        RequestLog {
            request_id: format!("cpa:{app_type}:{execution_id}"),
            provider_id,
            app_type,
            model: response_model,
            request_model: alias,
            pricing_model,
            usage,
            cost,
            latency_ms,
            first_token_ms: (ttft_ms > 0).then_some(ttft_ms),
            status_code,
            error_message: failed.then(|| extract_failure_message(&record)),
            session_id,
            provider_type: Some(provider_name),
            is_streaming: stream,
            cost_multiplier: "1".to_string(),
        },
    ))
}

/// Ingest a batch of raw CPA usage queue records into SQLite `proxy_request_logs`.
/// Resolves `api_key` via `key_store` in memory and immediately strips it.
pub(crate) fn ingest_usage_records(
    db: &Database,
    key_store: &ClientKeyStore,
    records: Vec<Value>,
) -> Result<usize, String> {
    if records.is_empty() {
        return Ok(0);
    }

    let logger = UsageLogger::new(db);
    let mut logs = Vec::with_capacity(records.len());
    for record in records {
        if let Some(parsed) = parse_record(record, key_store, &logger) {
            logs.push(parsed);
        }
    }
    if logs.is_empty() {
        return Ok(0);
    }

    let mut conn = db
        .conn
        .lock()
        .map_err(|_| "CPA usage database is unavailable".to_string())?;
    let tx = conn
        .transaction()
        .map_err(|_| "CPA usage transaction cannot start".to_string())?;
    let mut inserted = 0;
    for (created_at, log) in logs {
        let costs = log
            .cost
            .as_ref()
            .map(|cost| {
                [
                    cost.input_cost.to_string(),
                    cost.output_cost.to_string(),
                    cost.cache_read_cost.to_string(),
                    cost.cache_creation_cost.to_string(),
                    cost.total_cost.to_string(),
                ]
            })
            .unwrap_or_else(|| std::array::from_fn(|_| "0".to_string()));
        let semantics = if is_cache_inclusive_app(&log.app_type) {
            INPUT_TOKEN_SEMANTICS_TOTAL
        } else {
            INPUT_TOKEN_SEMANTICS_FRESH
        };
        inserted += tx
            .execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_token_semantics, input_cost_usd, output_cost_usd, cache_read_cost_usd,
                    cache_creation_cost_usd, total_cost_usd, latency_ms, first_token_ms,
                    status_code, error_message, provider_type, is_streaming, cost_multiplier, created_at, session_id
                ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)
                ON CONFLICT(request_id) DO NOTHING",
                rusqlite::params![
                    log.request_id,
                    log.provider_id,
                    log.app_type,
                    log.model,
                    log.request_model,
                    log.pricing_model,
                    log.usage.input_tokens,
                    log.usage.output_tokens,
                    log.usage.cache_read_tokens,
                    log.usage.cache_creation_tokens,
                    semantics,
                    costs[0],
                    costs[1],
                    costs[2],
                    costs[3],
                    costs[4],
                    log.latency_ms as i64,
                    log.first_token_ms.map(|v| v as i64),
                    log.status_code,
                    log.error_message,
                    log.provider_type,
                    log.is_streaming,
                    log.cost_multiplier,
                    created_at,
                    log.session_id,
                ],
            )
            .map_err(|e| format!("Store CPA usage record failed: {e}"))?;
    }
    tx.commit()
        .map_err(|_| "CPA usage transaction could not be committed".to_string())?;
    drop(conn);

    if inserted > 0 {
        crate::usage_events::notify_log_recorded();
    }
    Ok(inserted)
}

/// Drain pending usage events from CPA `/v8/management/observability/usage/queue` and archive them.
pub(crate) async fn drain_usage_queue(
    db: &Database,
    management: &CpaManagementClient,
    key_store: &ClientKeyStore,
) -> Result<usize, String> {
    let mut total_inserted = 0;
    for _ in 0..USAGE_DRAIN_MAX_ROUNDS {
        let batch = management.take_usage(USAGE_DRAIN_BATCH).await?;
        let count = batch.len();
        if count == 0 {
            break;
        }
        total_inserted += ingest_usage_records(db, key_store, batch)?;
        if count < USAGE_DRAIN_BATCH {
            break;
        }
    }
    Ok(total_inserted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpa::resident::ExternalClientKey;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn test_key_store() -> ClientKeyStore {
        ClientKeyStore {
            version: 1,
            agents: BTreeMap::from([
                ("claude".into(), "sk-ap-claude-secret111".into()),
                ("codex".into(), "sk-ap-codex-secret222".into()),
                ("claude_desktop".into(), "sk-ap-desktop-secret333".into()),
            ]),
            projects: BTreeMap::from([("proj-1".into(), "sk-ap-project-secret444".into())]),
            external: vec![ExternalClientKey {
                id: "ext-1".into(),
                name: "Cursor".into(),
                key: "sk-ap-ext-secret555".into(),
                enabled: true,
                created_at: "2026-12-18T00:00:00Z".into(),
            }],
        }
    }

    #[test]
    fn attributes_by_api_key_strips_plaintext_and_never_stalls_on_unknown_pricing() {
        let db = Database::memory().unwrap();
        let store = test_key_store();
        let records = vec![
            json!({
                "execution_id": "exec-claude",
                "timestamp": "2026-12-18T10:00:00Z",
                "provider": "claude",
                "auth_index": "idx1",
                "model": "claude-sonnet-4-5",
                "response_model": "claude-sonnet-4-5",
                "alias": "relay/claude-sonnet-4-5",
                "api_key": "sk-ap-claude-secret111",
                "latency_ms": 120,
                "ttft_ms": 25,
                "stream": true,
                "failed": false,
                "fail": { "status_code": 200 },
                "token_breakdown": {
                    "schema_version": 2,
                    "quality": "complete",
                    "total_tokens": 180,
                    "input": { "total_tokens": 130, "uncached_tokens": 100, "cache_read_tokens": 20, "cache_write_tokens": 10 },
                    "output": { "total_tokens": 50, "non_reasoning_tokens": 40, "reasoning_tokens": 10 }
                }
            }),
            json!({
                "execution_id": "exec-codex",
                "timestamp": "2026-12-18T10:00:01Z",
                "provider": "codex",
                "auth_index": "idx2",
                "model": "unpriced-custom-model",
                "api_key": "sk-ap-codex-secret222",
                "latency_ms": 90,
                "ttft_ms": 0,
                "stream": false,
                "failed": true,
                "fail": { "status_code": 429 },
                "tokens": { "input_tokens": 10, "output_tokens": 0 }
            }),
            json!({
                "execution_id": "exec-ext",
                "timestamp": "2026-12-18T10:00:02Z",
                "provider": "openai-compatibility",
                "model": "gpt-5",
                "api_key": "sk-ap-ext-secret555",
                "latency_ms": 50,
                "stream": false,
                "failed": false
            }),
            json!({
                "execution_id": "exec-proj",
                "timestamp": "2026-12-18T10:00:03Z",
                "provider": "claude",
                "model": "claude-opus-4",
                "api_key": "sk-ap-project-secret444",
                "latency_ms": 60,
                "stream": true,
                "failed": false
            }),
        ];

        assert_eq!(
            ingest_usage_records(&db, &store, records.clone()).unwrap(),
            4
        );
        // Idempotent re-ingest
        assert_eq!(ingest_usage_records(&db, &store, records).unwrap(), 0);

        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT request_id, app_type, provider_id, input_tokens, output_tokens, status_code, total_cost_usd FROM proxy_request_logs ORDER BY created_at ASC")
            .unwrap();
        let rows: Vec<(String, String, String, u32, u32, u16, String)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();

        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].1, "claude");
        assert_eq!(rows[0].3, 100); // fresh input tokens for claude
        assert_eq!(rows[0].4, 50);
        assert_eq!(rows[1].1, "codex");
        assert_eq!(rows[1].5, 429);
        assert_eq!(rows[1].6, "0");
        assert_eq!(rows[2].1, "external");
        assert_eq!(rows[3].1, "project:proj-1");

        // Ensure zero plaintext client keys ever entered SQLite
        let raw_dump: String = conn
            .query_row(
                "SELECT group_concat(request_id || provider_id || app_type || model || request_model || COALESCE(error_message, '')) FROM proxy_request_logs",
                [],
                |r| r.get(0),
            )
            .unwrap();
        for secret in [
            "secret111",
            "secret222",
            "secret333",
            "secret444",
            "secret555",
        ] {
            assert!(!raw_dump.contains(secret));
        }
    }

    #[test]
    fn extracts_sanitized_failure_reason_from_usage_record() {
        let db = Database::memory().unwrap();
        let store = test_key_store();
        let records = vec![
            json!({
                "execution_id": "exec-fail-detail",
                "timestamp": "2026-12-18T11:00:00Z",
                "provider": "claude",
                "auth_index": "idx-claude-1",
                "model": "claude-sonnet-4-5",
                "api_key": "sk-ap-claude-secret111",
                "latency_ms": 42,
                "failed": true,
                "fail": {
                    "status_code": 429,
                    "code": "rate_limit_exceeded",
                    "reason": "Quota exceeded for Bearer secret_bearer_token_999999 with key sk-ant-api03-abcdef1234567890"
                }
            }),
            json!({
                "execution_id": "exec-fail-fallback",
                "timestamp": "2026-12-18T11:00:01Z",
                "provider": "codex",
                "auth_index": "idx-codex-2",
                "model": "gpt-5",
                "api_key": "sk-ap-codex-secret222",
                "latency_ms": 15,
                "failed": true,
                "fail": { "status_code": 502 }
            }),
        ];

        assert_eq!(ingest_usage_records(&db, &store, records).unwrap(), 2);

        let conn = db.conn.lock().unwrap();
        let (provider_id, err_msg): (String, Option<String>) = conn
            .query_row(
                "SELECT provider_id, error_message FROM proxy_request_logs WHERE request_id = 'cpa:claude:exec-fail-detail'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(provider_id, "cpa:claude:idx-claude-1");
        let msg = err_msg.expect("error message stored");
        assert!(msg.contains("[rate_limit_exceeded]"), "msg: {msg}");
        assert!(msg.contains("Quota exceeded"), "msg: {msg}");
        assert!(!msg.contains("secret_bearer_token_999999"), "msg: {msg}");
        assert!(!msg.contains("abcdef1234567890"), "msg: {msg}");
        assert!(msg.contains("[REDACTED]"), "msg: {msg}");

        let fallback_msg: Option<String> = conn
            .query_row(
                "SELECT error_message FROM proxy_request_logs WHERE request_id = 'cpa:codex:exec-fail-fallback'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fallback_msg.as_deref(), Some("CPA request failed"));
    }
}
