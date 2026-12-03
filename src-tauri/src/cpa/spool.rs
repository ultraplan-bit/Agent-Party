//! Retain consumed accounting records until the usage database accepts them.
use super::{config::CpaModel, usage};
use crate::{app_config::AppType, database::Database};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Mutex,
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RECORDS: usize = 10_000;
// A replay holds this lock through its database commit and file removal, so it
// cannot delete a newer snapshot written by another live kernel.
static SPOOL_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    app: String,
    models: Vec<Model>,
    records: Vec<Value>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Model {
    provider_id: String,
    upstream_model: String,
    alias: String,
    endpoint_id: String,
    billing_multiplier: String,
    protocol: String,
    usage_provider: String,
    auth_index: String,
    #[serde(default)]
    is_oauth: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_app: Option<String>,
}

impl From<&CpaModel> for Model {
    fn from(model: &CpaModel) -> Self {
        Self {
            provider_id: model.provider_id.clone(),
            upstream_model: model.upstream_model.clone(),
            alias: model.alias.clone(),
            endpoint_id: model.endpoint_id.clone(),
            billing_multiplier: model.billing_multiplier.normalize().to_string(),
            protocol: model.protocol.clone(),
            usage_provider: model.usage_provider.clone(),
            auth_index: model.auth_index.clone(),
            is_oauth: model.is_oauth,
            source_app: model.source_app.clone(),
        }
    }
}

impl Snapshot {
    fn validated(&self) -> Result<(AppType, Vec<CpaModel>), String> {
        if self.version != 1 {
            return Err(
                "CPA pending usage has an unsupported version; the file was preserved".into(),
            );
        }
        let app = AppType::from_str(&self.app)
            .map_err(|_| "CPA pending usage contains an invalid Agent")?;
        if self.app != app.as_str()
            || !matches!(
                app,
                AppType::Claude
                    | AppType::Codex
                    | AppType::Gemini
                    | AppType::GrokBuild
                    | AppType::ClaudeDesktop
            )
            || self.records.is_empty()
            || self.records.len() > MAX_RECORDS
            || self.models.is_empty()
            || self.models.len() > MAX_RECORDS
        {
            return Err("CPA pending usage has an invalid Agent or record count".into());
        }
        if usage::redact_records(self.records.clone()) != self.records {
            return Err("CPA pending usage contains fields outside the accounting contract".into());
        }
        let mut models = Vec::with_capacity(self.models.len());
        for model in &self.models {
            if model.auth_index.len() != 16
                || !model
                    .auth_index
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err("CPA pending usage contains an invalid credential reference".into());
            }
            for value in [
                &model.provider_id,
                &model.upstream_model,
                &model.alias,
                &model.usage_provider,
            ] {
                if value.is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
                    return Err("CPA pending usage contains invalid model metadata".into());
                }
            }
            if model.endpoint_id.len() != 64
                || !model
                    .endpoint_id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                || !matches!(
                    model.protocol.as_str(),
                    "claude" | "codex" | "gemini" | "openai-compatibility"
                )
            {
                return Err("CPA pending usage contains an invalid connection snapshot".into());
            }
            let multiplier =
                crate::provider::parse_billing_multiplier(&model.billing_multiplier)
                    .map_err(|_| "CPA pending usage contains an invalid billing multiplier")?;
            models.push(CpaModel {
                provider_id: model.provider_id.clone(),
                upstream_model: model.upstream_model.clone(),
                alias: model.alias.clone(),
                // Replay only uses accounting identifiers; never restore a network destination.
                base_url: String::new(),
                endpoint_id: model.endpoint_id.clone(),
                billing_multiplier: multiplier,
                protocol: model.protocol.clone(),
                usage_provider: model.usage_provider.clone(),
                auth_index: model.auth_index.clone(),
                is_oauth: model.is_oauth,
                source_app: model.source_app.clone(),
            });
        }
        Ok((app, models))
    }
}

fn valid_id(id: &str) -> Result<(), String> {
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| "Invalid CPA pending usage ID")?;
    if uuid.hyphenated().to_string() != id {
        return Err("Invalid CPA pending usage ID".into());
    }
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn regular_directory(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => Ok(true),
        Ok(_) => Err("CPA pending usage directory must not be a link or file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Cannot inspect CPA pending usage directory".into()),
    }
}

fn directory(root: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    if !regular_directory(root)? {
        if !create {
            return Ok(None);
        }
        fs::create_dir_all(root).map_err(|_| "Cannot create CPA usage data directory")?;
    }
    let mut path = root.to_path_buf();
    for component in ["cpa", "pending-usage"] {
        path.push(component);
        if !regular_directory(&path)? {
            if !create {
                return Ok(None);
            }
            fs::create_dir(&path).map_err(|_| "Cannot create CPA pending usage directory")?;
        }
    }
    Ok(Some(path))
}

fn read(path: &Path) -> Result<Option<Snapshot>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot inspect CPA pending usage file".into()),
    };
    if !meta.is_file() || is_link(&meta) || meta.len() == 0 || meta.len() > MAX_BYTES {
        return Err("CPA pending usage must be a regular file no larger than 16 MiB".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| "Cannot read CPA pending usage file")?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read CPA pending usage file")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("CPA pending usage file exceeds 16 MiB".into());
    }
    let snapshot: Snapshot = serde_json::from_slice(&bytes)
        .map_err(|_| "CPA pending usage format is unsupported; the file was preserved")?;
    snapshot.validated()?;
    Ok(Some(snapshot))
}

fn save_at(
    root: &Path,
    id: &str,
    app: &AppType,
    models: &[CpaModel],
    records: &[Value],
) -> Result<(), String> {
    valid_id(id)?;
    if records.is_empty()
        || records.len() > MAX_RECORDS
        || models.is_empty()
        || models.len() > MAX_RECORDS
    {
        return Err("CPA pending usage has an invalid record count".into());
    }
    let snapshot = Snapshot {
        version: 1,
        app: app.as_str().into(),
        models: models.iter().map(Model::from).collect(),
        records: usage::redact_records(records.to_vec()),
    };
    snapshot.validated()?;
    let bytes = serde_json::to_vec(&snapshot).map_err(|_| "Cannot encode CPA pending usage")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("CPA pending usage snapshot exceeds 16 MiB".into());
    }
    let path = directory(root, true)?.unwrap().join(format!("{id}.json"));
    if let Some(previous) = read(&path)? {
        if previous.app != snapshot.app
            || previous.models != snapshot.models
            || !snapshot.records.starts_with(&previous.records)
        {
            return Err(
                "CPA pending usage changed unexpectedly; existing records were preserved".into(),
            );
        }
    }
    crate::config::stage_write(&path, &bytes, Some(0o600), true)
        .and_then(|staged| staged.commit())
        .map_err(|_| "Cannot save CPA pending usage; records remain in memory".into())
}

fn remove_at(root: &Path, id: &str) -> Result<(), String> {
    valid_id(id)?;
    let Some(directory) = directory(root, false)? else {
        return Ok(());
    };
    let path = directory.join(format!("{id}.json"));
    // Validate again: an unsupported or replaced file must not be silently deleted.
    if read(&path)?.is_none() {
        return Ok(());
    }
    fs::remove_file(path).map_err(|_| "Cannot remove archived CPA pending usage".into())
}

fn replay_at(root: &Path, db: &Database) -> Result<usize, String> {
    let Some(directory) = directory(root, false)? else {
        return Ok(0);
    };
    let mut paths = fs::read_dir(directory)
        .map_err(|_| "Cannot list CPA pending usage")?
        .map(|entry| {
            entry
                .map(|entry| entry.path())
                .map_err(|_| "Cannot inspect CPA pending usage entry")
        })
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    let mut inserted = 0;
    let mut failed = 0;
    for path in paths {
        // Atomic-write temporary files are never replayed or removed here.
        if path.extension().and_then(|v| v.to_str()) != Some("json") {
            continue;
        }
        let result = (|| {
            let id = path
                .file_stem()
                .and_then(|v| v.to_str())
                .ok_or("Invalid CPA pending usage filename")?;
            valid_id(id)?;
            let Some(snapshot) = read(&path)? else {
                return Ok(0);
            };
            let (app, models) = snapshot.validated()?;
            let count = usage::ingest_models(db, &app, &models, snapshot.records)?;
            fs::remove_file(&path).map_err(|_| "Cannot remove archived CPA pending usage")?;
            Ok::<_, String>(count)
        })();
        match result {
            Ok(count) => inserted += count,
            Err(_) => failed += 1,
        }
    }
    if failed > 0 {
        Err(format!(
            "{failed} CPA pending usage file(s) could not be archived and were preserved"
        ))
    } else {
        Ok(inserted)
    }
}

pub(crate) fn save(
    id: &str,
    app: &AppType,
    models: &[CpaModel],
    records: &[Value],
) -> Result<(), String> {
    let _guard = SPOOL_LOCK
        .lock()
        .map_err(|_| "CPA pending usage lock is unavailable")?;
    save_at(
        &crate::config::get_app_config_dir(),
        id,
        app,
        models,
        records,
    )
}

pub(crate) fn remove(id: &str) -> Result<(), String> {
    let _guard = SPOOL_LOCK
        .lock()
        .map_err(|_| "CPA pending usage lock is unavailable")?;
    remove_at(&crate::config::get_app_config_dir(), id)
}

pub(crate) fn replay(db: &Database) -> Result<usize, String> {
    let _guard = SPOOL_LOCK
        .lock()
        .map_err(|_| "CPA pending usage lock is unavailable")?;
    replay_at(&crate::config::get_app_config_dir(), db)
}

/// Return how many pending usage spool files are waiting to be archived.
pub(crate) fn pending_count() -> Result<usize, String> {
    let _guard = SPOOL_LOCK
        .lock()
        .map_err(|_| "CPA pending usage lock is unavailable")?;
    let Some(dir) = directory(&crate::config::get_app_config_dir(), false)? else {
        return Ok(0);
    };
    let mut count = 0;
    for entry in fs::read_dir(dir).map_err(|_| "Cannot list CPA pending usage")? {
        let entry = entry.map_err(|_| "Cannot inspect CPA pending usage entry")?;
        if entry.path().extension().and_then(|v| v.to_str()) == Some("json") {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model() -> CpaModel {
        use sha2::{Digest, Sha256};
        CpaModel {
            provider_id: "provider".into(),
            upstream_model: "model".into(),
            alias: "model".into(),
            base_url: "http://localhost:12345/v1".into(),
            endpoint_id: format!("{:x}", Sha256::digest(b"http://localhost:12345/v1")),
            billing_multiplier: rust_decimal::Decimal::ONE,
            protocol: "codex".into(),
            usage_provider: "codex".into(),
            auth_index: "0123456789abcdef".into(),
            is_oauth: false,
            source_app: None,
        }
    }

    fn record() -> Value {
        json!({"execution_id":"execution", "timestamp":"2026-11-29T00:00:00Z", "provider":"codex", "auth_index":"0123456789abcdef",
            "base_url":"http://localhost:12345/v1", "model":"model", "alias":"model", "latency_ms":10,
            "ttft_ms":2, "stream":false, "failed":false, "fail":{"status_code":200,"body":"secret"},
            "accounting_version":2, "tokens":{"cache_creation_1h_tokens":0},
            "token_breakdown":{"schema_version":2,"quality":"complete","total_tokens":3,"unclassified_tokens":0,
                "input":{"total_tokens":1,"uncached_tokens":1,"cache_read_tokens":0,"cache_write_tokens":0},
                "output":{"total_tokens":2,"non_reasoning_tokens":2,"reasoning_tokens":0}},
            "source":"secret", "api_key":"secret", "response_headers":{"authorization":"secret"}})
    }

    #[test]
    fn private_snapshot_retries_failed_database_and_removes_only_after_idempotent_commit() {
        let root = tempfile::tempdir().unwrap();
        let db = Database::memory().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).unwrap();
        let path = root.path().join(format!("cpa/pending-usage/{id}.json"));
        assert!(!fs::read_to_string(&path).unwrap().contains("secret"));
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON")
            .unwrap();
        assert!(replay_at(root.path(), &db).is_err());
        assert!(path.is_file());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = OFF")
            .unwrap();
        assert_eq!(replay_at(root.path(), &db).unwrap(), 1);
        assert!(!path.exists());
        save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).unwrap();
        assert_eq!(replay_at(root.path(), &db).unwrap(), 0);
        assert!(!path.exists());
        remove_at(root.path(), &id).unwrap();
    }

    #[test]
    fn preserves_unsupported_schema_and_rejects_ids_oversize_or_credential_urls() {
        let root = tempfile::tempdir().unwrap();
        let db = Database::memory().unwrap();
        assert!(save_at(
            root.path(),
            "../outside",
            &AppType::Codex,
            &[model()],
            &[record()]
        )
        .is_err());
        let id = uuid::Uuid::new_v4().to_string();
        save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).unwrap();
        let path = root.path().join(format!("cpa/pending-usage/{id}.json"));
        let mut unknown: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        unknown["version"] = json!(2);
        let unsupported = serde_json::to_vec(&unknown).unwrap();
        fs::write(&path, &unsupported).unwrap();
        assert!(replay_at(root.path(), &db).is_err());
        assert!(remove_at(root.path(), &id).is_err());
        assert!(save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).is_err());
        assert_eq!(fs::read(&path).unwrap(), unsupported);
        let mut bad = model();
        bad.endpoint_id = "http://user:secret@example.com".into();
        assert!(save_at(
            root.path(),
            &uuid::Uuid::new_v4().to_string(),
            &AppType::Codex,
            &[bad],
            &[record()]
        )
        .is_err());
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(read(&path).is_err());
        assert!(path.is_file());
    }

    #[test]
    fn never_persists_endpoint_paths_in_models_or_records() {
        use sha2::{Digest, Sha256};
        let root = tempfile::tempdir().unwrap();
        let mut target = model();
        target.base_url = "https://relay.example/private-path-secret/v1".into();
        target.endpoint_id = format!("{:x}", Sha256::digest(target.base_url.as_bytes()));
        let mut event = record();
        event["base_url"] = json!(target.base_url);
        let id = uuid::Uuid::new_v4().to_string();
        save_at(
            root.path(),
            &id,
            &AppType::Codex,
            &[target.clone()],
            &[event],
        )
        .unwrap();
        let path = root.path().join(format!("cpa/pending-usage/{id}.json"));
        let bytes = fs::read_to_string(&path).unwrap();
        assert!(!bytes.contains("relay.example") && !bytes.contains("private-path-secret"));
        let snapshot = read(&path).unwrap().unwrap();
        assert_eq!(snapshot.models[0].endpoint_id, target.endpoint_id);
        assert_eq!(snapshot.records[0]["endpoint_id"], target.endpoint_id);
        let (_, restored) = snapshot.validated().unwrap();
        assert!(restored[0].base_url.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_pending_file_without_touching_target() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = tempfile::tempdir().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).unwrap();
        let path = root.path().join(format!("cpa/pending-usage/{id}.json"));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let target = root.path().join("user-data");
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();
        assert!(remove_at(root.path(), &id).is_err());
        assert!(save_at(root.path(), &id, &AppType::Codex, &[model()], &[record()]).is_err());
        assert!(target.is_file());
    }
}
