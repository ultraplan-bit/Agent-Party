//! S3 v3 sync protocol layer.
//!
//! Implements manifest-based synchronization on top of the S3 transport
//! primitives in [`super::s3`]. Artifact set: `db.sql` + `skills.zip`.

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::s3::{self, S3Credentials};
use crate::settings::{update_s3_sync_status, S3SyncSettings, WebDavSyncStatus};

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

// ─── Public API ──────────────────────────────────────────────

/// Check S3 connectivity by issuing a HEAD request against the bucket.
pub async fn check_connection(settings: &S3SyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    s3::test_connection(&creds).await
}

/// Upload local snapshot (db + skills) to remote S3.
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let snapshot = build_local_snapshot(db)?;
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let previous_snapshot_id = read_previous_snapshot_id(&creds, &manifest_key).await;
    let same_snapshot = previous_snapshot_id.as_deref() == Some(snapshot.snapshot_id.as_str());

    // Upload order: artifacts first, manifest last (best-effort consistency)
    let db_key = s3_key(
        settings,
        &format!("{}/{REMOTE_DB_SQL}", snapshot.snapshot_id),
    );
    s3::put_object(&creds, &db_key, snapshot.db_sql, "application/sql").await?;

    let skills_key = s3_key(
        settings,
        &format!("{}/{REMOTE_SKILLS_ZIP}", snapshot.snapshot_id),
    );
    if let Err(err) =
        s3::put_object(&creds, &skills_key, snapshot.skills_zip, "application/zip").await
    {
        if !same_snapshot {
            cleanup_snapshot_artifacts_best_effort(
                settings,
                &creds,
                &snapshot.snapshot_id,
                &[REMOTE_DB_SQL],
            )
            .await;
        }
        return Err(err);
    }

    if let Err(err) = s3::put_object(
        &creds,
        &manifest_key,
        snapshot.manifest_bytes,
        "application/json",
    )
    .await
    {
        if !same_snapshot {
            cleanup_snapshot_artifacts_best_effort(
                settings,
                &creds,
                &snapshot.snapshot_id,
                &[REMOTE_DB_SQL, REMOTE_SKILLS_ZIP],
            )
            .await;
        }
        return Err(err);
    }

    // Best-effort cleanup of the superseded snapshot so repeated uploads do not
    // accumulate orphaned archives indefinitely.
    if let Some(old_snapshot_id) = previous_snapshot_id.filter(|id| id != &snapshot.snapshot_id) {
        cleanup_snapshot_artifacts_best_effort(
            settings,
            &creds,
            &old_snapshot_id,
            &[REMOTE_DB_SQL, REMOTE_SKILLS_ZIP],
        )
        .await;
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match s3::head_object(&creds, &manifest_key).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[S3] Failed to fetch ETag after upload: {e}");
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

async fn read_previous_snapshot_id(creds: &S3Credentials, manifest_key: &str) -> Option<String> {
    let bytes = match s3::get_object(creds, manifest_key, MAX_MANIFEST_BYTES).await {
        Ok(Some((bytes, _))) => bytes,
        Ok(None) => return None,
        Err(err) => {
            log::debug!("[S3] Skipping prior manifest lookup before upload: {err}");
            return None;
        }
    };
    let manifest: SyncManifest = match serde_json::from_slice(&bytes) {
        Ok(manifest) => manifest,
        Err(err) => {
            log::debug!("[S3] Ignoring unparseable prior manifest before upload: {err}");
            return None;
        }
    };
    is_safe_snapshot_id(&manifest.snapshot_id).then_some(manifest.snapshot_id)
}

async fn cleanup_snapshot_artifacts_best_effort(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    snapshot_id: &str,
    artifacts: &[&str],
) {
    if !is_safe_snapshot_id(snapshot_id) {
        return;
    }
    for artifact in artifacts {
        let key = s3_key(settings, &format!("{snapshot_id}/{artifact}"));
        if let Err(err) = s3::delete_object(creds, &key).await {
            log::warn!("[S3] Failed to delete orphaned snapshot artifact {key}: {err}");
        }
    }
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let (manifest_bytes, etag) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    validate_manifest_compat(&manifest)?;

    // Download and verify artifacts
    let db_sql = download_and_verify(settings, &creds, REMOTE_DB_SQL, &manifest).await?;
    let skills_zip = download_and_verify(settings, &creds, REMOTE_SKILLS_ZIP, &manifest).await?;

    // Apply snapshot
    apply_snapshot(db, &db_sql, &skills_zip)?;

    let manifest_hash = sha256_hex(&manifest_bytes);
    let _persisted =
        persist_sync_success_best_effort(settings, manifest_hash, etag, persist_sync_success);
    Ok(serde_json::json!({ "status": "downloaded" }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &S3SyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);

    let Some((bytes, _)) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };

    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;

    let compatible = validate_manifest_compat(&manifest).is_ok();

    let payload = serde_json::json!({
        "deviceName": manifest.device_name,
        "createdAt": manifest.created_at,
        "snapshotId": manifest.snapshot_id,
        "version": manifest.version,
        "protocolVersion": manifest.version,
        "dbCompatVersion": manifest.db_compat_version,
        "compatible": compatible,
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "remotePath": s3_dir_display(settings),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut S3SyncSettings,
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
    update_s3_sync_status(status)
}

// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    artifact_name: &str,
    manifest: &SyncManifest,
) -> Result<Vec<u8>, AppError> {
    let meta = manifest.artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "s3.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let key = s3_key(
        settings,
        &format!("{}/{artifact_name}", manifest.snapshot_id),
    );
    let (bytes, _) = s3::get_object(creds, &key, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

// ─── S3 key helpers ──────────────────────────────────────────

/// Build the S3 object key for a given artifact.
///
/// Format: `{remote_root}/v{PROTOCOL_VERSION}/db-v{DB_COMPAT_VERSION}/{profile}/{artifact}`
/// Example: `agent-party-sync/v3/db-v7/default/manifest.json`
fn s3_key(settings: &S3SyncSettings, artifact: &str) -> String {
    format!(
        "{}/v{}/db-v{}/{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile, artifact
    )
}

fn s3_dir_display(settings: &S3SyncSettings) -> String {
    format!(
        "{}/v{}/db-v{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile
    )
}

fn creds_for(settings: &S3SyncSettings) -> S3Credentials {
    S3Credentials {
        access_key_id: settings.access_key_id.clone(),
        secret_access_key: settings.secret_access_key.clone(),
        region: settings.region.clone(),
        bucket: settings.bucket.clone(),
        endpoint: settings.endpoint.clone(),
    }
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> S3SyncSettings {
        S3SyncSettings {
            remote_root: "agent-party-sync".to_string(),
            profile: "default".to_string(),
            ..S3SyncSettings::default()
        }
    }

    #[test]
    fn s3_key_uses_v3_and_correct_format() {
        let settings = test_settings();
        let key = s3_key(&settings, "manifest.json");
        assert_eq!(key, "agent-party-sync/v3/db-v8/default/manifest.json");
    }

    #[test]
    fn s3_key_with_custom_profile() {
        let settings = S3SyncSettings {
            remote_root: "my-root".to_string(),
            profile: "work".to_string(),
            ..S3SyncSettings::default()
        };
        assert_eq!(s3_key(&settings, "db.sql"), "my-root/v3/db-v8/work/db.sql");
    }

    #[test]
    fn s3_key_matches_expected_pattern() {
        let settings = test_settings();
        let key = s3_key(&settings, "skills.zip");
        // Should follow {remote_root}/v{version}/db-v{db}/{profile}/{artifact}
        let parts: Vec<&str> = key.splitn(5, '/').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], "agent-party-sync");
        assert_eq!(parts[1], "v3");
        assert_eq!(parts[2], "db-v8");
        assert_eq!(parts[3], "default");
        assert_eq!(parts[4], "skills.zip");
    }

    #[test]
    fn sync_mutex_is_singleton() {
        let m1 = sync_mutex();
        let m2 = sync_mutex();
        assert!(
            std::ptr::eq(m1, m2),
            "sync_mutex must return the same instance"
        );
    }

    #[test]
    fn creds_for_maps_all_fields() {
        let settings = S3SyncSettings {
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            region: "us-west-2".to_string(),
            bucket: "my-bucket".to_string(),
            endpoint: "minio.local:9000".to_string(),
            ..S3SyncSettings::default()
        };
        let creds = creds_for(&settings);
        assert_eq!(creds.access_key_id, "AKID");
        assert_eq!(creds.secret_access_key, "SECRET");
        assert_eq!(creds.region, "us-west-2");
        assert_eq!(creds.bucket, "my-bucket");
        assert_eq!(creds.endpoint, "minio.local:9000");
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
        use std::collections::HashMap;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        };

        let _home = crate::test_support::TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");

        #[derive(Clone, Default)]
        struct MockS3 {
            objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
            fail_skills_put: Arc<AtomicBool>,
        }

        let state = MockS3::default();
        let old_manifest_path = "/my-bucket/agent-party-sync/v3/db-v8/default/manifest.json";
        let old_db_path = "/my-bucket/agent-party-sync/v3/db-v8/default/old-snap/db.sql";
        let old_skills_path = "/my-bucket/agent-party-sync/v3/db-v8/default/old-snap/skills.zip";
        {
            let mut objects = state.objects.lock().unwrap();
            objects.insert(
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
            objects.insert(old_db_path.to_string(), b"old-db".to_vec());
            objects.insert(old_skills_path.to_string(), b"old-skills".to_vec());
        }

        let router = Router::new()
            .fallback(
                |State(mock): State<MockS3>, method: Method, uri: Uri, body: Bytes| async move {
                    let path = uri.path().to_string();
                    match method {
                        Method::GET => {
                            let guard = mock.objects.lock().unwrap();
                            match guard.get(&path) {
                                Some(data) => (StatusCode::OK, data.clone()),
                                None => (StatusCode::NOT_FOUND, Vec::new()),
                            }
                        }
                        Method::HEAD => {
                            let guard = mock.objects.lock().unwrap();
                            if guard.contains_key(&path) {
                                (StatusCode::OK, Vec::new())
                            } else {
                                (StatusCode::NOT_FOUND, Vec::new())
                            }
                        }
                        Method::PUT => {
                            if mock.fail_skills_put.load(Ordering::SeqCst)
                                && path.ends_with("/skills.zip")
                            {
                                return (StatusCode::INTERNAL_SERVER_ERROR, Vec::new());
                            }
                            mock.objects.lock().unwrap().insert(path, body.to_vec());
                            (StatusCode::OK, Vec::new())
                        }
                        Method::DELETE => {
                            mock.objects.lock().unwrap().remove(&path);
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

        let mut settings = S3SyncSettings {
            enabled: true,
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            region: "us-east-1".to_string(),
            bucket: "my-bucket".to_string(),
            endpoint: format!("http://{address}"),
            remote_root: "agent-party-sync".to_string(),
            profile: "default".to_string(),
            ..S3SyncSettings::default()
        };

        // 1. Failing on skills.zip must clean up the partial db.sql and keep old-snap intact.
        state.fail_skills_put.store(true, Ordering::SeqCst);
        assert!(upload(&db, &mut settings).await.is_err());
        {
            let objects = state.objects.lock().unwrap();
            assert!(objects.contains_key(old_db_path));
            assert!(objects.contains_key(old_skills_path));
            assert_eq!(
                objects.len(),
                3,
                "partial db.sql should be cleaned up: {:?}",
                objects.keys().collect::<Vec<_>>()
            );
        }

        // 2. Successful upload must publish the new snapshot and delete old-snap.
        state.fail_skills_put.store(false, Ordering::SeqCst);
        upload(&db, &mut settings)
            .await
            .expect("upload should succeed");
        {
            let objects = state.objects.lock().unwrap();
            assert!(
                !objects.contains_key(old_db_path),
                "old db.sql should be deleted"
            );
            assert!(
                !objects.contains_key(old_skills_path),
                "old skills.zip should be deleted"
            );
            assert_eq!(
                objects.len(),
                3,
                "only manifest + active snapshot artifacts should remain"
            );
        }

        // 3. Re-uploading an identical snapshot must not delete the active snapshot.
        upload(&db, &mut settings)
            .await
            .expect("repeat upload should succeed");
        {
            let objects = state.objects.lock().unwrap();
            assert_eq!(
                objects.len(),
                3,
                "active snapshot artifacts must be retained"
            );
        }

        server.abort();
    }
}
