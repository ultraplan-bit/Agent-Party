//! Managed CPA routing and aggregation kernel, with native-file transactions
//! owned by Agent Party and accounting archived to its existing database.

pub mod config;
pub mod gateway;
pub mod install;
pub mod kernel;
pub mod oauth;
pub mod policy;
pub(super) mod private_dir;
pub mod resident;
pub mod runtime;
pub(crate) mod spool;
pub mod universal;
pub(crate) mod usage;

pub const CORE_VERSION: &str = "8.1.29";

#[cfg(test)]
mod native_tests;
