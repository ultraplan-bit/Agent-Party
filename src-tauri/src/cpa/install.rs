//! Explicit installation of a pinned, checksum-verified CPA release.
use super::CORE_VERSION;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    time::Duration,
};

const DOWNLOAD_LIMIT: usize = 40 * 1024 * 1024;
const EXECUTABLE_LIMIT: u64 = 120 * 1024 * 1024;
const LICENSE_LIMIT: u64 = 32 * 1024;
const EXECUTABLE: &str = "cli-proxy-api.exe";
const DOWNLOAD_URL: &str = "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.3/CLIProxyAPI_8.1.3_windows_amd64.zip";
// Archive digest is from the official v8.1.3 GitHub release asset. The payload
// digests were measured only after that archive passed the pinned SHA256 check.
const ARTIFACT: Artifact = Artifact {
    archive: "764a79b0734338be5c191ff72b72a1441f38cdfcbc40b5d40e4de13d648ca23c",
    executable: "9c7f1f125715ae2cbd00d9e1c1b98a80f95493bd2085f75302492903b9b777a4",
    license: "93df585e5fa07ead6d47a3ab2dbdf0255782a39fe830022c0274a70394223cc8",
};
static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Artifact<'a> {
    archive: &'a str,
    executable: &'a str,
    license: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    pub installed: bool,
    pub version: &'static str,
    pub path: Option<String>,
    pub platform_supported: bool,
}

fn supported() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

fn install_dir() -> PathBuf {
    crate::config::get_app_config_dir()
        .join("cpa")
        .join("bin")
        .join(CORE_VERSION)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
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
        Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => Ok(true),
        Ok(_) => {
            Err("CPA installation path must be a regular directory, not a link or file".into())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Read CPA installation directory: {error}")),
    }
}

fn check_payload(path: &Path, expected: &str, limit: u64) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| {
        "CPA installation is incomplete; choose an empty installation directory before retrying"
            .to_string()
    })?;
    if !metadata.is_file() || is_link(&metadata) || metadata.len() > limit {
        return Err(
            "CPA installation contains an invalid file; existing data was preserved".into(),
        );
    }
    let bytes = fs::read(path).map_err(|e| format!("Read CPA installation: {e}"))?;
    if digest(&bytes) != expected {
        return Err("CPA installation checksum does not match the pinned release; existing data was preserved".into());
    }
    Ok(())
}

fn verified_at(directory: &Path, artifact: &Artifact<'_>) -> Result<bool, String> {
    if !regular_directory(directory)? {
        return Ok(false);
    }
    check_payload(
        &directory.join(EXECUTABLE),
        artifact.executable,
        EXECUTABLE_LIMIT,
    )?;
    check_payload(&directory.join("LICENSE"), artifact.license, LICENSE_LIMIT)?;
    Ok(true)
}

/// Runtime callers verify the installed bytes before creating the child process.
pub fn installed_binary() -> Result<PathBuf, String> {
    if !supported() {
        return Err("CPA bundled installation currently supports Windows x64 only".into());
    }
    let directory = install_dir();
    for parent in [
        directory.parent().unwrap().parent().unwrap(),
        directory.parent().unwrap(),
    ] {
        if !regular_directory(parent)? {
            return Err("CPA core is not installed. Install it in Settings → Local routing".into());
        }
    }
    if !verified_at(&directory, &ARTIFACT)? {
        return Err("CPA core is not installed. Install it in Settings → Local routing".into());
    }
    Ok(directory.join(EXECUTABLE))
}

fn status() -> Result<CoreStatus, String> {
    if !supported() {
        return Ok(CoreStatus {
            installed: false,
            version: CORE_VERSION,
            path: None,
            platform_supported: false,
        });
    }
    let directory = install_dir();
    for parent in [
        directory.parent().unwrap().parent().unwrap(),
        directory.parent().unwrap(),
    ] {
        if !regular_directory(parent)? {
            return Ok(CoreStatus {
                installed: false,
                version: CORE_VERSION,
                path: None,
                platform_supported: true,
            });
        }
    }
    let installed = verified_at(&directory, &ARTIFACT)?;
    Ok(CoreStatus {
        installed,
        version: CORE_VERSION,
        path: installed.then(|| directory.join(EXECUTABLE).to_string_lossy().into_owned()),
        platform_supported: true,
    })
}

#[tauri::command]
pub async fn get_cpa_core_status() -> Result<CoreStatus, String> {
    tokio::task::spawn_blocking(status)
        .await
        .map_err(|e| format!("Inspect CPA core: {e}"))?
}

#[tauri::command]
pub async fn install_cpa_core() -> Result<CoreStatus, String> {
    let _guard = INSTALL_LOCK
        .try_lock()
        .map_err(|_| "CPA installation is already in progress")?;
    if !supported() {
        return Err("CPA bundled installation currently supports Windows x64 only".into());
    }
    let current = get_cpa_core_status().await?;
    if current.installed {
        return Ok(current);
    }
    let mut response = crate::proxy::http_client::https_only()?
        .get(DOWNLOAD_URL)
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|_| "Download CPA core failed; check the network or proxy configuration")?
        .error_for_status()
        .map_err(|_| "The official CPA release download returned an error")?;
    if response
        .content_length()
        .is_some_and(|size| size > DOWNLOAD_LIMIT as u64)
    {
        return Err("CPA download exceeds the expected size limit".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "CPA download was interrupted")?
    {
        if bytes.len().saturating_add(chunk.len()) > DOWNLOAD_LIMIT {
            return Err("CPA download exceeds the expected size limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let directory = install_dir();
    tokio::task::spawn_blocking(move || install_archive(&bytes, &directory, &ARTIFACT))
        .await
        .map_err(|e| format!("Install CPA core: {e}"))??;
    get_cpa_core_status().await
}

fn install_archive(bytes: &[u8], directory: &Path, artifact: &Artifact<'_>) -> Result<(), String> {
    if bytes.len() > DOWNLOAD_LIMIT || digest(bytes) != artifact.archive {
        return Err("CPA archive SHA256 mismatch; nothing was installed".into());
    }
    // Validate the archive before creating any destination or extracting content.
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "Invalid CPA ZIP archive")?;
    let mut seen = std::collections::HashSet::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| "Invalid CPA ZIP entry")?;
        if !matches!(
            entry.name(),
            "cli-proxy-api.exe" | "LICENSE" | "config.example.yaml" | "README.md" | "README_CN.md"
        ) || entry.is_dir()
            || !seen.insert(entry.name().to_string())
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("CPA ZIP contains an unexpected path, link or duplicate entry".into());
        }
    }
    if !seen.contains(EXECUTABLE) || !seen.contains("LICENSE") {
        return Err("CPA ZIP is missing the executable or license".into());
    }
    let parent = directory.parent().ok_or("Invalid CPA install path")?;
    let managed_root = parent.parent().ok_or("Invalid CPA install path")?;
    for path in [managed_root, parent] {
        if !regular_directory(path)? {
            fs::create_dir(path).map_err(|e| format!("Create CPA install directory: {e}"))?;
        }
    }
    if regular_directory(directory)? {
        return verified_at(directory, artifact).map(|_| ());
    }
    let staging = tempfile::Builder::new()
        .prefix(".cpa-install-")
        .tempdir_in(parent)
        .map_err(|e| format!("Create CPA staging directory: {e}"))?;
    for (name, limit, expected) in [
        (EXECUTABLE, EXECUTABLE_LIMIT, artifact.executable),
        ("LICENSE", LICENSE_LIMIT, artifact.license),
    ] {
        let mut entry = zip
            .by_name(name)
            .map_err(|_| "CPA ZIP is missing a required file")?;
        if entry.size() == 0 || entry.size() > limit {
            return Err("CPA ZIP file exceeds its size limit".into());
        }
        let mut contents = Vec::new();
        (&mut entry)
            .take(limit + 1)
            .read_to_end(&mut contents)
            .map_err(|_| "Cannot read CPA ZIP content")?;
        if contents.len() as u64 > limit || digest(&contents) != expected {
            return Err("CPA extracted file checksum mismatch; nothing was installed".into());
        }
        fs::write(staging.path().join(name), contents)
            .map_err(|e| format!("Write CPA staging file: {e}"))?;
    }
    // Publish the two verified files together. Never replace an existing version directory.
    if fs::symlink_metadata(directory).is_ok() {
        return Err("CPA install destination changed; existing data was preserved".into());
    }
    fs::rename(staging.path(), directory).map_err(|e| format!("Publish CPA installation: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn verifies_installs_idempotently_and_preserves_existing_data() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/bin/8.1.3");
        let bytes = archive(&[(EXECUTABLE, b"binary"), ("LICENSE", b"license")]);
        let artifact = Artifact {
            archive: &digest(&bytes),
            executable: &digest(b"binary"),
            license: &digest(b"license"),
        };
        install_archive(&bytes, &target, &artifact).unwrap();
        install_archive(&bytes, &target, &artifact).unwrap();
        assert!(verified_at(&target, &artifact).unwrap());
        fs::write(target.join(EXECUTABLE), b"user-data").unwrap();
        assert!(install_archive(&bytes, &target, &artifact).is_err());
        assert_eq!(fs::read(target.join(EXECUTABLE)).unwrap(), b"user-data");
    }

    #[test]
    fn rejects_bad_digest_unsafe_paths_and_missing_license_before_install() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/bin/8.1.3");
        assert!(install_archive(b"wrong", &target, &ARTIFACT).is_err());
        for entries in [
            vec![
                ("../cli-proxy-api.exe", b"binary".as_slice()),
                ("LICENSE", b"license"),
            ],
            vec![(EXECUTABLE, b"binary".as_slice())],
        ] {
            let bytes = archive(&entries);
            let artifact = Artifact {
                archive: &digest(&bytes),
                executable: &digest(b"binary"),
                license: &digest(b"license"),
            };
            assert!(install_archive(&bytes, &target, &artifact).is_err());
            assert!(!target.exists());
        }
    }
}
