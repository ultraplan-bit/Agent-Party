use super::apply::plan_toggles;
use super::*;
use crate::store::AppState;
use std::collections::BTreeMap;

fn memory_state() -> AppState {
    AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ))
}

fn two_agent_profile(state: &AppState, id: &str) -> (Profile, ProfilePayload) {
    let mut payload = ProfilePayload::default();
    payload.skills.claude = Some(vec![]);
    payload.prompts.claude = Some(NO_ACTIVE_PROMPT.into());
    payload.mcp.codex = Some(vec![]);
    payload.prompts.codex = Some(NO_ACTIVE_PROMPT.into());
    payload.providers.claude = Some("provider-a".into());
    payload.models.claude = Some("claude-model".into());
    payload.native_config.claude = Some("{}".into());
    payload.mcp.claude = Some(vec!["mcp-a".into()]);
    payload
        .resource_names
        .claude
        .mcp
        .insert("mcp-a".into(), "MCP A".into());
    payload
        .project_aliases
        .claude
        .mcp
        .insert("mcp-a".into(), "native-a".into());
    payload.models.codex = Some("codex-model".into());
    payload.skills.codex = Some(vec!["skill-b".into()]);
    let profile = Profile {
        id: id.to_string(),
        target: crate::database::ProfileTarget::Global,
        name: "Source".to_string(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: Some(2),
        created_at: Some(1),
        updated_at: Some(2),
    };
    state.db.save_profile(&profile).unwrap();
    (profile, payload)
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

mod apply;
mod configuration;
mod lifecycle;
mod payload;
