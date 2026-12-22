//! Read Antigravity's exported transcripts without changing its conversation store.
//! Only `delete_session` writes that store, preserving agy's own picker deletion sequence.

mod database;
mod deletion;
mod discovery;
mod message_text;
mod tool_calls;
mod transcript;

pub use deletion::delete_session;
pub(crate) use discovery::transcript_files;
#[cfg(test)]
pub(crate) use discovery::transcript_files_in_roots;
pub use discovery::{scan_sessions, session_roots};
pub(crate) use message_text::model_from_settings_change;
pub use transcript::load_messages;
pub(crate) use transcript::{records, timestamp};

#[cfg(test)]
mod tests;
