//! Resident CLIProxyAPI core management, provider pool one-way sync,
//! unified management proxy client, and minimal usage queue ingestion.

pub mod api_keys;
pub mod install;
pub mod plugins;
pub(super) mod private_dir;
pub mod resident;
pub mod runtime;
pub mod sync;
pub mod updater;
pub(crate) mod usage;

pub const CORE_VERSION: &str = "8.1.29";

#[cfg(test)]
mod native_tests;
