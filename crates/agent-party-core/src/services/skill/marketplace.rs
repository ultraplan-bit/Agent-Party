//! Multi-marketplace Skill discovery and secure archive / well-known installation.
//!
//! Supported marketplaces & protocols:
//! - `clawhub`: OpenClaw ClawHub (`https://clawhub.ai/api/v1`)
//! - `skillhub`: Tencent SkillHub (`https://api.skillhub.cn`)
//! - `modelscope`: ModelScope Skills (`https://www.modelscope.cn/openapi/v1/skills`)
//! - `skillsmp`: SkillsMP (`https://skillsmp.com/api/v1/skills/search`, optional BYOK API key)
//! - `well_known`: Cloudflare Agent Skills Discovery RFC 0.2.0 (`/.well-known/agent-skills/index.json`)

use std::io::{Cursor, Read, Write};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use flate2::read::GzDecoder;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use super::*;

const MARKETPLACE_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const MARKETPLACE_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_SINGLE_SKILL_MD_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DOWNLOAD_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;

const CLAWHUB_BASE: &str = "https://clawhub.ai";
const SKILLHUB_BASE: &str = "https://api.skillhub.cn";
const MODELSCOPE_BASE: &str = "https://www.modelscope.cn";
const SKILLSMP_SEARCH_URL: &str = "https://skillsmp.com/api/v1/skills/search";
const WELL_KNOWN_SCHEMA_V02: &str = "https://schemas.agentskills.io/discovery/0.2.0/schema.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SkillDownloadSource {
    GitRepo {
        host: String,
        owner: String,
        name: String,
        branch: String,
        subdir: String,
    },
    ClawHub {
        slug: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String>,
    },
    ArchiveUrl {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        fallback_url: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
    },
    SingleSkillMd {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSkill {
    pub key: String,
    pub source: String,
    pub name: String,
    pub description: String,
    pub directory: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub audited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub download: SkillDownloadSource,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillMarketplaceSearchRequest {
    pub source: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub force_refresh: bool,
    #[serde(default)]
    pub well_known_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillMarketplaceSearchResult {
    pub skills: Vec<MarketplaceSkill>,
    pub source: String,
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

struct CachedMarketplaceBrowse {
    fetched_at: Instant,
    result: SkillMarketplaceSearchResult,
}

static MARKETPLACE_CACHE: OnceLock<Mutex<HashMap<String, CachedMarketplaceBrowse>>> =
    OnceLock::new();

fn marketplace_cache() -> &'static Mutex<HashMap<String, CachedMarketplaceBrowse>> {
    MARKETPLACE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn rfc_skill_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("valid RFC skill name regex"))
}

fn sha256_digest_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^sha256:([0-9a-f]{64})$").expect("valid sha256 regex"))
}

impl SkillService {
    /// Search or browse a public Skill marketplace or RFC 0.2.0 Well-Known endpoint.
    pub async fn search_marketplace(
        req: SkillMarketplaceSearchRequest,
    ) -> Result<SkillMarketplaceSearchResult> {
        let source = req.source.trim().to_ascii_lowercase();
        let query = req.query.trim();
        let limit = req.limit.unwrap_or(24).clamp(1, 60);
        let cursor = req.cursor.as_deref().map(str::trim).filter(|c| !c.is_empty());

        let can_cache = query.is_empty()
            && cursor.is_none()
            && matches!(source.as_str(), "clawhub" | "skillhub" | "modelscope");
        if can_cache && !req.force_refresh {
            if let Ok(guard) = marketplace_cache().lock() {
                if let Some(cached) = guard.get(&source) {
                    if cached.fetched_at.elapsed() < MARKETPLACE_CACHE_TTL {
                        return Ok(cached.result.clone());
                    }
                }
            }
        }

        let result = match source.as_str() {
            "clawhub" => search_clawhub(query, limit, cursor).await?,
            "skillhub" => search_skillhub(query, limit, cursor).await?,
            "modelscope" => search_modelscope_skills(query, limit, cursor, req.api_key.as_deref()).await?,
            "skillsmp" => search_skillsmp(query, limit, cursor, req.api_key.as_deref()).await?,
            "well_known" | "well-known" => {
                let target = req
                    .well_known_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| anyhow!("Please enter a domain or /.well-known/agent-skills/index.json URL"))?;
                discover_well_known(target, query).await?
            }
            other => return Err(anyhow!("Unsupported Skill marketplace source: {other}")),
        };

        if can_cache {
            if let Ok(mut guard) = marketplace_cache().lock() {
                guard.insert(
                    source,
                    CachedMarketplaceBrowse {
                        fetched_at: Instant::now(),
                        result: result.clone(),
                    },
                );
            }
        }

        Ok(result)
    }

    /// Install a skill discovered from any external marketplace or well-known URL.
    pub async fn install_marketplace_skill(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        current_app: Option<&AppType>,
        api_key: Option<&str>,
    ) -> Result<InstalledSkill> {
        let install_name = Self::sanitize_install_name(&item.directory)
            .or_else(|| Self::sanitize_install_name(&item.name))
            .ok_or_else(|| {
                anyhow!(format_skill_error(
                    "INVALID_SKILL_DIRECTORY",
                    &[("directory", &item.directory)],
                    Some("checkZipContent"),
                ))
            })?;

        match &item.download {
            SkillDownloadSource::GitRepo {
                host,
                owner,
                name,
                branch,
                subdir,
            } => {
                let discoverable = DiscoverableSkill {
                    key: item.key.clone(),
                    name: item.name.clone(),
                    description: item.description.clone(),
                    directory: if subdir.is_empty() {
                        install_name
                    } else {
                        subdir.clone()
                    },
                    readme_url: item.detail_url.clone(),
                    repo_host: if host.is_empty() {
                        GITHUB_HOST.to_string()
                    } else {
                        host.clone()
                    },
                    repo_owner: owner.clone(),
                    repo_name: name.clone(),
                    repo_branch: if branch.is_empty() {
                        "main".to_string()
                    } else {
                        branch.clone()
                    },
                };
                self.install(db, &discoverable, current_app).await
            }
            SkillDownloadSource::ClawHub { slug, version } => {
                self.install_from_clawhub(db, item, &install_name, slug, version.as_deref(), current_app)
                    .await
            }
            SkillDownloadSource::ArchiveUrl {
                url,
                fallback_url,
                sha256,
            } => {
                self.install_from_archive_url(
                    db,
                    item,
                    &install_name,
                    url,
                    fallback_url.as_deref(),
                    sha256.as_deref(),
                    api_key,
                    current_app,
                )
                .await
            }
            SkillDownloadSource::SingleSkillMd { url, sha256 } => {
                self.install_from_single_skill_md(
                    db,
                    item,
                    &install_name,
                    url,
                    sha256.as_deref(),
                    current_app,
                )
                .await
            }
        }
    }

    async fn install_from_clawhub(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        install_name: &str,
        slug: &str,
        version: Option<&str>,
        current_app: Option<&AppType>,
    ) -> Result<InstalledSkill> {
        let mut params = vec![("slug", slug)];
        if let Some(ver) = version.map(str::trim).filter(|v| !v.is_empty()) {
            params.push(("version", ver));
        }
        let url = Url::parse_with_params(&format!("{CLAWHUB_BASE}/api/v1/download"), &params)
            .context("Failed to construct ClawHub download URL")?;

        let (bytes, content_type) = download_bytes_bounded(url.as_str(), MAX_DOWNLOAD_ARCHIVE_BYTES, None)
            .await
            .context("Failed to download skill from ClawHub")?;

        // ClawHub returns JSON handoff for GitHub-backed skills without a hosted ZIP.
        let looks_json = content_type.contains("application/json") || bytes.first() == Some(&b'{');
        if looks_json {
            if let Ok(handoff) = serde_json::from_slice::<ClawHubHandoff>(&bytes) {
                if handoff.source_ref.as_deref() == Some("public-github") {
                    if let Some((owner, repo)) = handoff
                        .repo
                        .as_deref()
                        .and_then(|r| r.split_once('/'))
                    {
                        let subdir = handoff
                            .path
                            .as_deref()
                            .unwrap_or(install_name)
                            .trim_matches('/')
                            .to_string();
                        let discoverable = DiscoverableSkill {
                            key: item.key.clone(),
                            name: item.name.clone(),
                            description: item.description.clone(),
                            directory: if subdir.is_empty() {
                                install_name.to_string()
                            } else {
                                subdir
                            },
                            readme_url: item.detail_url.clone(),
                            repo_host: GITHUB_HOST.to_string(),
                            repo_owner: owner.to_string(),
                            repo_name: repo.to_string(),
                            repo_branch: handoff
                                .commit
                                .filter(|c| !c.trim().is_empty())
                                .unwrap_or_else(|| "main".to_string()),
                        };
                        return self.install(db, &discoverable, current_app).await;
                    }
                }
            }
            let snippet = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]);
            return Err(anyhow!("ClawHub returned an error instead of a skill archive: {snippet}"));
        }

        self.finalize_archive_bytes_install(db, item, install_name, &bytes, None, current_app)
    }

    #[allow(clippy::too_many_arguments)]
    async fn install_from_archive_url(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        install_name: &str,
        url: &str,
        fallback_url: Option<&str>,
        expected_sha256: Option<&str>,
        api_key: Option<&str>,
        current_app: Option<&AppType>,
    ) -> Result<InstalledSkill> {
        validate_download_url(url)?;
        let (bytes, content_type) = match download_bytes_bounded(url, MAX_DOWNLOAD_ARCHIVE_BYTES, api_key).await {
            Ok(ok) => ok,
            Err(first_err) => {
                if let Some(fb) = fallback_url {
                    validate_download_url(fb)?;
                    download_bytes_bounded(fb, MAX_DOWNLOAD_ARCHIVE_BYTES, api_key)
                        .await
                        .with_context(|| format!("Primary download failed ({first_err}); fallback also failed"))?
                } else {
                    return Err(first_err);
                }
            }
        };

        if content_type.contains("application/json") || bytes.first() == Some(&b'{') {
            let snippet = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]);
            return Err(anyhow!("Marketplace returned a JSON error payload: {snippet}"));
        }

        self.finalize_archive_bytes_install(
            db,
            item,
            install_name,
            &bytes,
            expected_sha256,
            current_app,
        )
    }

    async fn install_from_single_skill_md(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        install_name: &str,
        url: &str,
        expected_sha256: Option<&str>,
        current_app: Option<&AppType>,
    ) -> Result<InstalledSkill> {
        validate_download_url(url)?;
        let (bytes, _) = download_bytes_bounded(url, MAX_SINGLE_SKILL_MD_BYTES, None)
            .await
            .context("Failed to download SKILL.md")?;

        if let Some(expected) = expected_sha256 {
            verify_sha256(&bytes, expected)?;
        }

        let staging = tempfile::tempdir()?;
        let skill_md_path = staging.path().join("SKILL.md");
        fs::write(&skill_md_path, &bytes)?;

        let meta = Self::parse_skill_metadata_static(&skill_md_path).ok();
        self.commit_staged_skill_dir(db, item, install_name, staging.path(), meta, current_app)
    }

    fn finalize_archive_bytes_install(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        install_name: &str,
        bytes: &[u8],
        expected_sha256: Option<&str>,
        current_app: Option<&AppType>,
    ) -> Result<InstalledSkill> {
        if let Some(expected) = expected_sha256 {
            verify_sha256(bytes, expected)?;
        }

        let extracted = extract_archive_bytes_safe(bytes)?;
        let skill_dirs = Self::scan_skills_in_dir(extracted.path())?;
        let chosen = skill_dirs
            .iter()
            .find(|dir| {
                dir.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(install_name))
            })
            .or_else(|| skill_dirs.first())
            .ok_or_else(|| {
                anyhow!(format_skill_error(
                    "NO_SKILLS_IN_ZIP",
                    &[],
                    Some("checkZipContent"),
                ))
            })?;

        let meta = Self::parse_skill_metadata_static(&chosen.join("SKILL.md")).ok();
        self.commit_staged_skill_dir(db, item, install_name, chosen, meta, current_app)
    }

    fn commit_staged_skill_dir(
        &self,
        db: &Arc<Database>,
        item: &MarketplaceSkill,
        install_name: &str,
        source_dir: &Path,
        meta: Option<SkillMetadata>,
        current_app: Option<&AppType>,
    ) -> Result<InstalledSkill> {
        let _state_guard = skill_state_write_guard();
        let ssot_dir = Self::get_ssot_dir()?;
        let existing_skills = db.get_all_installed_skills()?;

        // Reuse existing installation if same ID or reject directory conflict.
        for existing in existing_skills.values() {
            if !existing.directory.eq_ignore_ascii_case(install_name) {
                continue;
            }
            if existing.id == item.key {
                let mut updated = existing.clone();
                if let Some(app) = current_app {
                    updated.apps.set_enabled_for(app, true);
                    db.save_skill(&updated)?;
                    Self::sync_to_app_dir(&updated.directory, app)?;
                    crate::services::profile::ProfileService::mark_current_stale(db, app)?;
                }
                return Ok(updated);
            }
            return Err(anyhow!(format_skill_error(
                "SKILL_DIRECTORY_CONFLICT",
                &[
                    ("directory", install_name),
                    ("existing_repo", &existing.id),
                    ("new_repo", &item.key),
                ],
                Some("uninstallFirst"),
            )));
        }

        if let Some(app) = current_app {
            Self::preflight_install_destination(source_dir, install_name, app)?;
        }

        let dest = ssot_dir.join(install_name);
        if dest.exists() {
            let _ = fs::remove_dir_all(&dest);
        }
        Self::copy_dir_recursive(source_dir, &dest)?;

        let content_hash = Self::compute_dir_hash(&dest).ok();
        let (display_name, description) = match meta {
            Some(m) => (
                m.name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| item.name.clone()),
                m.description
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| non_empty_string(&item.description)),
            ),
            None => (item.name.clone(), non_empty_string(&item.description)),
        };

        let host = item
            .detail_url
            .as_deref()
            .and_then(|u| Url::parse(u).ok())
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| item.source.clone());

        let installed = InstalledSkill {
            id: item.key.clone(),
            name: display_name,
            description,
            directory: install_name.to_string(),
            repo_host: Some(host),
            repo_owner: item.publisher.clone().or_else(|| Some(item.source.clone())),
            repo_name: Some(item.source.clone()),
            repo_branch: item.version.clone(),
            readme_url: item.detail_url.clone(),
            apps: current_app.map(SkillApps::only).unwrap_or_default(),
            installed_at: Utc::now().timestamp(),
            content_hash,
            updated_at: 0,
            tags: Vec::new(),
        };

        Self::persist_and_sync_new_skill(db, &installed, current_app)?;
        Ok(installed)
    }
}

// ───────────────────────────── ClawHub ─────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubListResponse {
    #[serde(default)]
    items: Vec<ClawHubListItem>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubListItem {
    #[serde(default)]
    owner_handle: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    updated_at: Option<i64>,
    #[serde(default)]
    stats: Option<ClawHubStats>,
    #[serde(default)]
    latest_version: Option<ClawHubVersion>,
}

#[derive(Debug, Default, Deserialize)]
struct ClawHubStats {
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    installs: u64,
    #[serde(default)]
    stars: u64,
}

#[derive(Debug, Default, Deserialize)]
struct ClawHubVersion {
    #[serde(default)]
    version: String,
}

#[derive(Debug, Deserialize)]
struct ClawHubSearchResponse {
    #[serde(default)]
    results: Vec<ClawHubSearchItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubSearchItem {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    owner_handle: Option<String>,
    #[serde(default)]
    downloads: Option<u64>,
    #[serde(default)]
    canonical_url: Option<String>,
    #[serde(default)]
    official: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubHandoff {
    #[serde(default)]
    source_ref: Option<String>,
    #[serde(default)]
    repo: Option<String>,
    #[serde(default)]
    commit: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

async fn search_clawhub(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
) -> Result<SkillMarketplaceSearchResult> {
    let client = crate::proxy::http_client::get();
    let limit_str = limit.to_string();

    if query.is_empty() {
        let mut params = vec![
            ("limit", limit_str.as_str()),
            ("sort", "downloads"),
            ("nonSuspiciousOnly", "true"),
        ];
        if let Some(c) = cursor {
            params.push(("cursor", c));
        }
        let url = Url::parse_with_params(&format!("{CLAWHUB_BASE}/api/v1/skills"), &params)?;
        let resp = client
            .get(url)
            .header("Accept", "application/json")
            .timeout(MARKETPLACE_TIMEOUT)
            .send()
            .await
            .context("Failed to connect to ClawHub")?;
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(anyhow!("ClawHub rate limit reached (429). Please retry shortly."));
        }
        let body = resp
            .error_for_status()
            .context("ClawHub returned an error status")?
            .json::<ClawHubListResponse>()
            .await
            .context("Failed to parse ClawHub skills response")?;

        let skills = body
            .items
            .into_iter()
            .filter_map(clawhub_list_item_to_skill)
            .collect();

        Ok(SkillMarketplaceSearchResult {
            skills,
            source: "clawhub".to_string(),
            query: String::new(),
            next_cursor: body.next_cursor.filter(|c| !c.trim().is_empty()),
            total_count: None,
            attribution: Some("ClawHub".to_string()),
        })
    } else {
        let params = vec![
            ("q", query),
            ("limit", limit_str.as_str()),
            ("nonSuspiciousOnly", "true"),
        ];
        let url = Url::parse_with_params(&format!("{CLAWHUB_BASE}/api/v1/search"), &params)?;
        let resp = client
            .get(url)
            .header("Accept", "application/json")
            .timeout(MARKETPLACE_TIMEOUT)
            .send()
            .await
            .context("Failed to connect to ClawHub search")?;
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(anyhow!("ClawHub rate limit reached (429). Please retry shortly."));
        }
        let body = resp
            .error_for_status()
            .context("ClawHub search returned an error status")?
            .json::<ClawHubSearchResponse>()
            .await
            .context("Failed to parse ClawHub search response")?;

        let skills = body
            .results
            .into_iter()
            .filter_map(clawhub_search_item_to_skill)
            .collect();

        Ok(SkillMarketplaceSearchResult {
            skills,
            source: "clawhub".to_string(),
            query: query.to_string(),
            next_cursor: None,
            total_count: None,
            attribution: Some("ClawHub".to_string()),
        })
    }
}

fn epoch_to_rfc3339(ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    let dt = if ts > 100_000_000_000 {
        chrono::DateTime::from_timestamp_millis(ts)?
    } else {
        chrono::DateTime::from_timestamp(ts, 0)?
    };
    Some(dt.to_rfc3339())
}

fn collect_skill_tags(groups: &[&[String]], max_len: usize) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for group in groups {
        for raw in *group {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen.insert(trimmed.to_ascii_lowercase()) {
                out.push(trimmed.to_string());
                if out.len() >= max_len {
                    return out;
                }
            }
        }
    }
    out
}

fn clawhub_list_item_to_skill(item: ClawHubListItem) -> Option<MarketplaceSkill> {
    let slug = item.slug.trim().to_string();
    if slug.is_empty() {
        return None;
    }
    let owner = item.owner_handle.trim().to_string();
    let dir = SkillService::sanitize_install_name(&slug)?;
    let name = non_empty_string(&item.display_name).unwrap_or_else(|| slug.clone());
    let summary = item.summary.as_deref().and_then(non_empty_string);
    let description = item.description.as_deref().and_then(non_empty_string);
    let desc = match (summary, description) {
        (Some(s), Some(d)) => {
            if d.len() > s.len() {
                d
            } else {
                s
            }
        }
        (Some(s), None) => s,
        (None, Some(d)) => d,
        (None, None) => String::new(),
    };
    let version = item
        .latest_version
        .map(|v| v.version)
        .filter(|v| !v.trim().is_empty());
    let installs = item
        .stats
        .as_ref()
        .map(|s| s.downloads.max(s.installs))
        .filter(|&n| n > 0);
    let stars = item.stats.as_ref().map(|s| s.stars).filter(|&n| n > 0);
    let category = item
        .categories
        .iter()
        .find_map(|c| non_empty_string(c));
    let tags = collect_skill_tags(&[&item.topics, &item.categories], 5);
    let updated_at = item.updated_at.and_then(epoch_to_rfc3339);
    let detail_url = if !owner.is_empty() {
        format!("{CLAWHUB_BASE}/{owner}/skills/{slug}")
    } else {
        format!("{CLAWHUB_BASE}/skills/{slug}")
    };
    let key = if !owner.is_empty() {
        format!("clawhub:{owner}/{slug}")
    } else {
        format!("clawhub:{slug}")
    };

    Some(MarketplaceSkill {
        key,
        source: "clawhub".to_string(),
        name,
        description: desc,
        directory: dir,
        publisher: non_empty_string(&owner),
        version: version.clone(),
        installs,
        stars,
        category,
        tags,
        updated_at,
        verified: false,
        audited: true, // Filtered with nonSuspiciousOnly=true (ClawScan + VirusTotal)
        detail_url: Some(detail_url),
        digest: None,
        download: SkillDownloadSource::ClawHub { slug, version },
    })
}

fn clawhub_search_item_to_skill(item: ClawHubSearchItem) -> Option<MarketplaceSkill> {
    let slug = item.slug.trim().to_string();
    if slug.is_empty() {
        return None;
    }
    let owner = item.owner_handle.unwrap_or_default().trim().to_string();
    let dir = SkillService::sanitize_install_name(&slug)?;
    let name = non_empty_string(&item.display_name).unwrap_or_else(|| slug.clone());
    let desc = item
        .summary
        .as_deref()
        .and_then(non_empty_string)
        .unwrap_or_default();
    let version = item.version.filter(|v| !v.trim().is_empty());
    let detail_url = match item.canonical_url.as_deref().map(str::trim) {
        Some(path) if path.starts_with('/') => format!("{CLAWHUB_BASE}{path}"),
        Some(full) if full.starts_with("https://") => full.to_string(),
        _ if !owner.is_empty() => format!("{CLAWHUB_BASE}/{owner}/skills/{slug}"),
        _ => format!("{CLAWHUB_BASE}/skills/{slug}"),
    };
    let key = if !owner.is_empty() {
        format!("clawhub:{owner}/{slug}")
    } else {
        format!("clawhub:{slug}")
    };

    Some(MarketplaceSkill {
        key,
        source: "clawhub".to_string(),
        name,
        description: desc,
        directory: dir,
        publisher: non_empty_string(&owner),
        version: version.clone(),
        installs: item.downloads.filter(|&n| n > 0),
        stars: None,
        category: None,
        tags: Vec::new(),
        updated_at: None,
        verified: item.official,
        audited: true,
        detail_url: Some(detail_url),
        digest: None,
        download: SkillDownloadSource::ClawHub { slug, version },
    })
}

// ───────────────────────────── Tencent SkillHub ─────────────────────────────

#[derive(Debug, Deserialize)]
struct SkillHubEnvelope {
    #[serde(default)]
    data: Option<SkillHubData>,
}

#[derive(Debug, Default, Deserialize)]
struct SkillHubData {
    #[serde(default)]
    skills: Vec<SkillHubItem>,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillHubItem {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default, rename = "description_zh")]
    description_zh: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    installs: u64,
    #[serde(default)]
    stars: u64,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default, alias = "updated_at")]
    updated_at: Option<i64>,
    #[serde(default, alias = "created_at")]
    created_at: Option<i64>,
    #[serde(default)]
    verified: bool,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    owner_name: Option<String>,
    #[serde(default)]
    publisher: Option<SkillHubPublisher>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillHubPublisher {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    verified: bool,
    #[serde(default)]
    certified_name: Option<String>,
}

async fn search_skillhub(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
) -> Result<SkillMarketplaceSearchResult> {
    let page = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .filter(|&p| p >= 1)
        .unwrap_or(1);
    let page_str = page.to_string();
    let size_str = limit.to_string();

    let mut params = vec![
        ("sortBy", "downloads"),
        ("order", "desc"),
        ("page", page_str.as_str()),
        ("pageSize", size_str.as_str()),
    ];
    if !query.is_empty() {
        params.push(("keyword", query));
    }

    let url = Url::parse_with_params(&format!("{SKILLHUB_BASE}/api/skills"), &params)?;
    let client = crate::proxy::http_client::get();
    let envelope = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(MARKETPLACE_TIMEOUT)
        .send()
        .await
        .context("Failed to connect to Tencent SkillHub")?
        .error_for_status()
        .context("Tencent SkillHub returned an error status")?
        .json::<SkillHubEnvelope>()
        .await
        .context("Failed to parse Tencent SkillHub response")?;

    let data = envelope.data.unwrap_or_default();
    let skills: Vec<MarketplaceSkill> = data
        .skills
        .into_iter()
        .filter_map(skillhub_item_to_skill)
        .collect();

    let next_cursor = if !skills.is_empty() && page.saturating_mul(limit) < data.total {
        Some((page + 1).to_string())
    } else {
        None
    };

    Ok(SkillMarketplaceSearchResult {
        skills,
        source: "skillhub".to_string(),
        query: query.to_string(),
        next_cursor,
        total_count: Some(data.total),
        attribution: Some("Tencent SkillHub".to_string()),
    })
}

fn skillhub_item_to_skill(item: SkillHubItem) -> Option<MarketplaceSkill> {
    let slug = item.slug.trim().to_string();
    if slug.is_empty() {
        return None;
    }
    let dir = SkillService::sanitize_install_name(&slug)?;
    let name = non_empty_string(&item.name).unwrap_or_else(|| slug.clone());
    let desc = item
        .description_zh
        .as_deref()
        .and_then(non_empty_string)
        .or_else(|| non_empty_string(&item.description))
        .unwrap_or_default();
    let pub_verified = item.publisher.as_ref().is_some_and(|p| p.verified);
    let publisher = item
        .publisher
        .as_ref()
        .and_then(|p| p.certified_name.as_deref().or(p.name.as_deref()))
        .and_then(non_empty_string)
        .or_else(|| item.owner_name.as_deref().and_then(non_empty_string));
    let installs = item.downloads.max(item.installs);
    let detail_url = item
        .homepage
        .filter(|u| u.starts_with("https://"))
        .unwrap_or_else(|| format!("https://skillhub.cn/skills/{slug}"));
    let download_url = Url::parse_with_params(
        &format!("{SKILLHUB_BASE}/api/v1/download"),
        &[("slug", slug.as_str())],
    )
    .ok()?
    .to_string();

    Some(MarketplaceSkill {
        key: format!("skillhub:{slug}"),
        source: "skillhub".to_string(),
        name,
        description: desc,
        directory: dir,
        publisher,
        version: item.version.filter(|v| !v.trim().is_empty()),
        installs: if installs > 0 { Some(installs) } else { None },
        stars: (item.stars > 0).then_some(item.stars),
        category: item.category.as_deref().and_then(non_empty_string),
        tags: collect_skill_tags(&[&item.tags], 5),
        updated_at: item.updated_at.or(item.created_at).and_then(epoch_to_rfc3339),
        verified: item.verified || pub_verified,
        audited: true,
        detail_url: Some(detail_url),
        digest: None,
        download: SkillDownloadSource::ArchiveUrl {
            url: download_url,
            fallback_url: None,
            sha256: None,
        },
    })
}

// ───────────────────────────── ModelScope Skills ─────────────────────────────

#[derive(Debug, Deserialize)]
struct ModelScopeSkillsEnvelope {
    #[serde(default)]
    data: Option<ModelScopeSkillsData>,
}

#[derive(Debug, Default, Deserialize)]
struct ModelScopeSkillsData {
    #[serde(default)]
    skills: Vec<ModelScopeSkillItem>,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Deserialize)]
struct ModelScopeSkillItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    developer: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    view_count: u64,
    #[serde(default)]
    stars: u64,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

async fn search_modelscope_skills(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    api_key: Option<&str>,
) -> Result<SkillMarketplaceSearchResult> {
    let page = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .filter(|&p| p >= 1)
        .unwrap_or(1);
    let page_str = page.to_string();
    let size_str = limit.clamp(1, 50).to_string();

    let mut params = vec![
        ("page_number", page_str.as_str()),
        ("page_size", size_str.as_str()),
    ];
    if !query.is_empty() {
        params.push(("search", query));
    }

    let url = Url::parse_with_params(&format!("{MODELSCOPE_BASE}/openapi/v1/skills"), &params)?;
    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(MARKETPLACE_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let envelope = req
        .send()
        .await
        .context("Failed to connect to ModelScope Skills")?
        .error_for_status()
        .context("ModelScope Skills returned an error status")?
        .json::<ModelScopeSkillsEnvelope>()
        .await
        .context("Failed to parse ModelScope Skills response")?;

    let data = envelope.data.unwrap_or_default();
    let skills: Vec<MarketplaceSkill> = data
        .skills
        .into_iter()
        .filter_map(modelscope_skill_to_entry)
        .collect();

    let next_cursor = if !skills.is_empty() && page.saturating_mul(limit) < data.total {
        Some((page + 1).to_string())
    } else {
        None
    };

    Ok(SkillMarketplaceSearchResult {
        skills,
        source: "modelscope".to_string(),
        query: query.to_string(),
        next_cursor,
        total_count: Some(data.total),
        attribution: Some("ModelScope".to_string()),
    })
}

fn modelscope_skill_to_entry(item: ModelScopeSkillItem) -> Option<MarketplaceSkill> {
    let raw_id = item.id.trim().to_string();
    if raw_id.is_empty() || raw_id.contains("..") {
        return None;
    }
    let clean_path = raw_id.trim_start_matches('@');
    let tail = clean_path.rsplit('/').next().unwrap_or(clean_path);
    let dir = SkillService::sanitize_install_name(tail)?;
    let name = non_empty_string(&item.display_name).unwrap_or_else(|| tail.to_string());
    let publisher = non_empty_string(&item.owner)
        .or_else(|| non_empty_string(&item.developer))
        .or_else(|| clean_path.split_once('/').map(|(o, _)| o.to_string()));
    let installs = if item.downloads > 0 {
        Some(item.downloads)
    } else if item.view_count > 0 {
        Some(item.view_count)
    } else {
        None
    };
    let detail_url = format!("{MODELSCOPE_BASE}/skills/{clean_path}");

    Some(MarketplaceSkill {
        key: format!("modelscope:{raw_id}"),
        source: "modelscope".to_string(),
        name,
        description: item.description.trim().to_string(),
        directory: dir,
        publisher,
        version: None,
        installs,
        stars: (item.stars > 0).then_some(item.stars),
        category: item.category.as_deref().and_then(non_empty_string),
        tags: collect_skill_tags(&[&item.tags], 5),
        updated_at: None,
        verified: false,
        audited: false,
        detail_url: Some(detail_url),
        digest: None,
        download: SkillDownloadSource::ArchiveUrl {
            url: format!("{MODELSCOPE_BASE}/skills/{clean_path}/archive/zip/master"),
            fallback_url: Some(format!("{MODELSCOPE_BASE}/skills/{clean_path}/archive/zip/main")),
            sha256: None,
        },
    })
}

// ───────────────────────────── SkillsMP ─────────────────────────────

#[derive(Debug, Deserialize)]
struct SkillsMpEnvelope {
    #[serde(default)]
    data: Option<SkillsMpData>,
}

#[derive(Debug, Default, Deserialize)]
struct SkillsMpData {
    #[serde(default)]
    skills: Vec<SkillsMpItem>,
    #[serde(default)]
    pagination: Option<SkillsMpPagination>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillsMpPagination {
    #[serde(default)]
    page: usize,
    #[serde(default)]
    has_next: bool,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillsMpItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    github_url: String,
    #[serde(default)]
    skill_url: String,
    #[serde(default)]
    stars: u64,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    updated_at: Option<String>,
}

async fn search_skillsmp(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    api_key: Option<&str>,
) -> Result<SkillMarketplaceSearchResult> {
    if query.chars().count() < 2 {
        return Ok(SkillMarketplaceSearchResult {
            skills: Vec::new(),
            source: "skillsmp".to_string(),
            query: query.to_string(),
            next_cursor: None,
            total_count: None,
            attribution: Some("SkillsMP".to_string()),
        });
    }

    let page = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .filter(|&p| p >= 1)
        .unwrap_or(1);
    let page_str = page.to_string();
    let limit_str = limit.clamp(1, 50).to_string();

    let url = Url::parse_with_params(
        SKILLSMP_SEARCH_URL,
        &[
            ("q", query),
            ("limit", limit_str.as_str()),
            ("page", page_str.as_str()),
        ],
    )?;

    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(MARKETPLACE_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let resp = req
        .send()
        .await
        .context("Failed to connect to SkillsMP")?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(anyhow!(
            "SkillsMP anonymous rate limit reached (50/day). Configure a free API key from skillsmp.com/developers."
        ));
    }
    let envelope = resp
        .error_for_status()
        .context("SkillsMP returned an error status")?
        .json::<SkillsMpEnvelope>()
        .await
        .context("Failed to parse SkillsMP response")?;

    let data = envelope.data.unwrap_or_default();
    let skills: Vec<MarketplaceSkill> = data
        .skills
        .into_iter()
        .filter_map(skillsmp_item_to_skill)
        .collect();

    let next_cursor = data
        .pagination
        .as_ref()
        .filter(|p| p.has_next && !skills.is_empty())
        .map(|p| (p.page.max(page) + 1).to_string());
    let total_count = data.pagination.map(|p| p.total);

    Ok(SkillMarketplaceSearchResult {
        skills,
        source: "skillsmp".to_string(),
        query: query.to_string(),
        next_cursor,
        total_count,
        attribution: Some("SkillsMP".to_string()),
    })
}

fn skillsmp_item_to_skill(item: SkillsMpItem) -> Option<MarketplaceSkill> {
    let parsed_gh = parse_github_tree_url(&item.github_url)?;
    let (owner, repo, branch, subdir) = parsed_gh;
    SkillService::validate_repo_ref(&owner, &repo, &branch).ok()?;

    let last_segment = subdir
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(&item.name);
    let dir = SkillService::sanitize_install_name(last_segment)
        .or_else(|| SkillService::sanitize_install_name(&item.name))?;
    let name = non_empty_string(&item.name).unwrap_or_else(|| dir.clone());
    let detail_url = non_empty_string(&item.skill_url)
        .filter(|u| u.starts_with("https://"))
        .or_else(|| non_empty_string(&item.github_url).filter(|u| u.starts_with("https://")));

    Some(MarketplaceSkill {
        key: if !item.id.trim().is_empty() {
            format!("skillsmp:{}", item.id.trim())
        } else {
            format!("skillsmp:{owner}/{repo}:{subdir}")
        },
        source: "skillsmp".to_string(),
        name,
        description: item.description.trim().to_string(),
        directory: dir,
        publisher: non_empty_string(&item.author).or(Some(owner.clone())),
        version: None,
        installs: None,
        stars: (item.stars > 0).then_some(item.stars),
        category: item.category.as_deref().and_then(non_empty_string),
        tags: collect_skill_tags(&[&item.tags], 5),
        updated_at: item.updated_at.as_deref().and_then(non_empty_string),
        verified: false,
        audited: false,
        detail_url,
        digest: None,
        download: SkillDownloadSource::GitRepo {
            host: GITHUB_HOST.to_string(),
            owner,
            name: repo,
            branch,
            subdir,
        },
    })
}

fn parse_github_tree_url(raw: &str) -> Option<(String, String, String, String)> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let host = parsed.host_str()?;
    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com") {
        return None;
    }
    let segs: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    if segs.len() < 2 {
        return None;
    }
    let owner = segs[0].to_string();
    let repo = segs[1].strip_suffix(".git").unwrap_or(segs[1]).to_string();
    let (branch, subdir) = if segs.len() >= 4 && matches!(segs[2], "tree" | "blob") {
        let b = segs[3].to_string();
        let mut sub = &segs[4..];
        if segs[2] == "blob" && !sub.is_empty() {
            sub = &sub[..sub.len() - 1];
        }
        (b, sub.join("/"))
    } else {
        ("main".to_string(), String::new())
    };
    Some((owner, repo, branch, subdir))
}

// ───────────────────── Well-Known RFC 0.2.0 Discovery ─────────────────────

#[derive(Debug, Deserialize)]
struct WellKnownIndex {
    #[serde(rename = "$schema", default)]
    schema: Option<String>,
    #[serde(default)]
    skills: Vec<WellKnownSkillEntry>,
}

#[derive(Debug, Deserialize)]
struct WellKnownSkillEntry {
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    dist_type: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    digest: String,
}

pub(crate) fn normalize_well_known_index_url(raw: &str) -> Result<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Well-known domain or URL is required"));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let mut parsed = Url::parse(&with_scheme).context("Invalid well-known URL")?;
    validate_https_or_local(&parsed)?;

    let path = parsed.path().trim_end_matches('/');
    if !path.ends_with("/.well-known/agent-skills/index.json") {
        if path.ends_with("/.well-known/agent-skills") {
            parsed.set_path(&format!("{path}/index.json"));
        } else if path.is_empty() {
            parsed.set_path("/.well-known/agent-skills/index.json");
        } else {
            parsed.set_path(&format!("{path}/.well-known/agent-skills/index.json"));
        }
    }
    parsed.set_query(None);
    parsed.set_fragment(None);
    Ok(parsed)
}

async fn discover_well_known(
    target: &str,
    query: &str,
) -> Result<SkillMarketplaceSearchResult> {
    let index_url = normalize_well_known_index_url(target)?;
    let client = crate::proxy::http_client::get();
    let text = client
        .get(index_url.clone())
        .header("Accept", "application/json")
        .timeout(MARKETPLACE_TIMEOUT)
        .send()
        .await
        .with_context(|| format!("Failed to fetch {}", index_url))?
        .error_for_status()
        .with_context(|| format!("Endpoint {} returned an error status", index_url))?
        .text()
        .await
        .context("Failed to read well-known index response")?;

    let mut skills = parse_well_known_index(&index_url, &text)?;
    let needle = query.trim().to_lowercase();
    if !needle.is_empty() {
        skills.retain(|s| {
            s.name.to_lowercase().contains(&needle)
                || s.description.to_lowercase().contains(&needle)
                || s.directory.to_lowercase().contains(&needle)
        });
    }

    let host = index_url.host_str().unwrap_or("well-known").to_string();
    Ok(SkillMarketplaceSearchResult {
        skills,
        source: "well_known".to_string(),
        query: query.to_string(),
        next_cursor: None,
        total_count: None,
        attribution: Some(host),
    })
}

pub(crate) fn parse_well_known_index(
    index_url: &Url,
    raw_json: &str,
) -> Result<Vec<MarketplaceSkill>> {
    let index: WellKnownIndex =
        serde_json::from_str(raw_json).context("Invalid well-known agent-skills index JSON")?;

    if let Some(schema) = index.schema.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if schema != WELL_KNOWN_SCHEMA_V02 {
            return Err(anyhow!(
                "Unsupported well-known agent-skills schema URI: {schema}"
            ));
        }
    }

    let host = index_url.host_str().unwrap_or("well-known").to_string();
    let mut out = Vec::new();

    for entry in index.skills {
        let name = entry.name.trim();
        if name.is_empty() || name.len() > 64 || !rfc_skill_name_re().is_match(name) {
            continue;
        }
        let Some(hex_digest) = parse_sha256_digest(&entry.digest) else {
            // RFC 0.2.0 mandates sha256:{64 hex} digest for integrity verification.
            continue;
        };
        let raw_url = entry.url.trim();
        let resolved_url = if raw_url.is_empty() && entry.dist_type == "skill-md" {
            index_url.join(&format!("/.well-known/agent-skills/{name}/SKILL.md")).ok()
        } else {
            index_url.join(raw_url).ok()
        };
        let Some(artifact_url) = resolved_url else {
            continue;
        };
        if validate_https_or_local(&artifact_url).is_err() {
            continue;
        }

        let download = match entry.dist_type.trim() {
            "skill-md" => SkillDownloadSource::SingleSkillMd {
                url: artifact_url.to_string(),
                sha256: Some(hex_digest.clone()),
            },
            "archive" => SkillDownloadSource::ArchiveUrl {
                url: artifact_url.to_string(),
                fallback_url: None,
                sha256: Some(hex_digest.clone()),
            },
            _ => continue,
        };

        out.push(MarketplaceSkill {
            key: format!("wellknown:{host}/{name}"),
            source: "well_known".to_string(),
            name: name.to_string(),
            description: entry.description.trim().to_string(),
            directory: name.to_string(),
            publisher: Some(host.clone()),
            version: None,
            installs: None,
            stars: None,
            category: None,
            tags: Vec::new(),
            updated_at: None,
            verified: true,
            audited: true, // Verified via SHA-256 content digest
            detail_url: Some(index_url.to_string()),
            digest: Some(format!("sha256:{hex_digest}")),
            download,
        });
    }

    Ok(out)
}

// ───────────────────── Safe Download, SHA-256 & Archive Extraction ─────────────────────

fn validate_https_or_local(parsed: &Url) -> Result<()> {
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let is_local = host == "localhost" || host == "127.0.0.1" || host == "::1";
    match parsed.scheme() {
        "https" => {}
        "http" if is_local => {}
        _ => {
            return Err(anyhow!(
                "Only HTTPS URLs are allowed (http:// is only allowed for localhost)"
            ));
        }
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(anyhow!("URLs with embedded credentials are not allowed"));
    }
    Ok(())
}

fn validate_download_url(raw: &str) -> Result<Url> {
    let parsed = Url::parse(raw.trim()).context("Invalid download URL")?;
    validate_https_or_local(&parsed)?;
    Ok(parsed)
}

async fn download_bytes_bounded(
    url: &str,
    max_bytes: u64,
    api_key: Option<&str>,
) -> Result<(Vec<u8>, String)> {
    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(url)
        .header("Accept", "application/zip, application/gzip, application/octet-stream, text/markdown, */*")
        .timeout(DOWNLOAD_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let mut resp = req
        .send()
        .await
        .with_context(|| format!("Network error downloading {url}"))?
        .error_for_status()
        .with_context(|| format!("Download failed with HTTP error for {url}"))?;

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(len) = resp.content_length() {
        if len > max_bytes {
            return Err(anyhow!(
                "Download size ({len} bytes) exceeds limit ({max_bytes} bytes)"
            ));
        }
    }

    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if (buf.len() as u64).saturating_add(chunk.len() as u64) > max_bytes {
            return Err(anyhow!(
                "Downloaded payload exceeded maximum allowed size ({max_bytes} bytes)"
            ));
        }
        buf.extend_from_slice(&chunk);
    }

    Ok((buf, content_type))
}

fn parse_sha256_digest(raw: &str) -> Option<String> {
    let caps = sha256_digest_re().captures(raw.trim())?;
    Some(caps[1].to_string())
}

pub(crate) fn verify_sha256(bytes: &[u8], expected_hex_or_prefixed: &str) -> Result<()> {
    let expected = expected_hex_or_prefixed
        .trim()
        .strip_prefix("sha256:")
        .unwrap_or(expected_hex_or_prefixed.trim())
        .to_ascii_lowercase();
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(anyhow!(
            "SHA-256 digest verification failed (expected {expected}, got {actual})"
        ));
    }
    Ok(())
}

/// Safely extract either a ZIP or gzip-compressed TAR archive (`.tar.gz` / `.tgz`) into a TempDir.
pub(crate) fn extract_archive_bytes_safe(bytes: &[u8]) -> Result<tempfile::TempDir> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        return extract_tar_gz_safe(bytes);
    }

    // Write ZIP bytes to a temp file and reuse the hardened `extract_local_zip` pipeline.
    let mut temp_zip = tempfile::NamedTempFile::new()?;
    temp_zip.write_all(bytes)?;
    temp_zip.flush()?;
    SkillService::extract_local_zip(temp_zip.path())
}

/// Minimal hardened USTAR/PAX `.tar.gz` extractor enforcing the same path-traversal,
/// symlink-rejection, entry-count, and uncompressed-byte budgets as ZIP extraction.
fn extract_tar_gz_safe(gz_bytes: &[u8]) -> Result<tempfile::TempDir> {
    let temp_dir = tempfile::tempdir()?;
    let temp_path = temp_dir.path();
    let mut decoder = GzDecoder::new(Cursor::new(gz_bytes));

    let mut header = [0u8; 512];
    let mut total_bytes: u64 = 0;
    let mut entry_count: usize = 0;
    let mut pax_path: Option<String> = None;
    let mut gnu_long_name: Option<String> = None;

    loop {
        if !read_exact_or_eof(&mut decoder, &mut header)? {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }

        entry_count += 1;
        if entry_count > MAX_ARCHIVE_ENTRIES {
            return Err(anyhow!(
                "Archive has too many entries (limit {MAX_ARCHIVE_ENTRIES})"
            ));
        }

        let size = parse_tar_octal(&header[124..136])?;
        let typeflag = header[156];
        let name_field = read_c_str(&header[0..100]);
        let prefix_field = read_c_str(&header[345..500]);
        let default_path = if prefix_field.is_empty() {
            name_field
        } else {
            format!("{prefix_field}/{name_field}")
        };

        let padded_rem = ((512 - (size % 512)) % 512) as usize;

        match typeflag {
            b'x' => {
                // PAX extended header for next entry
                let data = read_tar_small_payload(&mut decoder, size, padded_rem, &mut total_bytes)?;
                pax_path = parse_pax_path(&data);
                continue;
            }
            b'g' => {
                // Global PAX header: skip safely
                let _ = read_tar_small_payload(&mut decoder, size, padded_rem, &mut total_bytes)?;
                continue;
            }
            b'L' => {
                // GNU long name for next entry
                let data = read_tar_small_payload(&mut decoder, size, padded_rem, &mut total_bytes)?;
                gnu_long_name = Some(
                    String::from_utf8_lossy(&data)
                        .trim_end_matches('\0')
                        .to_string(),
                );
                continue;
            }
            _ => {}
        }

        let raw_path = pax_path
            .take()
            .or_else(|| gnu_long_name.take())
            .unwrap_or(default_path);

        let safe_rel = sanitize_tar_rel_path(&raw_path);
        match typeflag {
            b'5' => {
                if let Some(rel) = safe_rel {
                    SkillService::create_dir_all_within_budget(&temp_path.join(rel), &mut total_bytes)?;
                }
                skip_tar_payload(&mut decoder, size + padded_rem as u64, &mut total_bytes)?;
            }
            b'0' | 0 => {
                if let Some(rel) = safe_rel {
                    let out = temp_path.join(rel);
                    if let Some(parent) = out.parent() {
                        SkillService::create_dir_all_within_budget(parent, &mut total_bytes)?;
                    }
                    let entry_mode = parse_tar_octal(&header[100..108]).ok().map(|m| m as u32);
                    let mut limited = (&mut decoder).take(size);
                    SkillService::write_file_within_budget(&mut limited, &out, &mut total_bytes)?;
                    SkillService::apply_unix_exec_bit_if_needed(&out, entry_mode);
                    if padded_rem > 0 {
                        let mut pad = [0u8; 512];
                        decoder.read_exact(&mut pad[..padded_rem])?;
                    }
                } else {
                    skip_tar_payload(&mut decoder, size + padded_rem as u64, &mut total_bytes)?;
                }
            }
            // Reject/skip symlinks, hardlinks, device nodes, FIFOs
            _ => {
                skip_tar_payload(&mut decoder, size + padded_rem as u64, &mut total_bytes)?;
            }
        }
    }

    Ok(temp_dir)
}

fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = reader.read(&mut buf[filled..])?;
        if n == 0 {
            if filled == 0 {
                return Ok(false);
            }
            return Err(anyhow!("Unexpected EOF while reading tar header"));
        }
        filled += n;
    }
    Ok(true)
}

fn parse_tar_octal(field: &[u8]) -> Result<u64> {
    let s = std::str::from_utf8(field)
        .unwrap_or("")
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).context("Invalid octal size in tar header")
}

fn read_c_str(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).to_string()
}

fn read_tar_small_payload<R: Read>(
    reader: &mut R,
    size: u64,
    padded_rem: usize,
    total_bytes: &mut u64,
) -> Result<Vec<u8>> {
    if size > 64 * 1024 {
        return Err(anyhow!("Tar metadata header too large"));
    }
    SkillService::charge_archive_budget(total_bytes, size)?;
    let mut buf = vec![0u8; size as usize];
    reader.read_exact(&mut buf)?;
    if padded_rem > 0 {
        let mut pad = [0u8; 512];
        reader.read_exact(&mut pad[..padded_rem])?;
    }
    Ok(buf)
}

fn skip_tar_payload<R: Read>(reader: &mut R, mut remaining: u64, total_bytes: &mut u64) -> Result<()> {
    let mut scratch = [0u8; 8192];
    while remaining > 0 {
        let to_read = (remaining as usize).min(scratch.len());
        let n = reader.read(&mut scratch[..to_read])?;
        if n == 0 {
            return Err(anyhow!("Unexpected EOF skipping tar entry"));
        }
        SkillService::charge_archive_budget(total_bytes, n as u64)?;
        remaining -= n as u64;
    }
    Ok(())
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    for line in text.lines() {
        if let Some((_, kv)) = line.split_once(' ') {
            if let Some(path) = kv.strip_prefix("path=") {
                return Some(path.to_string());
            }
        }
    }
    None
}

fn sanitize_tar_rel_path(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./").trim_matches('/');
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return None;
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn non_empty_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    #[test]
    fn parses_well_known_rfc_v02_index_and_enforces_schema_name_and_digest() {
        let index_url = normalize_well_known_index_url("developers.example.com").unwrap();
        assert_eq!(
            index_url.as_str(),
            "https://developers.example.com/.well-known/agent-skills/index.json"
        );

        let digest = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let payload = format!(
            r#"{{
              "$schema": "{WELL_KNOWN_SCHEMA_V02}",
              "skills": [
                {{
                  "name": "code-review",
                  "type": "skill-md",
                  "description": "Review PRs",
                  "url": "/.well-known/agent-skills/code-review/SKILL.md",
                  "digest": "{digest}"
                }},
                {{
                  "name": "wrangler",
                  "type": "archive",
                  "description": "Cloudflare Workers",
                  "url": "wrangler.tar.gz",
                  "digest": "{digest}"
                }},
                {{
                  "name": "Invalid_Name",
                  "type": "skill-md",
                  "description": "Should be skipped",
                  "url": "/bad.md",
                  "digest": "{digest}"
                }},
                {{
                  "name": "missing-digest",
                  "type": "skill-md",
                  "description": "No digest",
                  "url": "/nodigest.md",
                  "digest": "md5:1234"
                }},
                {{
                  "name": "http-insecure",
                  "type": "skill-md",
                  "description": "Insecure HTTP",
                  "url": "http://evil.example.com/SKILL.md",
                  "digest": "{digest}"
                }}
              ]
            }}"#
        );

        let skills = parse_well_known_index(&index_url, &payload).unwrap();
        assert_eq!(skills.len(), 2);
        assert_eq!(skills[0].name, "code-review");
        assert_eq!(skills[0].digest.as_deref(), Some(digest));
        assert!(matches!(
            &skills[0].download,
            SkillDownloadSource::SingleSkillMd { url, .. }
                if url == "https://developers.example.com/.well-known/agent-skills/code-review/SKILL.md"
        ));
        assert_eq!(skills[1].name, "wrangler");
        assert!(matches!(
            &skills[1].download,
            SkillDownloadSource::ArchiveUrl { url, .. }
                if url == "https://developers.example.com/.well-known/agent-skills/wrangler.tar.gz"
        ));

        let bad_schema = r#"{"$schema":"https://example.com/unknown.json","skills":[]}"#;
        assert!(parse_well_known_index(&index_url, bad_schema).is_err());
    }

    #[test]
    fn verifies_sha256_integrity_strictly() {
        let data = b"---\nname: demo\ndescription: test\n---\nhello";
        let mut h = Sha256::new();
        h.update(data);
        let hex = format!("{:x}", h.finalize());

        assert!(verify_sha256(data, &format!("sha256:{hex}")).is_ok());
        assert!(verify_sha256(data, &hex).is_ok());
        assert!(verify_sha256(b"tampered", &format!("sha256:{hex}")).is_err());
    }

    #[test]
    fn extracts_tar_gz_safely_and_blocks_path_traversal() {
        let tar_gz = build_test_tar_gz(&[
            ("my-skill/SKILL.md", b"---\nname: my-skill\ndescription: ok\n---\nbody"),
            ("../escape.txt", b"evil"),
            ("/abs/evil.txt", b"evil"),
        ]);

        let dir = extract_archive_bytes_safe(&tar_gz).unwrap();
        let skill_md = dir.path().join("my-skill/SKILL.md");
        assert!(skill_md.exists());
        assert!(!dir.path().join("escape.txt").exists());
        assert!(!dir.path().parent().unwrap().join("escape.txt").exists());
    }

    #[test]
    fn parses_skillsmp_github_tree_item() {
        let item = SkillsMpItem {
            id: "openclaw-nano-pdf".into(),
            name: "nano-pdf".into(),
            author: "openclaw".into(),
            description: "Edit PDFs".into(),
            github_url: "https://github.com/openclaw/openclaw/tree/main/skills/nano-pdf".into(),
            skill_url: "https://skillsmp.com/creators/openclaw/openclaw/skills-nano-pdf".into(),
            stars: 1200,
            category: Some("documents".into()),
            tags: vec!["pdf".into()],
            updated_at: Some("2026-12-01T00:00:00Z".into()),
        };
        let skill = skillsmp_item_to_skill(item).unwrap();
        assert_eq!(skill.directory, "nano-pdf");
        assert_eq!(skill.stars, Some(1200));
        assert_eq!(skill.installs, None);
        assert_eq!(skill.category.as_deref(), Some("documents"));
        assert_eq!(skill.tags, vec!["pdf"]);
        assert!(!skill.audited);
        assert!(matches!(
            skill.download,
            SkillDownloadSource::GitRepo { owner, name, branch, subdir, .. }
                if owner == "openclaw" && name == "openclaw" && branch == "main" && subdir == "skills/nano-pdf"
        ));
    }

    fn build_test_tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, data) in entries {
            let mut header = [0u8; 512];
            let name_bytes = name.as_bytes();
            header[..name_bytes.len()].copy_from_slice(name_bytes);
            header[100..108].copy_from_slice(b"0000644\0");
            header[108..116].copy_from_slice(b"0000000\0");
            header[116..124].copy_from_slice(b"0000000\0");
            let size_octal = format!("{:011o}\0", data.len());
            header[124..136].copy_from_slice(size_octal.as_bytes());
            header[136..148].copy_from_slice(b"00000000000\0");
            header[148..156].copy_from_slice(b"        ");
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            let cksum: u32 = header.iter().map(|&b| b as u32).sum();
            let cksum_str = format!("{cksum:06o}\0 ");
            header[148..156].copy_from_slice(cksum_str.as_bytes());
            tar.extend_from_slice(&header);
            tar.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar.extend(std::iter::repeat_n(0u8, pad));
        }
        tar.extend(std::iter::repeat_n(0u8, 1024));

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar).unwrap();
        enc.finish().unwrap()
    }
}
