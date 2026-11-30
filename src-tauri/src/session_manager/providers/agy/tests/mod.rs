use super::database::{
    has_nonempty_wal, is_non_main_trajectory, open_db, open_db_immutable, trajectory_cache_key,
    wal_sibling_path, TRAJECTORY_CACHE,
};
use super::deletion::jetbox_without;
use super::discovery::{
    collect_t3_code_homes, scan_root, scan_roots, session_sources_for, ResumeMode, SessionSource,
};
use super::*;
use crate::session_manager::content::{resolve_content_ref, SourceLocation, ValidatedSource};
use crate::session_manager::model::{
    ContentRef, EventKind, ImageRef, ImageSource, SessionBlock, ToolKind, ToolStatus,
};
use crate::session_manager::providers::blocks;
use crate::session_manager::{SessionMessage, SessionMeta};
use crate::sync_utils::MutexExt;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

type CallTuple<'a> = (
    &'a str,
    ToolKind,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    Option<(u32, u32)>,
);

struct AgyFixture {
    _home: tempfile::TempDir,
    app: PathBuf,
}

impl AgyFixture {
    fn new(dir_name: &str, ids: &[&str]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join(dir_name);
        for sub in ["conversations", "annotations", "presence"] {
            fs::create_dir_all(app.join(sub)).unwrap();
        }
        let db = rusqlite::Connection::open(app.join("conversation_summaries.db")).unwrap();
        db.execute_batch(
                "CREATE TABLE conversation_summaries(conversation_id TEXT PRIMARY KEY, title TEXT);
                 CREATE VIRTUAL TABLE conversations_fts USING fts5(conversation_id UNINDEXED, title);
                 CREATE TABLE conversation_parents(conversation_id TEXT PRIMARY KEY, parent_id TEXT NOT NULL) WITHOUT ROWID;",
            )
            .unwrap();
        let mut jetbox = Vec::new();
        for id in ids {
            let logs = app.join("brain").join(id).join(".system_generated/logs");
            fs::create_dir_all(&logs).unwrap();
            fs::write(logs.join("transcript_full.jsonl"), "{}\n").unwrap();
            fs::write(app.join("conversations").join(format!("{id}.db")), "db").unwrap();
            fs::write(app.join("annotations").join(format!("{id}.pbtxt")), "title").unwrap();
            fs::write(app.join("presence").join(format!("{id}.lock")), "").unwrap();
            db.execute("INSERT INTO conversation_summaries VALUES (?1, 't')", [id])
                .unwrap();
            db.execute("INSERT INTO conversations_fts VALUES (?1, 't')", [id])
                .unwrap();
            jetbox.extend(jetbox_entry(id, b"summary"));
        }
        fs::write(app.join("jetbox_summaries_proto.pb"), jetbox).unwrap();
        Self { _home: home, app }
    }

    fn delete(&self, id: &str) -> Result<bool, String> {
        let root = self.app.join("brain").canonicalize().unwrap();
        let path = root
            .join(id)
            .join(".system_generated/logs/transcript_full.jsonl");
        delete_session(&root, &path.canonicalize().unwrap(), id)
    }

    fn rows(&self, table: &str, id: &str) -> i64 {
        rusqlite::Connection::open(self.app.join("conversation_summaries.db"))
            .unwrap()
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE conversation_id = ?1"),
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn traces(&self, id: &str) -> Vec<PathBuf> {
        [
            self.app.join("brain").join(id),
            self.app.join("conversations").join(format!("{id}.db")),
            self.app.join("annotations").join(format!("{id}.pbtxt")),
            self.app.join("presence").join(format!("{id}.lock")),
        ]
        .into_iter()
        .filter(|path| path.exists())
        .collect()
    }

    fn jetbox(&self) -> Vec<u8> {
        fs::read(self.app.join("jetbox_summaries_proto.pb")).unwrap()
    }
}

fn write_jsonl(path: &Path, lines: &[Value]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let raw: String = lines.iter().map(|v| format!("{v}\n")).collect();
    fs::write(path, raw).unwrap();
}

fn validated_source(file: &Path, root: &Path) -> ValidatedSource {
    ValidatedSource {
        provider_id: "agy".into(),
        raw: file.to_string_lossy().into_owned(),
        location: SourceLocation::Path {
            path: file.canonicalize().unwrap(),
            root: root.canonicalize().unwrap(),
        },
    }
}

fn call_tuple(block: &SessionBlock) -> CallTuple<'_> {
    match block {
        SessionBlock::ToolCall {
            id,
            kind,
            title,
            detail,
            server,
            diff,
            ..
        } => (
            id.as_str(),
            *kind,
            title.as_str(),
            detail.as_deref(),
            server.as_deref(),
            diff.as_ref().map(|d| (d.added, d.removed)),
        ),
        other => panic!("expected ToolCall, got {other:?}"),
    }
}

fn result_tuple(
    msg: &SessionMessage,
) -> (&str, ToolStatus, bool, &str, Option<&ContentRef>, usize) {
    match &msg.blocks[0] {
        SessionBlock::ToolResult {
            call_id,
            status,
            truncated,
            preview,
            full,
            images,
            ..
        } => (
            call_id.as_str(),
            *status,
            *truncated,
            preview.as_str(),
            full.as_ref(),
            images.len(),
        ),
        other => panic!("expected ToolResult, got {other:?}"),
    }
}

fn len_field(field: u8, payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() < 128);
    let mut out = vec![(field << 3) | 2, payload.len() as u8];
    out.extend_from_slice(payload);
    out
}

fn jetbox_entry(id: &str, summary: &[u8]) -> Vec<u8> {
    len_field(
        1,
        &[len_field(1, id.as_bytes()), len_field(2, summary)].concat(),
    )
}

mod acp;
mod cache;
mod database;
mod deletion;
mod discovery;
mod tool_blocks;
mod tool_results;
mod transcript;
