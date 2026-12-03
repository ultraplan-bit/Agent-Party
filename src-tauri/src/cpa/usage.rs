//! Consume only the accounting fields of CPA v8.1.3 usage records.
//! Credentials, request/response bodies, and transport metadata never enter logs or the database.

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::config::CpaModel;
#[cfg(test)]
use super::config::CpaPlan;
use crate::app_config::AppType;
use crate::database::{Database, PRICING_SOURCE_REQUEST, PRICING_SOURCE_RESPONSE};
use crate::proxy::usage::{
    calculator::CostCalculator,
    logger::{RequestLog, UsageLogger},
    parser::TokenUsage,
};
use crate::services::sql_helpers::{
    is_cache_inclusive_app, INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_TOTAL,
};

/// Normalize raw CPA records or reapply the whitelist to our current normalized records.
/// `ingest` accepts raw CPA input; `ingest_models` accepts only the normalized contract.
pub(crate) fn redact_records(records: Vec<Value>) -> Vec<Value> {
    fn fields(value: &Value, names: &[&str]) -> Value {
        let mut result = serde_json::Map::new();
        for name in names {
            if let Some(value) = value.get(*name) {
                // Every selected leaf is scalar; malformed nested payloads must not survive redaction.
                result.insert(
                    (*name).into(),
                    if value.is_object() || value.is_array() {
                        Value::Null
                    } else {
                        value.clone()
                    },
                );
            }
        }
        Value::Object(result)
    }
    records
        .into_iter()
        .map(|record| {
            let mut safe = fields(
                &record,
                &[
                    "execution_id",
                    "timestamp",
                    "provider",
                    "auth_index",
                    "endpoint_id",
                    "model",
                    "response_model",
                    "alias",
                    "latency_ms",
                    "ttft_ms",
                    "stream",
                    "failed",
                    "accounting_version",
                    "session_id",
                ],
            );
            if let Some(base_url) = record.get("base_url") {
                // The path may itself contain credentials. Persist only an exact-address digest.
                safe["endpoint_id"] = base_url
                    .as_str()
                    .map(|address| {
                        if address.trim().is_empty() {
                            Value::String(super::oauth::OAUTH_ENDPOINT_SENTINEL.to_string())
                        } else {
                            Value::String(format!("{:x}", Sha256::digest(address.as_bytes())))
                        }
                    })
                    .unwrap_or(Value::Null);
            } else if safe.get("endpoint_id").is_none() {
                safe["endpoint_id"] = Value::String(super::oauth::OAUTH_ENDPOINT_SENTINEL.to_string());
            }
            safe["fail"] = fields(&record["fail"], &["status_code"]);
            safe["tokens"] = fields(&record["tokens"], &["cache_creation_1h_tokens"]);
            let breakdown = &record["token_breakdown"];
            safe["token_breakdown"] = fields(
                breakdown,
                &[
                    "schema_version",
                    "quality",
                    "total_tokens",
                    "unclassified_tokens",
                ],
            );
            safe["token_breakdown"]["input"] = fields(
                &breakdown["input"],
                &[
                    "total_tokens",
                    "uncached_tokens",
                    "cache_read_tokens",
                    "cache_write_tokens",
                ],
            );
            safe["token_breakdown"]["output"] = fields(
                &breakdown["output"],
                &["total_tokens", "non_reasoning_tokens", "reasoning_tokens"],
            );
            safe
        })
        .collect()
}

// Unknown fields are intentionally discarded, particularly source, api_key and fail.body.
#[derive(Deserialize)]
struct Record {
    execution_id: String,
    timestamp: String,
    provider: String,
    auth_index: String,
    endpoint_id: String,
    model: String,
    #[serde(default)]
    response_model: String,
    alias: String,
    latency_ms: u64,
    ttft_ms: u64,
    stream: bool,
    failed: bool,
    fail: Failure,
    accounting_version: u32,
    token_breakdown: Breakdown,
    tokens: CacheTokens,
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct Failure {
    status_code: u16,
}

#[derive(Deserialize)]
struct CacheTokens {
    #[serde(default)]
    cache_creation_1h_tokens: u32,
}

#[derive(Deserialize)]
struct Breakdown {
    schema_version: u32,
    quality: String,
    total_tokens: u64,
    input: InputTokens,
    output: OutputTokens,
    unclassified_tokens: u64,
}

#[derive(Deserialize)]
struct InputTokens {
    total_tokens: u32,
    uncached_tokens: u32,
    cache_read_tokens: u32,
    cache_write_tokens: u32,
}

#[derive(Deserialize)]
struct OutputTokens {
    total_tokens: u32,
    non_reasoning_tokens: u32,
    reasoning_tokens: u32,
}

impl Breakdown {
    fn usage(&self, app: &AppType, cache_1h: u32) -> Result<TokenUsage, String> {
        if self.schema_version != 2
            || self.quality != "complete"
            || self.unclassified_tokens != 0
            || u64::from(self.input.total_tokens)
                != u64::from(self.input.uncached_tokens)
                    + u64::from(self.input.cache_read_tokens)
                    + u64::from(self.input.cache_write_tokens)
            || u64::from(self.output.total_tokens)
                != u64::from(self.output.non_reasoning_tokens)
                    + u64::from(self.output.reasoning_tokens)
            || self.total_tokens
                != u64::from(self.input.total_tokens) + u64::from(self.output.total_tokens)
            || cache_1h > self.input.cache_write_tokens
        {
            return Err("CPA usage has unsupported or inconsistent token accounting".into());
        }
        Ok(TokenUsage {
            input_tokens: if is_cache_inclusive_app(app.as_str()) {
                self.input.total_tokens
            } else {
                self.input.uncached_tokens
            },
            // The canonical output total already includes reasoning. Do not add it again.
            output_tokens: self.output.total_tokens,
            cache_read_tokens: self.input.cache_read_tokens,
            cache_creation_tokens: self.input.cache_write_tokens,
            cache_creation_1h_tokens: cache_1h,
            ..Default::default()
        })
    }
}

/// Validate the entire batch before committing any rows. The caller must retain a failed
/// batch because the CPA queue removes records when read. Returns the number of new rows.
#[cfg(test)]
pub(crate) fn ingest(
    db: &Database,
    app: &AppType,
    plan: &CpaPlan,
    records: Vec<Value>,
) -> Result<usize, String> {
    if plan.app != *app {
        return Err("CPA usage Agent does not match its configuration plan".into());
    }
    if records
        .iter()
        .any(|record| record.get("base_url").and_then(Value::as_str).is_none())
    {
        return Err("CPA raw usage record is missing its upstream address".into());
    }
    ingest_models(db, app, &plan.models, redact_records(records))
}

pub(crate) fn ingest_models(
    db: &Database,
    app: &AppType,
    models: &[CpaModel],
    records: Vec<Value>,
) -> Result<usize, String> {
    if !app.spec().local_proxy && app != &AppType::ClaudeDesktop {
        return Err("CPA usage is not supported for this Agent".into());
    }
    if records.is_empty() {
        return Ok(0);
    }
    if redact_records(records.clone()) != records {
        return Err(
            "CPA accounting requires normalized records without raw transport fields".into(),
        );
    }
    // Same rule as UsageLogger::resolve_pricing_model_source: Desktop shares Claude pricing.
    let pricing_app = if app == &AppType::ClaudeDesktop {
        &AppType::Claude
    } else {
        app
    };
    let pricing_source: String = db
        .conn
        .lock()
        .map_err(|_| "CPA usage database is unavailable")?
        .query_row(
            "SELECT pricing_model_source FROM proxy_config WHERE app_type = ?1",
            [pricing_app.as_str()],
            |row| row.get(0),
        )
        .map_err(|_| "CPA usage pricing configuration is unavailable")?;
    if !matches!(
        pricing_source.as_str(),
        PRICING_SOURCE_REQUEST | PRICING_SOURCE_RESPONSE
    ) {
        return Err("CPA usage pricing configuration is invalid".into());
    }
    let logger = UsageLogger::new(db);
    let mut logs = Vec::with_capacity(records.len());
    for value in records {
        let record: Record = serde_json::from_value(value)
            .map_err(|_| "CPA usage record does not match the pinned accounting format")?;
        if record.accounting_version != 2
            || record.execution_id.is_empty()
            || record.execution_id.len() > 256
            || record.execution_id.chars().any(char::is_control)
            || record.response_model.len() > 512
            || record.response_model.chars().any(char::is_control)
            || record.endpoint_id.len() != 64
            || !record
                .endpoint_id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || record.latency_ms > i64::MAX as u64
            || record.ttft_ms > i64::MAX as u64
            || !(100..=599).contains(&record.fail.status_code)
            || (!record.failed && !(200..400).contains(&record.fail.status_code))
        {
            return Err("CPA usage record contains invalid accounting fields".into());
        }
        let mut targets = models.iter().filter(|model| {
            model.alias == record.alias
                && model.upstream_model == record.model
                && (model.is_oauth || model.endpoint_id == record.endpoint_id)
                && model.usage_provider == record.provider
                && model.auth_index == record.auth_index
        });
        let target = targets
            .next()
            .ok_or("CPA usage target is not in its configuration plan")?;
        if targets.any(|other| other.provider_id != target.provider_id) {
            return Err("CPA usage target matches multiple providers".into());
        }
        let target_app = target
            .source_app
            .as_deref()
            .and_then(|s| s.parse::<AppType>().ok())
            .unwrap_or_else(|| app.clone());
        let session_id = record
            .session_id
            .filter(|value| !value.is_empty())
            .map(|value| {
                let parsed =
                    uuid::Uuid::parse_str(&value).map_err(|_| "CPA usage session ID is invalid")?;
                if parsed.hyphenated().to_string() != value {
                    return Err("CPA usage session ID is not canonical");
                }
                Ok(value)
            })
            .transpose()?;
        let created_at = chrono::DateTime::parse_from_rfc3339(&record.timestamp)
            .map_err(|_| "CPA usage timestamp is invalid")?
            .timestamp();
        if created_at < 0 {
            return Err("CPA usage timestamp predates the supported range".into());
        }
        let usage = record
            .token_breakdown
            .usage(&target_app, record.tokens.cache_creation_1h_tokens)?;
        let response_model = if record.response_model.is_empty() {
            target.upstream_model.clone()
        } else {
            record.response_model
        };
        let pricing_model = if pricing_source == PRICING_SOURCE_REQUEST {
            target.alias.clone()
        } else {
            response_model.clone()
        };
        let pricing = logger
            .get_model_pricing(&pricing_model)
            .map_err(|_| "CPA usage model pricing cannot be read")?;
        let cost = CostCalculator::try_calculate_for_app(
            target_app.as_str(),
            &usage,
            pricing.as_ref(),
            target.billing_multiplier,
        );
        logs.push((
            created_at,
            RequestLog {
                // Each failover attempt has its own execution ID; its logical request ID is shared.
                request_id: format!("cpa:{}:{}", target_app.as_str(), record.execution_id),
                provider_id: target.provider_id.clone(),
                app_type: target_app.as_str().into(),
                model: response_model,
                request_model: target.alias.clone(),
                pricing_model,
                usage,
                cost,
                latency_ms: record.latency_ms,
                first_token_ms: (record.ttft_ms > 0).then_some(record.ttft_ms),
                status_code: if record.failed && record.fail.status_code < 400 {
                    // A stream can fail after an HTTP 200 header. Preserve failure in existing UI queries.
                    502
                } else {
                    record.fail.status_code
                },
                error_message: record.failed.then(|| "CPA request failed".to_string()),
                session_id,
                provider_type: Some(target.protocol.clone()),
                is_streaming: record.stream,
                cost_multiplier: target.billing_multiplier.normalize().to_string(),
            },
        ));
    }

    let mut conn = db
        .conn
        .lock()
        .map_err(|_| "CPA usage database is unavailable")?;
    let tx = conn
        .transaction()
        .map_err(|_| "CPA usage transaction cannot start")?;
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
        inserted += tx.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_token_semantics, input_cost_usd, output_cost_usd, cache_read_cost_usd,
                cache_creation_cost_usd, total_cost_usd, latency_ms, first_token_ms,
                status_code, error_message, provider_type, is_streaming, cost_multiplier, created_at, session_id
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)
            ON CONFLICT(request_id) DO NOTHING",
            rusqlite::params![
                log.request_id, log.provider_id, log.app_type, log.model, log.request_model, log.pricing_model,
                log.usage.input_tokens, log.usage.output_tokens, log.usage.cache_read_tokens, log.usage.cache_creation_tokens,
                if is_cache_inclusive_app(app.as_str()) { INPUT_TOKEN_SEMANTICS_TOTAL } else { INPUT_TOKEN_SEMANTICS_FRESH },
                costs[0], costs[1], costs[2], costs[3], costs[4], log.latency_ms as i64,
                log.first_token_ms.map(|value| value as i64), log.status_code, log.error_message,
                log.provider_type, log.is_streaming, log.cost_multiplier, created_at, log.session_id,
            ],
        ).map_err(|_| "CPA usage records could not be stored")?;
    }
    tx.commit()
        .map_err(|_| "CPA usage transaction could not be committed")?;
    drop(conn);
    if inserted > 0 {
        crate::usage_events::notify_log_recorded();
    }
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Provider, ProviderMeta};
    use serde_json::json;

    fn plan(app: &AppType) -> CpaPlan {
        let settings = if app == &AppType::Claude {
            json!({"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:12345", "ANTHROPIC_AUTH_TOKEN":"secret", "ANTHROPIC_MODEL":"cpa-test-model"}})
        } else {
            json!({"auth":{"OPENAI_API_KEY":"secret"}, "config":"model = 'cpa-test-model'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = 'http://127.0.0.1:12345/v1'\nwire_api = 'responses'\n"})
        };
        let mut provider = Provider::with_id("test-provider".into(), "Test".into(), settings, None);
        provider.meta = Some(ProviderMeta {
            billing_multiplier: Some("0.5".into()),
            ..Default::default()
        });
        CpaPlan::route(app, &provider).unwrap()
    }

    fn record(plan: &CpaPlan, id: &str) -> Value {
        let target = &plan.models[0];
        json!({
            "request_id":"shared-logical-request", "execution_id":id,
            "session_id":"46f1ecfa-f606-4a2f-a526-40bb71640fb5",
            "timestamp":"2026-11-29T13:31:34.8542216+08:00",
            "provider":target.usage_provider, "auth_index":target.auth_index, "base_url":target.base_url,
            "model":target.upstream_model, "alias":target.alias,
            "latency_ms":40, "ttft_ms":12, "stream":true, "failed":false,
            "fail":{"status_code":200, "body":"secret upstream response"},
            "source":"secret upstream key", "api_key":"secret client key",
            "accounting_version":2, "tokens":{"cache_creation_1h_tokens":5},
            "token_breakdown":{
                "schema_version":2, "quality":"complete", "total_tokens":180, "unclassified_tokens":0,
                "input":{"total_tokens":130,"uncached_tokens":100,"cache_read_tokens":20,"cache_write_tokens":10},
                "output":{"total_tokens":50,"non_reasoning_tokens":40,"reasoning_tokens":10}
            }
        })
    }

    #[test]
    fn stores_normalized_costs_failures_and_timestamps_without_credentials_or_duplicates() {
        for app in [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
            AppType::ClaudeDesktop,
        ] {
            let db = Database::memory().unwrap();
            db.conn.lock().unwrap().execute(
                "INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million) VALUES ('cpa-test-model','Test','2','10','0.2','2.5')", [],
            ).unwrap();
            let mut plan = plan(if app == AppType::Codex {
                &AppType::Codex
            } else {
                &AppType::Claude
            });
            // Accounting depends on the Agent's storage semantics, not its wire protocol.
            plan.app = app.clone();
            let success = record(&plan, "success");
            let mut failure = record(&plan, "failure");
            failure["failed"] = json!(true);
            failure["fail"]["status_code"] = json!(429);
            let batch = vec![success, failure];
            assert_eq!(ingest(&db, &app, &plan, batch.clone()).unwrap(), 2);
            assert_eq!(ingest(&db, &app, &plan, batch).unwrap(), 0);
            let conn = db.conn.lock().unwrap();
            let row: (u32, u32, String, i64, Option<String>, String) = conn.query_row(
                "SELECT input_tokens,output_tokens,total_cost_usd,created_at,error_message,provider_id FROM proxy_request_logs WHERE request_id=?1",
                [format!("cpa:{}:success", app.as_str())],
                |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)),
            ).unwrap();
            assert_eq!(
                row.0,
                if is_cache_inclusive_app(app.as_str()) {
                    130
                } else {
                    100
                }
            );
            assert_eq!(row.1, 50);
            assert_eq!(
                row.2.parse::<rust_decimal::Decimal>().unwrap(),
                "0.00036825".parse::<rust_decimal::Decimal>().unwrap()
            );
            assert_eq!(
                row.3,
                chrono::DateTime::parse_from_rfc3339("2026-11-29T13:31:34+08:00")
                    .unwrap()
                    .timestamp()
            );
            assert_eq!(row.4, None);
            assert_eq!(row.5, "test-provider");
            let session: Option<String> = conn
                .query_row(
                    "SELECT session_id FROM proxy_request_logs WHERE request_id=?1",
                    [format!("cpa:{}:success", app.as_str())],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(
                session.as_deref(),
                Some("46f1ecfa-f606-4a2f-a526-40bb71640fb5")
            );
            let failed: (u16, String) = conn
                .query_row(
                    "SELECT status_code,error_message FROM proxy_request_logs WHERE request_id=?1",
                    [format!("cpa:{}:failure", app.as_str())],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(failed, (429, "CPA request failed".into()));
        }
    }

    #[test]
    fn desktop_uses_claude_pricing_preference() {
        let db = Database::memory().unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE proxy_config SET pricing_model_source='request' WHERE app_type='claude'",
                [],
            )
            .unwrap();
        let mut plan = plan(&AppType::Claude);
        plan.app = AppType::ClaudeDesktop;
        let mut record = record(&plan, "desktop");
        record["response_model"] = json!("different-response-model");
        ingest_models(
            &db,
            &AppType::ClaudeDesktop,
            &plan.models,
            redact_records(vec![record]),
        )
        .unwrap();
        let pricing_model: String = db.conn.lock().unwrap().query_row(
            "SELECT pricing_model FROM proxy_request_logs WHERE request_id='cpa:claude-desktop:desktop'", [], |r| r.get(0),
        ).unwrap();
        assert_eq!(pricing_model, plan.models[0].alias);
    }

    #[test]
    fn credential_index_distinguishes_same_endpoint_and_model() {
        let db = Database::memory().unwrap();
        let app = AppType::Claude;
        let mut plan = plan(&app);
        let mut other = plan.models[0].clone();
        other.provider_id = "other-provider".into();
        other.auth_index = "0123456789abcdef".into();
        let mut value = record(&plan, "second-credential");
        value["auth_index"] = json!(other.auth_index);
        plan.models.push(other);
        assert_eq!(ingest(&db, &app, &plan, vec![value]).unwrap(), 1);
        let provider: String = db.conn.lock().unwrap().query_row(
            "SELECT provider_id FROM proxy_request_logs WHERE request_id='cpa:claude:second-credential'", [], |r| r.get(0),
        ).unwrap();
        assert_eq!(provider, "other-provider");
    }

    #[test]
    fn normalized_accounting_removes_endpoint_paths_and_keeps_session_identity() {
        let db = Database::memory().unwrap();
        let mut plan = plan(&AppType::Claude);
        plan.models[0].base_url = "https://example.test/private-path-secret/v1".into();
        plan.models[0].endpoint_id =
            format!("{:x}", Sha256::digest(plan.models[0].base_url.as_bytes()));
        let raw = record(&plan, "private-endpoint");
        assert!(ingest_models(&db, &AppType::Claude, &plan.models, vec![raw.clone()]).is_err());
        let normalized = redact_records(vec![raw]);
        assert!(!normalized[0].to_string().contains("private-path-secret"));
        assert!(normalized[0].get("base_url").is_none());
        assert_eq!(normalized[0]["endpoint_id"], plan.models[0].endpoint_id);
        assert_eq!(redact_records(normalized.clone()), normalized);
        // A persisted model snapshot has no need to retain the original URL.
        plan.models[0].base_url.clear();
        assert_eq!(
            ingest_models(&db, &AppType::Claude, &plan.models, normalized).unwrap(),
            1
        );
    }

    #[test]
    fn rejects_unknown_or_ambiguous_targets_and_bad_accounting_before_any_write() {
        let db = Database::memory().unwrap();
        let app = AppType::Claude;
        let mut plan = plan(&app);
        let good = record(&plan, "good");
        for field in ["alias", "model", "base_url", "provider", "auth_index"] {
            let mut bad = record(&plan, "bad");
            bad[field] = json!("secret-not-a-target");
            let error = ingest(&db, &app, &plan, vec![good.clone(), bad]).unwrap_err();
            assert!(!error.contains("secret"));
        }
        let mut bad = record(&plan, "bad-accounting");
        bad["token_breakdown"]["input"]["total_tokens"] = json!(131);
        assert!(ingest(&db, &app, &plan, vec![good.clone(), bad]).is_err());
        let mut duplicate = plan.models[0].clone();
        duplicate.provider_id = "other-provider".into();
        plan.models.push(duplicate);
        assert!(ingest(&db, &app, &plan, vec![good]).is_err());
        let count: usize = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
