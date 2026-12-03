//! Own one immutable routing plan until its final in-flight request releases it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use futures::{Stream, StreamExt};
use serde::Serialize;
use serde_json::Value;
use tokio::{sync::oneshot, task::JoinHandle};

use super::{
    config::CpaPlan,
    oauth,
    runtime::{read_sanitized_log_tail, CpaManagementClient, CpaRawCredential, CpaRuntime},
    spool, usage,
};
use crate::database::Database;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;

const MAX_PENDING_RECORDS: usize = 10_000;
const QUEUE_BATCH_SIZE: usize = 100;
const STOP_TIMEOUT: Duration = Duration::from_secs(25);
const OAUTH_SYNC_EVERY_TICKS: u32 = 15;
type LifecycleTask = Arc<tokio::sync::Mutex<Option<JoinHandle<Result<(), String>>>>>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaKernelDiagnostics {
    pub namespace: String,
    pub healthy: bool,
    pub last_error: Option<String>,
    pub provider_count: usize,
    pub model_count: usize,
    pub oauth_account_count: usize,
    pub routing_strategy: String,
    pub max_retry_interval: u32,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaProviderCredentialStatus {
    pub provider_id: String,
    pub auth_index: String,
    /// `"active"` | `"cooling"` | `"error"` | `"disabled"`
    pub status: String,
    pub unavailable: bool,
    pub status_message: Option<String>,
    pub next_retry_after: Option<String>,
    pub success: u64,
    pub failed: u64,
    pub is_oauth: bool,
}

pub struct Kernel {
    pub plan: Arc<CpaPlan>,
    origin: String,
    client_key: String,
    management: CpaManagementClient,
    log_path: PathBuf,
    last_log_snapshot: Arc<Mutex<Option<String>>>,
    started_at: String,
    stop: KernelStop,
}

/// Retains completion without retaining the request-facing Kernel itself.
/// Dropping this handle does not request shutdown; the Kernel's final Drop does.
#[derive(Clone)]
pub struct KernelStop {
    healthy: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    shutdown: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    task: LifecycleTask,
}

impl Kernel {
    pub async fn start(
        db: Arc<Database>,
        mut plan: CpaPlan,
        binary: &Path,
        logging: bool,
        codex_oauth: Option<Arc<CodexOAuthManager>>,
    ) -> Result<Arc<Self>, String> {
        // Current-format pending accounting belongs to the application, not the ephemeral process.
        spool::replay(&db)?;
        let runtime = CpaRuntime::start_with_proxy(
            binary,
            &plan,
            crate::proxy::http_client::get_current_proxy_url(),
        )
        .await?;

        if !plan.oauth_credentials.is_empty() {
            match runtime.resolve_oauth_auth_indices().await {
                Ok(indices) => plan.bind_oauth_auth_indices(&indices),
                Err(error) => {
                    let _ = runtime.stop().await;
                    return Err(format!("CPA failed to bind OAuth credential indices: {error}"));
                }
            }
        }

        let origin = runtime.origin().to_string();
        let client_key = runtime.client_key().to_string();
        let management = runtime.management_client();
        let log_path = runtime.log_path().to_path_buf();
        let started_at = chrono::Utc::now().to_rfc3339();
        let last_log_snapshot = Arc::new(Mutex::new(None));
        let oauth_specs = plan.oauth_credentials.clone();
        let plan = Arc::new(plan);
        let healthy = Arc::new(AtomicBool::new(true));
        let error = Arc::new(Mutex::new(None));
        let (shutdown, cancelled) = oneshot::channel();
        let task = tokio::spawn(run(
            runtime,
            db,
            plan.clone(),
            logging,
            healthy.clone(),
            error.clone(),
            last_log_snapshot.clone(),
            oauth_specs,
            codex_oauth,
            cancelled,
        ));
        Ok(Arc::new(Self {
            plan,
            origin,
            client_key,
            management,
            log_path,
            last_log_snapshot,
            started_at,
            stop: KernelStop {
                healthy,
                error,
                shutdown: Arc::new(Mutex::new(Some(shutdown))),
                task: Arc::new(tokio::sync::Mutex::new(Some(task))),
            },
        }))
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn client_key(&self) -> &str {
        &self.client_key
    }

    pub fn healthy(&self) -> bool {
        self.stop.healthy.load(Ordering::Acquire)
            && self
                .stop
                .shutdown
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .is_some()
    }

    pub fn last_error(&self) -> Option<String> {
        self.stop.last_error()
    }

    pub fn diagnostics(&self) -> CpaKernelDiagnostics {
        CpaKernelDiagnostics {
            namespace: self.plan.namespace.clone(),
            healthy: self.healthy(),
            last_error: self.last_error(),
            provider_count: self.plan.provider_count(),
            model_count: self.plan.models.len(),
            oauth_account_count: self.plan.oauth_provider_count(),
            routing_strategy: self.plan.routing_strategy.as_cpa_str().to_string(),
            max_retry_interval: self.plan.max_retry_interval,
            started_at: self.started_at.clone(),
        }
    }

    pub fn read_logs(&self, max_lines: usize) -> Result<String, String> {
        if let Ok(live) = read_sanitized_log_tail(&self.log_path, max_lines) {
            return Ok(live);
        }
        self.last_log_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "CPA runtime log is unavailable".to_string())
    }

    pub async fn provider_health(&self) -> Result<Vec<CpaProviderCredentialStatus>, String> {
        let raw_list = self.management.list_credentials().await?;
        let by_index: HashMap<&str, &CpaRawCredential> = raw_list
            .iter()
            .filter(|c| !c.auth_index.is_empty())
            .map(|c| (c.auth_index.as_str(), c))
            .collect();

        let mut results = Vec::new();
        for (provider_id, indices) in &self.plan.provider_auth_indices {
            for auth_index in indices {
                let Some(raw) = by_index.get(auth_index.as_str()) else {
                    continue;
                };
                let is_cooling = raw.next_retry_after.as_deref().is_some_and(|ts| {
                    chrono::DateTime::parse_from_rfc3339(ts)
                        .map(|dt| dt.with_timezone(&chrono::Utc) > chrono::Utc::now())
                        .unwrap_or(false)
                });
                let status = if raw.disabled || raw.status == "disabled" {
                    "disabled"
                } else if is_cooling {
                    "cooling"
                } else if raw.unavailable || raw.status == "error" {
                    "error"
                } else {
                    "active"
                };
                results.push(CpaProviderCredentialStatus {
                    provider_id: provider_id.clone(),
                    auth_index: auth_index.clone(),
                    status: status.to_string(),
                    unavailable: raw.unavailable,
                    status_message: (!raw.status_message.trim().is_empty())
                        .then(|| raw.status_message.clone()),
                    next_retry_after: raw.next_retry_after.clone(),
                    success: raw.success,
                    failed: raw.failed,
                    is_oauth: !raw.runtime_only,
                });
            }
        }
        results.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        Ok(results)
    }

    pub async fn reset_provider_cooldown(&self, provider_id: &str) -> Result<(), String> {
        let indices = self
            .plan
            .provider_auth_indices
            .get(provider_id)
            .ok_or_else(|| format!("Provider '{provider_id}' is not active in this CPA kernel"))?;
        if indices.is_empty() {
            return Err(format!(
                "Provider '{provider_id}' has no active CPA credential index"
            ));
        }
        for auth_index in indices {
            self.management.reset_cooldown(auth_index).await?;
        }
        Ok(())
    }

    pub fn stop_handle(&self) -> KernelStop {
        self.stop.clone()
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.stop.stop().await
    }
}

impl KernelStop {
    fn last_error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn request_stop(&self) {
        self.healthy.store(false, Ordering::Release);
        if let Some(shutdown) = self
            .shutdown
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = shutdown.send(());
        }
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.request_stop();
        let mut slot = self.task.lock().await;
        let Some(task) = slot.as_mut() else {
            return self.last_error().map_or(Ok(()), Err);
        };
        let result = match tokio::time::timeout(STOP_TIMEOUT, &mut *task).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("CPA lifecycle task terminated unexpectedly".into()),
            Err(_) => {
                task.abort();
                // Runtime owns the process; abort invokes its bounded owned-process cleanup.
                let _ = tokio::time::timeout(Duration::from_secs(3), &mut *task).await;
                Err("Timed out stopping CPA; process cleanup was requested".into())
            }
        };
        *slot = None;
        self.healthy.store(false, Ordering::Release);
        set_error(&self.error, result.as_ref().err().cloned());
        result
    }

    pub fn is_finished(&self) -> bool {
        self.task
            .try_lock()
            .map(|slot| slot.as_ref().is_none_or(JoinHandle::is_finished))
            .unwrap_or(false)
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // The task owns no Arc<Kernel>, so the last request dropping its Arc reaches here.
        self.stop.request_stop();
    }
}

fn set_error(error: &Mutex<Option<String>>, value: Option<String>) {
    *error.lock().unwrap_or_else(|error| error.into_inner()) = value;
}

async fn collect_usage(
    db: &Database,
    plan: &CpaPlan,
    pending: &mut Vec<Value>,
    spool_id: &str,
    logging: bool,
    batch: impl std::future::Future<Output = Result<Vec<Value>, String>>,
) -> Result<Option<String>, String> {
    let _ = persist_then_archive(db, plan, pending, spool_id)?;
    if pending.len() > MAX_PENDING_RECORDS - QUEUE_BATCH_SIZE {
        return Err("CPA usage backlog reached 10000 records; queue consumption is paused".into());
    }
    let records = batch.await?;
    if records.len() > QUEUE_BATCH_SIZE {
        return Err("CPA returned an oversized usage batch".into());
    }
    if logging {
        pending.extend(usage::redact_records(records));
        persist_then_archive(db, plan, pending, spool_id)
    } else {
        Ok(None)
    }
}

/// Disk persistence errors stop queue consumption; database errors leave a durable batch.
fn persist_then_archive(
    db: &Database,
    plan: &CpaPlan,
    pending: &mut Vec<Value>,
    spool_id: &str,
) -> Result<Option<String>, String> {
    if pending.is_empty() {
        return Ok(None);
    }
    spool::save(spool_id, &plan.app, &plan.models, pending)?;
    if let Err(error) = usage::ingest_models(db, &plan.app, &plan.models, pending.clone()) {
        return Ok(Some(error));
    }
    if let Err(error) = spool::remove(spool_id) {
        return Ok(Some(error));
    }
    pending.clear();
    Ok(None)
}

async fn drain_usage(
    db: &Database,
    plan: &CpaPlan,
    logging: bool,
    pending: &mut Vec<Value>,
    spool_id: &str,
    batches: impl Stream<Item = Result<Vec<Value>, String>>,
) -> Result<(), String> {
    let _ = persist_then_archive(db, plan, pending, spool_id)?;
    futures::pin_mut!(batches);
    for _ in 0..(MAX_PENDING_RECORDS / QUEUE_BATCH_SIZE) {
        if logging && pending.len() > MAX_PENDING_RECORDS - QUEUE_BATCH_SIZE {
            return Err(
                "CPA shutdown backlog reached 10000; unread queue records may remain".into(),
            );
        }
        let records = batches
            .next()
            .await
            .ok_or("CPA usage queue ended before an empty batch")??;
        if records.len() > QUEUE_BATCH_SIZE {
            return Err("CPA returned an oversized usage batch".into());
        }
        let empty = records.is_empty();
        if logging {
            pending.extend(usage::redact_records(records));
            let _ = persist_then_archive(db, plan, pending, spool_id)?;
        }
        if empty {
            return Ok(());
        }
    }
    Err("CPA usage queue could not be drained within the shutdown limit".into())
}

#[allow(clippy::too_many_arguments)]
async fn run(
    mut runtime: CpaRuntime,
    db: Arc<Database>,
    plan: Arc<CpaPlan>,
    logging: bool,
    healthy: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    last_log_snapshot: Arc<Mutex<Option<String>>>,
    mut oauth_specs: Vec<oauth::OAuthCredentialSpec>,
    codex_oauth: Option<Arc<CodexOAuthManager>>,
    mut cancelled: oneshot::Receiver<()>,
) -> Result<(), String> {
    let spool_id = uuid::Uuid::new_v4().to_string();
    let mut pending = Vec::new();
    let mut process_error = None;
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tick_count: u32 = 0;

    loop {
        tokio::select! {
            _ = &mut cancelled => break,
            _ = interval.tick() => {}
        }
        if let Err(failure) = runtime.ensure_running() {
            process_error = Some(failure);
            break;
        }
        let collected = collect_usage(
            &db,
            &plan,
            &mut pending,
            &spool_id,
            logging,
            runtime.take_usage(),
        )
        .await;
        healthy.store(collected.is_ok(), Ordering::Release);
        let cycle_error = collected.unwrap_or_else(Some);
        set_error(&error, cycle_error);

        tick_count = tick_count.wrapping_add(1);
        if !oauth_specs.is_empty() && tick_count % OAUTH_SYNC_EVERY_TICKS == 0 {
            oauth::sync_refreshed_oauth_files(
                runtime.auth_dir(),
                &mut oauth_specs,
                codex_oauth.as_ref(),
            )
            .await;
        }
    }

    healthy.store(false, Ordering::Release);
    let mut final_error = process_error;

    // Persist any CPA-refreshed OAuth tokens before tearing down workspace/auth/.
    if !oauth_specs.is_empty() {
        oauth::sync_refreshed_oauth_files(
            runtime.auth_dir(),
            &mut oauth_specs,
            codex_oauth.as_ref(),
        )
        .await;
    }

    // Preserve a sanitized snapshot of core.log before workspace removal so diagnostics remain visible.
    if let Ok(tail) = read_sanitized_log_tail(runtime.log_path(), 300) {
        *last_log_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tail);
    }

    let batches = futures::stream::unfold(&mut runtime, |runtime| async move {
        Some((runtime.take_usage().await, runtime))
    });
    let drain = drain_usage(&db, &plan, logging, &mut pending, &spool_id, batches);
    match tokio::time::timeout(Duration::from_secs(8), drain).await {
        Ok(Ok(())) => {}
        Ok(Err(failure)) => {
            final_error.get_or_insert(failure);
        }
        Err(_) => {
            final_error.get_or_insert("CPA usage shutdown drain timed out".into());
        }
    }
    if !pending.is_empty() {
        let accounting_error = match spool::save(&spool_id, &plan.app, &plan.models, &pending) {
            Ok(()) => format!(
                "CPA stopped with {} accounting records saved for retry",
                pending.len()
            ),
            Err(_) => format!(
                "CPA stopped with {} accounting records that could not be saved",
                pending.len()
            ),
        };
        final_error = Some(match final_error {
            Some(error) => format!("{error}; {accounting_error}"),
            None => accounting_error,
        });
    }
    if let Err(failure) = runtime.stop().await {
        final_error.get_or_insert(failure);
    }
    set_error(&error, final_error.clone());
    if let Some(failure) = final_error {
        log::warn!("CPA kernel shutdown: {failure}");
        Err(failure)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    #[serial_test::serial]
    async fn disk_failure_pauses_consumption_and_database_failure_keeps_shutdown_durable() {
        let _home = crate::test_support::TestHome::new();
        std::fs::create_dir_all(crate::config::get_app_config_dir()).unwrap();
        let db = Database::memory().unwrap();
        let provider = crate::provider::Provider::with_id(
            "test".into(),
            "Test".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:1", "ANTHROPIC_AUTH_TOKEN":"test", "ANTHROPIC_MODEL":"test-model"}}),
            None,
        );
        let plan = CpaPlan::route(&crate::app_config::AppType::Claude, &provider).unwrap();
        let target = &plan.models[0];
        let record = |id: &str| {
            json!({
                "execution_id":id, "timestamp":"2026-11-29T00:00:00Z", "provider":target.usage_provider,
                "auth_index":target.auth_index, "base_url":target.base_url, "model":target.upstream_model,
                "alias":target.alias, "latency_ms":1, "ttft_ms":1, "stream":false, "failed":false,
                "fail":{"status_code":200,"body":"secret"}, "source":"secret", "api_key":"secret",
                "accounting_version":2, "tokens":{"cache_creation_1h_tokens":0},
                "token_breakdown":{"schema_version":2,"quality":"complete","total_tokens":3,"unclassified_tokens":0,
                    "input":{"total_tokens":1,"uncached_tokens":1,"cache_read_tokens":0,"cache_write_tokens":0},
                    "output":{"total_tokens":2,"non_reasoning_tokens":2,"reasoning_tokens":0}}
            })
        };
        let blocked = crate::config::get_app_config_dir().join("cpa");
        std::fs::write(&blocked, "test-owned obstruction").unwrap();
        let consumed = std::cell::Cell::new(false);
        let retry_id = uuid::Uuid::new_v4().to_string();
        let mut retry_pending = usage::redact_records(vec![record("before-disk-failure")]);
        let before = retry_pending.clone();
        let result = collect_usage(&db, &plan, &mut retry_pending, &retry_id, true, async {
            consumed.set(true);
            Ok(vec![record("must-not-be-consumed")])
        })
        .await;
        assert!(
            result.is_err(),
            "an undurable batch must make the kernel unhealthy"
        );
        assert!(!consumed.get());
        assert_eq!(retry_pending, before);
        std::fs::remove_file(&blocked).unwrap();
        assert!(
            collect_usage(&db, &plan, &mut retry_pending, &retry_id, true, async {
                consumed.set(true);
                Ok(vec![record("after-disk-recovery")])
            })
            .await
            .unwrap()
            .is_none()
        );
        assert!(consumed.get());
        assert!(retry_pending.is_empty());
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| row
                    .get::<_, i64>(0),)
                .unwrap(),
            2
        );
        assert_eq!(spool::replay(&db).unwrap(), 0);

        let id = uuid::Uuid::new_v4().to_string();
        let mut pending = usage::redact_records(vec![record("before-shutdown")]);
        let batches = futures::stream::iter(vec![
            Ok(vec![record("completed-during-shutdown-1")]),
            Ok(vec![record("completed-during-shutdown-2")]),
            Ok(Vec::new()),
        ]);
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON")
            .unwrap();
        drain_usage(&db, &plan, true, &mut pending, &id, batches)
            .await
            .unwrap();
        assert_eq!(pending.len(), 3);
        let path = crate::config::get_app_config_dir()
            .join("cpa")
            .join("pending-usage")
            .join(format!("{id}.json"));
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("secret"));
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap()["records"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = OFF")
            .unwrap();
        assert_eq!(spool::replay(&db).unwrap(), 3);
        assert!(!path.exists());
        assert_eq!(spool::replay(&db).unwrap(), 0);
    }
}
