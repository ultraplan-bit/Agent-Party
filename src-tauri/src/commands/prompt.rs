use crate::error::AppError;
use indexmap::IndexMap;
use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::commands::skill::SkillServiceState;
use crate::prompt::{Prompt, PromptRepo};
use crate::services::pi_prompt_files::{
    PiPromptFileKind, PiPromptFileService, PiPromptFileSnapshot, PiPromptTemplate,
    PiPromptTemplateService,
};
use crate::services::prompt::{PromptService, PromptTargetSnapshot};
use crate::services::prompt_import::{
    PromptBatchImportItem, PromptBatchImportResult, PromptImportConflictStrategy,
    PromptImportScanResult, PromptImportService,
};
use crate::services::prompt_runtime::{
    AgentPromptTakeoverConfig, AgentPromptTakeoverStatus, PromptRuntimeService,
};
use crate::store::AppState;

#[tauri::command]
pub async fn get_prompts(state: State<'_, AppState>) -> Result<IndexMap<String, Prompt>, AppError> {
    PromptService::get_prompts(&state)
}

#[tauri::command]
pub async fn upsert_prompt(
    id: String,
    prompt: Prompt,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    PromptService::upsert_prompt(&state, &id, prompt)
}

#[tauri::command]
pub async fn delete_prompt(id: String, state: State<'_, AppState>) -> Result<(), AppError> {
    PromptService::delete_prompt(&state, &id)
}

#[tauri::command]
pub async fn apply_prompt(
    app: String,
    id: String,
    expected_revision: String,
    expected_content: String,
    state: State<'_, AppState>,
) -> Result<PromptTargetSnapshot, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::apply_prompt(&state, app_type, &id, &expected_revision, &expected_content)
}

#[tauri::command]
pub async fn get_prompt_target(
    app: String,
    state: State<'_, AppState>,
) -> Result<PromptTargetSnapshot, AppError> {
    PromptService::get_target(&state, AppType::from_str(&app)?)
}

#[tauri::command]
pub async fn remove_prompt_application(
    app: String,
    expected_revision: String,
    state: State<'_, AppState>,
) -> Result<PromptTargetSnapshot, AppError> {
    PromptService::remove_prompt_application(&state, AppType::from_str(&app)?, &expected_revision)
}

#[tauri::command]
pub async fn import_prompt_from_file(
    app: String,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::import_from_file(&state, app_type)
}

#[tauri::command]
pub async fn get_pi_prompt_file(kind: PiPromptFileKind) -> Result<PiPromptFileSnapshot, String> {
    PiPromptFileService::read(kind).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn replace_pi_prompt_file(
    kind: PiPromptFileKind,
    #[allow(non_snake_case)] expectedRevision: String,
    content: String,
) -> Result<PiPromptFileSnapshot, String> {
    PiPromptFileService::replace(kind, &expectedRevision, &content)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_pi_prompt_file(
    kind: PiPromptFileKind,
    #[allow(non_snake_case)] expectedRevision: String,
) -> Result<bool, String> {
    PiPromptFileService::delete(kind, &expectedRevision).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn list_pi_prompt_templates() -> Result<Vec<PiPromptTemplate>, String> {
    PiPromptTemplateService::list().map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn upsert_pi_prompt_template(
    slug: String,
    #[allow(non_snake_case)] originalSlug: Option<String>,
    #[allow(non_snake_case)] expectedRevision: String,
    content: String,
) -> Result<PiPromptTemplate, String> {
    PiPromptTemplateService::upsert(&slug, originalSlug.as_deref(), &expectedRevision, &content)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_pi_prompt_template(
    slug: String,
    #[allow(non_snake_case)] expectedRevision: String,
) -> Result<bool, String> {
    PiPromptTemplateService::delete(&slug, &expectedRevision).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_prompt_repos(state: State<'_, AppState>) -> Result<Vec<PromptRepo>, AppError> {
    PromptImportService::list_repos(&state)
}

#[tauri::command]
pub async fn add_prompt_repo(
    spec: String,
    branch: Option<String>,
    subpath: Option<String>,
    mirror_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<PromptRepo, AppError> {
    PromptImportService::add_repo(
        &state,
        &spec,
        branch.as_deref(),
        subpath.as_deref(),
        mirror_url.as_deref(),
    )
}

#[tauri::command]
pub async fn remove_prompt_repo(id: String, state: State<'_, AppState>) -> Result<(), AppError> {
    PromptImportService::remove_repo(&state, &id)
}

#[tauri::command]
pub async fn toggle_prompt_repo(
    id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    PromptImportService::toggle_repo(&state, &id, enabled)
}

#[tauri::command]
pub async fn scan_prompt_repo(
    spec: String,
    branch: Option<String>,
    subpath: Option<String>,
    mirror_url: Option<String>,
    state: State<'_, AppState>,
    skill_service: State<'_, SkillServiceState>,
) -> Result<PromptImportScanResult, AppError> {
    let token = if mirror_url
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        None
    } else {
        skill_service.0.github_token().await.ok().flatten()
    };
    PromptImportService::scan_github_repo(
        &state,
        &spec,
        branch.as_deref(),
        subpath.as_deref(),
        mirror_url.as_deref(),
        token,
    )
    .await
}

#[tauri::command]
pub async fn scan_prompt_directory(
    path: String,
    state: State<'_, AppState>,
) -> Result<PromptImportScanResult, AppError> {
    let app_state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        PromptImportService::scan_local_directory(&app_state, &path)
    })
    .await
    .map_err(|e| AppError::Message(format!("Directory scan task failed: {e}")))?
}

#[tauri::command]
pub async fn import_prompts_batch(
    items: Vec<PromptBatchImportItem>,
    strategy: PromptImportConflictStrategy,
    state: State<'_, AppState>,
) -> Result<PromptBatchImportResult, AppError> {
    PromptImportService::import_batch(&state, items, strategy)
}

#[tauri::command]
pub async fn get_prompt_takeover_status(
    app: String,
    state: State<'_, AppState>,
) -> Result<AgentPromptTakeoverStatus, AppError> {
    PromptRuntimeService::get_status(&state, AppType::from_str(&app)?)
}

#[tauri::command]
pub async fn update_prompt_takeover(
    app: String,
    config: AgentPromptTakeoverConfig,
    state: State<'_, AppState>,
) -> Result<AgentPromptTakeoverStatus, AppError> {
    PromptRuntimeService::update_config(&state, AppType::from_str(&app)?, config)
}

#[tauri::command]
pub async fn reapply_prompt_takeover(
    app: String,
    state: State<'_, AppState>,
) -> Result<AgentPromptTakeoverStatus, AppError> {
    PromptRuntimeService::reapply(&state, AppType::from_str(&app)?)
}
