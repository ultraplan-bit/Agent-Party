//! Shared project bindings for deployment tests.

use super::{ConflictResolution, ProjectDeployResult, ProjectProfileService};
use crate::error::AppError;
use crate::services::profile::ProfileScope;
use crate::store::AppState;
use std::path::Path;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;

struct TemporaryCodexTrust {
    path: std::path::PathBuf,
    original: Option<Vec<u8>>,
}

impl TemporaryCodexTrust {
    fn new(root: &Path) -> Self {
        let root = root.canonicalize().expect("test project canonicalizes");
        let path = crate::codex_config::get_codex_config_path();
        let original = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => panic!("read test Codex config: {error}"),
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create test Codex config directory");
        }
        let mut document = match &original {
            Some(bytes) => std::str::from_utf8(bytes)
                .expect("test Codex config is UTF-8")
                .parse::<toml_edit::DocumentMut>()
                .expect("test Codex config parses"),
            None => toml_edit::DocumentMut::new(),
        };
        let key = super::codex_trust::project_key(&root);
        document["projects"][key]["trust_level"] = toml_edit::value("trusted");
        fs::write(&path, document.to_string()).expect("write test Codex trust entry");
        Self { path, original }
    }
}

impl Drop for TemporaryCodexTrust {
    fn drop(&mut self) {
        match &self.original {
            Some(bytes) => fs::write(&self.path, bytes).expect("restore test Codex config"),
            None => {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

thread_local! {
    static DEFAULT: RefCell<Option<String>> = const { RefCell::new(None) };
    static BOUND: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Project used by Profiles without their own binding.
pub fn use_project(root: &Path) {
    DEFAULT.with(|default| *default.borrow_mut() = Some(root.to_string_lossy().into_owned()));
}

pub fn bind(profile_id: &str, root: &Path) {
    BOUND.with(|bound| {
        bound
            .borrow_mut()
            .insert(profile_id.to_string(), root.to_string_lossy().into_owned())
    });
}

fn root_of(profile_id: &str) -> String {
    BOUND
        .with(|bound| bound.borrow().get(profile_id).cloned())
        .or_else(|| DEFAULT.with(|default| default.borrow().clone()))
        .expect("test Profile has a project")
}

pub fn deploy(
    state: &AppState,
    profile_id: &str,
    scope: ProfileScope,
    resolution: Option<ConflictResolution>,
) -> Result<ProjectDeployResult, AppError> {
    let path = root_of(profile_id);
    crate::services::profile::ProfileService::add_project(state, &path)?;
    let _codex_trust =
        (scope == ProfileScope::Codex).then(|| TemporaryCodexTrust::new(Path::new(&path)));
    // These fixtures exercise file deployment independently of API setup.
    // The connection prompt is covered through the public default entry below.
    ProjectProfileService::deploy_with_connection_choice(
        state, profile_id, scope, &path, resolution, true,
    )
}

/// Agents whose project deployment is this exact Profile revision.
pub fn deployed_scopes(profile: &crate::database::Profile) -> Vec<ProfileScope> {
    let status = ProjectProfileService::project_status_with(&root_of(&profile.id), |id| {
        (id == profile.id).then(|| profile.payload.clone())
    });
    [ProfileScope::Claude, ProfileScope::Codex]
        .into_iter()
        .filter(|scope| {
            status
                .deployed
                .get(scope.as_str())
                .is_some_and(|deployed| deployed.profile_id == profile.id && !deployed.stale)
        })
        .collect()
}
