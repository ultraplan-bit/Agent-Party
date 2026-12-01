//! Session FTS storage, transactional source replacement and query aggregation.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{params, Connection, OptionalExtension};

use super::super::cache::Fingerprint;
use super::text::make_highlighted_snippet;
use super::{ContentHit, ContentSnippet};

/// 索引格式版本；表结构或收录规则变了就加一，旧索引整体重建
pub(super) const INDEX_VERSION: i64 = 3;
/// rowid 里留给消息序号的位数（单个会话最多 1600 万条消息，超出部分不收）
pub(super) const ROW_SHIFT: u32 = 24;
/// 一次查询最多取的命中行数（按会话聚合前）
pub(super) const MAX_HIT_ROWS: i64 = 20_000;
/// 每个会话最多给几条摘录
pub(super) const MAX_SNIPPETS_PER_SESSION: usize = 3;
/// trigram 能用上索引的最短查询（字符数）
const MIN_MATCH_CHARS: usize = 3;

/// 存进索引的指纹：mtime（纳秒，取不到为 None）+ 长度
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredFingerprint {
    pub modified_ns: Option<i64>,
    pub len: i64,
}

impl From<Fingerprint> for StoredFingerprint {
    fn from(fp: Fingerprint) -> Self {
        Self {
            modified_ns: fp
                .modified
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos().min(i64::MAX as u128) as i64),
            len: fp.len.min(i64::MAX as u64) as i64,
        }
    }
}

/// FTS5 短语查询：整段查询按子串匹配
fn match_expression(query: &str) -> String {
    format!("\"{}\"", query.replace('"', "\"\""))
}

pub struct SessionIndex {
    pub(super) conn: Connection,
}

impl SessionIndex {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    pub(super) fn init(conn: Connection) -> rusqlite::Result<Self> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version != INDEX_VERSION {
            conn.execute_batch(
                "DROP TABLE IF EXISTS message_text;
                 DROP TABLE IF EXISTS indexed_sources;",
            )?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS indexed_sources (
                 id INTEGER PRIMARY KEY,
                 provider_id TEXT NOT NULL,
                 source_path TEXT NOT NULL,
                 modified_ns INTEGER,
                 len INTEGER NOT NULL,
                 UNIQUE (provider_id, source_path)
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS message_text
                 USING fts5(text UNINDEXED, normalized, tokenize = 'trigram case_sensitive 1');",
        )?;
        conn.pragma_update(None, "user_version", INDEX_VERSION)?;
        Ok(Self { conn })
    }

    pub fn stored_fingerprint(
        &self,
        provider_id: &str,
        source_path: &str,
    ) -> rusqlite::Result<Option<StoredFingerprint>> {
        self.conn
            .query_row(
                "SELECT modified_ns, len FROM indexed_sources
                 WHERE provider_id = ?1 AND source_path = ?2",
                params![provider_id, source_path],
                |row| {
                    Ok(StoredFingerprint {
                        modified_ns: row.get(0)?,
                        len: row.get(1)?,
                    })
                },
            )
            .optional()
    }

    /// 用新解析的正文替换一个会话的全部索引行
    pub fn replace_source(
        &mut self,
        provider_id: &str,
        source_path: &str,
        fingerprint: StoredFingerprint,
        rows: &[(usize, String)],
    ) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM indexed_sources WHERE provider_id = ?1 AND source_path = ?2",
                params![provider_id, source_path],
                |row| row.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                delete_rows(&tx, id)?;
                tx.execute(
                    "UPDATE indexed_sources SET modified_ns = ?1, len = ?2 WHERE id = ?3",
                    params![fingerprint.modified_ns, fingerprint.len, id],
                )?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO indexed_sources (provider_id, source_path, modified_ns, len)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        provider_id,
                        source_path,
                        fingerprint.modified_ns,
                        fingerprint.len
                    ],
                )?;
                tx.last_insert_rowid()
            }
        };
        {
            let mut insert = tx.prepare(
                "INSERT INTO message_text (rowid, text, normalized) VALUES (?1, ?2, ?3)",
            )?;
            for (index, text) in rows {
                insert.execute(params![
                    (id << ROW_SHIFT) + *index as i64,
                    text,
                    text.to_lowercase()
                ])?;
            }
        }
        tx.commit()
    }

    /// 合并 FTS 段并 VACUUM（会持锁数秒，只在大批量重建后调用）
    pub fn compact(&self) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO message_text (message_text) VALUES ('optimize')",
            [],
        )?;
        self.conn.execute_batch("VACUUM;")?;
        self.checkpoint()
    }

    /// 把 WAL 写回主库并截断，免得 `-wal` 文件留在磁盘上占空间
    pub fn checkpoint(&self) -> rusqlite::Result<()> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    pub fn remove_source(&mut self, provider_id: &str, source_path: &str) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM indexed_sources WHERE provider_id = ?1 AND source_path = ?2",
                params![provider_id, source_path],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            delete_rows(&tx, id)?;
            tx.execute("DELETE FROM indexed_sources WHERE id = ?1", params![id])?;
        }
        tx.commit()
    }

    /// 删掉已经不在会话列表里的源（会话在外部被删、移走）；扫描不完整的提供商保留旧正文和指纹。
    pub fn retain_sources(
        &mut self,
        keep: &HashSet<(String, String)>,
        complete_providers: &HashSet<String>,
    ) -> rusqlite::Result<()> {
        let stale: Vec<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT provider_id, source_path FROM indexed_sources")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.filter_map(Result::ok)
                .filter(|key| complete_providers.contains(&key.0) && !keep.contains(key))
                .collect()
        };
        for (provider_id, source_path) in stale {
            self.remove_source(&provider_id, &source_path)?;
        }
        Ok(())
    }

    /// 按会话聚合的正文命中。`providers` 为 None 时不按应用过滤。
    pub fn search(
        &self,
        query: &str,
        providers: Option<&HashSet<String>>,
        limit: usize,
    ) -> rusqlite::Result<Vec<ContentHit>> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let sources: HashMap<i64, (String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, provider_id, source_path FROM indexed_sources")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        // 应用过滤要在截断（MAX_HIT_ROWS）之前生效，否则其他应用的大量命中会把选中应用挤掉
        let allowed: Option<Vec<i64>> = providers.map(|set| {
            sources
                .iter()
                .filter(|(_, (provider_id, _))| set.contains(provider_id))
                .map(|(id, _)| *id)
                .collect()
        });
        if allowed.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Vec::new());
        }
        // 传给 SQL 的源 id 列表（JSON 数组）；None 表示不过滤
        let allowed_json = allowed
            .as_ref()
            .map(|ids| serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()));
        let source_filter =
            format!("(?3 IS NULL OR (rowid >> {ROW_SHIFT}) IN (SELECT value FROM json_each(?3)))");

        let normalized = query.to_lowercase();
        let rowids: Vec<i64> = if normalized.chars().count() >= MIN_MATCH_CHARS {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT rowid FROM message_text WHERE message_text MATCH ?1 AND {source_filter}
                 ORDER BY rank LIMIT ?2"
            ))?;
            let rows = stmt.query_map(
                params![match_expression(&normalized), MAX_HIT_ROWS, allowed_json],
                |row| row.get(0),
            )?;
            rows.collect::<rusqlite::Result<_>>()?
        } else {
            // 短词在已规范化的正文上精确匹配；不经过 LIKE 的 ASCII 折叠或通配符。
            // 在 LIMIT 前完成匹配与应用过滤，错误候选不会消耗命中预算。
            let mut stmt = self.conn.prepare(&format!(
                "SELECT rowid FROM message_text WHERE instr(normalized, ?1) > 0 AND {source_filter}
                 ORDER BY rowid DESC LIMIT ?2"
            ))?;
            let rows = stmt.query_map(params![normalized, MAX_HIT_ROWS, allowed_json], |row| {
                row.get(0)
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if rowids.is_empty() {
            return Ok(Vec::new());
        }

        // 按会话聚合：保留最先出现（最相关）的几行，累计命中条数
        let mut order: Vec<i64> = Vec::new();
        let mut best: HashMap<i64, (Vec<i64>, usize)> = HashMap::new();
        for rowid in rowids {
            let source_id = rowid >> ROW_SHIFT;
            if !sources.contains_key(&source_id) {
                continue;
            }
            let (top, count) = best.entry(source_id).or_insert_with(|| {
                order.push(source_id);
                (Vec::new(), 0)
            });
            *count += 1;
            if top.len() < MAX_SNIPPETS_PER_SESSION {
                top.push(rowid);
            }
        }

        let mut text_stmt = self
            .conn
            .prepare("SELECT text FROM message_text WHERE rowid = ?1")?;
        let mut hits = Vec::new();
        for source_id in order.into_iter().take(limit) {
            let (top, match_count) = &best[&source_id];
            let (provider_id, source_path) = &sources[&source_id];
            let snippets = top
                .iter()
                .map(|&rowid| {
                    let text: String = text_stmt.query_row(params![rowid], |row| row.get(0))?;
                    let (text, highlights) = make_highlighted_snippet(&text, query);
                    Ok(ContentSnippet {
                        message_index: (rowid & ((1 << ROW_SHIFT) - 1)) as usize,
                        text,
                        highlights,
                    })
                })
                .collect::<rusqlite::Result<_>>()?;
            hits.push(ContentHit {
                provider_id: provider_id.clone(),
                source_path: source_path.clone(),
                snippets,
                match_count: *match_count,
            });
        }
        Ok(hits)
    }
}

fn delete_rows(conn: &Connection, source_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM message_text WHERE rowid >= ?1 AND rowid < ?2",
        params![source_id << ROW_SHIFT, (source_id + 1) << ROW_SHIFT],
    )?;
    Ok(())
}
