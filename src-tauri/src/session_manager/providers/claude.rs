//! Claude session discovery and transcript parsing.
mod blocks;
mod discovery;
mod records;
mod text;
mod transcript;
#[cfg(test)]
pub(crate) use discovery::scan_sessions_in_root;
pub(crate) use discovery::scan_sessions_with_status;
pub use discovery::{delete_session, scan_sessions};
pub use transcript::load_messages;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transcript_tests;
