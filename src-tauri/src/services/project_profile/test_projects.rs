//! Shared project bindings for deployment tests.

use super::{ConflictResolution, ProjectDeployResult, ProjectProfileService};
use crate::error::AppError;
use crate::services::profile::ProfileScope;
use crate::store::AppState;
use std::path::Path;

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static DEFAULT: RefCell<Option<String>> = const { RefCell::new(None) };
    static BOUND: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Project used by Profiles without their own binding.
pub(crate) fn use_project(root: &Path) {
    DEFAULT.with(|default| *default.borrow_mut() = Some(root.to_string_lossy().into_owned()));
}

pub(crate) fn bind(profile_id: &str, root: &Path) {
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

pub(crate) fn deploy(
    state: &AppState,
    profile_id: &str,
    scope: ProfileScope,
    resolution: Option<ConflictResolution>,
) -> Result<ProjectDeployResult, AppError> {
    let path = root_of(profile_id);
    crate::services::profile::ProfileService::add_project(state, &path)?;
    // These fixtures exercise file deployment independently of API setup.
    // The connection prompt is covered through the public default entry below.
    ProjectProfileService::deploy_with_connection_choice(
        state, profile_id, scope, &path, resolution, true,
    )
}

/// Agents whose project deployment is this exact Profile revision.
pub(crate) fn deployed_scopes(profile: &crate::database::Profile) -> Vec<ProfileScope> {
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
