//! 本地路由辅助模块（HTTP 客户端、模型映射、上游防回环、用量核算与协议适配器）。

pub mod error;
pub mod http_client;
pub mod model_mapper;
pub mod provider_router;
pub mod providers;
pub(crate) mod switch_lock;
pub(crate) mod types;
pub(crate) mod upstream_guard;
pub mod usage;

pub use error::ProxyError;
