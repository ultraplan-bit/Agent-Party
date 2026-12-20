//! Shared CLI discovery, environment and process execution. No IPC dependencies.

pub(crate) mod discovery;
pub(crate) mod environment;
pub(crate) mod local_version;
pub(crate) mod managed_child;
pub(crate) mod output;
pub(crate) mod process;
pub(crate) mod registry;
pub(crate) mod search_paths;
pub(crate) mod shell;
