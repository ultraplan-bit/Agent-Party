//! Headless async runtime helpers for `agent-party-core`.
//!
//! Allows core services to spawn background tasks and run blocking bridges
//! consistently across Tauri desktop, the `ap` CLI, headless daemon, and unit tests
//! without coupling to `tauri::async_runtime`.

use std::future::Future;
use std::sync::OnceLock;
use tokio::runtime::{Builder, Handle, Runtime, RuntimeFlavor};
use tokio::task::JoinHandle;

static REGISTERED_HANDLE: OnceLock<Handle> = OnceLock::new();
static FALLBACK_RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// Register an existing Tokio runtime handle (e.g., Tauri's runtime on desktop startup).
pub fn set_handle(handle: Handle) {
    let _ = REGISTERED_HANDLE.set(handle);
}

fn fallback_runtime() -> &'static Runtime {
    FALLBACK_RUNTIME.get_or_init(|| {
        Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ap-core-runtime")
            .enable_all()
            .build()
            .expect("failed to build fallback Tokio runtime for agent-party-core")
    })
}

/// Obtain a Tokio runtime handle: prefer the current runtime, then any registered
/// host runtime, finally falling back to a dedicated lazy multi-thread runtime.
pub fn handle() -> Handle {
    if let Ok(current) = Handle::try_current() {
        return current;
    }
    if let Some(registered) = REGISTERED_HANDLE.get() {
        return registered.clone();
    }
    fallback_runtime().handle().clone()
}

pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(future)
}

pub fn spawn_blocking<F, R>(func: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(func)
}

/// Run an async future to completion from synchronous code, safely handling both
/// non-Tokio threads and callers already inside a Tokio runtime.
pub fn block_on<F>(future: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    if let Ok(current) = Handle::try_current() {
        match current.runtime_flavor() {
            RuntimeFlavor::MultiThread => tokio::task::block_in_place(|| current.block_on(future)),
            _ => std::thread::scope(|scope| {
                scope
                    .spawn(|| fallback_runtime().block_on(future))
                    .join()
                    .expect("blocking bridge thread panicked")
            }),
        }
    } else if let Some(registered) = REGISTERED_HANDLE.get() {
        registered.block_on(future)
    } else {
        fallback_runtime().block_on(future)
    }
}
