//! WebDAV v3 sync protocol layer with DB compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_remote, ensure_remote_directories, get_bytes,
    head_etag, path_segments, put_bytes, test_connection, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, is_safe_snapshot_id, localized,
    persist_sync_success_best_effort, sha256_hex, validate_artifact_size_limit,
    validate_manifest_compat, verify_artifact, SyncManifest, DB_COMPAT_VERSION, MAX_MANIFEST_BYTES,
    MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

#[cfg(test)]
pub(crate) fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    super::sync_protocol::sync_mutex()
}

pub(crate) mod archive;

/// Content type for WebDAV binary/manifest PUTs. Some WebDAV servers (e.g.
/// CSTCloud Data Capsule for `application/json`, or strict cloud drives such as
/// Jianguoyun for `application/zip`) apply MIME-specific checks or reject
/// payloads with 403/500, while accepting the same bytes as a generic binary
/// stream. The payload bytes and SHA-256 verification are unchanged.
const BINARY_CONTENT_TYPE: &str = "application/octet-stream";

struct RemoteSnapshot {
    manifest: SyncManifest,
    manifest_bytes: Vec<u8>,
    manifest_etag: Option<String>,
}
// ─── Public API ──────────────────────────────────────────────

/// Check WebDAV connectivity and ensure remote directory structure.
pub async fn check_connection(settings: &WebDavSyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    test_connection(&settings.base_url, &auth).await?;
    let dir_segs = remote_dir_segments(settings);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;
    Ok(())
}

/// Upload local snapshot (db + skills) to remote.
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = build_local_snapshot(db)?;
    let previous_snapshot_id = read_previous_snapshot_id(settings, &auth).await;
    let same_snapshot = previous_snapshot_id.as_deref() == Some(snapshot.snapshot_id.as_str());

    let mut dir_segs = remote_dir_segments(settings);
    dir_segs.push(snapshot.snapshot_id.clone());
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    // Upload order: artifacts first, manifest last (best-effort consistency)
    let db_url = remote_file_url(
        settings,
        &format!("{}/{REMOTE_DB_SQL}", snapshot.snapshot_id),
    )?;
    if let Err(err) = put_bytes(&db_url, &auth, snapshot.db_sql, "application/sql").await {
        if !same_snapshot {
            cleanup_snapshot_dir_best_effort(settings, &auth, &snapshot.snapshot_id, &[]).await;
        }
        return Err(err);
    }

    let skills_url = remote_file_url(
        settings,
        &format!("{}/{REMOTE_SKILLS_ZIP}", snapshot.snapshot_id),
    )?;
    if let Err(err) = put_bytes(&skills_url, &auth, snapshot.skills_zip, BINARY_CONTENT_TYPE).await
    {
        if !same_snapshot {
            cleanup_snapshot_dir_best_effort(
                settings,
                &auth,
                &snapshot.snapshot_id,
                &[REMOTE_DB_SQL],
            )
            .await;
        }
        return Err(err);
    }

    let manifest_url = remote_file_url(settings, REMOTE_MANIFEST)?;
    if let Err(err) = put_bytes(
        &manifest_url,
        &auth,
        snapshot.manifest_bytes,
        BINARY_CONTENT_TYPE,
    )
    .await
    {
        if !same_snapshot {
            cleanup_snapshot_dir_best_effort(
                settings,
                &auth,
                &snapshot.snapshot_id,
                &[REMOTE_DB_SQL, REMOTE_SKILLS_ZIP],
            )
            .await;
        }
        return Err(err);
    }

    // Best-effort cleanup of the superseded snapshot so repeated uploads do not
    // accumulate orphaned directories indefinitely.
    if let Some(old_snapshot_id) = previous_snapshot_id.filter(|id| id != &snapshot.snapshot_id) {
        cleanup_snapshot_dir_best_effort(
            settings,
            &auth,
            &old_snapshot_id,
            &[REMOTE_DB_SQL, REMOTE_SKILLS_ZIP],
        )
        .await;
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match head_etag(&manifest_url, &auth).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[WebDAV] Failed to fetch ETag after upload: {e}");
            None
        }
    };

    let _persisted = persist_sync_success_best_effort(
        settings,
        snapshot.manifest_hash,
        etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({ "status": "uploaded" }))
}

async fn read_previous_snapshot_id(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
) -> Option<String> {
    let snapshot = match fetch_remote_snapshot(settings, auth).await {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => return None,
        Err(err) => {
            log::debug!("[WebDAV] Skipping prior manifest lookup before upload: {err}");
            return None;
        }
    };
    is_safe_snapshot_id(&snapshot.manifest.snapshot_id).then_some(snapshot.manifest.snapshot_id)
}

async fn cleanup_snapshot_dir_best_effort(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    snapshot_id: &str,
    artifacts: &[&str],
) {
    if !is_safe_snapshot_id(snapshot_id) {
        return;
    }
    for artifact in artifacts {
        if let Ok(url) = remote_file_url(settings, &format!("{snapshot_id}/{artifact}")) {
            if let Err(err) = delete_remote(&url, auth).await {
                log::warn!(
                    "[WebDAV] Failed to delete orphaned snapshot artifact {artifact}: {err}"
                );
            }
        }
    }
    if let Ok(mut dir_url) = remote_file_url(settings, snapshot_id) {
        if !dir_url.ends_with('/') {
            dir_url.push('/');
        }
        if let Err(err) = delete_remote(&dir_url, auth).await {
            log::warn!(
                "[WebDAV] Failed to delete orphaned snapshot directory {snapshot_id}: {err}"
            );
        }
    }
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = fetch_remote_snapshot(settings, &auth)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    validate_manifest_compat(&snapshot.manifest)?;

    // Download and verify artifacts
    let db_sql = download_and_verify(settings, &auth, REMOTE_DB_SQL, &snapshot.manifest).await?;
    let skills_zip =
        download_and_verify(settings, &auth, REMOTE_SKILLS_ZIP, &snapshot.manifest).await?;

    // Apply snapshot
    apply_snapshot(db, &db_sql, &skills_zip)?;

    let manifest_hash = sha256_hex(&snapshot.manifest_bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        snapshot.manifest_etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({
        "status": "downloaded",
        "sourcePath": remote_dir_display(settings),
    }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &WebDavSyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let Some(snapshot) = fetch_remote_snapshot(settings, &auth).await? else {
        return Ok(None);
    };
    let compatible = validate_manifest_compat(&snapshot.manifest).is_ok();

    let payload = serde_json::json!({
        "deviceName": snapshot.manifest.device_name,
        "createdAt": snapshot.manifest.created_at,
        "snapshotId": snapshot.manifest.snapshot_id,
        "version": snapshot.manifest.version,
        "protocolVersion": snapshot.manifest.version,
        "dbCompatVersion": snapshot.manifest.db_compat_version,
        "compatible": compatible,
        "artifacts": snapshot.manifest.artifacts.keys().collect::<Vec<_>>(),
        "remotePath": remote_dir_display(settings),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut WebDavSyncSettings,
    manifest_hash: String,
    etag: Option<String>,
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
    };
    settings.status = status.clone();
    update_webdav_sync_status(status)
}

async fn fetch_remote_snapshot(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
) -> Result<Option<RemoteSnapshot>, AppError> {
    let manifest_url = remote_file_url(settings, REMOTE_MANIFEST)?;
    let Some((manifest_bytes, manifest_etag)) =
        get_bytes(&manifest_url, auth, MAX_MANIFEST_BYTES).await?
    else {
        return Ok(None);
    };

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    Ok(Some(RemoteSnapshot {
        manifest,
        manifest_bytes,
        manifest_etag,
    }))
}
// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    artifact_name: &str,
    manifest: &SyncManifest,
) -> Result<Vec<u8>, AppError> {
    let meta = manifest.artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "webdav.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let url = remote_file_url(
        settings,
        &format!("{}/{artifact_name}", manifest.snapshot_id),
    )?;
    let (bytes, _) = get_bytes(&url, auth, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

// ─── Remote path helpers ─────────────────────────────────────

fn remote_dir_segments(settings: &WebDavSyncSettings) -> Vec<String> {
    let mut segs = Vec::new();
    segs.extend(path_segments(&settings.remote_root).map(str::to_string));
    segs.push(format!("v{PROTOCOL_VERSION}"));
    segs.push(format!("db-v{DB_COMPAT_VERSION}"));
    segs.extend(path_segments(&settings.profile).map(str::to_string));
    segs
}

fn remote_file_url(settings: &WebDavSyncSettings, file_name: &str) -> Result<String, AppError> {
    let mut segs = remote_dir_segments(settings);
    segs.extend(path_segments(file_name).map(str::to_string));
    build_remote_url(&settings.base_url, &segs)
}

fn remote_dir_display(settings: &WebDavSyncSettings) -> String {
    let segs = remote_dir_segments(settings);
    format!("/{}", segs.join("/"))
}

fn auth_for(settings: &WebDavSyncSettings) -> WebDavAuth {
    auth_from_credentials(&settings.username, &settings.password)
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_current_snapshot_does_not_probe_old_paths() {
        use axum::{extract::State, http::StatusCode, Router};
        use std::sync::{Arc, Mutex};

        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let router = Router::new()
            .fallback(
                |State(requests): State<Arc<Mutex<Vec<String>>>>, uri: axum::http::Uri| async move {
                    requests.lock().unwrap().push(uri.path().to_string());
                    StatusCode::NOT_FOUND
                },
            )
            .with_state(requests.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        let settings = WebDavSyncSettings {
            base_url: format!("http://{address}/dav"),
            username: "test".to_string(),
            password: "test".to_string(),
            ..WebDavSyncSettings::default()
        };

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            fetch_remote_info(&settings),
        )
        .await;
        server.abort();
        assert!(result.unwrap().unwrap().is_none());
        assert_eq!(
            *requests.lock().unwrap(),
            ["/dav/agent-party-sync/v3/db-v8/default/manifest.json"]
        );
    }

    #[test]
    fn remote_dir_segments_uses_current_layout() {
        let settings = WebDavSyncSettings {
            remote_root: "agent-party-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let segs = remote_dir_segments(&settings);
        assert_eq!(segs, vec!["agent-party-sync", "v3", "db-v8", "default"]);
    }

    #[test]
    fn current_manifest_url_uses_versioned_directory() {
        let settings = WebDavSyncSettings {
            base_url: "https://dav.example.com/dav".to_string(),
            remote_root: "agent-party-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        assert_eq!(
            remote_file_url(&settings, REMOTE_MANIFEST).unwrap(),
            "https://dav.example.com/dav/agent-party-sync/v3/db-v8/default/manifest.json"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn upload_deletes_superseded_snapshot_and_cleans_up_failed_partial_uploads() {
        use axum::{
            body::Bytes,
            extract::State,
            http::{Method, StatusCode, Uri},
            Router,
        };
        use std::collections::{HashMap, HashSet};
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        };

        let _home = crate::test_support::TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");

        #[derive(Clone, Default)]
        struct MockDav {
            files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
            dirs: Arc<Mutex<HashSet<String>>>,
            fail_skills_put: Arc<AtomicBool>,
        }

        let state = MockDav::default();
        let old_manifest_path = "/dav/agent-party-sync/v3/db-v8/default/manifest.json";
        let old_dir_path = "/dav/agent-party-sync/v3/db-v8/default/old-snap/";
        let old_db_path = "/dav/agent-party-sync/v3/db-v8/default/old-snap/db.sql";
        let old_skills_path = "/dav/agent-party-sync/v3/db-v8/default/old-snap/skills.zip";
        {
            let mut files = state.files.lock().unwrap();
            files.insert(
                old_manifest_path.to_string(),
                serde_json::json!({
                    "format": "agent-party-sync",
                    "version": PROTOCOL_VERSION,
                    "dbCompatVersion": DB_COMPAT_VERSION,
                    "deviceName": "old-device",
                    "createdAt": "2026-01-01T00:00:00Z",
                    "snapshotId": "old-snap",
                    "artifacts": {}
                })
                .to_string()
                .into_bytes(),
            );
            files.insert(old_db_path.to_string(), b"old-db".to_vec());
            files.insert(old_skills_path.to_string(), b"old-skills".to_vec());
            state.dirs.lock().unwrap().insert(old_dir_path.to_string());
        }

        let router = Router::new()
            .fallback(
                |State(mock): State<MockDav>, method: Method, uri: Uri, body: Bytes| async move {
                    let path = uri.path().to_string();
                    match method.as_str() {
                        "MKCOL" => {
                            mock.dirs.lock().unwrap().insert(path);
                            (StatusCode::CREATED, Vec::new())
                        }
                        "GET" => {
                            let guard = mock.files.lock().unwrap();
                            match guard.get(&path) {
                                Some(data) => (StatusCode::OK, data.clone()),
                                None => (StatusCode::NOT_FOUND, Vec::new()),
                            }
                        }
                        "HEAD" => {
                            let guard = mock.files.lock().unwrap();
                            if guard.contains_key(&path) {
                                (StatusCode::OK, Vec::new())
                            } else {
                                (StatusCode::NOT_FOUND, Vec::new())
                            }
                        }
                        "PUT" => {
                            if mock.fail_skills_put.load(Ordering::SeqCst)
                                && path.ends_with("/skills.zip")
                            {
                                return (StatusCode::INSUFFICIENT_STORAGE, Vec::new());
                            }
                            mock.files.lock().unwrap().insert(path, body.to_vec());
                            (StatusCode::CREATED, Vec::new())
                        }
                        "DELETE" => {
                            if path.ends_with('/') {
                                mock.dirs.lock().unwrap().remove(&path);
                                mock.files
                                    .lock()
                                    .unwrap()
                                    .retain(|k, _| !k.starts_with(&path));
                            } else {
                                mock.files.lock().unwrap().remove(&path);
                            }
                            (StatusCode::NO_CONTENT, Vec::new())
                        }
                        _ => (StatusCode::METHOD_NOT_ALLOWED, Vec::new()),
                    }
                },
            )
            .with_state(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await });

        let mut settings = WebDavSyncSettings {
            enabled: true,
            base_url: format!("http://{address}/dav"),
            username: "test".to_string(),
            password: "test".to_string(),
            remote_root: "agent-party-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };

        // 1. Failing on skills.zip must clean up the partial snapshot directory and db.sql.
        state.fail_skills_put.store(true, Ordering::SeqCst);
        assert!(upload(&db, &mut settings).await.is_err());
        {
            let files = state.files.lock().unwrap();
            assert!(files.contains_key(old_db_path));
            assert!(files.contains_key(old_skills_path));
            assert_eq!(
                files.len(),
                3,
                "partial db.sql should be cleaned up: {:?}",
                files.keys().collect::<Vec<_>>()
            );
        }

        // 2. Successful upload must publish the new snapshot and delete old-snap.
        state.fail_skills_put.store(false, Ordering::SeqCst);
        upload(&db, &mut settings)
            .await
            .expect("upload should succeed");
        {
            let files = state.files.lock().unwrap();
            assert!(
                !files.contains_key(old_db_path),
                "old db.sql should be deleted"
            );
            assert!(
                !files.contains_key(old_skills_path),
                "old skills.zip should be deleted"
            );
            assert_eq!(
                files.len(),
                3,
                "only manifest + active snapshot artifacts should remain"
            );
            assert!(
                !state.dirs.lock().unwrap().contains(old_dir_path),
                "old snapshot directory should be deleted"
            );
        }

        // 3. Re-uploading an identical snapshot must not delete the active snapshot.
        upload(&db, &mut settings)
            .await
            .expect("repeat upload should succeed");
        {
            let files = state.files.lock().unwrap();
            assert_eq!(files.len(), 3, "active snapshot artifacts must be retained");
        }

        server.abort();
    }
}
