//! Count completed outcomes only after the response body has finished.

use super::types::ProxyStatus;
use std::sync::Arc;
use tokio::sync::RwLock;
pub(crate) struct ActiveConnectionGuard {
    status: Arc<RwLock<ProxyStatus>>,
    completed: bool,
    failure: Option<String>,
}

impl ActiveConnectionGuard {
    pub(crate) async fn acquire(status: Arc<RwLock<ProxyStatus>>) -> Self {
        let last_request_at = chrono::Utc::now().to_rfc3339();
        {
            let mut s = status.write().await;
            s.active_connections = s.active_connections.saturating_add(1);
            s.total_requests = s.total_requests.saturating_add(1);
            s.last_request_at = Some(last_request_at);
        }
        Self {
            status,
            completed: false,
            failure: None,
        }
    }

    pub(crate) fn succeed(&mut self) {
        if self.failure.is_none() {
            self.completed = true;
        }
    }

    /// Only pass diagnostics generated locally, never upstream bodies or headers.
    pub(crate) fn fail(&mut self, reason: &str) {
        self.completed = false;
        self.failure = Some(reason.chars().take(512).collect());
    }
}

fn settle(status: &mut ProxyStatus, completed: bool, failure: Option<String>) {
    status.active_connections = status.active_connections.saturating_sub(1);
    if completed {
        status.success_requests = status.success_requests.saturating_add(1);
    } else {
        status.failed_requests = status.failed_requests.saturating_add(1);
        status.last_error = Some(failure.unwrap_or_else(|| "CPA response did not complete".into()));
    }
    let finished = status
        .success_requests
        .saturating_add(status.failed_requests);
    status.success_rate = (status.success_requests as f64 / finished.max(1) as f64 * 100.0) as f32;
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        let failure = self.failure.take();
        if let Ok(mut status) = self.status.try_write() {
            settle(&mut status, self.completed, failure);
            return;
        }
        let status = self.status.clone();
        let completed = self.completed;
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut s = status.write().await;
                settle(&mut s, completed, failure);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn completed_bodies_succeed_while_dropped_or_failed_bodies_fail_once() {
        let status = Arc::new(RwLock::new(ProxyStatus::default()));
        let mut success = ActiveConnectionGuard::acquire(status.clone()).await;
        let dropped = ActiveConnectionGuard::acquire(status.clone()).await;
        let mut failed = ActiveConnectionGuard::acquire(status.clone()).await;
        success.succeed();
        assert_eq!(status.read().await.success_requests, 0);
        drop(success);
        {
            let state = status.read().await;
            assert_eq!(state.success_requests, 1);
            assert_eq!(state.active_connections, 2);
            assert_eq!(state.success_rate, 100.0);
        }
        drop(dropped);
        failed.fail("CPA stream idle timeout");
        failed.succeed(); // A late completion cannot undo a recorded stream error.
        drop(failed);
        let state = status.read().await;
        assert_eq!(
            (
                state.total_requests,
                state.success_requests,
                state.failed_requests
            ),
            (3, 1, 2)
        );
        assert_eq!(state.active_connections, 0);
        assert_eq!(state.last_error.as_deref(), Some("CPA stream idle timeout"));
        assert!((state.success_rate - 100.0 / 3.0).abs() < 0.01);
    }

    #[tokio::test]
    async fn timeout_and_locked_drop_settle_after_release() {
        let status = Arc::new(RwLock::new(ProxyStatus::default()));
        let timed = ActiveConnectionGuard::acquire(status.clone()).await;
        let result = tokio::time::timeout(std::time::Duration::from_millis(1), async move {
            let _guard = timed;
            std::future::pending::<()>().await;
        })
        .await;
        assert!(result.is_err());
        assert_eq!(status.read().await.failed_requests, 1);
        let mut guard = ActiveConnectionGuard::acquire(status.clone()).await;
        guard.succeed();
        let read = status.read().await;
        drop(guard);
        assert_eq!(read.success_requests, 0);
        drop(read);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while status.read().await.active_connections > 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let state = status.read().await;
        assert_eq!(
            (
                state.total_requests,
                state.success_requests,
                state.failed_requests
            ),
            (2, 1, 1)
        );
        assert_eq!(state.success_rate, 50.0);
    }
}
