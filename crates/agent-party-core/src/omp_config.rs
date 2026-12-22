//! Oh My Pi (`omp`, can1357/oh-my-pi) owns its defaults and login. Agent Party manages only the
//! explicit `providers` entries in `models.yml` and the MCP servers in `mcp.json`, and reads
//! `config.yml` for the default model.
//!
//! The agent dir is `~/.omp/agent`, or `~/.omp/profiles/<name>/agent` for a named profile.
//! models.yml is edited as text: bytes outside the one entry Agent Party writes are never touched,
//! and a document it can't edit safely (anchors, tags, flow style) is refused, not rewritten.

use crate::error::AppError;
use std::path::PathBuf;
use std::sync::Mutex;

mod credentials;
mod file_transaction;
mod mcp;
mod paths;
mod providers;
mod validation;
mod yaml_edit;

pub use credentials::resolve_usage_api_key;
pub use file_transaction::{read_bytes, write_and_commit};
pub use mcp::update_omp_mcp_document;
pub use paths::{
    get_omp_active_profile, get_omp_data_dir, get_omp_mcp_path, get_omp_models_path,
    get_omp_native_agent_dir, get_omp_settings_path,
};
pub use providers::{
    change_and_commit, get_providers, provider_base_url, read_default_provider_id,
};
pub use validation::validate_provider;
pub use yaml_edit::has_yaml_reference_tokens;

pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
static MODELS_LOCK: Mutex<()> = Mutex::new(());
static MCP_LOCK: Mutex<()> = Mutex::new(());
#[cfg(any(test, feature = "test-hooks"))]
static TEST_AGENT_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn get_omp_agent_dir() -> Result<PathBuf, AppError> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(path) = TEST_AGENT_DIR
        .lock()
        .expect("lock Oh My Pi test directory")
        .clone()
    {
        return Ok(path);
    }

    if let Some(dir) = crate::settings::get_override_dir(&crate::app_config::AppType::Omp) {
        return Ok(dir);
    }

    get_omp_native_agent_dir()
}

#[derive(Clone, Copy)]
pub enum Change {
    Insert,
    ReplaceIfPresent,
    Remove,
}

#[cfg(any(test, feature = "test-hooks"))]
pub mod test_support {
    use std::path::PathBuf;

    pub struct TestAgentDir {
        _dir: Option<tempfile::TempDir>,
        previous: Option<PathBuf>,
    }

    impl Default for TestAgentDir {
        fn default() -> Self {
            Self::new()
        }
    }

    impl TestAgentDir {
        pub fn new() -> Self {
            let dir = tempfile::tempdir().expect("create Oh My Pi test directory");
            let agent_dir = dir.path().join("agent");
            std::fs::create_dir_all(&agent_dir).expect("create Oh My Pi agent directory");
            Self::set(agent_dir, Some(dir))
        }

        fn set(agent_dir: PathBuf, dir: Option<tempfile::TempDir>) -> Self {
            let previous = super::TEST_AGENT_DIR
                .lock()
                .expect("lock Oh My Pi test directory")
                .replace(agent_dir);
            Self {
                _dir: dir,
                previous,
            }
        }
    }

    impl Drop for TestAgentDir {
        fn drop(&mut self) {
            *super::TEST_AGENT_DIR
                .lock()
                .expect("lock Oh My Pi test directory") = self.previous.take();
        }
    }
}

#[cfg(test)]
mod tests;
