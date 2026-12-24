//! Shared CLI discovery, environment and process execution. No IPC dependencies.

pub mod cancellation;
pub mod discovery;
pub mod environment;
pub mod local_version;
pub mod managed_child;
pub mod output;
pub mod process;
pub mod registry;
pub mod search_paths;
pub mod shell;
