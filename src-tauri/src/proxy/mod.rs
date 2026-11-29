//! 代理服务器模块
//!
//! 提供本地HTTP代理服务，支持多Provider故障转移和请求透传

mod browser_guard;
mod codex_models_passthrough;
pub(crate) mod connection;
pub(crate) mod content_encoding;
pub mod error;
pub(crate) mod handlers;
pub mod http_client;
pub mod log_codes;
pub(crate) mod loopback_probe;
pub mod model_mapper;
pub mod privacy_filter;
pub mod provider_router;
pub mod providers;
pub(crate) mod server;
pub(crate) mod switch_lock;
pub(crate) mod types;
pub(crate) mod upstream_guard;
pub mod usage;

pub use error::ProxyError;
