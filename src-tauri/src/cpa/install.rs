//! Bundled auto-extraction and checksum-verified lifecycle maintenance of the pinned CPA core.
use super::CORE_VERSION;
use crate::store::AppState;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::RwLock,
    time::Duration,
};

const DOWNLOAD_LIMIT: usize = 64 * 1024 * 1024;
const EXECUTABLE_LIMIT: u64 = 128 * 1024 * 1024;
const LICENSE_LIMIT: u64 = 32 * 1024;
const MANIFEST_LIMIT: u64 = 4 * 1024;
const MANIFEST_FILE: &str = ".core-manifest.json";
/// Windows release ZIPs package `LICENSE` with CRLF line endings.
const LICENSE_DIGEST_WINDOWS: &str =
    "93df585e5fa07ead6d47a3ab2dbdf0255782a39fe830022c0274a70394223cc8";
/// macOS / Linux release tarballs package `LICENSE` with LF line endings.
const LICENSE_DIGEST_UNIX: &str =
    "879792e89cf1bdd6a8d446033ec87e30496f97dcafc4656dc53f641509b346a6";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
}

#[derive(Clone, Copy)]
struct Artifact<'a> {
    target: &'a str,
    asset_name: &'a str,
    url: &'a str,
    kind: ArchiveKind,
    executable_name: &'a str,
    archive: &'a str,
    /// Pinned executable SHA-256 verified on extraction and every launch.
    executable: Option<&'a str>,
    license: &'a str,
}

// Official v8.1.29 GitHub release asset and binary digests across all 6 desktop targets.
// Linux targets strictly use the standard build (with dynamic library plugin support),
// never the `_no-plugin` asset.
#[cfg_attr(
    not(all(target_os = "windows", target_arch = "x86_64")),
    allow(dead_code)
)]
const ARTIFACT_WINDOWS_X64: Artifact<'static> = Artifact {
    target: "windows-x86_64",
    asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_windows_amd64.zip",
    kind: ArchiveKind::Zip,
    executable_name: "cli-proxy-api.exe",
    archive: "31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e",
    executable: Some("d6c56c8fbe15cad61906cdb35c818e7e099d9cf6b8407ebf2ba5fd9f04869232"),
    license: LICENSE_DIGEST_WINDOWS,
};

#[cfg_attr(
    not(all(target_os = "windows", target_arch = "aarch64")),
    allow(dead_code)
)]
const ARTIFACT_WINDOWS_ARM64: Artifact<'static> = Artifact {
    target: "windows-aarch64",
    asset_name: "CLIProxyAPI_8.1.29_windows_aarch64.zip",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_windows_aarch64.zip",
    kind: ArchiveKind::Zip,
    executable_name: "cli-proxy-api.exe",
    archive: "fb69c4d228992b9c2d1744091ec18dcfbccda92a8c4bd1b0c792c689b0650bef",
    executable: Some("5abfff1cc4ce51a5c9bd75cf6c89a3b4537b4dcbbc55675cc59c49a04f69b753"),
    license: LICENSE_DIGEST_WINDOWS,
};

#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    allow(dead_code)
)]
const ARTIFACT_MACOS_ARM64: Artifact<'static> = Artifact {
    target: "macos-aarch64",
    asset_name: "CLIProxyAPI_8.1.29_darwin_aarch64.tar.gz",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_darwin_aarch64.tar.gz",
    kind: ArchiveKind::TarGz,
    executable_name: "cli-proxy-api",
    archive: "cb86a78166cf96ba8f11dc350f729f7e72a66ec55af1f3bf0f4683d9b032b84f",
    executable: Some("650412b585acae08fbd7d8744823a770e532e219159c28609ffa21537c90c380"),
    license: LICENSE_DIGEST_UNIX,
};

#[cfg_attr(
    not(all(target_os = "macos", target_arch = "x86_64")),
    allow(dead_code)
)]
const ARTIFACT_MACOS_X64: Artifact<'static> = Artifact {
    target: "macos-x86_64",
    asset_name: "CLIProxyAPI_8.1.29_darwin_amd64.tar.gz",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_darwin_amd64.tar.gz",
    kind: ArchiveKind::TarGz,
    executable_name: "cli-proxy-api",
    archive: "a5e402801a2e8151f27a6947578d551e314bdf4395e314d103d07c33921dc923",
    executable: Some("15a44921076c7905bbb1eacfd480dc8a037190b8f88aae0f74809ffd29a01499"),
    license: LICENSE_DIGEST_UNIX,
};

#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    allow(dead_code)
)]
const ARTIFACT_LINUX_X64: Artifact<'static> = Artifact {
    target: "linux-x86_64",
    asset_name: "CLIProxyAPI_8.1.29_linux_amd64.tar.gz",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_linux_amd64.tar.gz",
    kind: ArchiveKind::TarGz,
    executable_name: "cli-proxy-api",
    archive: "bcc6d6e4a47312ff8cdee2e269419f80210c84b88422f53a44f6591cb7176a77",
    executable: Some("1f1c625f3628f093e4a2a8a9dcb3aca784646eefbd79cfa0299114a09ce0011c"),
    license: LICENSE_DIGEST_UNIX,
};

#[cfg_attr(
    not(all(target_os = "linux", target_arch = "aarch64")),
    allow(dead_code)
)]
const ARTIFACT_LINUX_ARM64: Artifact<'static> = Artifact {
    target: "linux-aarch64",
    asset_name: "CLIProxyAPI_8.1.29_linux_aarch64.tar.gz",
    url: "https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.1.29/CLIProxyAPI_8.1.29_linux_aarch64.tar.gz",
    kind: ArchiveKind::TarGz,
    executable_name: "cli-proxy-api",
    archive: "2b2923083189a753878780e6aa58108e5436a37af9386fc0e59296f58fc603d9",
    executable: Some("27d3fc8772440fa0661dafcc445025ecd2c7fb8aebec75db4f94f1fcb849cd0f"),
    license: LICENSE_DIGEST_UNIX,
};

static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static RESOURCE_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CoreManifest {
    version: String,
    target: String,
    asset_name: String,
    archive_sha256: String,
    executable_sha256: String,
    license_sha256: String,
    installed_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    pub installed: bool,
    pub bundled: bool,
    pub version: &'static str,
    pub path: Option<String>,
    pub platform_supported: bool,
    pub target: &'static str,
}

/// Record Tauri's application resource directory so bundled CPA archives can be located at startup.
pub fn set_resource_dir(dir: Option<PathBuf>) {
    if let Ok(mut slot) = RESOURCE_DIR.write() {
        *slot = dir;
    }
}

fn stored_resource_dir() -> Option<PathBuf> {
    RESOURCE_DIR.read().ok().and_then(|slot| slot.clone())
}

fn current_artifact() -> Option<&'static Artifact<'static>> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some(&ARTIFACT_WINDOWS_X64)
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        Some(&ARTIFACT_WINDOWS_ARM64)
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some(&ARTIFACT_MACOS_ARM64)
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some(&ARTIFACT_MACOS_X64)
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some(&ARTIFACT_LINUX_X64)
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some(&ARTIFACT_LINUX_ARM64)
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        None
    }
}

fn current_target_label() -> &'static str {
    current_artifact().map_or("unsupported", |artifact| artifact.target)
}

pub(crate) fn core_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("cpa").join("core")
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

fn is_regular_nonempty_file(path: &Path, limit: u64) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.is_file() && !is_link(&meta) && meta.len() > 0 && meta.len() <= limit)
        .unwrap_or(false)
}

fn read_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| {
        "CPA installation is incomplete; repair CPA core in Settings → Local routing".to_string()
    })?;
    if !metadata.is_file() || is_link(&metadata) || metadata.len() == 0 || metadata.len() > limit {
        return Err(
            "CPA installation contains an invalid file; existing data was preserved".into(),
        );
    }
    fs::read(path).map_err(|e| format!("Read CPA installation: {e}"))
}

fn check_payload(path: &Path, expected: &str, limit: u64) -> Result<(), String> {
    let bytes = read_regular_file(path, limit)?;
    if digest(&bytes) != expected {
        return Err(
            "CPA installation checksum does not match the pinned release; existing data was preserved"
                .into(),
        );
    }
    Ok(())
}

fn bundled_archive_candidates(
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("AGENT_PARTY_CPA_BUNDLE_DIR") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            candidates.push(dir.join(artifact.asset_name));
        }
    }
    if let Some(res_dir) = resource_dir {
        candidates.push(res_dir.join("cpa-core").join(artifact.asset_name));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join("cpa-core").join(artifact.asset_name));
            candidates.push(
                exe_dir
                    .join("resources")
                    .join("cpa-core")
                    .join(artifact.asset_name),
            );
        }
    }
    #[cfg(debug_assertions)]
    {
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("cpa-core")
                .join(artifact.asset_name),
        );
    }
    candidates.push(
        crate::config::get_app_config_dir()
            .join("cpa")
            .join("cache")
            .join(artifact.asset_name),
    );
    candidates
}

fn find_bundled_archive(resource_dir: Option<&Path>, artifact: &Artifact<'_>) -> Option<PathBuf> {
    bundled_archive_candidates(resource_dir, artifact)
        .into_iter()
        .find(|path| is_regular_nonempty_file(path, DOWNLOAD_LIMIT as u64))
}

fn read_manifest(directory: &Path) -> Result<Option<CoreManifest>, String> {
    let manifest_path = directory.join(MANIFEST_FILE);
    match fs::symlink_metadata(&manifest_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Inspect CPA manifest: {error}")),
        Ok(_) => {
            let bytes = read_regular_file(&manifest_path, MANIFEST_LIMIT)?;
            let manifest = serde_json::from_slice::<CoreManifest>(&bytes)
                .map_err(|_| "CPA installation manifest is invalid; repair CPA core".to_string())?;
            Ok(Some(manifest))
        }
    }
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Returns `Ok(true)` if `directory` holds a checksum-verified installation of `CORE_VERSION`.
/// Returns `Ok(false)` if missing or if an older release version is present (eligible for auto-upgrade).
/// Returns `Err` if files for the current version are tampered or paths are invalid.
fn verified_at(directory: &Path, artifact: &Artifact<'_>) -> Result<bool, String> {
    if !regular_directory(directory)? {
        return Ok(false);
    }
    let Some(manifest) = read_manifest(directory)? else {
        return Ok(false);
    };
    if manifest.version != CORE_VERSION {
        return Ok(false);
    }
    if manifest.target != artifact.target
        || manifest.asset_name != artifact.asset_name
        || manifest.archive_sha256 != artifact.archive
        || manifest.license_sha256 != artifact.license
        || !is_sha256_hex(&manifest.executable_sha256)
    {
        return Err(
            "CPA installation manifest does not match the pinned release; existing data was preserved"
                .into(),
        );
    }
    let expected_exe = match artifact.executable {
        Some(pinned) => {
            if manifest.executable_sha256 != pinned {
                return Err(
                    "CPA installation manifest checksum does not match the pinned release; existing data was preserved"
                        .into(),
                );
            }
            pinned
        }
        None => manifest.executable_sha256.as_str(),
    };
    check_payload(
        &directory.join(artifact.executable_name),
        expected_exe,
        EXECUTABLE_LIMIT,
    )?;
    check_payload(&directory.join("LICENSE"), artifact.license, LICENSE_LIMIT)?;
    Ok(true)
}

/// Runtime callers verify the installed bytes before creating the child process.
pub fn installed_binary() -> Result<PathBuf, String> {
    let artifact = current_artifact()
        .ok_or("CPA bundled installation is not supported on this platform/architecture")?;
    let directory = core_dir();
    if let Some(parent) = directory.parent() {
        if !regular_directory(parent)? {
            return Err("CPA core is not installed. Repair it in Settings → Local routing".into());
        }
    }
    if !verified_at(&directory, artifact)? {
        return Err("CPA core is not installed. Repair it in Settings → Local routing".into());
    }
    let exe_path = directory.join(artifact.executable_name);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::symlink_metadata(&exe_path) {
            if meta.permissions().mode() & 0o111 == 0 {
                fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("Restore CPA executable permissions: {e}"))?;
            }
        }
    }
    Ok(exe_path)
}

fn status_with_resource_dir(resource_dir: Option<&Path>) -> Result<CoreStatus, String> {
    let Some(artifact) = current_artifact() else {
        return Ok(CoreStatus {
            installed: false,
            bundled: false,
            version: CORE_VERSION,
            path: None,
            platform_supported: false,
            target: current_target_label(),
        });
    };
    let bundled = find_bundled_archive(resource_dir, artifact).is_some();
    let directory = core_dir();
    if let Some(parent) = directory.parent() {
        if !regular_directory(parent)? {
            return Ok(CoreStatus {
                installed: false,
                bundled,
                version: CORE_VERSION,
                path: None,
                platform_supported: true,
                target: artifact.target,
            });
        }
    }
    let installed = verified_at(&directory, artifact)?;
    Ok(CoreStatus {
        installed,
        bundled,
        version: CORE_VERSION,
        path: installed.then(|| {
            directory
                .join(artifact.executable_name)
                .to_string_lossy()
                .into_owned()
        }),
        platform_supported: true,
        target: artifact.target,
    })
}

fn status() -> Result<CoreStatus, String> {
    let resource_dir = stored_resource_dir();
    status_with_resource_dir(resource_dir.as_deref())
}

/// Silently extract or upgrade the bundled CPA archive into `~/.agent-party/cpa/core/`
/// when missing or outdated. Safe to run on every startup; no-op when already verified.
pub async fn ensure_bundled_core_installed_async() -> Result<CoreStatus, String> {
    let _guard = INSTALL_LOCK.lock().await;
    let resource_dir = stored_resource_dir();
    tokio::task::spawn_blocking(move || {
        ensure_bundled_core_at(&core_dir(), resource_dir.as_deref())
    })
    .await
    .map_err(|e| format!("Extract bundled CPA core: {e}"))?
}

fn ensure_bundled_core_at(
    directory: &Path,
    resource_dir: Option<&Path>,
) -> Result<CoreStatus, String> {
    let Some(artifact) = current_artifact() else {
        return Ok(CoreStatus {
            installed: false,
            bundled: false,
            version: CORE_VERSION,
            path: None,
            platform_supported: false,
            target: current_target_label(),
        });
    };
    if matches!(verified_at(directory, artifact), Ok(true)) {
        return status_with_resource_dir(resource_dir);
    }
    let Some(archive_path) = find_bundled_archive(resource_dir, artifact) else {
        return status_with_resource_dir(resource_dir);
    };
    let bytes = read_regular_file(&archive_path, DOWNLOAD_LIMIT as u64)?;
    reinstall_archive(&bytes, directory, artifact)?;
    log::info!(
        "CPA v{} core extracted from bundled archive ({})",
        CORE_VERSION,
        archive_path.display()
    );
    status_with_resource_dir(resource_dir)
}

async fn download_artifact(artifact: &Artifact<'_>) -> Result<Vec<u8>, String> {
    let mut response = crate::proxy::http_client::https_only()?
        .get(artifact.url)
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
    Ok(bytes)
}

fn checked_managed_core_dir(directory: &Path) -> Result<bool, String> {
    let parent = directory.parent().ok_or("Invalid CPA install path")?;
    if !regular_directory(parent)? {
        return Ok(false);
    }
    if !regular_directory(directory)? {
        return Ok(false);
    }
    for entry in fs::read_dir(directory).map_err(|e| format!("Inspect CPA directory: {e}"))? {
        let entry = entry.map_err(|e| format!("Inspect CPA directory entry: {e}"))?;
        let meta = fs::symlink_metadata(entry.path())
            .map_err(|e| format!("Inspect CPA file metadata: {e}"))?;
        if is_link(&meta) || meta.is_dir() {
            return Err(
                "CPA core directory contains unexpected entries; manual cleanup required".into(),
            );
        }
    }
    Ok(true)
}

#[tauri::command]
pub async fn get_cpa_core_status() -> Result<CoreStatus, String> {
    tokio::task::spawn_blocking(status)
        .await
        .map_err(|e| format!("Inspect CPA core: {e}"))?
}

/// Repair or re-extract the pinned CPA core. Prefers the bundled release archive and falls back
/// to downloading the official checksum-verified archive when running from a dev build without a
/// staged bundle. Stops and restarts the resident CPA daemon around binary replacement.
#[tauri::command]
pub async fn reinstall_cpa_core(state: tauri::State<'_, AppState>) -> Result<CoreStatus, String> {
    let _guard = INSTALL_LOCK
        .try_lock()
        .map_err(|_| "CPA core maintenance is already in progress")?;
    if state.proxy_service.is_running().await {
        return Err("Stop local routing before repairing CPA core".into());
    }
    let artifact = current_artifact()
        .ok_or("CPA bundled installation is not supported on this platform/architecture")?;

    let resource_dir = stored_resource_dir();
    let bundled_bytes = {
        let resource_dir = resource_dir.clone();
        tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
            let path = find_bundled_archive(resource_dir.as_deref(), artifact)?;
            let bytes = read_regular_file(&path, DOWNLOAD_LIMIT as u64).ok()?;
            (digest(&bytes) == artifact.archive).then_some(bytes)
        })
        .await
        .map_err(|e| format!("Inspect bundled CPA archive: {e}"))?
    };

    let bytes = match bundled_bytes {
        Some(bytes) => bytes,
        None => download_artifact(artifact).await?,
    };

    let resident_was_running = state.resident_cpa.is_running().await;
    // Stop the resident daemon so Windows does not hold an open executable lock during swap.
    let _ = state.resident_cpa.stop().await;

    let directory = core_dir();
    let install_result =
        tokio::task::spawn_blocking(move || reinstall_archive(&bytes, &directory, artifact))
            .await
            .map_err(|e| format!("Repair CPA core: {e}"))
            .and_then(|result| result.map_err(|error| format!("Repair CPA core: {error}")));
    if let Err(error) = install_result {
        if resident_was_running {
            if let Err(restart_error) = state.resident_cpa.ensure_started().await {
                return Err(format!(
                    "{error}; previous resident CPA restart failed: {restart_error}"
                ));
            }
        }
        return Err(error);
    }

    // Restart the resident daemon on the freshly verified binary.
    if let Err(error) = state.resident_cpa.ensure_started().await {
        log::warn!("Resident CPA restart after core repair failed: {error}");
    }

    get_cpa_core_status().await
}

fn is_allowed_archive_entry(name: &str, executable_name: &str) -> bool {
    name == executable_name
        || matches!(
            name,
            "LICENSE" | "config.example.yaml" | "README.md" | "README_CN.md"
        )
}

fn extract_zip_payloads(
    bytes: &[u8],
    artifact: &Artifact<'_>,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "Invalid CPA ZIP archive")?;
    let mut seen = HashSet::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| "Invalid CPA ZIP entry")?;
        if !is_allowed_archive_entry(entry.name(), artifact.executable_name)
            || entry.is_dir()
            || !seen.insert(entry.name().to_string())
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("CPA ZIP contains an unexpected path, link or duplicate entry".into());
        }
    }
    if !seen.contains(artifact.executable_name) || !seen.contains("LICENSE") {
        return Err("CPA ZIP is missing the executable or license".into());
    }

    let read_entry = |zip: &mut zip::ZipArchive<Cursor<&[u8]>>,
                      name: &str,
                      limit: u64|
     -> Result<Vec<u8>, String> {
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
        if contents.is_empty() || contents.len() as u64 > limit {
            return Err("CPA ZIP file exceeds its size limit".into());
        }
        Ok(contents)
    };

    let exe = read_entry(&mut zip, artifact.executable_name, EXECUTABLE_LIMIT)?;
    let license = read_entry(&mut zip, "LICENSE", LICENSE_LIMIT)?;
    Ok((exe, license))
}

fn parse_tar_octal(field: &[u8]) -> Result<u64, String> {
    let text = std::str::from_utf8(field)
        .map_err(|_| "Invalid CPA TAR header")?
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).map_err(|_| "Invalid CPA TAR octal field".into())
}

fn parse_tar_string(field: &[u8]) -> Result<String, String> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end])
        .map(str::to_string)
        .map_err(|_| "Invalid CPA TAR entry name".into())
}

fn verify_tar_header_checksum(header: &[u8; 512]) -> Result<(), String> {
    let expected = parse_tar_octal(&header[148..156])?;
    let mut sum: u64 = 0;
    for (idx, &byte) in header.iter().enumerate() {
        if (148..156).contains(&idx) {
            sum += u64::from(b' ');
        } else {
            sum += u64::from(byte);
        }
    }
    if sum != expected {
        return Err("Invalid CPA TAR header checksum".into());
    }
    Ok(())
}

/// Minimal, strict POSIX ustar `.tar.gz` extractor with zero extra crate dependencies.
fn extract_targz_payloads(
    bytes: &[u8],
    artifact: &Artifact<'_>,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut gz = GzDecoder::new(Cursor::new(bytes));
    let mut seen = HashSet::new();
    let mut exe_bytes: Option<Vec<u8>> = None;
    let mut license_bytes: Option<Vec<u8>> = None;
    let mut total_unpacked: u64 = 0;
    const MAX_ARCHIVE_UNPACKED: u64 = EXECUTABLE_LIMIT + 8 * 1024 * 1024;

    loop {
        let mut header = [0u8; 512];
        let mut read = 0usize;
        while read < 512 {
            let n = gz
                .read(&mut header[read..])
                .map_err(|_| "Invalid CPA TAR.GZ stream")?;
            if n == 0 {
                if read == 0 {
                    break;
                }
                return Err("Truncated CPA TAR header".into());
            }
            read += n;
        }
        if read == 0 || header.iter().all(|&b| b == 0) {
            break;
        }
        verify_tar_header_checksum(&header)?;
        let raw_name = parse_tar_string(&header[0..100])?;
        let prefix = parse_tar_string(&header[345..500])?;
        let full_name = if prefix.is_empty() {
            raw_name
        } else {
            format!("{prefix}/{raw_name}")
        };
        let normalized_name = full_name.strip_prefix("./").unwrap_or(&full_name);
        let size = parse_tar_octal(&header[124..136])?;
        let typeflag = header[156];
        let padded_size = size.div_ceil(512).saturating_mul(512);
        total_unpacked = total_unpacked
            .checked_add(size)
            .ok_or("CPA TAR.GZ size overflow")?;
        if total_unpacked > MAX_ARCHIVE_UNPACKED {
            return Err("CPA TAR.GZ exceeds total size limit".into());
        }

        // Skip PAX extended metadata headers ('x' / 'g'), reject symlinks/hardlinks/devices.
        if matches!(typeflag, b'x' | b'g') {
            if size > 64 * 1024 {
                return Err("CPA TAR.GZ PAX header too large".into());
            }
            let mut skip = vec![0u8; padded_size as usize];
            gz.read_exact(&mut skip)
                .map_err(|_| "Truncated CPA TAR PAX header")?;
            continue;
        }
        if typeflag == b'5' && (normalized_name.is_empty() || normalized_name == ".") {
            continue;
        }
        if !matches!(typeflag, 0 | b'0') {
            return Err(
                "CPA TAR.GZ contains an unexpected directory, link or special entry".into(),
            );
        }
        if normalized_name.contains("..")
            || normalized_name.starts_with('/')
            || normalized_name.contains('\\')
            || !is_allowed_archive_entry(normalized_name, artifact.executable_name)
            || !seen.insert(normalized_name.to_string())
        {
            return Err("CPA TAR.GZ contains an unexpected path, link or duplicate entry".into());
        }

        let limit = if normalized_name == artifact.executable_name {
            EXECUTABLE_LIMIT
        } else if normalized_name == "LICENSE" {
            LICENSE_LIMIT
        } else {
            4 * 1024 * 1024
        };
        if size == 0 || size > limit {
            return Err("CPA TAR.GZ file exceeds its size limit".into());
        }
        let mut content = vec![0u8; size as usize];
        gz.read_exact(&mut content)
            .map_err(|_| "Truncated CPA TAR.GZ entry content")?;
        let pad_len = (padded_size - size) as usize;
        if pad_len > 0 {
            let mut pad = [0u8; 512];
            gz.read_exact(&mut pad[..pad_len])
                .map_err(|_| "Truncated CPA TAR.GZ padding")?;
        }

        if normalized_name == artifact.executable_name {
            exe_bytes = Some(content);
        } else if normalized_name == "LICENSE" {
            license_bytes = Some(content);
        }
    }

    match (exe_bytes, license_bytes) {
        (Some(exe), Some(license)) => Ok((exe, license)),
        _ => Err("CPA TAR.GZ is missing the executable or license".into()),
    }
}

#[cfg(test)]
fn install_archive(bytes: &[u8], directory: &Path, artifact: &Artifact<'_>) -> Result<(), String> {
    install_archive_inner(bytes, directory, artifact, false)
}

fn reinstall_archive(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
) -> Result<(), String> {
    install_archive_inner(bytes, directory, artifact, true)
}

fn install_archive_inner(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
    replace: bool,
) -> Result<(), String> {
    if bytes.len() > DOWNLOAD_LIMIT || digest(bytes) != artifact.archive {
        return Err("CPA archive SHA256 mismatch; nothing was installed".into());
    }
    // Validate and extract payloads before creating any destination directory.
    let (exe_bytes, license_bytes) = match artifact.kind {
        ArchiveKind::Zip => extract_zip_payloads(bytes, artifact)?,
        ArchiveKind::TarGz => extract_targz_payloads(bytes, artifact)?,
    };

    let exe_digest = digest(&exe_bytes);
    let license_digest = digest(&license_bytes);
    if let Some(expected_exe) = artifact.executable {
        if exe_digest != expected_exe {
            return Err("CPA extracted file checksum mismatch; nothing was installed".into());
        }
    }
    if license_digest != artifact.license {
        return Err("CPA extracted license checksum mismatch; nothing was installed".into());
    }

    let parent = directory.parent().ok_or("Invalid CPA install path")?;
    if !regular_directory(parent)? {
        fs::create_dir_all(parent).map_err(|e| format!("Create CPA install directory: {e}"))?;
    }
    if regular_directory(directory)? && !replace {
        return verified_at(directory, artifact).and_then(|ok| {
            if ok {
                Ok(())
            } else {
                Err("CPA installation directory already exists with unverified contents".into())
            }
        });
    }

    let staging = tempfile::Builder::new()
        .prefix(".cpa-install-")
        .tempdir_in(parent)
        .map_err(|e| format!("Create CPA staging directory: {e}"))?;

    let exe_path = staging.path().join(artifact.executable_name);
    fs::write(&exe_path, &exe_bytes).map_err(|e| format!("Write CPA staging file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Set CPA executable permissions: {e}"))?;
    }
    fs::write(staging.path().join("LICENSE"), &license_bytes)
        .map_err(|e| format!("Write CPA staging file: {e}"))?;
    let manifest = CoreManifest {
        version: CORE_VERSION.to_string(),
        target: artifact.target.to_string(),
        asset_name: artifact.asset_name.to_string(),
        archive_sha256: artifact.archive.to_string(),
        executable_sha256: exe_digest,
        license_sha256: license_digest,
        installed_at: chrono::Utc::now().to_rfc3339(),
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|_| "Encode CPA manifest".to_string())?;
    fs::write(staging.path().join(MANIFEST_FILE), manifest_bytes)
        .map_err(|e| format!("Write CPA manifest: {e}"))?;

    if replace {
        return replace_staged_installation(staging.path(), directory);
    }

    if fs::symlink_metadata(directory).is_ok() {
        return Err("CPA install destination changed; existing data was preserved".into());
    }
    fs::rename(staging.path(), directory).map_err(|e| format!("Publish CPA installation: {e}"))?;
    Ok(())
}

fn replace_staged_installation(staging: &Path, directory: &Path) -> Result<(), String> {
    if !checked_managed_core_dir(directory)? {
        return fs::rename(staging, directory)
            .map_err(|e| format!("Publish CPA installation: {e}"));
    }
    let parent = directory.parent().ok_or("Invalid CPA install path")?;
    let backup = tempfile::Builder::new()
        .prefix(".cpa-backup-")
        .tempdir_in(parent)
        .map_err(|e| format!("Create CPA backup directory: {e}"))?;
    let previous = backup.path().join("previous");
    fs::rename(directory, &previous).map_err(|e| format!("Back up CPA installation: {e}"))?;

    if let Err(publish_error) = fs::rename(staging, directory) {
        let restore = match fs::symlink_metadata(directory) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::rename(&previous, directory)
            }
            Ok(_) => Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "CPA installation destination changed",
            )),
            Err(error) => Err(error),
        };
        if let Err(restore_error) = restore {
            let preserved = backup.keep().join("previous");
            return Err(format!(
                "Publish CPA installation: {publish_error}; restore failed: {restore_error}; previous installation preserved at {}",
                preserved.display()
            ));
        }
        return Err(format!(
            "Publish CPA installation: {publish_error}; previous installation restored"
        ));
    }
    backup
        .close()
        .map_err(|e| format!("Remove previous CPA installation: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    fn zip_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn tar_header(name: &str, size: usize, typeflag: u8) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000755\0");
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        let size_octal = format!("{size:011o}\0");
        h[124..136].copy_from_slice(size_octal.as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[148..156].copy_from_slice(b"        ");
        h[156] = typeflag;
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        let sum: u64 = h.iter().map(|&b| u64::from(b)).sum();
        let sum_octal = format!("{sum:06o}\0 ");
        h[148..156].copy_from_slice(sum_octal.as_bytes());
        h
    }

    fn targz_archive(entries: &[(&str, &[u8], u8)]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, bytes, typeflag) in entries {
            tar.extend_from_slice(&tar_header(name, bytes.len(), *typeflag));
            tar.extend_from_slice(bytes);
            let rem = bytes.len() % 512;
            if rem != 0 {
                tar.resize(tar.len() + (512 - rem), 0);
            }
        }
        tar.resize(tar.len() + 1024, 0);
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn verifies_zip_installs_idempotently_and_preserves_existing_data() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        let bytes = zip_archive(&[("cli-proxy-api.exe", b"binary"), ("LICENSE", b"license")]);
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &digest(&bytes),
            executable: Some(&digest(b"binary")),
            license: &digest(b"license"),
        };
        install_archive(&bytes, &target, &artifact).unwrap();
        install_archive(&bytes, &target, &artifact).unwrap();
        assert!(verified_at(&target, &artifact).unwrap());
        fs::write(target.join("cli-proxy-api.exe"), b"user-data").unwrap();
        assert!(install_archive(&bytes, &target, &artifact).is_err());
        assert_eq!(
            fs::read(target.join("cli-proxy-api.exe")).unwrap(),
            b"user-data"
        );
    }

    #[test]
    fn reinstall_preserves_working_core_until_replacement_is_verified() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        let original = zip_archive(&[("cli-proxy-api.exe", b"original"), ("LICENSE", b"license")]);
        let original_artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &digest(&original),
            executable: Some(&digest(b"original")),
            license: &digest(b"license"),
        };
        install_archive(&original, &target, &original_artifact).unwrap();

        assert!(reinstall_archive(b"invalid download", &target, &original_artifact).is_err());
        assert!(verified_at(&target, &original_artifact).unwrap());

        let missing_license = zip_archive(&[("cli-proxy-api.exe", b"replacement")]);
        let replacement = zip_archive(&[
            ("cli-proxy-api.exe", b"replacement"),
            ("LICENSE", b"license"),
        ]);
        let replacement_artifact = Artifact {
            archive: &digest(&replacement),
            executable: Some(&digest(b"replacement")),
            ..original_artifact
        };
        let invalid_artifact = Artifact {
            archive: &digest(&missing_license),
            ..replacement_artifact
        };
        assert!(reinstall_archive(&missing_license, &target, &invalid_artifact).is_err());
        assert!(verified_at(&target, &original_artifact).unwrap());

        reinstall_archive(&replacement, &target, &replacement_artifact).unwrap();
        assert!(verified_at(&target, &replacement_artifact).unwrap());
        assert_eq!(
            fs::read(target.join("cli-proxy-api.exe")).unwrap(),
            b"replacement"
        );
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn failed_reinstall_publish_restores_previous_directory() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        let bytes = zip_archive(&[("cli-proxy-api.exe", b"original"), ("LICENSE", b"license")]);
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &digest(&bytes),
            executable: Some(&digest(b"original")),
            license: &digest(b"license"),
        };
        install_archive(&bytes, &target, &artifact).unwrap();

        let error =
            replace_staged_installation(&temp.path().join("missing-staging"), &target).unwrap_err();
        assert!(error.contains("previous installation restored"));
        assert!(verified_at(&target, &artifact).unwrap());
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn older_manifest_version_is_treated_as_unverified_for_upgrade() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        let bytes = zip_archive(&[("cli-proxy-api.exe", b"binary"), ("LICENSE", b"license")]);
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &digest(&bytes),
            executable: Some(&digest(b"binary")),
            license: &digest(b"license"),
        };
        install_archive(&bytes, &target, &artifact).unwrap();
        // Simulate an older installed version manifest
        let mut manifest: CoreManifest =
            serde_json::from_slice(&fs::read(target.join(MANIFEST_FILE)).unwrap()).unwrap();
        manifest.version = "8.1.3".into();
        fs::write(
            target.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        assert!(!verified_at(&target, &artifact).unwrap());
        // Atomic upgrade replaces the older version cleanly
        reinstall_archive(&bytes, &target, &artifact).unwrap();
        assert!(verified_at(&target, &artifact).unwrap());
    }

    #[test]
    fn verifies_targz_cross_platform_install() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        let bytes = targz_archive(&[
            ("./cli-proxy-api", b"unix-binary", b'0'),
            ("./LICENSE", b"license-text", b'0'),
            ("README.md", b"readme", b'0'),
        ]);
        let artifact = Artifact {
            target: "linux-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_linux_amd64.tar.gz",
            url: "https://example.invalid/cpa.tar.gz",
            kind: ArchiveKind::TarGz,
            executable_name: "cli-proxy-api",
            archive: &digest(&bytes),
            executable: None,
            license: &digest(b"license-text"),
        };
        install_archive(&bytes, &target, &artifact).unwrap();
        assert!(verified_at(&target, &artifact).unwrap());

        fs::write(target.join("cli-proxy-api"), b"tampered").unwrap();
        assert!(verified_at(&target, &artifact).is_err());
    }

    #[test]
    fn rejects_bad_digest_unsafe_paths_links_and_missing_license_before_install() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("cpa/core");
        assert!(install_archive(b"wrong", &target, &ARTIFACT_WINDOWS_X64).is_err());

        for entries in [
            vec![
                ("../cli-proxy-api.exe", b"binary".as_slice()),
                ("LICENSE", b"license"),
            ],
            vec![("cli-proxy-api.exe", b"binary".as_slice())],
        ] {
            let bytes = zip_archive(&entries);
            let artifact = Artifact {
                target: "windows-x86_64",
                asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
                url: "https://example.invalid/cpa.zip",
                kind: ArchiveKind::Zip,
                executable_name: "cli-proxy-api.exe",
                archive: &digest(&bytes),
                executable: Some(&digest(b"binary")),
                license: &digest(b"license"),
            };
            assert!(install_archive(&bytes, &target, &artifact).is_err());
            assert!(!target.exists());
        }

        let symlink_tar = targz_archive(&[
            ("cli-proxy-api", b"binary", b'2'),
            ("LICENSE", b"license", b'0'),
        ]);
        let artifact = Artifact {
            target: "macos-aarch64",
            asset_name: "CLIProxyAPI_8.1.29_darwin_aarch64.tar.gz",
            url: "https://example.invalid/cpa.tar.gz",
            kind: ArchiveKind::TarGz,
            executable_name: "cli-proxy-api",
            archive: &digest(&symlink_tar),
            executable: None,
            license: &digest(b"license"),
        };
        assert!(install_archive(&symlink_tar, &target, &artifact).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn all_platform_artifacts_have_pinned_hex_digests_plugin_support_and_os_license_checksums() {
        let all = [
            ARTIFACT_WINDOWS_X64,
            ARTIFACT_WINDOWS_ARM64,
            ARTIFACT_MACOS_ARM64,
            ARTIFACT_MACOS_X64,
            ARTIFACT_LINUX_X64,
            ARTIFACT_LINUX_ARM64,
        ];
        let mut targets = HashSet::new();
        for artifact in all {
            assert!(targets.insert(artifact.target));
            assert!(
                !artifact.asset_name.contains("_no-plugin"),
                "must bundle standard plugin-capable build: {}",
                artifact.asset_name
            );
            assert!(
                artifact.url.ends_with(artifact.asset_name),
                "url must match asset_name: {}",
                artifact.url
            );
            assert!(
                artifact.asset_name.contains(CORE_VERSION),
                "asset_name must match CORE_VERSION: {}",
                artifact.asset_name
            );
            assert!(is_sha256_hex(artifact.archive), "{}", artifact.target);
            let exe = artifact
                .executable
                .expect("all targets must pin executable sha256");
            assert!(is_sha256_hex(exe), "{}", artifact.target);
            assert!(is_sha256_hex(artifact.license), "{}", artifact.target);
            if artifact.target.starts_with("windows-") {
                assert_eq!(artifact.kind, ArchiveKind::Zip);
                assert_eq!(artifact.executable_name, "cli-proxy-api.exe");
                assert_eq!(artifact.license, LICENSE_DIGEST_WINDOWS);
            } else {
                assert_eq!(artifact.kind, ArchiveKind::TarGz);
                assert_eq!(artifact.executable_name, "cli-proxy-api");
                assert_eq!(artifact.license, LICENSE_DIGEST_UNIX);
            }
        }
    }
}
