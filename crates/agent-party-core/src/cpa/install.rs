//! Bundled auto-extraction, online version updates, and checksum-verified lifecycle
//! maintenance of the local CPA core.
use super::CORE_VERSION;
use crate::store::AppState;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::RwLock,
    time::Duration,
};

pub(crate) const DOWNLOAD_LIMIT: usize = 64 * 1024 * 1024;
const EXECUTABLE_LIMIT: u64 = 128 * 1024 * 1024;
const LICENSE_LIMIT: u64 = 32 * 1024;
const MANIFEST_LIMIT: u64 = 4 * 1024;
const BUNDLED_CHECKSUMS_LIMIT: u64 = 16 * 1024;
const MANIFEST_FILE: &str = ".core-manifest.json";
const BUNDLED_CHECKSUMS_FILE: &str = "bundled-checksums.json";
const BUNDLED_HANDLED_VERSION_FILE: &str = ".bundled-core-handled";
/// Windows release ZIPs package `LICENSE` with CRLF line endings.
const LICENSE_DIGEST_WINDOWS: &str =
    "93df585e5fa07ead6d47a3ab2dbdf0255782a39fe830022c0274a70394223cc8";
/// macOS / Linux release tarballs package `LICENSE` with LF line endings.
const LICENSE_DIGEST_UNIX: &str =
    "879792e89cf1bdd6a8d446033ec87e30496f97dcafc4656dc53f641509b346a6";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArchiveKind {
    Zip,
    TarGz,
}

impl ArchiveKind {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Artifact<'a> {
    pub(crate) target: &'a str,
    pub(crate) asset_name: &'a str,
    pub(crate) url: &'a str,
    pub(crate) kind: ArchiveKind,
    pub(crate) executable_name: &'a str,
    pub(crate) archive: &'a str,
    /// Pinned executable SHA-256 verified on extraction and every launch.
    pub(crate) executable: Option<&'a str>,
    pub(crate) license: &'a str,
}

impl Artifact<'_> {
    pub(crate) fn release_asset_name(&self, version: &str) -> Option<String> {
        let normalized = normalize_version_bare(version);
        if normalized.is_empty() {
            return None;
        }
        let (os, arch) = match self.target {
            "windows-x86_64" => ("windows", "amd64"),
            "windows-aarch64" => ("windows", "aarch64"),
            "macos-aarch64" => ("darwin", "aarch64"),
            "macos-x86_64" => ("darwin", "amd64"),
            "linux-x86_64" => ("linux", "amd64"),
            "linux-aarch64" => ("linux", "aarch64"),
            _ => return None,
        };
        Some(format!(
            "CLIProxyAPI_{normalized}_{os}_{arch}.{}",
            self.kind.extension()
        ))
    }
}

/// Minimal SemVer 2.0.0 parser and comparator (zero external dependencies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SemVer {
    pub(crate) major: u64,
    pub(crate) minor: u64,
    pub(crate) patch: u64,
    pub(crate) pre: Vec<PreIdent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreIdent {
    Numeric(u64),
    AlphaNumeric(String),
}

impl Ord for PreIdent {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNumeric(_)) => Ordering::Less,
            (Self::AlphaNumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNumeric(a), Self::AlphaNumeric(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreIdent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl SemVer {
    pub(crate) fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }

    pub(crate) fn canonical(&self) -> String {
        if self.pre.is_empty() {
            format!("{}.{}.{}", self.major, self.minor, self.patch)
        } else {
            let pre: Vec<String> = self
                .pre
                .iter()
                .map(|item| match item {
                    PreIdent::Numeric(n) => n.to_string(),
                    PreIdent::AlphaNumeric(s) => s.clone(),
                })
                .collect();
            format!(
                "{}.{}.{}-{}",
                self.major,
                self.minor,
                self.patch,
                pre.join(".")
            )
        }
    }
}

pub(crate) fn normalize_version_bare(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
}

pub(crate) fn parse_semver(raw: &str) -> Option<SemVer> {
    let bare = normalize_version_bare(raw);
    let without_build = bare.split_once('+').map_or(bare, |(v, _)| v);
    let (core, pre_part) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre_part {
        None => Vec::new(),
        Some(raw_pre) => {
            if raw_pre.is_empty() {
                return None;
            }
            let mut idents = Vec::new();
            for seg in raw_pre.split('.') {
                if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return None;
                }
                if seg.bytes().all(|b| b.is_ascii_digit()) {
                    idents.push(PreIdent::Numeric(seg.parse::<u64>().ok()?));
                } else {
                    idents.push(PreIdent::AlphaNumeric(seg.to_string()));
                }
            }
            idents
        }
    };
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

pub(crate) fn is_supported_cpa_v8_version(ver: &SemVer) -> bool {
    ver.major >= 8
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

pub(crate) static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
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

/// Digests for macOS `.app`-bundled CPA tarballs whose `cli-proxy-api` Mach-O binary was
/// re-signed with the app's Apple Developer ID & Hardened Runtime entitlements prior to
/// notarization. This file lives inside `Contents/Resources/cpa-core/` and is sealed by
/// the `.app` bundle's own Apple code signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundledChecksumEntry {
    asset_name: String,
    archive_sha256: String,
    executable_sha256: String,
    license_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundledChecksums {
    version: String,
    entries: Vec<BundledChecksumEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpectedDigests {
    pub(crate) archive: String,
    pub(crate) executable: Option<String>,
    pub(crate) license: Option<String>,
}

impl ExpectedDigests {
    pub(crate) fn from_artifact(artifact: &Artifact<'_>) -> Self {
        Self {
            archive: artifact.archive.to_string(),
            executable: artifact.executable.map(str::to_string),
            license: Some(artifact.license.to_string()),
        }
    }

    pub(crate) fn archive_only(archive_sha256: String) -> Self {
        Self {
            archive: archive_sha256,
            executable: None,
            license: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    pub installed: bool,
    pub bundled: bool,
    pub version: String,
    pub bundled_version: &'static str,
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

pub(crate) fn stored_resource_dir() -> Option<PathBuf> {
    RESOURCE_DIR.read().ok().and_then(|slot| slot.clone())
}

pub(crate) fn current_artifact() -> Option<&'static Artifact<'static>> {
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
                .join("../..")
                .join("src-tauri")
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

/// Read signed-bundle digests from `<resource_dir>/cpa-core/bundled-checksums.json` on macOS.
/// Only macOS `.app` bundles re-sign the bundled `cli-proxy-api` binary for Apple notarization;
/// Windows, Linux, and online downloads always use the hardcoded upstream digests.
#[cfg(target_os = "macos")]
fn discover_macos_app_resource_dir() -> Option<PathBuf> {
    if cfg!(test) || crate::config::test_home_override().is_some() {
        return None;
    }
    if let Ok(exe) = std::env::current_exe() {
        let exe_str = exe.to_string_lossy();
        if let Some(pos) = exe_str.find(".app/Contents/") {
            let candidate = PathBuf::from(&exe_str[..pos + 4])
                .join("Contents")
                .join("Resources");
            if candidate
                .join("cpa-core")
                .join(BUNDLED_CHECKSUMS_FILE)
                .is_file()
            {
                return Some(candidate);
            }
        }
    }
    let home = crate::config::get_home_dir();
    for app_dir in [
        PathBuf::from("/Applications/Agent Party.app"),
        home.join("Applications").join("Agent Party.app"),
    ] {
        let candidate = app_dir.join("Contents").join("Resources");
        if candidate
            .join("cpa-core")
            .join(BUNDLED_CHECKSUMS_FILE)
            .is_file()
        {
            return Some(candidate);
        }
    }
    None
}

fn read_macos_bundled_digests(
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Result<Option<ExpectedDigests>, String> {
    if !artifact.target.starts_with("macos-") {
        return Ok(None);
    }
    #[cfg(target_os = "macos")]
    let discovered = if resource_dir.is_none() {
        discover_macos_app_resource_dir()
    } else {
        None
    };
    #[cfg(not(target_os = "macos"))]
    let discovered: Option<PathBuf> = None;

    let Some(res_dir) = resource_dir.or(discovered.as_deref()) else {
        return Ok(None);
    };
    let checksums_path = res_dir.join("cpa-core").join(BUNDLED_CHECKSUMS_FILE);
    match fs::symlink_metadata(&checksums_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Inspect bundled CPA checksums: {error}")),
        Ok(_) => {}
    }

    let bytes = read_regular_file(&checksums_path, BUNDLED_CHECKSUMS_LIMIT)?;
    let parsed: BundledChecksums = serde_json::from_slice(&bytes)
        .map_err(|_| "Bundled CPA checksums manifest is invalid".to_string())?;
    if parsed.version != CORE_VERSION {
        return Err("Bundled CPA checksums version does not match the pinned release".into());
    }
    let Some(entry) = parsed
        .entries
        .into_iter()
        .find(|item| item.asset_name == artifact.asset_name)
    else {
        return Err("Bundled CPA checksums manifest is missing the current platform entry".into());
    };
    if !is_sha256_hex(&entry.archive_sha256)
        || !is_sha256_hex(&entry.executable_sha256)
        || entry.license_sha256 != artifact.license
    {
        return Err("Bundled CPA checksums manifest contains invalid digests".into());
    }

    Ok(Some(ExpectedDigests {
        archive: entry.archive_sha256,
        executable: Some(entry.executable_sha256),
        license: Some(artifact.license.to_string()),
    }))
}

fn expected_digests_for_resource_dir(
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Result<ExpectedDigests, String> {
    if let Some(digests) = read_macos_bundled_digests(resource_dir, artifact)? {
        return Ok(digests);
    }
    Ok(ExpectedDigests::from_artifact(artifact))
}

fn digests_for_archive_path(
    archive_path: &Path,
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Result<ExpectedDigests, String> {
    if let Some(res_dir) = resource_dir {
        if archive_path == res_dir.join("cpa-core").join(artifact.asset_name) {
            return expected_digests_for_resource_dir(Some(res_dir), artifact);
        }
    }
    Ok(ExpectedDigests::from_artifact(artifact))
}

/// Read the manifest version installed in `directory`, if present and valid JSON.
pub(crate) fn manifest_version_in(directory: &Path) -> Option<String> {
    read_manifest(directory).ok().flatten().map(|m| m.version)
}

/// Read the currently verified installed CPA version from the managed core directory.
pub(crate) fn installed_version() -> Option<String> {
    manifest_version_in(&core_dir())
}

fn bundled_version_handled(parent: &Path, bundled_version: &str) -> bool {
    let Some(expected) = parse_semver(bundled_version) else {
        return false;
    };
    fs::read_to_string(parent.join(BUNDLED_HANDLED_VERSION_FILE))
        .ok()
        .and_then(|raw| parse_semver(&raw))
        .is_some_and(|recorded| recorded == expected)
}

pub(crate) fn mark_bundled_version_handled(parent: &Path, bundled_version: &str) {
    if !regular_directory(parent).unwrap_or(false) {
        return;
    }
    let path = parent.join(BUNDLED_HANDLED_VERSION_FILE);
    let _ = fs::write(path, bundled_version);
}

/// Returns `Ok(true)` if `directory` holds a checksum-verified installation (either the pinned
/// bundled `CORE_VERSION` or a checksum-verified online v8+ release).
/// Returns `Ok(false)` if missing or if an older release version is eligible for automatic
/// bundled upgrade.
/// Returns `Err` if installed files are tampered or paths are invalid.
#[cfg(test)]
fn verified_at(directory: &Path, artifact: &Artifact<'_>) -> Result<bool, String> {
    verified_at_with_digests(
        directory,
        artifact,
        &ExpectedDigests::from_artifact(artifact),
    )
}

fn verified_at_with_digests(
    directory: &Path,
    artifact: &Artifact<'_>,
    expected: &ExpectedDigests,
) -> Result<bool, String> {
    if !regular_directory(directory)? {
        return Ok(false);
    }
    let Some(manifest) = read_manifest(directory)? else {
        return Ok(false);
    };
    if manifest.version != CORE_VERSION {
        let Some(installed_ver) = parse_semver(&manifest.version) else {
            return Ok(false);
        };
        if !is_supported_cpa_v8_version(&installed_ver) {
            return Ok(false);
        }
        let bundled_ver = parse_semver(CORE_VERSION);
        let handled = directory
            .parent()
            .is_some_and(|parent| bundled_version_handled(parent, CORE_VERSION));
        // If a newer bundled core arrived with an app upgrade and wasn't explicitly handled yet,
        // mark the older install as eligible for automatic bundled upgrade.
        if bundled_ver
            .as_ref()
            .is_some_and(|bundled| &installed_ver < bundled)
            && !handled
        {
            return Ok(false);
        }
        let expected_asset = artifact
            .release_asset_name(&manifest.version)
            .ok_or_else(|| "Unsupported CPA platform target".to_string())?;
        if manifest.target != artifact.target
            || manifest.asset_name != expected_asset
            || manifest.asset_name.contains("_no-plugin")
            || !is_sha256_hex(&manifest.archive_sha256)
            || !is_sha256_hex(&manifest.executable_sha256)
            || !is_sha256_hex(&manifest.license_sha256)
        {
            return Err("CPA installation manifest is invalid; existing data was preserved".into());
        }
        check_payload(
            &directory.join(artifact.executable_name),
            &manifest.executable_sha256,
            EXECUTABLE_LIMIT,
        )?;
        check_payload(
            &directory.join("LICENSE"),
            &manifest.license_sha256,
            LICENSE_LIMIT,
        )?;
        return Ok(true);
    }
    let expected_license = expected.license.as_deref().unwrap_or(artifact.license);
    if manifest.target != artifact.target
        || manifest.asset_name != artifact.asset_name
        || manifest.license_sha256 != expected_license
        || !is_sha256_hex(&manifest.executable_sha256)
    {
        return Err(
            "CPA installation manifest does not match the pinned release; existing data was preserved"
                .into(),
        );
    }
    if manifest.archive_sha256 != expected.archive {
        // On macOS, smoothly upgrade an intact upstream-unsigned install of the same
        // CORE_VERSION when a notarized `.app` bundle provides a signed archive.
        let is_intact_upstream_install = artifact.target.starts_with("macos-")
            && manifest.archive_sha256 == artifact.archive
            && artifact
                .executable
                .is_some_and(|exe| manifest.executable_sha256 == exe)
            && check_payload(
                &directory.join(artifact.executable_name),
                &manifest.executable_sha256,
                EXECUTABLE_LIMIT,
            )
            .is_ok()
            && check_payload(&directory.join("LICENSE"), artifact.license, LICENSE_LIMIT).is_ok();
        if is_intact_upstream_install {
            return Ok(false);
        }
        return Err(
            "CPA installation manifest does not match the pinned release; existing data was preserved"
                .into(),
        );
    }
    let expected_exe = match expected.executable.as_deref() {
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
    check_payload(&directory.join("LICENSE"), expected_license, LICENSE_LIMIT)?;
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
    let resource_dir = stored_resource_dir();
    let expected = expected_digests_for_resource_dir(resource_dir.as_deref(), artifact)?;
    if !verified_at_with_digests(&directory, artifact, &expected)? {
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
            version: CORE_VERSION.to_string(),
            bundled_version: CORE_VERSION,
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
                version: CORE_VERSION.to_string(),
                bundled_version: CORE_VERSION,
                path: None,
                platform_supported: true,
                target: artifact.target,
            });
        }
    }
    let expected = expected_digests_for_resource_dir(resource_dir, artifact)?;
    let installed = verified_at_with_digests(&directory, artifact, &expected)?;
    let version = if installed {
        manifest_version_in(&directory).unwrap_or_else(|| CORE_VERSION.to_string())
    } else {
        CORE_VERSION.to_string()
    };
    Ok(CoreStatus {
        installed,
        bundled,
        version,
        bundled_version: CORE_VERSION,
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
            version: CORE_VERSION.to_string(),
            bundled_version: CORE_VERSION,
            path: None,
            platform_supported: false,
            target: current_target_label(),
        });
    };
    ensure_bundled_core_for_artifact(directory, resource_dir, artifact)?;
    status_with_resource_dir(resource_dir)
}

fn ensure_bundled_core_for_artifact(
    directory: &Path,
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Result<(), String> {
    let expected = expected_digests_for_resource_dir(resource_dir, artifact)?;
    if matches!(
        verified_at_with_digests(directory, artifact, &expected),
        Ok(true)
    ) {
        if let Some(parent) = directory.parent() {
            if !bundled_version_handled(parent, CORE_VERSION) {
                mark_bundled_version_handled(parent, CORE_VERSION);
            }
        }
        return Ok(());
    }
    let Some(archive_path) = find_bundled_archive(resource_dir, artifact) else {
        return Ok(());
    };
    let archive_expected = digests_for_archive_path(&archive_path, resource_dir, artifact)?;
    let bytes = read_regular_file(&archive_path, DOWNLOAD_LIMIT as u64)?;
    reinstall_archive_with_digests(&bytes, directory, artifact, &archive_expected)?;
    if let Some(parent) = directory.parent() {
        mark_bundled_version_handled(parent, CORE_VERSION);
    }
    log::info!(
        "CPA v{} core extracted from bundled archive ({})",
        CORE_VERSION,
        archive_path.display()
    );
    Ok(())
}

pub(crate) fn load_verified_bundled_payload(
    resource_dir: Option<&Path>,
    artifact: &Artifact<'_>,
) -> Option<(Vec<u8>, ExpectedDigests)> {
    let path = find_bundled_archive(resource_dir, artifact)?;
    let expected = digests_for_archive_path(&path, resource_dir, artifact).ok()?;
    let bytes = read_regular_file(&path, DOWNLOAD_LIMIT as u64).ok()?;
    (digest(&bytes) == expected.archive).then_some((bytes, expected))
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

pub async fn get_cpa_core_status() -> Result<CoreStatus, String> {
    tokio::task::spawn_blocking(status)
        .await
        .map_err(|e| format!("Inspect CPA core: {e}"))?
}

/// Repair or re-extract the bundled CPA core. Prefers the bundled release archive and falls back
/// to downloading the official checksum-verified archive when running from a dev build without a
/// staged bundle. Stops and restarts the resident CPA daemon around binary replacement, rolling
/// back automatically if the repaired binary fails startup verification.
pub async fn reinstall_cpa_core(state: &AppState) -> Result<CoreStatus, String> {
    if state.resident_cpa.server_config().await.is_remote() {
        return Err("远程 CPA 模式下不支持修复本地内核".into());
    }
    let _guard = INSTALL_LOCK
        .try_lock()
        .map_err(|_| "CPA core maintenance is already in progress")?;
    let artifact = current_artifact()
        .ok_or("CPA bundled installation is not supported on this platform/architecture")?;

    let resource_dir = stored_resource_dir();
    let bundled_payload = {
        let resource_dir = resource_dir.clone();
        tokio::task::spawn_blocking(move || {
            load_verified_bundled_payload(resource_dir.as_deref(), artifact)
        })
        .await
        .map_err(|e| format!("Inspect bundled CPA archive: {e}"))?
    };

    let (bytes, expected) = match bundled_payload {
        Some(payload) => payload,
        None => (
            download_artifact(artifact).await?,
            ExpectedDigests::from_artifact(artifact),
        ),
    };

    let directory = core_dir();
    let staged = tokio::task::spawn_blocking(move || {
        stage_verified_archive_for_version(
            &bytes,
            &directory,
            artifact,
            CORE_VERSION,
            artifact.asset_name,
            &expected,
        )
    })
    .await
    .map_err(|e| format!("Repair CPA core: {e}"))?
    .map_err(|e| format!("Repair CPA core: {e}"))?;

    apply_staged_core_with_resident_restart(state, staged, CORE_VERSION).await?;
    get_cpa_core_status().await
}

/// Apply a verified staged CPA directory with atomic backup, resident restart verification,
/// and automatic rollback to the previous working version if startup verification fails.
pub(crate) async fn apply_staged_core_with_resident_restart(
    state: &AppState,
    staged: StagedCoreDir,
    target_version: &str,
) -> Result<(), String> {
    let resident_was_running = state.resident_cpa.is_running().await;
    // Stop the resident daemon so Windows does not hold an open executable lock during swap.
    let _ = state.resident_cpa.stop().await;

    let directory = core_dir();
    let swap = tokio::task::spawn_blocking(move || publish_staged_core(staged, &directory))
        .await
        .map_err(|e| format!("Publish CPA core: {e}"))?;

    let swap = match swap {
        Ok(swap) => swap,
        Err(error) => {
            if resident_was_running {
                if let Err(restart_error) = state.resident_cpa.ensure_started().await {
                    crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
                    return Err(format!(
                        "{error}; previous resident CPA restart failed: {restart_error}"
                    ));
                }
            }
            crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
            return Err(error);
        }
    };

    // Always start and verify the newly installed binary in local mode so broken kernels
    // are caught immediately and rolled back.
    if let Err(start_error) = state.resident_cpa.ensure_started().await {
        let _ = state.resident_cpa.stop().await;
        if swap.has_backup() {
            let rollback_res = tokio::task::spawn_blocking(move || swap.rollback())
                .await
                .map_err(|e| format!("Rollback CPA core: {e}"))
                .and_then(|res| res);
            match rollback_res {
                Ok(()) => {
                    if resident_was_running {
                        let _ = state.resident_cpa.ensure_started().await;
                        let _ =
                            crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa)
                                .await;
                    }
                    crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
                    return Err(format!(
                        "CPA v{target_version} 启动验证失败，已自动回滚至上一版本：{start_error}"
                    ));
                }
                Err(rb_err) => {
                    crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
                    return Err(format!(
                        "CPA v{target_version} 启动验证失败（{start_error}），且回滚失败：{rb_err}"
                    ));
                }
            }
        }
        crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
        return Err(format!(
            "CPA v{target_version} 已安装，但启动验证失败：{start_error}"
        ));
    }

    let parent = core_dir().parent().map(Path::to_path_buf);
    let _ = tokio::task::spawn_blocking(move || {
        let _ = swap.commit();
        if let Some(parent) = parent {
            mark_bundled_version_handled(&parent, CORE_VERSION);
        }
    })
    .await;

    if let Err(error) =
        crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
    {
        log::warn!("CPA core updated to v{target_version}, but provider pool sync failed: {error}");
    }
    crate::events::emit("cpa-resident-status-changed", serde_json::Value::Null);
    Ok(())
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
    install_archive_inner(
        bytes,
        directory,
        artifact,
        &ExpectedDigests::from_artifact(artifact),
        false,
    )
}

#[cfg(test)]
fn reinstall_archive(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
) -> Result<(), String> {
    reinstall_archive_with_digests(
        bytes,
        directory,
        artifact,
        &ExpectedDigests::from_artifact(artifact),
    )
}

fn reinstall_archive_with_digests(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
    expected: &ExpectedDigests,
) -> Result<(), String> {
    install_archive_inner(bytes, directory, artifact, expected, true)
}

pub(crate) struct StagedCoreDir {
    tempdir: tempfile::TempDir,
}

impl StagedCoreDir {
    pub(crate) fn path(&self) -> &Path {
        self.tempdir.path()
    }
}

pub(crate) struct PublishedCoreSwap {
    directory: PathBuf,
    backup: Option<tempfile::TempDir>,
}

impl PublishedCoreSwap {
    pub(crate) fn has_backup(&self) -> bool {
        self.backup.is_some()
    }

    pub(crate) fn commit(self) -> Result<(), String> {
        if let Some(backup) = self.backup {
            backup
                .close()
                .map_err(|e| format!("Remove previous CPA installation: {e}"))?;
        }
        Ok(())
    }

    pub(crate) fn rollback(self) -> Result<(), String> {
        let Some(backup) = self.backup else {
            return Ok(());
        };
        let previous = backup.path().join("previous");
        if fs::symlink_metadata(&self.directory).is_ok() {
            if let Err(err) = fs::remove_dir_all(&self.directory) {
                let preserved = backup.keep().join("previous");
                return Err(format!(
                    "Remove failed CPA installation: {err}; previous installation preserved at {}",
                    preserved.display()
                ));
            }
        }
        if let Err(err) = fs::rename(&previous, &self.directory) {
            let preserved = backup.keep().join("previous");
            return Err(format!(
                "Restore previous CPA installation: {err}; previous installation preserved at {}",
                preserved.display()
            ));
        }
        let _ = backup.close();
        Ok(())
    }
}

pub(crate) fn stage_verified_archive_for_version(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
    version: &str,
    asset_name: &str,
    expected: &ExpectedDigests,
) -> Result<StagedCoreDir, String> {
    if bytes.len() > DOWNLOAD_LIMIT || digest(bytes) != expected.archive {
        return Err("CPA archive SHA256 mismatch; nothing was installed".into());
    }
    // Validate and extract payloads before creating any destination directory.
    let (exe_bytes, license_bytes) = match artifact.kind {
        ArchiveKind::Zip => extract_zip_payloads(bytes, artifact)?,
        ArchiveKind::TarGz => extract_targz_payloads(bytes, artifact)?,
    };

    let exe_digest = digest(&exe_bytes);
    let license_digest = digest(&license_bytes);
    if let Some(expected_exe) = expected.executable.as_deref() {
        if exe_digest != expected_exe {
            return Err("CPA extracted file checksum mismatch; nothing was installed".into());
        }
    }
    if let Some(expected_license) = expected.license.as_deref() {
        if license_digest != expected_license {
            return Err("CPA extracted license checksum mismatch; nothing was installed".into());
        }
    }

    let parent = directory.parent().ok_or("Invalid CPA install path")?;
    if !regular_directory(parent)? {
        fs::create_dir_all(parent).map_err(|e| format!("Create CPA install directory: {e}"))?;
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
        version: normalize_version_bare(version).to_string(),
        target: artifact.target.to_string(),
        asset_name: asset_name.to_string(),
        archive_sha256: expected.archive.clone(),
        executable_sha256: exe_digest,
        license_sha256: license_digest,
        installed_at: chrono::Utc::now().to_rfc3339(),
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|_| "Encode CPA manifest".to_string())?;
    fs::write(staging.path().join(MANIFEST_FILE), manifest_bytes)
        .map_err(|e| format!("Write CPA manifest: {e}"))?;

    Ok(StagedCoreDir { tempdir: staging })
}

pub(crate) fn publish_staged_core(
    staged: StagedCoreDir,
    directory: &Path,
) -> Result<PublishedCoreSwap, String> {
    publish_staged_path(staged.path(), directory)
}

fn publish_staged_path(staging: &Path, directory: &Path) -> Result<PublishedCoreSwap, String> {
    if !checked_managed_core_dir(directory)? {
        fs::rename(staging, directory).map_err(|e| format!("Publish CPA installation: {e}"))?;
        return Ok(PublishedCoreSwap {
            directory: directory.to_path_buf(),
            backup: None,
        });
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
    Ok(PublishedCoreSwap {
        directory: directory.to_path_buf(),
        backup: Some(backup),
    })
}

fn install_archive_inner(
    bytes: &[u8],
    directory: &Path,
    artifact: &Artifact<'_>,
    expected: &ExpectedDigests,
    replace: bool,
) -> Result<(), String> {
    if !replace {
        let parent = directory.parent().ok_or("Invalid CPA install path")?;
        if regular_directory(parent)? && regular_directory(directory)? {
            return verified_at_with_digests(directory, artifact, expected).and_then(|ok| {
                if ok {
                    Ok(())
                } else {
                    Err("CPA installation directory already exists with unverified contents".into())
                }
            });
        }
    }

    let staged = stage_verified_archive_for_version(
        bytes,
        directory,
        artifact,
        CORE_VERSION,
        artifact.asset_name,
        expected,
    )?;

    if replace {
        return replace_staged_installation(staged.path(), directory);
    }

    if fs::symlink_metadata(directory).is_ok() {
        return Err("CPA install destination changed; existing data was preserved".into());
    }
    fs::rename(staged.path(), directory).map_err(|e| format!("Publish CPA installation: {e}"))?;
    Ok(())
}

fn replace_staged_installation(staging: &Path, directory: &Path) -> Result<(), String> {
    let swap = publish_staged_path(staging, directory)?;
    swap.commit()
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

    #[test]
    fn macos_signed_bundle_checksums_verify_upgrade_and_enforce_boundaries() {
        let temp = tempfile::tempdir().unwrap();
        let target_dir = temp.path().join("cpa/core");
        let res_dir = temp.path().join("App.app/Contents/Resources");
        let res_cpa_dir = res_dir.join("cpa-core");
        fs::create_dir_all(&res_cpa_dir).unwrap();

        let unsigned_archive = targz_archive(&[
            ("cli-proxy-api", b"unsigned-upstream-macho", b'0'),
            ("LICENSE", b"license-lf", b'0'),
        ]);
        let signed_archive = targz_archive(&[
            ("cli-proxy-api", b"apple-signed-macho", b'0'),
            ("LICENSE", b"license-lf", b'0'),
        ]);
        let unsigned_archive_sha = digest(&unsigned_archive);
        let unsigned_exe_sha = digest(b"unsigned-upstream-macho");
        let signed_archive_sha = digest(&signed_archive);
        let signed_exe_sha = digest(b"apple-signed-macho");
        let license_sha = digest(b"license-lf");

        let artifact = Artifact {
            target: "macos-aarch64",
            asset_name: "CLIProxyAPI_8.1.29_darwin_aarch64.tar.gz",
            url: "https://example.invalid/cpa-darwin.tar.gz",
            kind: ArchiveKind::TarGz,
            executable_name: "cli-proxy-api",
            archive: &unsigned_archive_sha,
            executable: Some(&unsigned_exe_sha),
            license: &license_sha,
        };

        // 1. Pre-install intact upstream unsigned binary.
        install_archive(&unsigned_archive, &target_dir, &artifact).unwrap();
        assert!(verified_at(&target_dir, &artifact).unwrap());

        // 2. Stage signed tarball + bundled-checksums.json inside Contents/Resources/cpa-core/.
        fs::write(res_cpa_dir.join(artifact.asset_name), &signed_archive).unwrap();
        let checksums = BundledChecksums {
            version: CORE_VERSION.to_string(),
            entries: vec![BundledChecksumEntry {
                asset_name: artifact.asset_name.to_string(),
                archive_sha256: signed_archive_sha.clone(),
                executable_sha256: signed_exe_sha.clone(),
                license_sha256: license_sha.clone(),
            }],
        };
        fs::write(
            res_cpa_dir.join(BUNDLED_CHECKSUMS_FILE),
            serde_json::to_vec_pretty(&checksums).unwrap(),
        )
        .unwrap();

        // 3. Intact upstream install is eligible for automatic replacement by the signed bundle.
        let signed_expected = expected_digests_for_resource_dir(Some(&res_dir), &artifact).unwrap();
        assert_eq!(signed_expected.archive, signed_archive_sha);
        assert_eq!(
            signed_expected.executable.as_deref(),
            Some(signed_exe_sha.as_str())
        );
        assert!(!verified_at_with_digests(&target_dir, &artifact, &signed_expected).unwrap());

        ensure_bundled_core_for_artifact(&target_dir, Some(&res_dir), &artifact).unwrap();
        assert!(verified_at_with_digests(&target_dir, &artifact, &signed_expected).unwrap());
        assert_eq!(
            fs::read(target_dir.join("cli-proxy-api")).unwrap(),
            b"apple-signed-macho"
        );

        // 4. Tampering with the installed signed binary still fails verification.
        fs::write(target_dir.join("cli-proxy-api"), b"tampered").unwrap();
        assert!(verified_at_with_digests(&target_dir, &artifact, &signed_expected).is_err());

        // 5. External archive outside resource_dir never inherits bundled-checksums.json.
        let external_path = temp.path().join("cache").join(artifact.asset_name);
        let external_expected =
            digests_for_archive_path(&external_path, Some(&res_dir), &artifact).unwrap();
        assert_eq!(external_expected.archive, unsigned_archive_sha);

        // 6. Non-macOS targets ignore bundled-checksums.json completely.
        let linux_artifact = Artifact {
            target: "linux-x86_64",
            asset_name: artifact.asset_name,
            ..artifact
        };
        assert!(read_macos_bundled_digests(Some(&res_dir), &linux_artifact)
            .unwrap()
            .is_none());

        // 7. Mismatched LICENSE digest in bundled-checksums.json is rejected.
        let bad_checksums = BundledChecksums {
            version: CORE_VERSION.to_string(),
            entries: vec![BundledChecksumEntry {
                asset_name: artifact.asset_name.to_string(),
                archive_sha256: signed_archive_sha,
                executable_sha256: signed_exe_sha,
                license_sha256: digest(b"forged-license"),
            }],
        };
        fs::write(
            res_cpa_dir.join(BUNDLED_CHECKSUMS_FILE),
            serde_json::to_vec_pretty(&bad_checksums).unwrap(),
        )
        .unwrap();
        assert!(read_macos_bundled_digests(Some(&res_dir), &artifact).is_err());
    }

    #[test]
    fn semver_parsing_and_ordering_handles_v_prefix_and_prereleases() {
        assert!(parse_semver("v8.1.34").unwrap() > parse_semver("8.1.29").unwrap());
        assert!(parse_semver("8.1.10").unwrap() > parse_semver("8.1.9").unwrap());
        assert!(parse_semver("8.2.0").unwrap() > parse_semver("8.2.0-rc.1").unwrap());
        assert!(parse_semver("8.2.0-rc.2").unwrap() > parse_semver("8.2.0-rc.1").unwrap());
        assert!(parse_semver("8.2.0-beta.1").unwrap() > parse_semver("8.2.0-alpha.9").unwrap());
        assert_eq!(parse_semver("v8.1.34+meta").unwrap().canonical(), "8.1.34");
        assert!(parse_semver("not-a-version").is_none());
        assert!(parse_semver("8.1").is_none());
        assert!(is_supported_cpa_v8_version(
            &parse_semver("8.1.29").unwrap()
        ));
        assert!(!is_supported_cpa_v8_version(
            &parse_semver("7.9.9").unwrap()
        ));
    }

    #[test]
    fn online_updated_v8_version_verifies_survives_bundled_check_and_detects_tampering() {
        let temp = tempfile::tempdir().unwrap();
        let target_dir = temp.path().join("cpa/core");
        let res_dir = temp.path().join("resources");
        let res_cpa_dir = res_dir.join("cpa-core");
        fs::create_dir_all(&res_cpa_dir).unwrap();

        let bundled_bytes =
            zip_archive(&[("cli-proxy-api.exe", b"bundled-8129"), ("LICENSE", b"lic")]);
        let bundled_sha = digest(&bundled_bytes);
        let bundled_exe_sha = digest(b"bundled-8129");
        let lic_sha = digest(b"lic");
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa-8129.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &bundled_sha,
            executable: Some(&bundled_exe_sha),
            license: &lic_sha,
        };
        fs::write(res_cpa_dir.join(artifact.asset_name), &bundled_bytes).unwrap();

        // Install bundled 8.1.29 first
        ensure_bundled_core_for_artifact(&target_dir, Some(&res_dir), &artifact).unwrap();
        assert_eq!(
            manifest_version_in(&target_dir).as_deref(),
            Some(CORE_VERSION)
        );

        // Simulate online update to 8.1.34
        let newer_bytes = zip_archive(&[
            ("cli-proxy-api.exe", b"online-8134"),
            ("LICENSE", b"lic-new"),
        ]);
        let newer_sha = digest(&newer_bytes);
        let staged = stage_verified_archive_for_version(
            &newer_bytes,
            &target_dir,
            &artifact,
            "8.1.34",
            "CLIProxyAPI_8.1.34_windows_amd64.zip",
            &ExpectedDigests::archive_only(newer_sha),
        )
        .unwrap();
        let swap = publish_staged_core(staged, &target_dir).unwrap();
        swap.commit().unwrap();

        assert!(verified_at(&target_dir, &artifact).unwrap());
        assert_eq!(manifest_version_in(&target_dir).as_deref(), Some("8.1.34"));

        // Startup bundled check must NOT downgrade 8.1.34 back to 8.1.29
        ensure_bundled_core_for_artifact(&target_dir, Some(&res_dir), &artifact).unwrap();
        assert_eq!(manifest_version_in(&target_dir).as_deref(), Some("8.1.34"));
        assert_eq!(
            fs::read(target_dir.join("cli-proxy-api.exe")).unwrap(),
            b"online-8134"
        );

        // Tampering with the online-updated binary is still rejected
        fs::write(target_dir.join("cli-proxy-api.exe"), b"tampered").unwrap();
        assert!(verified_at(&target_dir, &artifact).is_err());
    }

    #[test]
    fn published_swap_rollback_restores_previous_working_version() {
        let temp = tempfile::tempdir().unwrap();
        let target_dir = temp.path().join("cpa/core");
        let old_bytes = zip_archive(&[("cli-proxy-api.exe", b"working-old"), ("LICENSE", b"lic")]);
        let old_sha = digest(&old_bytes);
        let old_exe_sha = digest(b"working-old");
        let lic_sha = digest(b"lic");
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: &old_sha,
            executable: Some(&old_exe_sha),
            license: &lic_sha,
        };
        install_archive(&old_bytes, &target_dir, &artifact).unwrap();

        let broken_bytes =
            zip_archive(&[("cli-proxy-api.exe", b"broken-new"), ("LICENSE", b"lic")]);
        let staged = stage_verified_archive_for_version(
            &broken_bytes,
            &target_dir,
            &artifact,
            "8.1.34",
            "CLIProxyAPI_8.1.34_windows_amd64.zip",
            &ExpectedDigests::archive_only(digest(&broken_bytes)),
        )
        .unwrap();
        let swap = publish_staged_core(staged, &target_dir).unwrap();
        assert_eq!(manifest_version_in(&target_dir).as_deref(), Some("8.1.34"));

        // Rollback restores working-old cleanly and removes backup dir
        swap.rollback().unwrap();
        assert!(verified_at(&target_dir, &artifact).unwrap());
        assert_eq!(
            manifest_version_in(&target_dir).as_deref(),
            Some(CORE_VERSION)
        );
        assert_eq!(
            fs::read(target_dir.join("cli-proxy-api.exe")).unwrap(),
            b"working-old"
        );
        assert_eq!(
            fs::read_dir(target_dir.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn intentional_downgrade_to_older_v8_is_preserved_after_bundled_handled_marker() {
        let temp = tempfile::tempdir().unwrap();
        let target_dir = temp.path().join("cpa/core");
        let v8120 = zip_archive(&[("cli-proxy-api.exe", b"bin-8120"), ("LICENSE", b"lic")]);
        let artifact = Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: "31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e",
            executable: Some("d6c56c8fbe15cad61906cdb35c818e7e099d9cf6b8407ebf2ba5fd9f04869232"),
            license: LICENSE_DIGEST_WINDOWS,
        };
        let staged = stage_verified_archive_for_version(
            &v8120,
            &target_dir,
            &artifact,
            "8.1.20",
            "CLIProxyAPI_8.1.20_windows_amd64.zip",
            &ExpectedDigests::archive_only(digest(&v8120)),
        )
        .unwrap();
        publish_staged_core(staged, &target_dir)
            .unwrap()
            .commit()
            .unwrap();

        // Without handled marker: older v8 is eligible for bundled auto-upgrade
        assert!(!verified_at(&target_dir, &artifact).unwrap());

        // With handled marker (recorded after user explicitly installed a version): preserved!
        mark_bundled_version_handled(target_dir.parent().unwrap(), CORE_VERSION);
        assert!(verified_at(&target_dir, &artifact).unwrap());
    }
}
