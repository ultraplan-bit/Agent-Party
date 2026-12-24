//! 统一的同步 / 异步操作取消信号、按 key 登记表与线程局部作用域传递。
//!
//! 覆盖两类安装/执行场景：
//! - 异步网络任务（Skill 下载、MCP 市场详情解析）：通过 `race_cancel` 在 `.await` 点立刻中断；
//! - 阻塞子进程任务（Agent 工具、基础运行环境、Plugin CLI）：通过 `with_thread_cancel` 注入
//!   线程局部信号，由子进程等待循环检测并终止整个进程树。

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// 底层进程/任务被取消时的统一错误码，由命令层映射为各领域稳定错误码。
pub const OPERATION_CANCELLED_ERROR: &str = "OPERATION_CANCELLED";

/// 一次性取消信号：同步侧可无锁轮询，异步侧可 `.await` 即时唤醒。
#[derive(Default)]
pub struct CancelSignal {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancelSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::Release) {
            self.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(OPERATION_CANCELLED_ERROR.to_string())
        } else {
            Ok(())
        }
    }

    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

struct CancelRegistryInner {
    entries: Mutex<HashMap<String, (u64, Arc<CancelSignal>)>>,
    next_id: AtomicU64,
}

impl Default for CancelRegistryInner {
    fn default() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }
}

/// 按任务 key 管理活跃操作的取消信号，支持多任务并发登记与精确取消。
#[derive(Clone, Default)]
pub struct CancelRegistry {
    inner: Arc<CancelRegistryInner>,
}

impl CancelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, key: impl Into<String>) -> CancelRegistration {
        self.register_with_signal(key, CancelSignal::new())
    }

    pub fn register_with_signal(
        &self,
        key: impl Into<String>,
        signal: Arc<CancelSignal>,
    ) -> CancelRegistration {
        let key = key.into();
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let mut guard = self
            .inner
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(key.clone(), (id, Arc::clone(&signal)));
        CancelRegistration {
            inner: Arc::clone(&self.inner),
            key,
            id,
            signal,
        }
    }

    pub fn cancel(&self, key: &str) -> bool {
        let signal = {
            let guard = self
                .inner
                .entries
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.get(key).map(|(_, signal)| Arc::clone(signal))
        };
        match signal {
            Some(signal) => {
                signal.cancel();
                true
            }
            None => false,
        }
    }
}

/// 取消登记的 RAII 守卫：离开作用域时自动注销，仅移除与自身 `id` 匹配的条目，
/// 避免旧任务清理时误删同 key 的新任务。
pub struct CancelRegistration {
    inner: Arc<CancelRegistryInner>,
    key: String,
    id: u64,
    signal: Arc<CancelSignal>,
}

impl CancelRegistration {
    pub fn signal(&self) -> Arc<CancelSignal> {
        Arc::clone(&self.signal)
    }

    pub fn is_cancelled(&self) -> bool {
        self.signal.is_cancelled()
    }
}

impl Drop for CancelRegistration {
    fn drop(&mut self) {
        let mut guard = self
            .inner
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.get(&self.key).is_some_and(|(id, _)| *id == self.id) {
            guard.remove(&self.key);
        }
    }
}

thread_local! {
    static THREAD_CANCEL: RefCell<Option<Arc<CancelSignal>>> = const { RefCell::new(None) };
}

struct ThreadCancelRestore(Option<Arc<CancelSignal>>);

impl Drop for ThreadCancelRestore {
    fn drop(&mut self) {
        THREAD_CANCEL.with(|slot| {
            *slot.borrow_mut() = self.0.take();
        });
    }
}

/// 在当前线程作用域内绑定取消信号，退出（含 panic）时自动恢复原值。
pub fn with_thread_cancel<T>(signal: Arc<CancelSignal>, f: impl FnOnce() -> T) -> T {
    let previous = THREAD_CANCEL.with(|slot| slot.borrow_mut().replace(signal));
    let _restore = ThreadCancelRestore(previous);
    f()
}

pub fn current_thread_cancel() -> Option<Arc<CancelSignal>> {
    THREAD_CANCEL.with(|slot| slot.borrow().clone())
}

pub fn is_current_thread_cancelled() -> bool {
    THREAD_CANCEL.with(|slot| slot.borrow().as_deref().is_some_and(CancelSignal::is_cancelled))
}

/// 将异步任务与取消信号赛跑；取消优先（`biased`），避免已取消时仍进入后续状态提交。
pub async fn race_cancel<F, T, E>(
    signal: &CancelSignal,
    fut: F,
    on_cancel: impl FnOnce() -> E,
) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
{
    tokio::select! {
        biased;
        _ = signal.cancelled() => Err(on_cancel()),
        result = fut => {
            if signal.is_cancelled() {
                Err(on_cancel())
            } else {
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn registry_cancels_active_key_and_drops_safely() {
        let registry = CancelRegistry::new();
        let reg1 = registry.register("claude");
        assert!(!reg1.is_cancelled());
        assert!(registry.cancel("claude"));
        assert!(reg1.is_cancelled());

        // 同 key 新注册覆盖旧项后，旧 registration Drop 不得误删新项。
        let reg2 = registry.register("claude");
        drop(reg1);
        assert!(!reg2.is_cancelled());
        assert!(registry.cancel("claude"));
        assert!(reg2.is_cancelled());

        drop(reg2);
        assert!(!registry.cancel("claude"));
    }

    #[test]
    fn thread_cancel_scope_restores_on_exit_and_panic() {
        assert!(current_thread_cancel().is_none());
        let outer = CancelSignal::new();
        let inner = CancelSignal::new();

        with_thread_cancel(Arc::clone(&outer), || {
            assert!(!is_current_thread_cancelled());
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_thread_cancel(Arc::clone(&inner), || {
                    inner.cancel();
                    assert!(is_current_thread_cancelled());
                    panic!("expected panic");
                });
            }));
            // panic 后必须恢复为外层 signal
            assert!(!is_current_thread_cancelled());
            outer.cancel();
            assert!(is_current_thread_cancelled());
        });

        assert!(current_thread_cancel().is_none());
    }

    #[tokio::test]
    async fn race_cancel_aborts_pending_future() {
        let signal = CancelSignal::new();
        let trigger = Arc::clone(&signal);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            trigger.cancel();
        });

        let result: Result<(), &'static str> = race_cancel(
            &signal,
            async {
                tokio::time::sleep(Duration::from_secs(10)).await;
                Ok(())
            },
            || "CANCELLED",
        )
        .await;

        assert_eq!(result, Err("CANCELLED"));
    }
}
