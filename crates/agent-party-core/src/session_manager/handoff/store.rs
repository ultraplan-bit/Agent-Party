//! 逻辑任务链与跨 Agent 交接记录存储（独立 WAL SQLite：`~/.agent-party/session-handoffs.db`）。
//!
//! 独立数据库的好处：
//! 1. 不触发主配置库 `agent-party.db` 的 SCHEMA_VERSION 变更；
//! 2. WAL 模式天然支持桌面端、未来 `ap` CLI 和移动端远控并发读写；
//! 3. 完全不改写任何 Agent 的原生会话文件。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::OmittedRange;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HandoffRecord {
    pub id: String,
    pub thread_id: String,
    pub source_provider: String,
    pub source_session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_last_turn_index: Option<u32>,
    pub target_provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<String>,
    pub budget_preset: String,
    pub estimated_tokens: usize,
    pub payload_bytes: usize,
    pub omitted_turns: Vec<OmittedRange>,
    pub delivery_mode: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionLineage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<HandoffRecord>,
    pub handed_off_to: Vec<HandoffRecord>,
    /// 该逻辑任务链上的完整有序交接轨迹（按时间升序）
    #[serde(default)]
    pub thread_hops: Vec<HandoffRecord>,
}

/// 切回同一任务链中原先参与过的 Agent 会话时的增量同步信息（Paseo Ferry 机制）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchBackCandidate {
    pub thread_id: String,
    pub prior_session_id: String,
    /// 从当前源会话的第几轮（1-indexed）开始属于目标 Agent 离开期间的新内容
    pub delta_start_turn: u32,
}

pub struct NewHandoffRecord<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub source_provider: &'a str,
    pub source_session_id: &'a str,
    pub source_source_path: Option<&'a str>,
    pub source_last_turn_index: Option<u32>,
    pub target_provider: &'a str,
    pub target_session_id: Option<&'a str>,
    pub project_dir: Option<&'a str>,
    pub budget_preset: &'a str,
    pub estimated_tokens: usize,
    pub payload_bytes: usize,
    pub omitted_turns: &'a [OmittedRange],
    pub delivery_mode: &'a str,
    pub status: &'a str,
    pub error_message: Option<&'a str>,
}

pub struct HandoffStore {
    conn: Connection,
}

impl HandoffStore {
    pub fn default_path() -> PathBuf {
        crate::config::get_app_config_dir().join("session-handoffs.db")
    }

    pub fn open_default() -> Result<Self, String> {
        let path = Self::default_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create handoff store dir: {e}"))?;
        }
        Self::open(&path)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path)
            .map_err(|e| format!("Failed to open handoff store {}: {e}", path.display()))?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn =
            Connection::open_in_memory().map_err(|e| format!("Failed to open memory db: {e}"))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, String> {
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("Failed to enable WAL on handoff store: {e}"))?;
        conn.pragma_update(None, "busy_timeout", 3000)
            .map_err(|e| format!("Failed to set busy_timeout on handoff store: {e}"))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| format!("Failed to enable foreign_keys on handoff store: {e}"))?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS logical_threads (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL,
                project_dir TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS session_handoffs (
                id TEXT PRIMARY KEY NOT NULL,
                thread_id TEXT NOT NULL,
                source_provider TEXT NOT NULL,
                source_session_id TEXT NOT NULL,
                source_source_path TEXT,
                source_last_turn_index INTEGER,
                target_provider TEXT NOT NULL,
                target_session_id TEXT,
                project_dir TEXT,
                budget_preset TEXT NOT NULL,
                estimated_tokens INTEGER NOT NULL,
                payload_bytes INTEGER NOT NULL,
                omitted_turns_json TEXT NOT NULL DEFAULT '[]',
                delivery_mode TEXT NOT NULL,
                status TEXT NOT NULL,
                error_message TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (thread_id) REFERENCES logical_threads(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_handoffs_source
                ON session_handoffs (source_provider, source_session_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_handoffs_target
                ON session_handoffs (target_provider, target_session_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_handoffs_thread
                ON session_handoffs (thread_id, created_at ASC);",
        )
        .map_err(|e| format!("Failed to initialize handoff tables: {e}"))?;

        Ok(Self { conn })
    }

    /// 查找某个会话是否已经属于某条逻辑任务链（作为前序交接的目标，或已有交接的来源）。
    fn find_thread_id_for_session(
        &self,
        provider_id: &str,
        session_id: &str,
    ) -> Result<Option<String>, String> {
        let from_target: Option<String> = self
            .conn
            .query_row(
                "SELECT thread_id FROM session_handoffs
                 WHERE target_provider = ?1 AND target_session_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![provider_id, session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to query target thread_id: {e}"))?;
        if from_target.is_some() {
            return Ok(from_target);
        }

        self.conn
            .query_row(
                "SELECT thread_id FROM session_handoffs
                 WHERE source_provider = ?1 AND source_session_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![provider_id, session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to query source thread_id: {e}"))
    }

    /// 记录一次跨 Agent 交接，自动续接已有逻辑任务链或新建一条任务链。
    pub fn record_handoff(&self, input: NewHandoffRecord<'_>) -> Result<HandoffRecord, String> {
        let now = now_millis();
        let thread_id = match self
            .find_thread_id_for_session(input.source_provider, input.source_session_id)?
        {
            Some(existing) => {
                self.conn
                    .execute(
                        "UPDATE logical_threads SET updated_at = ?1 WHERE id = ?2",
                        params![now, &existing],
                    )
                    .map_err(|e| format!("Failed to touch logical_threads: {e}"))?;
                existing
            }
            None => {
                let new_id = format!("lt_{}", uuid::Uuid::new_v4().simple());
                self.conn
                    .execute(
                        "INSERT INTO logical_threads (id, title, project_dir, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![&new_id, input.title, input.project_dir, now, now],
                    )
                    .map_err(|e| format!("Failed to insert logical_thread: {e}"))?;
                new_id
            }
        };

        let omitted_json = serde_json::to_string(input.omitted_turns)
            .map_err(|e| format!("Failed to serialize omitted turns: {e}"))?;

        self.conn
            .execute(
                "INSERT INTO session_handoffs (
                    id, thread_id, source_provider, source_session_id, source_source_path,
                    source_last_turn_index, target_provider, target_session_id, project_dir,
                    budget_preset, estimated_tokens, payload_bytes, omitted_turns_json,
                    delivery_mode, status, error_message, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                params![
                    input.id,
                    &thread_id,
                    input.source_provider,
                    input.source_session_id,
                    input.source_source_path,
                    input.source_last_turn_index.map(i64::from),
                    input.target_provider,
                    input.target_session_id,
                    input.project_dir,
                    input.budget_preset,
                    input.estimated_tokens as i64,
                    input.payload_bytes as i64,
                    omitted_json,
                    input.delivery_mode,
                    input.status,
                    input.error_message,
                    now,
                ],
            )
            .map_err(|e| format!("Failed to insert session_handoff: {e}"))?;

        Ok(HandoffRecord {
            id: input.id.to_string(),
            thread_id,
            source_provider: input.source_provider.to_string(),
            source_session_id: input.source_session_id.to_string(),
            source_source_path: input.source_source_path.map(str::to_string),
            source_last_turn_index: input.source_last_turn_index,
            target_provider: input.target_provider.to_string(),
            target_session_id: input.target_session_id.map(str::to_string),
            project_dir: input.project_dir.map(str::to_string),
            budget_preset: input.budget_preset.to_string(),
            estimated_tokens: input.estimated_tokens,
            payload_bytes: input.payload_bytes,
            omitted_turns: input.omitted_turns.to_vec(),
            delivery_mode: input.delivery_mode.to_string(),
            status: input.status.to_string(),
            error_message: input.error_message.map(str::to_string),
            created_at: now,
        })
    }

    /// 查询某个会话的上游来源（`continued_from`）和下游转交目标（`handed_off_to`）。
    pub fn get_lineage(
        &self,
        provider_id: &str,
        session_id: &str,
    ) -> Result<SessionLineage, String> {
        let continued_from = self
            .conn
            .query_row(
                "SELECT id, thread_id, source_provider, source_session_id, source_source_path,
                        source_last_turn_index, target_provider, target_session_id, project_dir,
                        budget_preset, estimated_tokens, payload_bytes, omitted_turns_json,
                        delivery_mode, status, error_message, created_at
                 FROM session_handoffs
                 WHERE target_provider = ?1 AND target_session_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![provider_id, session_id],
                row_to_record,
            )
            .optional()
            .map_err(|e| format!("Failed to query continued_from: {e}"))?;

        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, thread_id, source_provider, source_session_id, source_source_path,
                        source_last_turn_index, target_provider, target_session_id, project_dir,
                        budget_preset, estimated_tokens, payload_bytes, omitted_turns_json,
                        delivery_mode, status, error_message, created_at
                 FROM session_handoffs
                 WHERE source_provider = ?1 AND source_session_id = ?2
                   AND status = 'completed'
                 ORDER BY created_at DESC LIMIT 10",
            )
            .map_err(|e| format!("Failed to prepare handed_off_to query: {e}"))?;

        let handed_off_to = stmt
            .query_map(params![provider_id, session_id], row_to_record)
            .map_err(|e| format!("Failed to query handed_off_to: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Failed to decode handed_off_to: {e}"))?;

        let thread_id = continued_from
            .as_ref()
            .map(|r| r.thread_id.clone())
            .or_else(|| handed_off_to.first().map(|r| r.thread_id.clone()));

        let thread_hops = if let Some(tid) = thread_id.as_deref() {
            self.list_thread_hops(tid)?
        } else {
            Vec::new()
        };

        Ok(SessionLineage {
            thread_id,
            continued_from,
            handed_off_to,
            thread_hops,
        })
    }

    pub fn list_thread_hops(&self, thread_id: &str) -> Result<Vec<HandoffRecord>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, thread_id, source_provider, source_session_id, source_source_path,
                        source_last_turn_index, target_provider, target_session_id, project_dir,
                        budget_preset, estimated_tokens, payload_bytes, omitted_turns_json,
                        delivery_mode, status, error_message, created_at
                 FROM session_handoffs
                 WHERE thread_id = ?1 AND status = 'completed'
                 ORDER BY created_at ASC LIMIT 24",
            )
            .map_err(|e| format!("Failed to prepare thread_hops query: {e}"))?;

        let hops = stmt
            .query_map(params![thread_id], row_to_record)
            .map_err(|e| format!("Failed to query thread_hops: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Failed to decode thread_hops: {e}"))?;
        Ok(hops)
    }

    /// 查找目标 Agent 是否已在当前逻辑任务链中出现过，用于切回原会话增量补发（Ferry 机制）。
    pub fn find_switch_back_candidate(
        &self,
        source_provider: &str,
        source_session_id: &str,
        target_provider: &str,
    ) -> Result<Option<SwitchBackCandidate>, String> {
        if source_provider == target_provider {
            return Ok(None);
        }
        let Some(thread_id) =
            self.find_thread_id_for_session(source_provider, source_session_id)?
        else {
            return Ok(None);
        };
        let hops = self.list_thread_hops(&thread_id)?;
        if hops.is_empty() {
            return Ok(None);
        }

        // 从最近一跳往前找目标 Agent 最近一次持有的原生会话 ID
        let mut prior_session_id: Option<String> = None;
        for hop in hops.iter().rev() {
            if hop.target_provider == target_provider {
                if let Some(sid) = hop
                    .target_session_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    prior_session_id = Some(sid.to_string());
                    break;
                }
            }
            if hop.source_provider == target_provider && !hop.source_session_id.trim().is_empty() {
                prior_session_id = Some(hop.source_session_id.clone());
                break;
            }
        }
        let Some(prior_session_id) = prior_session_id else {
            return Ok(None);
        };

        // 如果当前源会话本身是通过 protocol_seed 创建的，第 1 轮是当初注入的交接上下文，
        // 真正离开期间的新增工作从第 2 轮开始；若它之前已经切回同步过，则从上次同步轮次之后开始。
        let mut delta_start_turn = 1u32;
        for hop in hops.iter().rev() {
            if hop.source_provider == source_provider
                && hop.source_session_id == source_session_id
                && hop.target_provider == target_provider
            {
                if let Some(last) = hop.source_last_turn_index {
                    delta_start_turn = delta_start_turn.max(last.saturating_add(1));
                }
                break;
            }
            if hop.target_provider == source_provider
                && hop.target_session_id.as_deref() == Some(source_session_id)
                && hop.delivery_mode == "protocol_seed"
            {
                delta_start_turn = delta_start_turn.max(2);
            }
        }

        Ok(Some(SwitchBackCandidate {
            thread_id,
            prior_session_id,
            delta_start_turn,
        }))
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<HandoffRecord> {
    let omitted_json: String = row.get(12)?;
    let omitted_turns = serde_json::from_str(&omitted_json).unwrap_or_default();
    let last_turn: Option<i64> = row.get(5)?;
    let est_tokens: i64 = row.get(10)?;
    let payload_bytes: i64 = row.get(11)?;
    Ok(HandoffRecord {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        source_provider: row.get(2)?,
        source_session_id: row.get(3)?,
        source_source_path: row.get(4)?,
        source_last_turn_index: last_turn.and_then(|v| u32::try_from(v).ok()),
        target_provider: row.get(6)?,
        target_session_id: row.get(7)?,
        project_dir: row.get(8)?,
        budget_preset: row.get(9)?,
        estimated_tokens: est_tokens.max(0) as usize,
        payload_bytes: payload_bytes.max(0) as usize,
        omitted_turns,
        delivery_mode: row.get(13)?,
        status: row.get(14)?,
        error_message: row.get(15)?,
        created_at: row.get(16)?,
    })
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_multiple_hops_under_same_logical_thread_and_queries_lineage() {
        let store = HandoffStore::open_in_memory().expect("memory store");

        let hop1 = store
            .record_handoff(NewHandoffRecord {
                id: "ho_1",
                title: "Refactor auth",
                source_provider: "claude",
                source_session_id: "claude-s1",
                source_source_path: Some("/tmp/c1.jsonl"),
                source_last_turn_index: Some(6),
                target_provider: "codex",
                target_session_id: Some("codex-t1"),
                project_dir: Some("/repo"),
                budget_preset: "standard",
                estimated_tokens: 4200,
                payload_bytes: 12600,
                omitted_turns: &[OmittedRange {
                    start_turn: 2,
                    end_turn: 4,
                    omitted_count: 3,
                }],
                delivery_mode: "protocol_seed",
                status: "completed",
                error_message: None,
            })
            .expect("record hop1");

        let hop2 = store
            .record_handoff(NewHandoffRecord {
                id: "ho_2",
                title: "Refactor auth",
                source_provider: "codex",
                source_session_id: "codex-t1",
                source_source_path: Some("/tmp/x1.jsonl"),
                source_last_turn_index: Some(3),
                target_provider: "claude",
                target_session_id: Some("claude-s2"),
                project_dir: Some("/repo"),
                budget_preset: "standard",
                estimated_tokens: 3100,
                payload_bytes: 9300,
                omitted_turns: &[],
                delivery_mode: "protocol_seed",
                status: "completed",
                error_message: None,
            })
            .expect("record hop2");

        // Second hop inherits the exact same logical thread_id!
        assert_eq!(hop1.thread_id, hop2.thread_id);

        let middle_lineage = store.get_lineage("codex", "codex-t1").expect("lineage");
        assert_eq!(
            middle_lineage
                .continued_from
                .as_ref()
                .map(|r| r.id.as_str()),
            Some("ho_1")
        );
        assert_eq!(middle_lineage.handed_off_to.len(), 1);
        assert_eq!(middle_lineage.handed_off_to[0].id, "ho_2");
        assert_eq!(middle_lineage.thread_hops.len(), 2);
        assert_eq!(
            middle_lineage.continued_from.unwrap().omitted_turns.len(),
            1
        );

        // From codex-t1 back to claude should detect claude-s1 as switch-back target!
        let sb = store
            .find_switch_back_candidate("codex", "codex-t1", "claude")
            .expect("switch back")
            .expect("should find claude prior visit");
        assert_eq!(sb.thread_id, hop1.thread_id);
        assert_eq!(sb.prior_session_id, "claude-s2");
        assert_eq!(sb.delta_start_turn, 4);
    }
}
