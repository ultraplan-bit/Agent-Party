//! Online version check, release listing, checksum-verified download, and rollback-safe
//! update workflow for the local resident CPA (CLIProxyAPI) core.
//!
//! Reference architecture: `router-for-me/EasyCLIProxyAPI` (`ecpa-core/src/core_runtime.rs`),
//! adapted to Agent Party's strict HTTPS-only, SHA-256-verified, zero-extra-dependency runtime.

use super::install::{
    apply_staged_core_with_resident_restart, core_dir, current_artifact, installed_version,
    is_supported_cpa_v8_version, load_verified_bundled_payload, normalize_version_bare,
    parse_semver, stage_verified_archive_for_version, stored_resource_dir, Artifact, CoreStatus,
    ExpectedDigests, SemVer, DOWNLOAD_LIMIT, INSTALL_LOCK,
};
use super::CORE_VERSION;
use crate::store::AppState;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::Emitter;
use tokio::sync::Notify;

const RELEASE_ATOM_URL: &str = "https://github.com/router-for-me/CLIProxyAPI/releases.atom";
const RELEASE_LATEST_PAGE_URL: &str = "https://github.com/router-for-me/CLIProxyAPI/releases/latest";
const RELEASES_API_URL: &str =
    "https://api.github.com/repos/router-for-me/CLIProxyAPI/releases?per_page=50";
const RELEASE_DOWNLOAD_PREFIX: &str =
    "https://github.com/router-for-me/CLIProxyAPI/releases/download/";
const CHECKSUMS_LIMIT: usize = 256 * 1024;
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

pub const CPA_CORE_INSTALL_PROGRESS_EVENT: &str = "cpa-core-install-progress";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpaDownloadSource {
    Github,
    GhProxy,
    GhFast,
}

impl CpaDownloadSource {
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        let normalized = raw.unwrap_or("github").trim().to_ascii_lowercase();
        match normalized.as_str() {
            "" | "github" => Ok(Self::Github),
            "gh-proxy" => Ok(Self::GhProxy),
            "gh-fast" => Ok(Self::GhFast),
            other => Err(format!("Unsupported CPA download source: {other}")),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::GhProxy => "gh-proxy.com",
            Self::GhFast => "ghfast.top",
        }
    }

    /// Rewrite a `https://github.com/...` URL through the selected mirror if configured.
    pub fn rewrite_github_url(self, github_url: &str) -> String {
        match self {
            Self::Github => github_url.to_string(),
            Self::GhProxy => format!("https://gh-proxy.com/{github_url}"),
            Self::GhFast => format!("https://ghfast.top/{github_url}"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaCoreLatestInfo {
    pub version: String,
    pub asset_name: String,
    pub current_version: Option<String>,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaCoreVersionOption {
    pub version: String,
    pub asset_name: String,
    pub prerelease: bool,
    pub is_bundled: bool,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaCoreInstallTask {
    pub running: bool,
    pub cancellable: bool,
    pub phase: String,
    pub target_version: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<f64>,
    pub message: Option<String>,
}

impl Default for CpaCoreInstallTask {
    fn default() -> Self {
        Self {
            running: false,
            cancellable: false,
            phase: "idle".to_string(),
            target_version: None,
            downloaded: 0,
            total: None,
            percent: None,
            message: None,
        }
    }
}

#[derive(Default)]
struct CancelSignal {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancelSignal {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

#[derive(Default)]
struct InstallTaskRuntime {
    snapshot: CpaCoreInstallTask,
    cancel: Option<Arc<CancelSignal>>,
    last_emit: Option<Instant>,
}

static INSTALL_TASK: LazyLock<Mutex<InstallTaskRuntime>> =
    LazyLock::new(|| Mutex::new(InstallTaskRuntime::default()));

fn user_agent() -> String {
    format!("agent-party/{}", env!("CARGO_PKG_VERSION"))
}

fn begin_task(app: &tauri::AppHandle, target_version: &str) -> Arc<CancelSignal> {
    let signal = Arc::new(CancelSignal::default());
    let snapshot = CpaCoreInstallTask {
        running: true,
        cancellable: true,
        phase: "checking".to_string(),
        target_version: Some(target_version.to_string()),
        downloaded: 0,
        total: None,
        percent: None,
        message: None,
    };
    if let Ok(mut rt) = INSTALL_TASK.lock() {
        rt.snapshot = snapshot.clone();
        rt.cancel = Some(signal.clone());
        rt.last_emit = Some(Instant::now());
    }
    let _ = app.emit(CPA_CORE_INSTALL_PROGRESS_EVENT, &snapshot);
    signal
}

fn update_task_progress(
    app: &tauri::AppHandle,
    phase: &str,
    downloaded: u64,
    total: Option<u64>,
    cancellable: bool,
    force_emit: bool,
) {
    let percent = total.filter(|&t| t > 0).map(|t| {
        let raw = (downloaded as f64 / t as f64) * 100.0;
        raw.clamp(0.0, 100.0)
    });
    let mut should_emit = force_emit;
    let snapshot = {
        let Ok(mut rt) = INSTALL_TASK.lock() else {
            return;
        };
        if rt.snapshot.phase != phase {
            should_emit = true;
        }
        if !should_emit {
            let now = Instant::now();
            if rt
                .last_emit
                .is_none_or(|prev| now.duration_since(prev) >= PROGRESS_EMIT_INTERVAL)
            {
                should_emit = true;
            }
        }
        rt.snapshot.running = true;
        rt.snapshot.cancellable = cancellable;
        rt.snapshot.phase = phase.to_string();
        rt.snapshot.downloaded = downloaded;
        rt.snapshot.total = total;
        rt.snapshot.percent = percent;
        rt.snapshot.message = None;
        if should_emit {
            rt.last_emit = Some(Instant::now());
        }
        rt.snapshot.clone()
    };
    if should_emit {
        let _ = app.emit(CPA_CORE_INSTALL_PROGRESS_EVENT, &snapshot);
    }
}

fn finish_task(app: &tauri::AppHandle, phase: &str, message: Option<String>) {
    let snapshot = {
        let Ok(mut rt) = INSTALL_TASK.lock() else {
            return;
        };
        rt.snapshot.running = false;
        rt.snapshot.cancellable = false;
        rt.snapshot.phase = phase.to_string();
        if phase == "completed" {
            if let Some(total) = rt.snapshot.total {
                rt.snapshot.downloaded = total;
            }
            rt.snapshot.percent = Some(100.0);
        }
        rt.snapshot.message = message;
        rt.cancel = None;
        rt.last_emit = Some(Instant::now());
        rt.snapshot.clone()
    };
    let _ = app.emit(CPA_CORE_INSTALL_PROGRESS_EVENT, &snapshot);
}

#[derive(Debug, Deserialize)]
struct GithubReleaseEntry {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn parse_release_tag_from_entry(entry: &str) -> Option<String> {
    if let Some((_, tail)) = entry.split_once("/releases/tag/") {
        let tag = tail
            .split(['"', '\'', '<', '?', '#', ' ', '\n', '\r'])
            .next()
            .unwrap_or_default()
            .trim_matches('/');
        if !tag.is_empty() {
            return Some(normalize_version_bare(tag).to_string());
        }
    }
    let title = entry
        .split_once("<title>")?
        .1
        .split_once("</title>")?
        .0
        .trim();
    if title.is_empty() {
        None
    } else {
        Some(normalize_version_bare(title).to_string())
    }
}

fn parse_latest_tag_from_atom(xml: &str) -> Option<String> {
    for chunk in xml.split("<entry>").skip(1) {
        let entry = chunk.split_once("</entry>").map_or(chunk, |(body, _)| body);
        let Some(tag) = parse_release_tag_from_entry(entry) else {
            continue;
        };
        if let Some(ver) = parse_semver(&tag) {
            if is_supported_cpa_v8_version(&ver) && !ver.is_prerelease() {
                return Some(ver.canonical());
            }
        }
    }
    // Fallback to the very first valid v8 tag if only prereleases exist.
    for chunk in xml.split("<entry>").skip(1) {
        let entry = chunk.split_once("</entry>").map_or(chunk, |(body, _)| body);
        let Some(tag) = parse_release_tag_from_entry(entry) else {
            continue;
        };
        if let Some(ver) = parse_semver(&tag) {
            if is_supported_cpa_v8_version(&ver) {
                return Some(ver.canonical());
            }
        }
    }
    None
}

fn parse_versions_from_atom(xml: &str) -> Vec<GithubReleaseEntry> {
    xml.split("<entry>")
        .skip(1)
        .filter_map(|chunk| {
            let entry = chunk.split_once("</entry>").map_or(chunk, |(body, _)| body);
            let tag = parse_release_tag_from_entry(entry)?;
            let parsed = parse_semver(&tag)?;
            Some(GithubReleaseEntry {
                tag_name: parsed.canonical(),
                draft: false,
                prerelease: parsed.is_prerelease(),
            })
        })
        .collect()
}

fn parse_release_tag_from_url(url: &reqwest::Url) -> Option<String> {
    let seg = url.path_segments()?.next_back()?.trim();
    if seg.is_empty() || seg.eq_ignore_ascii_case("latest") {
        return None;
    }
    let parsed = parse_semver(seg)?;
    is_supported_cpa_v8_version(&parsed).then(|| parsed.canonical())
}

fn parse_checksum_for_asset(checksums_text: &str, asset_name: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let mut fields = line.split_whitespace();
        let Some(raw_hash) = fields.next() else {
            continue;
        };
        let Some(raw_name) = fields.next() else {
            continue;
        };
        let name = raw_name.trim_start_matches('*');
        if name == asset_name && raw_hash.len() == 64 && raw_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(raw_hash.to_ascii_lowercase());
        }
    }
    None
}

fn build_version_options(
    releases: Vec<GithubReleaseEntry>,
    artifact: &Artifact<'_>,
    current_version: Option<&str>,
) -> Vec<CpaCoreVersionOption> {
    let current_semver = current_version.and_then(parse_semver);
    let bundled_semver = parse_semver(CORE_VERSION);

    let mut parsed_items: Vec<(SemVer, CpaCoreVersionOption)> = releases
        .into_iter()
        .filter(|item| !item.draft)
        .filter_map(|item| {
            let semver = parse_semver(&item.tag_name)?;
            if !is_supported_cpa_v8_version(&semver) {
                return None;
            }
            let version = semver.canonical();
            let asset_name = artifact.release_asset_name(&version)?;
            if asset_name.contains("_no-plugin") {
                return None;
            }
            let is_bundled = bundled_semver.as_ref().is_some_and(|b| b == &semver);
            let is_current = current_semver.as_ref().is_some_and(|c| c == &semver);
            let opt = CpaCoreVersionOption {
                version,
                asset_name,
                prerelease: item.prerelease || semver.is_prerelease(),
                is_bundled,
                is_current,
            };
            Some((semver, opt))
        })
        .collect();

    parsed_items.sort_by(|a, b| b.0.cmp(&a.0));
    let mut result: Vec<CpaCoreVersionOption> = parsed_items.into_iter().map(|(_, opt)| opt).collect();
    result.dedup_by(|a, b| a.version == b.version);
    result
}

async fn fetch_latest_tag_from_atom(
    client: &reqwest::Client,
    source: CpaDownloadSource,
) -> Result<String, String> {
    let url = source.rewrite_github_url(RELEASE_ATOM_URL);
    let body = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/atom+xml,application/xml,text/xml")
        .header(reqwest::header::USER_AGENT, user_agent())
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Atom feed request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Atom feed returned error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed to read Atom feed: {e}"))?;
    parse_latest_tag_from_atom(&body)
        .ok_or_else(|| "Atom feed did not contain a valid CLIProxyAPI v8 release tag".to_string())
}

async fn fetch_latest_tag_from_redirect(
    client: &reqwest::Client,
    source: CpaDownloadSource,
) -> Result<String, String> {
    let url = source.rewrite_github_url(RELEASE_LATEST_PAGE_URL);
    let response = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml")
        .header(reqwest::header::USER_AGENT, user_agent())
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Release page request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Release page returned error: {e}"))?;
    parse_release_tag_from_url(response.url())
        .ok_or_else(|| "Release redirect URL did not contain a valid v8 tag".to_string())
}

async fn fetch_releases_api(client: &reqwest::Client) -> Result<Vec<GithubReleaseEntry>, String> {
    client
        .get(RELEASES_API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, user_agent())
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("GitHub Releases API request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub Releases API returned error: {e}"))?
        .json::<Vec<GithubReleaseEntry>>()
        .await
        .map_err(|e| format!("Failed to parse GitHub Releases API response: {e}"))
}

async fn fetch_releases_atom(
    client: &reqwest::Client,
    source: CpaDownloadSource,
) -> Result<Vec<GithubReleaseEntry>, String> {
    let url = source.rewrite_github_url(RELEASE_ATOM_URL);
    let body = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/atom+xml,application/xml,text/xml")
        .header(reqwest::header::USER_AGENT, user_agent())
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Releases Atom feed request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Releases Atom feed returned error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed to read Releases Atom feed: {e}"))?;
    let releases = parse_versions_from_atom(&body);
    if releases.is_empty() {
        return Err("Atom feed did not contain selectable v8 release tags".to_string());
    }
    Ok(releases)
}

async fn fetch_release_checksum(
    client: &reqwest::Client,
    source: CpaDownloadSource,
    version: &str,
    asset_name: &str,
    cancel: &CancelSignal,
) -> Result<String, String> {
    let github_url = format!("{RELEASE_DOWNLOAD_PREFIX}v{version}/checksums.txt");
    let url = source.rewrite_github_url(&github_url);
    let response = tokio::select! {
        res = client
            .get(&url)
            .header(reqwest::header::USER_AGENT, user_agent())
            .timeout(CHECK_TIMEOUT)
            .send() => res.map_err(|e| format!("下载官方 checksums.txt 失败（{}）: {e}", source.display_name()))?,
        _ = cancel.cancelled() => return Err("下载已取消".into()),
    }
    .error_for_status()
    .map_err(|e| format!("获取 v{version} 的官方 checksums.txt 失败: {e}"))?;

    if response
        .content_length()
        .is_some_and(|len| len > CHECKSUMS_LIMIT as u64)
    {
        return Err("checksums.txt 超出大小限制".into());
    }

    let mut bytes = Vec::new();
    let mut response = response;
    loop {
        let next_chunk = tokio::select! {
            chunk = response.chunk() => chunk.map_err(|e| format!("读取 checksums.txt 失败: {e}"))?,
            _ = cancel.cancelled() => return Err("下载已取消".into()),
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        if bytes.len().saturating_add(chunk.len()) > CHECKSUMS_LIMIT {
            return Err("checksums.txt 超出大小限制".into());
        }
        bytes.extend_from_slice(&chunk);
    }

    let text = String::from_utf8(bytes).map_err(|_| "checksums.txt 不是有效的 UTF-8 文本".to_string())?;
    parse_checksum_for_asset(&text, asset_name).ok_or_else(|| {
        format!("官方 checksums.txt 中未找到 {asset_name} 的 SHA-256 校验值")
    })
}

async fn download_release_archive(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    source: CpaDownloadSource,
    version: &str,
    asset_name: &str,
    expected_sha256: &str,
    cancel: &CancelSignal,
) -> Result<Vec<u8>, String> {
    let github_url = format!("{RELEASE_DOWNLOAD_PREFIX}v{version}/{asset_name}");
    let url = source.rewrite_github_url(&github_url);

    update_task_progress(app, "downloading", 0, None, true, true);
    let mut response = tokio::select! {
        res = client
            .get(&url)
            .header(reqwest::header::USER_AGENT, user_agent())
            .timeout(DOWNLOAD_TIMEOUT)
            .send() => res.map_err(|e| format!("下载 CPA v{version} 失败（{}）: {e}", source.display_name()))?,
        _ = cancel.cancelled() => return Err("下载已取消".into()),
    }
    .error_for_status()
    .map_err(|e| format!("下载 CPA v{version} 返回错误状态: {e}"))?;

    let total = response.content_length();
    if total.is_some_and(|size| size > DOWNLOAD_LIMIT as u64) {
        return Err("CPA 下载包超出允许的大小上限（64 MiB）".into());
    }
    update_task_progress(app, "downloading", 0, total, true, true);

    let mut bytes = Vec::with_capacity(
        total
            .map(|n| (n as usize).min(DOWNLOAD_LIMIT))
            .unwrap_or(0),
    );
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;

    loop {
        let next_chunk = tokio::select! {
            chunk = response.chunk() => chunk.map_err(|e| format!("CPA 下载中断: {e}"))?,
            _ = cancel.cancelled() => return Err("下载已取消".into()),
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        if bytes.len().saturating_add(chunk.len()) > DOWNLOAD_LIMIT {
            return Err("CPA 下载包超出允许的大小上限（64 MiB）".into());
        }
        hasher.update(&chunk);
        bytes.extend_from_slice(&chunk);
        downloaded = bytes.len() as u64;
        let is_complete = total == Some(downloaded);
        update_task_progress(app, "downloading", downloaded, total, true, is_complete);
    }

    if let Some(expected_total) = total {
        if downloaded != expected_total {
            return Err(format!(
                "CPA 下载体积校验失败：收到 {downloaded} 字节，预期 {expected_total} 字节"
            ));
        }
    }

    update_task_progress(app, "verifying", downloaded, Some(downloaded), false, true);
    let actual_sha256 = format!("{:x}", hasher.finalize());
    if actual_sha256 != expected_sha256 {
        return Err(
            "CPA 下载归档 SHA-256 校验失败，已中止安装并保留现有内核".into(),
        );
    }

    Ok(bytes)
}

/// Check the latest upstream CLIProxyAPI v8 release for the current platform.
/// Prefers GitHub Atom feed (unauthenticated, no REST API rate limit) and falls back
/// to the `/releases/latest` redirect URL.
#[tauri::command]
pub async fn check_latest_cpa_core(
    source: Option<String>,
) -> Result<CpaCoreLatestInfo, String> {
    let artifact = current_artifact()
        .ok_or("当前平台或架构暂不支持本地 CPA 内核更新")?;
    let download_source = CpaDownloadSource::parse(source.as_deref())?;
    let client = crate::proxy::http_client::https_only()?;

    let latest_version = match fetch_latest_tag_from_atom(&client, download_source).await {
        Ok(ver) => ver,
        Err(atom_err) => fetch_latest_tag_from_redirect(&client, download_source)
            .await
            .map_err(|page_err| {
                format!(
                    "检查 {} 最新 CPA 版本失败（Atom: {atom_err}; Redirect: {page_err}）",
                    download_source.display_name()
                )
            })?,
    };

    let asset_name = artifact
        .release_asset_name(&latest_version)
        .ok_or("无法生成当前平台的 CPA 资产文件名")?;
    let current_version = tokio::task::spawn_blocking(installed_version)
        .await
        .map_err(|e| format!("读取本地 CPA 版本失败: {e}"))?;
    let update_available = match (
        current_version.as_deref().and_then(parse_semver),
        parse_semver(&latest_version),
    ) {
        (Some(cur), Some(latest)) => latest > cur,
        (None, Some(_)) => true,
        _ => false,
    };

    Ok(CpaCoreLatestInfo {
        version: latest_version,
        asset_name,
        current_version,
        update_available,
    })
}

/// List selectable upstream CLIProxyAPI v8 releases for the current platform.
#[tauri::command]
pub async fn list_cpa_core_versions(
    source: Option<String>,
) -> Result<Vec<CpaCoreVersionOption>, String> {
    let artifact = current_artifact()
        .ok_or("当前平台或架构暂不支持本地 CPA 内核更新")?;
    let download_source = CpaDownloadSource::parse(source.as_deref())?;
    let client = crate::proxy::http_client::https_only()?;

    let releases = if download_source == CpaDownloadSource::Github {
        match fetch_releases_api(&client).await {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => fetch_releases_atom(&client, download_source).await?,
            Err(api_err) => fetch_releases_atom(&client, download_source)
                .await
                .map_err(|atom_err| {
                    format!("获取 CPA 版本列表失败（API: {api_err}; Atom: {atom_err}）")
                })?,
        }
    } else {
        match fetch_releases_atom(&client, download_source).await {
            Ok(list) => list,
            Err(atom_err) => fetch_releases_api(&client)
                .await
                .map_err(|api_err| {
                    format!(
                        "获取 {} CPA 版本列表失败（Atom: {atom_err}; API: {api_err}）",
                        download_source.display_name()
                    )
                })?,
        }
    };

    let current_version = tokio::task::spawn_blocking(installed_version)
        .await
        .map_err(|e| format!("读取本地 CPA 版本失败: {e}"))?;
    let options = build_version_options(releases, artifact, current_version.as_deref());
    if options.is_empty() {
        return Err("未找到适用于当前平台的 CPA v8 可选版本".into());
    }
    Ok(options)
}

/// Inspect the current local CPA core installation/update task state.
#[tauri::command]
pub fn get_cpa_core_install_task() -> CpaCoreInstallTask {
    INSTALL_TASK
        .lock()
        .map(|rt| rt.snapshot.clone())
        .unwrap_or_default()
}

/// Cancel an in-progress downloadable CPA core update (effective during checking/downloading).
#[tauri::command]
pub fn cancel_cpa_core_install() -> Result<(), String> {
    if let Ok(rt) = INSTALL_TASK.lock() {
        if let Some(cancel) = &rt.cancel {
            cancel.cancel();
        }
    }
    Ok(())
}

/// Download, SHA-256 verify, extract, atomically switch, and restart-verify a specific
/// CLIProxyAPI v8 release for the local resident CPA core.
///
/// The running resident daemon stays online during download and extraction, and is paused
/// only for the atomic directory swap. If startup verification of the new binary fails,
/// the previous working installation is automatically restored and restarted.
#[tauri::command]
pub async fn install_cpa_core_version(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    version: String,
    source: Option<String>,
) -> Result<CoreStatus, String> {
    if state.resident_cpa.server_config().await.is_remote() {
        return Err("远程 CPA 模式下不支持更新本地内核".into());
    }
    let artifact = current_artifact()
        .ok_or("当前平台或架构暂不支持本地 CPA 内核更新")?;
    let parsed_ver = parse_semver(&version)
        .ok_or_else(|| format!("无效的 CPA 版本号：{version}"))?;
    if !is_supported_cpa_v8_version(&parsed_ver) {
        return Err(format!(
            "不支持安装 CPA v{}：当前仅兼容 v8 及以上版本",
            parsed_ver.canonical()
        ));
    }
    let canonical_version = parsed_ver.canonical();
    let asset_name = artifact
        .release_asset_name(&canonical_version)
        .ok_or("无法生成当前平台的 CPA 资产文件名")?;
    if asset_name.contains("_no-plugin") {
        return Err("拒绝安装不含插件引擎的 _no-plugin 构建".into());
    }
    let download_source = CpaDownloadSource::parse(source.as_deref())?;

    let _guard = INSTALL_LOCK
        .try_lock()
        .map_err(|_| "CPA 内核维护或更新任务正在进行中，请稍候")?;

    let cancel = begin_task(&app, &canonical_version);

    let outcome: Result<CoreStatus, String> = async {
        // 1. Prefer verified bundled archive when installing the bundled CORE_VERSION.
        let (archive_bytes, expected_digests) = if canonical_version == CORE_VERSION {
            let resource_dir = stored_resource_dir();
            let bundled = tokio::task::spawn_blocking(move || {
                load_verified_bundled_payload(resource_dir.as_deref(), artifact)
            })
            .await
            .map_err(|e| format!("检查随包 CPA 归档失败: {e}"))?;

            if let Some(payload) = bundled {
                payload
            } else {
                let client = crate::proxy::http_client::https_only()?;
                let expected_sha = fetch_release_checksum(
                    &client,
                    download_source,
                    &canonical_version,
                    &asset_name,
                    &cancel,
                )
                .await?;
                let bytes = download_release_archive(
                    &app,
                    &client,
                    download_source,
                    &canonical_version,
                    &asset_name,
                    &expected_sha,
                    &cancel,
                )
                .await?;
                (bytes, ExpectedDigests::from_artifact(artifact))
            }
        } else {
            let client = crate::proxy::http_client::https_only()?;
            let expected_sha = fetch_release_checksum(
                &client,
                download_source,
                &canonical_version,
                &asset_name,
                &cancel,
            )
            .await?;
            let bytes = download_release_archive(
                &app,
                &client,
                download_source,
                &canonical_version,
                &asset_name,
                &expected_sha,
                &cancel,
            )
            .await?;
            (bytes, ExpectedDigests::archive_only(expected_sha))
        };

        if cancel.is_cancelled() {
            return Err("下载已取消".into());
        }

        // 2. Stage and verify extraction while the existing resident CPA is still serving.
        let byte_len = archive_bytes.len() as u64;
        update_task_progress(&app, "extracting", byte_len, Some(byte_len), false, true);
        let directory = core_dir();
        let ver_for_stage = canonical_version.clone();
        let asset_for_stage = asset_name.clone();
        let staged = tokio::task::spawn_blocking(move || {
            stage_verified_archive_for_version(
                &archive_bytes,
                &directory,
                artifact,
                &ver_for_stage,
                &asset_for_stage,
                &expected_digests,
            )
        })
        .await
        .map_err(|e| format!("解压 CPA v{canonical_version} 失败: {e}"))??;

        // 3. Pause resident CPA, atomically swap binary, and verify startup (auto-rollback on error).
        update_task_progress(&app, "switching", byte_len, Some(byte_len), false, true);
        apply_staged_core_with_resident_restart(&app, &state, staged, &canonical_version).await?;

        super::install::get_cpa_core_status().await
    }
    .await;

    match &outcome {
        Ok(status) => {
            finish_task(
                &app,
                "completed",
                Some(format!("CPA 内核已更新至 v{}", status.version)),
            );
        }
        Err(err) => {
            let phase = if cancel.is_cancelled() || err.contains("已取消") {
                "cancelled"
            } else {
                "failed"
            };
            finish_task(&app, phase, Some(err.clone()));
        }
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpa::install::ArchiveKind;

    fn sample_artifact() -> Artifact<'static> {
        Artifact {
            target: "windows-x86_64",
            asset_name: "CLIProxyAPI_8.1.29_windows_amd64.zip",
            url: "https://example.invalid/cpa.zip",
            kind: ArchiveKind::Zip,
            executable_name: "cli-proxy-api.exe",
            archive: "0000000000000000000000000000000000000000000000000000000000000000",
            executable: None,
            license: "0000000000000000000000000000000000000000000000000000000000000000",
        }
    }

    #[test]
    fn download_source_whitelist_rewrites_and_rejects_unknown() {
        assert_eq!(
            CpaDownloadSource::parse(None).unwrap(),
            CpaDownloadSource::Github
        );
        assert_eq!(
            CpaDownloadSource::parse(Some("gh-proxy"))
                .unwrap()
                .rewrite_github_url("https://github.com/router-for-me/CLIProxyAPI/releases.atom"),
            "https://gh-proxy.com/https://github.com/router-for-me/CLIProxyAPI/releases.atom"
        );
        assert_eq!(
            CpaDownloadSource::parse(Some("gh-fast"))
                .unwrap()
                .rewrite_github_url("https://github.com/router-for-me/CLIProxyAPI/releases/latest"),
            "https://ghfast.top/https://github.com/router-for-me/CLIProxyAPI/releases/latest"
        );
        assert!(CpaDownloadSource::parse(Some("https://evil.example")).is_err());
    }

    #[test]
    fn atom_parser_extracts_latest_stable_and_all_v8_versions() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <entry>
            <link rel="alternate" href="https://github.com/router-for-me/CLIProxyAPI/releases/tag/v8.2.0-rc.1"/>
            <title>v8.2.0-rc.1</title>
          </entry>
          <entry>
            <link rel="alternate" href="https://github.com/router-for-me/CLIProxyAPI/releases/tag/v8.1.34"/>
            <title>v8.1.34</title>
          </entry>
          <entry>
            <link rel="alternate" href="https://github.com/router-for-me/CLIProxyAPI/releases/tag/v8.1.29"/>
            <title>v8.1.29</title>
          </entry>
          <entry>
            <link rel="alternate" href="https://github.com/router-for-me/CLIProxyAPI/releases/tag/v7.3.16"/>
            <title>v7.3.16</title>
          </entry>
        </feed>"#;

        // Latest prefers stable over prerelease
        assert_eq!(parse_latest_tag_from_atom(xml).as_deref(), Some("8.1.34"));

        let parsed = parse_versions_from_atom(xml);
        let options = build_version_options(parsed, &sample_artifact(), Some("8.1.29"));
        // Filters out incompatible v7.3.16, preserves descending semver order
        let versions: Vec<&str> = options.iter().map(|o| o.version.as_str()).collect();
        assert_eq!(versions, vec!["8.2.0-rc.1", "8.1.34", "8.1.29"]);
        assert!(options[0].prerelease);
        assert!(!options[1].prerelease);
        assert!(options[2].is_bundled);
        assert!(options[2].is_current);
        assert_eq!(
            options[1].asset_name,
            "CLIProxyAPI_8.1.34_windows_amd64.zip"
        );
    }

    #[test]
    fn redirect_url_parser_extracts_v8_tag_and_rejects_latest_or_v7() {
        let ok = reqwest::Url::parse(
            "https://github.com/router-for-me/CLIProxyAPI/releases/tag/v8.1.34",
        )
        .unwrap();
        assert_eq!(parse_release_tag_from_url(&ok).as_deref(), Some("8.1.34"));

        let latest = reqwest::Url::parse(
            "https://github.com/router-for-me/CLIProxyAPI/releases/latest",
        )
        .unwrap();
        assert!(parse_release_tag_from_url(&latest).is_none());

        let v7 = reqwest::Url::parse(
            "https://github.com/router-for-me/CLIProxyAPI/releases/tag/v7.9.1",
        )
        .unwrap();
        assert!(parse_release_tag_from_url(&v7).is_none());
    }

    #[test]
    fn checksums_parser_matches_standard_and_asterisk_entries() {
        let text = "\
31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e  CLIProxyAPI_8.1.34_windows_amd64.zip\n\
BCC6D6E4A47312FF8CDEE2E269419F80210C84B88422F53A44F6591CB7176A77 *CLIProxyAPI_8.1.34_linux_amd64.tar.gz\n\
short  CLIProxyAPI_8.1.34_darwin_amd64.tar.gz\n";

        assert_eq!(
            parse_checksum_for_asset(text, "CLIProxyAPI_8.1.34_windows_amd64.zip").as_deref(),
            Some("31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e")
        );
        assert_eq!(
            parse_checksum_for_asset(text, "CLIProxyAPI_8.1.34_linux_amd64.tar.gz").as_deref(),
            Some("bcc6d6e4a47312ff8cdee2e269419f80210c84b88422f53a44f6591cb7176a77")
        );
        assert!(parse_checksum_for_asset(text, "CLIProxyAPI_8.1.34_darwin_amd64.tar.gz").is_none());
        assert!(parse_checksum_for_asset(text, "missing.zip").is_none());
    }
}
