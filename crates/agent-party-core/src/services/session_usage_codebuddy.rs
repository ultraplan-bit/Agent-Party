//! Import WorkBuddy Code session usage from its isolated project logs.

use crate::database::Database;
use crate::error::AppError;
use crate::services::session_usage::SessionSyncResult;
use crate::services::session_usage_workbuddy::{sync_projects_for, UsageSource};
use crate::session_manager::providers::codebuddy;

const CODEBUDDY: UsageSource = UsageSource {
    app: "codebuddy",
    display_name: "WorkBuddy Code",
    data_source: "codebuddy_session",
    provider_id: "_codebuddy_session",
    cursor_prefix: "codebuddy:v1:",
};

pub fn sync_codebuddy_usage(db: &Database) -> Result<SessionSyncResult, AppError> {
    sync_projects_for(db, &codebuddy::projects_dir(), &CODEBUDDY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn imports_parent_and_subagent_usage_with_codebuddy_identity() {
        let projects = tempfile::tempdir().unwrap();
        let project = projects.path().join("Users-me-project");
        let subagents = project.join("parent-id").join("subagents");
        fs::create_dir_all(&subagents).unwrap();
        fs::write(
            project.join("parent-id.jsonl"),
            concat!(r#"{"id":"req-parent","timestamp":1792764379226,"type":"message","role":"assistant","sessionId":"parent-id","providerData":{"model":"model-a","rawUsage":{"prompt_tokens":120,"prompt_cache_hit_tokens":20,"completion_tokens":4}}}"#, "\n"),
        )
        .unwrap();
        fs::write(
            subagents.join("agent-test.jsonl"),
            concat!(r#"{"id":"req-child","timestamp":1792764379227,"type":"function_call","name":"Read","sessionId":"child-id","providerData":{"model":"model-a","rawUsage":{"prompt_tokens":100,"prompt_cache_hit_tokens":20,"completion_tokens":5}}}"#, "\n"),
        )
        .unwrap();

        let db = Database::memory().unwrap();
        let result = sync_projects_for(&db, projects.path(), &CODEBUDDY).unwrap();
        assert_eq!(result.imported, 2);
        assert_eq!(
            sync_projects_for(&db, projects.path(), &CODEBUDDY)
                .unwrap()
                .imported,
            0
        );

        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT request_id, provider_id, app_type, session_id, data_source, input_tokens, cache_read_tokens FROM proxy_request_logs WHERE app_type = 'codebuddy' ORDER BY request_id")
            .unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            (
                "codebuddy:parent-id:req-child".into(),
                "_codebuddy_session".into(),
                "codebuddy".into(),
                "parent-id".into(),
                "codebuddy_session".into(),
                80,
                20
            )
        );
        assert_eq!(rows[1].0, "codebuddy:parent-id:req-parent");
    }
}
