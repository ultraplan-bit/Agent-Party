//! Codex 会话：发现与元数据、标题索引，以及按序解析 rollout 内容。

mod parser;
mod prompt_text;
mod scan;
mod titles;

pub use parser::load_messages;
pub(crate) use scan::scan_sessions_with_status;
pub use scan::{delete_session, scan_sessions, session_roots};

const PROVIDER_ID: &str = "codex";

#[cfg(test)]
mod tests;
