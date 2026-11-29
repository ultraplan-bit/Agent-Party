//! Own one immutable routing plan until its final in-flight request releases it.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use futures::{Stream, StreamExt};
use serde_json::Value;
use tokio::{sync::oneshot, task::JoinHandle};

use super::{config::CpaPlan, runtime::CpaRuntime, spool, usage};
use crate::database::Database;

const MAX_PENDING_RECORDS: usize = 10_000;
const QUEUE_BATCH_SIZE: usize = 100;
const STOP_TIMEOUT: Duration = Duration::from_secs(25);
type LifecycleTask = Arc<tokio::sync::Mutex<Option<JoinHandle<Result<(), String>>>>>;

pub struct Kernel {
    pub plan: Arc<CpaPlan>,
    origin: String,
    client_key: String,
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
        plan: CpaPlan,
        binary: &Path,
        logging: bool,
    ) -> Result<Arc<Self>, String> {
        // Current-format pending accounting belongs to the application, not the ephemeral process.
        spool::replay(&db)?;
        let runtime = CpaRuntime::start_with_proxy(
            binary,
            &plan,
            crate::proxy::http_client::get_current_proxy_url(),
        )
        .await?;
        let origin = runtime.origin().to_string();
        let client_key = runtime.client_key().to_string();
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
            cancelled,
        ));
        Ok(Arc::new(Self {
            plan,
            origin,
            client_key,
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
    // Do not poll the consuming request until the previous batch is durable.
    // A database error is recoverable because that batch is already on disk.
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
    // Save before committing: a crash between DB commit and remove is safe because ingest is idempotent.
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
    // A temporarily unwritable database must not prevent draining later completed requests.
    // Only a failed durable write stops consumption; successful disk snapshots can keep growing.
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

async fn run(
    mut runtime: CpaRuntime,
    db: Arc<Database>,
    plan: Arc<CpaPlan>,
    logging: bool,
    healthy: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    mut cancelled: oneshot::Receiver<()>,
) -> Result<(), String> {
    let spool_id = uuid::Uuid::new_v4().to_string();
    let mut pending = Vec::new();
    let mut process_error = None;
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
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
    }

    healthy.store(false, Ordering::Release);
    let mut final_error = process_error;
    // No new requests own this kernel after final Drop. Explicit stop is also bounded;
    // continuously arriving records cannot keep shutdown alive indefinitely.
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
        // Only generated diagnostics reach logs, never queue payloads or credentials.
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
        // An unusable spool path must stop the consuming future before it is polled.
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

    fn kernel_with_task(
        task: JoinHandle<Result<(), String>>,
        shutdown: oneshot::Sender<()>,
    ) -> Arc<Kernel> {
        let provider = crate::provider::Provider::with_id(
            "test".into(),
            "Test".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:1", "ANTHROPIC_AUTH_TOKEN":"test", "ANTHROPIC_MODEL":"test-model"}}),
            None,
        );
        Arc::new(Kernel {
            plan: Arc::new(CpaPlan::route(&crate::app_config::AppType::Claude, &provider).unwrap()),
            origin: "http://127.0.0.1:1".into(),
            client_key: "test".into(),
            stop: KernelStop {
                healthy: Arc::new(AtomicBool::new(true)),
                error: Arc::new(Mutex::new(None)),
                shutdown: Arc::new(Mutex::new(Some(shutdown))),
                task: Arc::new(tokio::sync::Mutex::new(Some(task))),
            },
        })
    }

    #[tokio::test]
    async fn retirement_handle_waits_after_the_final_kernel_reference_is_dropped() {
        let (shutdown, cancelled) = oneshot::channel();
        let (draining, draining_started) = oneshot::channel();
        let (finish, finished) = oneshot::channel();
        let task = tokio::spawn(async move {
            cancelled.await.unwrap();
            let _ = draining.send(());
            finished.await.unwrap();
            Ok(())
        });
        let kernel = kernel_with_task(task, shutdown);
        let weak = Arc::downgrade(&kernel);
        let retirement = kernel.stop_handle();
        let request = kernel.clone();
        drop(kernel);
        drop(retirement.clone());
        assert!(request.healthy());
        assert!(!retirement.is_finished());
        drop(request);
        assert!(weak.upgrade().is_none());
        draining_started.await.unwrap();
        assert!(!retirement.is_finished());
        let _ = finish.send(());
        retirement.stop().await.unwrap();
        assert!(retirement.is_finished());
        retirement.stop().await.unwrap();
    }

    #[tokio::test]
    async fn retirement_handle_preserves_cleanup_failure_for_every_waiter() {
        let (shutdown, cancelled) = oneshot::channel();
        let task = tokio::spawn(async move {
            cancelled.await.unwrap();
            Err("cleanup failed".to_string())
        });
        let kernel = kernel_with_task(task, shutdown);
        let retirement = kernel.stop_handle();
        drop(kernel);
        assert_eq!(retirement.stop().await.unwrap_err(), "cleanup failed");
        assert_eq!(
            retirement.clone().stop().await.unwrap_err(),
            "cleanup failed"
        );
    }

    #[test]
    fn pending_records_drop_credentials_and_error_payloads() {
        let redacted = usage::redact_records(vec![json!({
            "source":"secret", "api_key":"secret", "response_headers":{"authorization":"secret"},
            "alias":{"source":"secret"},
            "fail":{"status_code":500, "body":"secret"},
            "tokens":{"cache_creation_1h_tokens":5, "extra":"secret"},
            "token_breakdown":{"input":{"total_tokens":1, "extra":"secret"}, "output":{}, "extra":"secret"},
            "execution_id":"safe-id"
        })]);
        assert!(!redacted[0].to_string().contains("secret"));
        assert_eq!(redacted[0]["execution_id"], "safe-id");
        assert_eq!(redacted[0]["fail"]["status_code"], 500);
    }
}
