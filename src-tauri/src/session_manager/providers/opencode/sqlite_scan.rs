use super::schema::{
    get_v2_migration_cutoff_ts_with_status, sqlite_table_exists_with_status, OpenCodeSchema,
};
use super::{get_opencode_db_path, PROVIDER_ID};
use crate::session_manager::providers::utils::{path_basename, ScanStatus};
use crate::session_manager::SessionMeta;
use rusqlite::Connection;
use std::collections::HashMap;

#[cfg(test)]
pub(super) fn scan_sessions_sqlite() -> Vec<SessionMeta> {
    scan_sessions_sqlite_with_status(&mut ScanStatus::default())
}

pub(super) fn scan_sessions_sqlite_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let db_path = get_opencode_db_path();
    if status.metadata(&db_path).is_none() {
        return Vec::new();
    }

    let conn = match Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let schema = if sqlite_table_exists_with_status(&conn, "session_v2", status)
        && sqlite_table_exists_with_status(&conn, "session_message", status)
    {
        OpenCodeSchema::V2
    } else {
        OpenCodeSchema::V1
    };
    let db_display = db_path.display().to_string();

    match schema {
        OpenCodeSchema::V1 => scan_sessions_sqlite_v1(&conn, &db_display, status),
        OpenCodeSchema::V2 => scan_sessions_sqlite_v2(&conn, &db_display, status),
    }
}

fn parse_sqlite_session_row(
    row: &rusqlite::Row<'_>,
    db_display: &str,
) -> rusqlite::Result<SessionMeta> {
    let session_id: String = row.get(0)?;
    let title: String = row.get(1)?;
    let directory: String = row.get(2)?;
    let created: i64 = row.get(3)?;
    let updated: i64 = row.get(4)?;

    let display_title = if title.trim().is_empty() {
        path_basename(&directory)
    } else {
        Some(title)
    };
    Ok(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id: session_id.clone(),
        title: display_title.clone(),
        summary: display_title,
        project_dir: if directory.is_empty() {
            None
        } else {
            Some(directory)
        },
        created_at: Some(created),
        last_active_at: Some(updated),
        source_path: Some(format!("sqlite:{db_display}:{session_id}")),
        resume_command: Some(format!("opencode -s {session_id}")),
    })
}

fn scan_sessions_sqlite_v1(
    conn: &Connection,
    db_display: &str,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    let sql = "SELECT id, COALESCE(title, ''), directory, time_created, time_updated \
               FROM session ORDER BY time_updated DESC";

    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let iter = match stmt.query_map([], |row| parse_sqlite_session_row(row, db_display)) {
        Ok(rows) => rows,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    iter.filter_map(|row| status.record(row)).collect()
}

fn scan_sessions_sqlite_v2(
    conn: &Connection,
    db_display: &str,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    let sql = "SELECT s.id, \
                      COALESCE(s.title, ''), \
                      s.directory, \
                      s.time_created, \
                      MAX(s.time_updated, COALESCE(MAX(m.time_updated), s.time_updated)) AS last_active_at \
               FROM session_v2 s \
               LEFT JOIN session_message m ON m.session_id = s.id \
               GROUP BY s.id \
               ORDER BY last_active_at DESC";

    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let iter = match stmt.query_map([], |row| parse_sqlite_session_row(row, db_display)) {
        Ok(rows) => rows,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let mut sessions: Vec<SessionMeta> = iter.filter_map(|row| status.record(row)).collect();

    // Include V1 sessions for mixed V1/V2 databases (e.g. user tested 2.x beta then continued on 1.x,
    // or migration was interrupted).
    if sqlite_table_exists_with_status(conn, "session", status) {
        let cutoff_ts = get_v2_migration_cutoff_ts_with_status(conn, status);
        let v1_sql = "SELECT id, COALESCE(title, ''), directory, time_created, time_updated \
                      FROM session \
                      WHERE time_updated > ?1 \
                      ORDER BY time_updated DESC";
        if let Some(mut v1_stmt) = status.record(conn.prepare(v1_sql)) {
            if let Some(rows) = status.record(
                v1_stmt.query_map([cutoff_ts], |row| parse_sqlite_session_row(row, db_display)),
            ) {
                let mut session_index_by_id: HashMap<String, usize> = sessions
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (s.session_id.clone(), i))
                    .collect();

                for v1_meta in rows.filter_map(|row| status.record(row)) {
                    if let Some(&idx) = session_index_by_id.get(&v1_meta.session_id) {
                        if v1_meta.last_active_at > sessions[idx].last_active_at {
                            let v2_title = sessions[idx].title.take();
                            let v2_summary = sessions[idx].summary.take();
                            let mut meta = v1_meta;
                            if (meta.title.is_none()
                                || meta.title
                                    == path_basename(meta.project_dir.as_deref().unwrap_or("")))
                                && v2_title.is_some()
                            {
                                meta.title = v2_title;
                                meta.summary = v2_summary;
                            }
                            sessions[idx] = meta;
                        }
                    } else {
                        session_index_by_id.insert(v1_meta.session_id.clone(), sessions.len());
                        sessions.push(v1_meta);
                    }
                }
                sessions.sort_by_key(|s| std::cmp::Reverse(s.last_active_at));
            }
        }
    }

    sessions
}
