//! Prompt repository discovery, local directory scanning, Markdown + YAML frontmatter
//! parsing, and batch import with conflict strategies.
//!
//! Inspired by the generic Markdown/frontmatter import pipeline in `ZiChuanLan/agent-purge`
//! (GitHub repo/branch/subpath parsing, mirror acceleration without token leakage,
//! `raw` -> `git blob` fallback, and local directory scanning).

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use futures::stream::{self, StreamExt};
use reqwest::header::{ACCEPT, AUTHORIZATION, USER_AGENT};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::AppError;
use crate::prompt::{Prompt, PromptRepo};
use crate::proxy::http_client;
use crate::services::skill::SkillService;
use crate::store::AppState;

const MAX_SCAN_FILES: usize = 200;
const MAX_SCAN_DEPTH: usize = 8;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const FETCH_CONCURRENCY: usize = 6;
const REQUEST_TIMEOUT_SECS: u64 = 20;
const GITHUB_USER_AGENT: &str = "Agent-Party-Prompt-Importer";

const IGNORED_FILENAMES: &[&str] = &[
    "readme.md",
    "readme.markdown",
    "license.md",
    "license.markdown",
    "changelog.md",
    "changelog.markdown",
    "contributing.md",
    "contributing.markdown",
    "code_of_conduct.md",
    "security.md",
    "summary.md",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGitHubPromptSpec {
    pub owner: String,
    pub name: String,
    pub branch: Option<String>,
    pub subpath: Option<String>,
    /// True when the user pasted a direct `/blob/<branch>/path/file.md` URL.
    pub single_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PromptImportCandidate {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub source_path: String,
    pub source_label: String,
    pub exists_in_library: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PromptImportScanResult {
    pub source_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_branch: Option<String>,
    pub items: Vec<PromptImportCandidate>,
    pub skipped: usize,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PromptImportConflictStrategy {
    Skip,
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptBatchImportItem {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PromptBatchImportResult {
    pub imported: usize,
    pub overwritten: usize,
    pub skipped: usize,
}

#[derive(Debug, Deserialize)]
struct FrontmatterDoc {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    tags: Option<FrontmatterTags>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FrontmatterTags {
    List(Vec<String>),
    Single(String),
}

#[derive(Debug, Deserialize)]
struct GitTreeResponse {
    tree: Vec<GitTreeEntry>,
}

#[derive(Debug, Deserialize)]
struct GitTreeEntry {
    path: String,
    #[serde(rename = "type")]
    entry_type: String,
    sha: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GitBlobResponse {
    content: String,
    encoding: String,
}

fn normalize_subpath(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let trimmed = raw.trim_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut parts = Vec::new();
    for segment in trimmed.split('/') {
        let seg = segment.trim();
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains('\\') {
            return Err(AppError::InvalidInput(format!(
                "Invalid repository subpath: {raw}"
            )));
        }
        parts.push(seg);
    }
    Ok(Some(parts.join("/")))
}

/// Validates and normalizes an optional GitHub mirror base URL.
///
/// Only HTTPS URLs without embedded credentials, query strings, or fragments are accepted.
pub fn validate_mirror_url(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let test_str = if raw.contains("{url}") {
        raw.replace(
            "{url}",
            "https://raw.githubusercontent.com/owner/repo/main/a.md",
        )
    } else {
        raw.to_string()
    };
    let parsed = Url::parse(&test_str)
        .map_err(|e| AppError::InvalidInput(format!("Invalid mirror URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Mirror URL must use https://".into(),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(AppError::InvalidInput("Mirror URL is missing host".into()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput(
            "Mirror URL must not contain credentials".into(),
        ));
    }
    if !raw.contains("{url}") && (parsed.query().is_some() || parsed.fragment().is_some()) {
        return Err(AppError::InvalidInput(
            "Mirror URL must not include query or fragment".into(),
        ));
    }
    Ok(Some(raw.trim_end_matches('/').to_string()))
}

/// Security invariant: GitHub tokens may ONLY be attached when NO mirror is active
/// and the target host is strictly `api.github.com` or `raw.githubusercontent.com`.
pub fn should_send_github_token(request_url: &str, mirror_url: Option<&str>) -> bool {
    if mirror_url.is_some_and(|value| !value.trim().is_empty()) {
        return false;
    }
    let Ok(parsed) = Url::parse(request_url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    matches!(
        parsed
            .host_str()
            .map(|host| host.to_ascii_lowercase())
            .as_deref(),
        Some("api.github.com") | Some("raw.githubusercontent.com")
    )
}

fn percent_encode_path_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            _ => {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    encoded
}

fn encode_repo_path(path: &str) -> String {
    path.split('/')
        .map(percent_encode_path_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Builds the raw file download URL, optionally accelerated via a validated mirror.
pub fn build_raw_github_url(
    owner: &str,
    repo: &str,
    branch: &str,
    file_path: &str,
    mirror_url: Option<&str>,
) -> String {
    let direct = format!(
        "https://raw.githubusercontent.com/{}/{}/{}/{}",
        percent_encode_path_segment(owner),
        percent_encode_path_segment(repo),
        encode_repo_path(branch),
        encode_repo_path(file_path),
    );
    match mirror_url.map(str::trim).filter(|value| !value.is_empty()) {
        Some(mirror) if mirror.contains("{url}") => mirror.replace("{url}", &direct),
        Some(mirror) => format!("{}/{}", mirror.trim_end_matches('/'), direct),
        None => direct,
    }
}

/// Parses GitHub repository specs:
/// - `owner/repo`
/// - `owner/repo@branch`
/// - `owner/repo/sub/path`
/// - `owner/repo@branch/sub/path`
/// - `https://github.com/owner/repo[.git]`
/// - `https://github.com/owner/repo/tree/<branch>[/sub/path]`
/// - `https://github.com/owner/repo/blob/<branch>/path/to/file.md`
pub fn parse_github_prompt_spec(
    input: &str,
    branch_override: Option<&str>,
    subpath_override: Option<&str>,
) -> Result<ParsedGitHubPromptSpec, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "Repository URL or owner/repo is required".into(),
        ));
    }

    let owner: String;
    let name: String;
    let mut parsed_branch: Option<String> = None;
    let mut parsed_subpath: Option<String> = None;
    let mut single_file = false;

    if trimmed.starts_with("http://") {
        return Err(AppError::InvalidInput(
            "Only https:// GitHub URLs or owner/repo shorthand are supported".into(),
        ));
    }

    if trimmed.starts_with("https://") {
        let url = Url::parse(trimmed)
            .map_err(|e| AppError::InvalidInput(format!("Invalid GitHub URL: {e}")))?;
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        if host != "github.com" && host != "www.github.com" {
            return Err(AppError::InvalidInput(
                "Only github.com repositories are supported".into(),
            ));
        }
        let segments: Vec<&str> = url
            .path_segments()
            .map(|iter| iter.filter(|seg| !seg.is_empty()).collect())
            .unwrap_or_default();
        if segments.len() < 2 {
            return Err(AppError::InvalidInput(
                "GitHub URL must include owner and repository name".into(),
            ));
        }
        owner = segments[0].to_string();
        name = segments[1].trim_end_matches(".git").to_string();
        if segments.len() >= 4 && (segments[2] == "tree" || segments[2] == "blob") {
            parsed_branch = Some(segments[3].to_string());
            if segments.len() > 4 {
                parsed_subpath = Some(segments[4..].join("/"));
            }
            if segments[2] == "blob" {
                single_file = true;
            }
        } else if segments.len() > 2 {
            return Err(AppError::InvalidInput(
                "Unsupported GitHub URL path; use repo root or /tree/<branch>/<path>".into(),
            ));
        }
    } else {
        let cleaned = trimmed.trim_matches('/');
        let parts: Vec<&str> = cleaned.split('/').filter(|seg| !seg.is_empty()).collect();
        if parts.len() < 2 {
            return Err(AppError::InvalidInput(
                "Expected owner/repo, owner/repo@branch, or a GitHub URL".into(),
            ));
        }
        owner = parts[0].to_string();
        let repo_part = parts[1];
        if let Some((repo_name, branch)) = repo_part.split_once('@') {
            name = repo_name.trim_end_matches(".git").to_string();
            if !branch.trim().is_empty() {
                parsed_branch = Some(branch.trim().to_string());
            }
        } else {
            name = repo_part.trim_end_matches(".git").to_string();
        }
        if parts.len() > 2 {
            parsed_subpath = Some(parts[2..].join("/"));
        }
    }

    let final_branch = branch_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or(parsed_branch);
    let final_subpath = match subpath_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => normalize_subpath(Some(value))?,
        None => normalize_subpath(parsed_subpath.as_deref())?,
    };

    SkillService::validate_repo_ref(&owner, &name, final_branch.as_deref().unwrap_or("")).map_err(
        |e| AppError::InvalidInput(format!("Invalid GitHub repository coordinate: {e}")),
    )?;

    Ok(ParsedGitHubPromptSpec {
        owner,
        name,
        branch: final_branch,
        subpath: final_subpath,
        single_file,
    })
}

/// Returns true when a relative file path should be ignored during prompt scanning
/// (non-markdown, hidden files/folders, `node_modules`, README/LICENSE/etc.).
pub fn should_skip_prompt_file(relative_path: &str) -> bool {
    let normalized = relative_path.replace('\\', "/");
    let segments: Vec<&str> = normalized
        .split('/')
        .filter(|seg| !seg.is_empty())
        .collect();
    if segments.is_empty() {
        return true;
    }
    for segment in &segments {
        if segment.starts_with('.') || segment.eq_ignore_ascii_case("node_modules") {
            return true;
        }
    }
    let file_name = segments.last().copied().unwrap_or_default();
    let lower = file_name.to_ascii_lowercase();
    if !(lower.ends_with(".md") || lower.ends_with(".markdown")) {
        return true;
    }
    IGNORED_FILENAMES.contains(&lower.as_str())
}

fn split_frontmatter(raw: &str) -> (Option<FrontmatterDoc>, &str) {
    let content = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines = content.split_inclusive('\n');
    let Some(first_line) = lines.next() else {
        return (None, content);
    };
    if first_line.trim() != "---" {
        return (None, content);
    }

    let mut yaml_end = first_line.len();
    let mut found_closing = false;
    let mut yaml_body = String::new();
    for line in lines {
        let trimmed = line.trim();
        yaml_end += line.len();
        if trimmed == "---" || trimmed == "..." {
            found_closing = true;
            break;
        }
        yaml_body.push_str(line);
    }
    if !found_closing {
        return (None, content);
    }
    match serde_yaml::from_str::<FrontmatterDoc>(&yaml_body) {
        Ok(doc) => (Some(doc), &content[yaml_end..]),
        Err(_) => (None, content),
    }
}

fn slugify_prompt_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_dash = false;
        } else if matches!(ch, '-' | '_' | ' ' | '/' | '.' | ':') {
            if !out.is_empty() && !last_dash {
                out.push('-');
                last_dash = true;
            }
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "prompt".to_string()
    } else {
        out
    }
}

fn first_markdown_heading(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let title = rest.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
        break;
    }
    None
}

fn file_stem_from_relative(relative_path: &str) -> String {
    let normalized = relative_path.replace('\\', "/");
    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    file_name
        .strip_suffix(".markdown")
        .or_else(|| file_name.strip_suffix(".MARKDOWN"))
        .or_else(|| file_name.strip_suffix(".md"))
        .or_else(|| file_name.strip_suffix(".MD"))
        .unwrap_or(file_name)
        .to_string()
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.into_iter()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty() && seen.insert(tag.clone()))
        .collect()
}

/// Parses a Markdown prompt file with optional YAML frontmatter.
/// Returns `None` if the prompt body is empty after trimming.
pub fn parse_prompt_markdown(
    raw: &str,
    relative_path: &str,
    source_label: &str,
) -> Option<PromptImportCandidate> {
    let (frontmatter, body_raw) = split_frontmatter(raw);
    let body = body_raw.trim().replace("\r\n", "\n");
    if body.is_empty() {
        return None;
    }

    let stem = file_stem_from_relative(relative_path);
    let path_without_ext = relative_path
        .replace('\\', "/")
        .trim_end_matches(".markdown")
        .trim_end_matches(".MARKDOWN")
        .trim_end_matches(".md")
        .trim_end_matches(".MD")
        .to_string();

    let (fm_id, fm_name, fm_desc, fm_tags) = match frontmatter {
        Some(doc) => {
            let tags = match doc.tags {
                Some(FrontmatterTags::List(items)) => normalize_tags(items),
                Some(FrontmatterTags::Single(value)) => {
                    normalize_tags(value.split([',', '，']).map(str::to_string).collect())
                }
                None => Vec::new(),
            };
            (
                doc.id
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                doc.name
                    .or(doc.title)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                doc.description
                    .or(doc.summary)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                tags,
            )
        }
        None => (None, None, None, Vec::new()),
    };

    let id = fm_id
        .map(|v| slugify_prompt_id(&v))
        .unwrap_or_else(|| slugify_prompt_id(&path_without_ext));
    let name = fm_name
        .or_else(|| first_markdown_heading(&body))
        .unwrap_or_else(|| stem.replace(['-', '_'], " "));

    Some(PromptImportCandidate {
        id,
        name,
        content: body,
        description: fm_desc,
        tags: fm_tags,
        source_path: relative_path.replace('\\', "/"),
        source_label: source_label.to_string(),
        exists_in_library: false,
    })
}

fn ensure_unique_candidate_ids(items: &mut [PromptImportCandidate]) {
    let mut used = HashSet::new();
    for item in items.iter_mut() {
        let base = item.id.clone();
        if used.insert(base.clone()) {
            continue;
        }
        let mut suffix = 2usize;
        loop {
            let candidate = format!("{base}-{suffix}");
            if used.insert(candidate.clone()) {
                item.id = candidate;
                break;
            }
            suffix += 1;
        }
    }
}

fn build_repo_id(owner: &str, name: &str, branch: &str, subpath: Option<&str>) -> String {
    match subpath {
        Some(sub) if !sub.is_empty() => format!("{owner}/{name}@{branch}/{sub}"),
        _ => format!("{owner}/{name}@{branch}"),
    }
}

fn collect_local_markdown_files(
    root: &Path,
    current: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf)>,
    skipped: &mut usize,
) -> Result<(), AppError> {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return Ok(());
    }
    let entries = std::fs::read_dir(current).map_err(|e| AppError::io(current, e))?;
    let mut sorted_entries: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    sorted_entries.sort();

    for path in sorted_entries {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            // Ensure symlinks do not escape the selected directory.
            let Ok(canonical) = path.canonicalize() else {
                *skipped += 1;
                continue;
            };
            if !canonical.starts_with(root) {
                *skipped += 1;
                continue;
            }
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            *skipped += 1;
            continue;
        };
        if file_name.starts_with('.') || file_name.eq_ignore_ascii_case("node_modules") {
            continue;
        }
        let target_meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        if target_meta.is_dir() {
            collect_local_markdown_files(root, &path, depth + 1, out, skipped)?;
        } else if target_meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if should_skip_prompt_file(&rel) {
                *skipped += 1;
                continue;
            }
            if target_meta.len() > MAX_FILE_BYTES {
                *skipped += 1;
                continue;
            }
            out.push((rel, path));
        }
    }
    Ok(())
}

async fn fetch_text_with_optional_token(
    client: &reqwest::Client,
    url: &str,
    mirror_url: Option<&str>,
    github_token: Option<&str>,
    accept: &str,
) -> Result<reqwest::Response, AppError> {
    let mut req = client
        .get(url)
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .header(USER_AGENT, GITHUB_USER_AGENT)
        .header(ACCEPT, accept);
    if should_send_github_token(url, mirror_url) {
        if let Some(token) = github_token.filter(|value| !value.trim().is_empty()) {
            req = req.header(AUTHORIZATION, format!("Bearer {}", token.trim()));
        }
    }
    req.send()
        .await
        .map_err(|e| AppError::Message(format!("Network request failed: {e}")))
}

async fn fetch_github_blob_text(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    sha: &str,
    mirror_url: Option<&str>,
    github_token: Option<&str>,
) -> Result<String, AppError> {
    let blob_url = format!(
        "https://api.github.com/repos/{}/{}/git/blobs/{}",
        percent_encode_path_segment(owner),
        percent_encode_path_segment(repo),
        percent_encode_path_segment(sha),
    );
    let resp = fetch_text_with_optional_token(
        client,
        &blob_url,
        mirror_url,
        github_token,
        "application/vnd.github+json",
    )
    .await?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "GitHub blob API returned HTTP {}",
            resp.status()
        )));
    }
    let blob: GitBlobResponse = resp
        .json()
        .await
        .map_err(|e| AppError::Message(format!("Failed to parse GitHub blob response: {e}")))?;
    if blob.encoding.eq_ignore_ascii_case("base64") {
        let compact: String = blob
            .content
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(compact)
            .map_err(|e| AppError::Message(format!("Failed to decode base64 blob: {e}")))?;
        String::from_utf8(bytes)
            .map_err(|e| AppError::Message(format!("Prompt file is not valid UTF-8: {e}")))
    } else {
        Ok(blob.content)
    }
}

fn collect_remote_candidates(
    fetched: Vec<(String, Result<Option<PromptImportCandidate>, AppError>)>,
    skipped: &mut usize,
) -> Result<(Vec<PromptImportCandidate>, Vec<String>), AppError> {
    let mut items = Vec::new();
    let mut failures = Vec::new();
    let mut read_count = 0;
    for (path, result) in fetched {
        match result {
            Ok(candidate) => {
                read_count += 1;
                if let Some(candidate) = candidate {
                    items.push(candidate);
                } else {
                    *skipped += 1;
                }
            }
            Err(error) => failures.push(format!("{path}: {error}")),
        }
    }
    if read_count == 0 && !failures.is_empty() {
        return Err(AppError::Message(format!(
            "Failed to read prompt files: {}",
            failures.join("; ")
        )));
    }
    Ok((items, failures))
}

pub struct PromptImportService;

impl PromptImportService {
    pub fn list_repos(state: &AppState) -> Result<Vec<PromptRepo>, AppError> {
        state.db.get_prompt_repos()
    }

    pub fn add_repo(
        state: &AppState,
        spec: &str,
        branch: Option<&str>,
        subpath: Option<&str>,
        mirror_url: Option<&str>,
    ) -> Result<PromptRepo, AppError> {
        let parsed = parse_github_prompt_spec(spec, branch, subpath)?;
        let normalized_mirror = validate_mirror_url(mirror_url)?;
        let resolved_branch = parsed.branch.unwrap_or_else(|| "main".to_string());
        let id = build_repo_id(
            &parsed.owner,
            &parsed.name,
            &resolved_branch,
            parsed.subpath.as_deref(),
        );
        let repo = PromptRepo {
            id: id.clone(),
            owner: parsed.owner,
            name: parsed.name,
            branch: resolved_branch,
            subpath: parsed.subpath,
            mirror_url: normalized_mirror,
            enabled: true,
        };
        let mut repos = state.db.get_prompt_repos()?;
        if let Some(existing) = repos.iter_mut().find(|item| item.id == id) {
            *existing = repo.clone();
        } else {
            repos.push(repo.clone());
        }
        state.db.save_prompt_repos(&repos)?;
        Ok(repo)
    }

    pub fn remove_repo(state: &AppState, id: &str) -> Result<(), AppError> {
        let mut repos = state.db.get_prompt_repos()?;
        repos.retain(|item| item.id != id);
        state.db.save_prompt_repos(&repos)
    }

    pub fn toggle_repo(state: &AppState, id: &str, enabled: bool) -> Result<(), AppError> {
        let mut repos = state.db.get_prompt_repos()?;
        let Some(repo) = repos.iter_mut().find(|item| item.id == id) else {
            return Err(AppError::InvalidInput(format!(
                "Prompt repository not found: {id}"
            )));
        };
        repo.enabled = enabled;
        state.db.save_prompt_repos(&repos)
    }

    pub async fn scan_github_repo(
        state: &AppState,
        spec: &str,
        branch: Option<&str>,
        subpath: Option<&str>,
        mirror_url: Option<&str>,
        github_token: Option<String>,
    ) -> Result<PromptImportScanResult, AppError> {
        let parsed = parse_github_prompt_spec(spec, branch, subpath)?;
        let normalized_mirror = validate_mirror_url(mirror_url)?;
        let client = http_client::get();

        // Candidate branch order: explicit branch -> main -> master
        let mut branch_candidates: Vec<String> = Vec::new();
        if let Some(explicit) = parsed
            .branch
            .as_deref()
            .filter(|b| !b.is_empty() && !b.eq_ignore_ascii_case("HEAD"))
        {
            branch_candidates.push(explicit.to_string());
        }
        if !branch_candidates.iter().any(|b| b == "main") {
            branch_candidates.push("main".to_string());
        }
        if !branch_candidates.iter().any(|b| b == "master") {
            branch_candidates.push("master".to_string());
        }

        let mut resolved_branch: Option<String> = None;
        let mut tree_entries: Vec<GitTreeEntry> = Vec::new();
        let mut last_error: Option<String> = None;

        for candidate_branch in &branch_candidates {
            let tree_url = format!(
                "https://api.github.com/repos/{}/{}/git/trees/{}?recursive=1",
                percent_encode_path_segment(&parsed.owner),
                percent_encode_path_segment(&parsed.name),
                encode_repo_path(candidate_branch),
            );
            let resp = fetch_text_with_optional_token(
                &client,
                &tree_url,
                normalized_mirror.as_deref(),
                github_token.as_deref(),
                "application/vnd.github+json",
            )
            .await?;
            if resp.status().as_u16() == 404 {
                last_error = Some(format!(
                    "Branch or repository not found ({}/{}@{})",
                    parsed.owner, parsed.name, candidate_branch
                ));
                continue;
            }
            if !resp.status().is_success() {
                return Err(AppError::Message(format!(
                    "GitHub API returned HTTP {} while listing {}/{}",
                    resp.status(),
                    parsed.owner,
                    parsed.name
                )));
            }
            let tree: GitTreeResponse = resp
                .json()
                .await
                .map_err(|e| AppError::Message(format!("Failed to parse GitHub tree: {e}")))?;
            resolved_branch = Some(candidate_branch.clone());
            tree_entries = tree.tree;
            break;
        }

        let Some(active_branch) = resolved_branch else {
            return Err(AppError::Message(last_error.unwrap_or_else(|| {
                format!(
                    "Unable to access repository {}/{}",
                    parsed.owner, parsed.name
                )
            })));
        };

        let subpath_prefix = parsed
            .subpath
            .as_deref()
            .map(|p| format!("{}/", p.trim_matches('/')));

        let mut skipped = 0usize;
        let mut selected_blobs: Vec<(String, String, String)> = Vec::new();
        for entry in tree_entries {
            if entry.entry_type != "blob" {
                continue;
            }
            if let Some(size) = entry.size {
                if size > MAX_FILE_BYTES {
                    skipped += 1;
                    continue;
                }
            }
            let relative_to_scope = if parsed.single_file {
                if parsed.subpath.as_deref() == Some(entry.path.as_str()) {
                    entry.path.clone()
                } else {
                    continue;
                }
            } else if let Some(prefix) = &subpath_prefix {
                let Some(stripped) = entry.path.strip_prefix(prefix) else {
                    continue;
                };
                stripped.to_string()
            } else {
                entry.path.clone()
            };

            if should_skip_prompt_file(&relative_to_scope) {
                skipped += 1;
                continue;
            }
            selected_blobs.push((entry.path, relative_to_scope, entry.sha));
            if selected_blobs.len() >= MAX_SCAN_FILES {
                break;
            }
        }

        let source_label = build_repo_id(
            &parsed.owner,
            &parsed.name,
            &active_branch,
            parsed.subpath.as_deref(),
        );
        let owner_ref = parsed.owner.clone();
        let name_ref = parsed.name.clone();
        let branch_ref = active_branch.clone();
        let mirror_ref = normalized_mirror.clone();
        let token_ref = github_token.clone();
        let label_ref = source_label.clone();

        let fetched = stream::iter(selected_blobs.into_iter().map(
            move |(full_path, rel_path, sha)| {
                let client = client.clone();
                let owner = owner_ref.clone();
                let name = name_ref.clone();
                let branch = branch_ref.clone();
                let mirror = mirror_ref.clone();
                let token = token_ref.clone();
                let source_label = label_ref.clone();
                async move {
                    let raw_url =
                        build_raw_github_url(&owner, &name, &branch, &full_path, mirror.as_deref());
                    let raw_result = match fetch_text_with_optional_token(
                        &client,
                        &raw_url,
                        mirror.as_deref(),
                        token.as_deref(),
                        "text/plain",
                    )
                    .await
                    {
                        Ok(resp) if resp.status().is_success() => {
                            resp.text().await.map_err(|error| {
                                AppError::Message(format!("Failed to read prompt: {error}"))
                            })
                        }
                        Ok(resp) => Err(AppError::Message(format!(
                            "Raw file returned HTTP {}",
                            resp.status()
                        ))),
                        Err(error) => Err(error),
                    };

                    // Fallback: raw -> GitHub Git Blob API (still obeying mirror/token rules).
                    let content = match raw_result {
                        Ok(text) => Ok(text),
                        Err(raw_error) => fetch_github_blob_text(
                            &client,
                            &owner,
                            &name,
                            &sha,
                            mirror.as_deref(),
                            token.as_deref(),
                        )
                        .await
                        .map_err(|blob_error| {
                            AppError::Message(format!("{raw_error}; {blob_error}"))
                        }),
                    };

                    (
                        rel_path.clone(),
                        content.map(|text| parse_prompt_markdown(&text, &rel_path, &source_label)),
                    )
                }
            },
        ))
        .buffer_unordered(FETCH_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

        let (mut items, failures) = collect_remote_candidates(fetched, &mut skipped)?;
        items.sort_by(|a, b| a.source_path.cmp(&b.source_path));
        ensure_unique_candidate_ids(&mut items);

        let existing = state.db.get_prompts()?;
        for item in &mut items {
            item.exists_in_library = existing.contains_key(&item.id);
        }

        Ok(PromptImportScanResult {
            source_label,
            resolved_branch: Some(active_branch),
            items,
            skipped,
            failures,
        })
    }

    pub fn scan_local_directory(
        state: &AppState,
        dir_path: &str,
    ) -> Result<PromptImportScanResult, AppError> {
        let trimmed = dir_path.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("Directory path is required".into()));
        }
        let path = Path::new(trimmed);
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(AppError::InvalidInput(
                "Directory path must not contain parent traversal segments".into(),
            ));
        }
        let canonical = path.canonicalize().map_err(|e| AppError::io(path, e))?;
        if !canonical.is_dir() {
            return Err(AppError::InvalidInput(format!(
                "Path is not a directory: {}",
                canonical.display()
            )));
        }

        let source_label = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| canonical.display().to_string());

        let mut files = Vec::new();
        let mut skipped = 0usize;
        collect_local_markdown_files(&canonical, &canonical, 0, &mut files, &mut skipped)?;

        let mut items = Vec::new();
        for (rel_path, full_path) in files {
            let Ok(raw) = std::fs::read_to_string(&full_path) else {
                skipped += 1;
                continue;
            };
            match parse_prompt_markdown(&raw, &rel_path, &source_label) {
                Some(candidate) => items.push(candidate),
                None => skipped += 1,
            }
        }
        ensure_unique_candidate_ids(&mut items);

        let existing = state.db.get_prompts()?;
        for item in &mut items {
            item.exists_in_library = existing.contains_key(&item.id);
        }

        Ok(PromptImportScanResult {
            source_label,
            resolved_branch: None,
            items,
            skipped,
            failures: Vec::new(),
        })
    }

    pub fn import_batch(
        state: &AppState,
        items: Vec<PromptBatchImportItem>,
        strategy: PromptImportConflictStrategy,
    ) -> Result<PromptBatchImportResult, AppError> {
        let existing = state.db.get_prompts()?;
        let now = chrono::Utc::now().timestamp();
        let mut imported = 0usize;
        let mut overwritten = 0usize;
        let mut skipped = 0usize;

        for item in items {
            let id = item.id.trim().to_string();
            let name = item.name.trim().to_string();
            if id.is_empty() || name.is_empty() || item.content.trim().is_empty() {
                skipped += 1;
                continue;
            }
            let existing_prompt = existing.get(&id);
            if existing_prompt.is_some() && strategy == PromptImportConflictStrategy::Skip {
                skipped += 1;
                continue;
            }
            let tags = normalize_tags(item.tags);
            let prompt = Prompt {
                id: id.clone(),
                name,
                content: item.content,
                description: item
                    .description
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                tags: if tags.is_empty() { None } else { Some(tags) },
                created_at: existing_prompt.and_then(|p| p.created_at).or(Some(now)),
                updated_at: Some(now),
            };
            state.db.save_prompt(&prompt)?;
            if existing_prompt.is_some() {
                overwritten += 1;
            } else {
                imported += 1;
            }
        }

        Ok(PromptBatchImportResult {
            imported,
            overwritten,
            skipped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use std::sync::Arc;

    fn test_state() -> AppState {
        let db = Arc::new(Database::memory().expect("in-memory db"));
        AppState::new(db)
    }

    #[tokio::test]
    #[ignore = "requires network and AGENT_PARTY_PROMPT_TEST_REPO"]
    async fn scans_configured_remote_repository() {
        let spec = std::env::var("AGENT_PARTY_PROMPT_TEST_REPO").expect("repository to verify");
        let scan =
            PromptImportService::scan_github_repo(&test_state(), &spec, None, None, None, None)
                .await
                .expect("remote repository scan");
        println!(
            "Scanned {}: {} candidates, {} skipped, {} failures",
            scan.source_label,
            scan.items.len(),
            scan.skipped,
            scan.failures.len()
        );
        assert!(!scan.items.is_empty());
        assert!(scan.failures.is_empty(), "{:?}", scan.failures);
    }

    #[test]
    fn reports_download_failures_instead_of_succeeding_with_an_empty_scan() {
        let failure = || Err(AppError::Message("HTTP 403".to_string()));
        let mut skipped = 0;
        let error = collect_remote_candidates(vec![("rule.md".into(), failure())], &mut skipped)
            .unwrap_err();
        assert!(error.to_string().contains("rule.md"));
        assert!(error.to_string().contains("HTTP 403"));
        assert_eq!(skipped, 0);

        let candidate = parse_prompt_markdown(
            "---\nid: example\nname: Example\nharness: any\nmodel: any\norder: 1\n---\n# A prompt\nKeep useful rules.",
            "example.md", "example/prompts@main",
        ).unwrap();
        let (items, failures) = collect_remote_candidates(
            vec![
                ("example.md".into(), Ok(Some(candidate))),
                ("rule.md".into(), failure()),
                ("empty.md".into(), Ok(None)),
            ],
            &mut skipped,
        )
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "example");
        assert_eq!(failures, vec!["rule.md: HTTP 403"]);
        assert_eq!(skipped, 1);
    }

    #[test]
    fn parses_shorthand_and_full_github_urls_with_branch_and_subpath() {
        let basic = parse_github_prompt_spec("acme/prompts", None, None).unwrap();
        assert_eq!(basic.owner, "acme");
        assert_eq!(basic.name, "prompts");
        assert_eq!(basic.branch, None);
        assert_eq!(basic.subpath, None);

        let with_branch =
            parse_github_prompt_spec("acme/prompts@develop/coding/review", None, None).unwrap();
        assert_eq!(with_branch.owner, "acme");
        assert_eq!(with_branch.name, "prompts");
        assert_eq!(with_branch.branch.as_deref(), Some("develop"));
        assert_eq!(with_branch.subpath.as_deref(), Some("coding/review"));

        let tree_url = parse_github_prompt_spec(
            "https://github.com/acme/prompts/tree/v2/templates/zh",
            None,
            None,
        )
        .unwrap();
        assert_eq!(tree_url.owner, "acme");
        assert_eq!(tree_url.name, "prompts");
        assert_eq!(tree_url.branch.as_deref(), Some("v2"));
        assert_eq!(tree_url.subpath.as_deref(), Some("templates/zh"));
        assert!(!tree_url.single_file);

        let blob_url = parse_github_prompt_spec(
            "https://github.com/acme/prompts/blob/main/review.md",
            None,
            None,
        )
        .unwrap();
        assert!(blob_url.single_file);
        assert_eq!(blob_url.subpath.as_deref(), Some("review.md"));

        assert!(parse_github_prompt_spec("http://github.com/acme/prompts", None, None).is_err());
        assert!(parse_github_prompt_spec("https://gitlab.com/acme/prompts", None, None).is_err());
        assert!(parse_github_prompt_spec("acme/prompts/../../secret", None, None).is_err());
    }

    #[test]
    fn enforces_mirror_validation_and_never_sends_token_to_mirrors() {
        assert_eq!(
            validate_mirror_url(Some("https://ghfast.top/"))
                .unwrap()
                .as_deref(),
            Some("https://ghfast.top")
        );
        assert!(validate_mirror_url(Some("http://ghfast.top")).is_err());
        assert!(validate_mirror_url(Some("https://user:pass@ghfast.top")).is_err());

        let direct = build_raw_github_url("acme", "prompts", "main", "zh/review.md", None);
        assert_eq!(
            direct,
            "https://raw.githubusercontent.com/acme/prompts/main/zh/review.md"
        );
        assert!(should_send_github_token(&direct, None));
        assert!(should_send_github_token(
            "https://api.github.com/repos/acme/prompts/git/trees/main",
            None
        ));

        let mirrored = build_raw_github_url(
            "acme",
            "prompts",
            "main",
            "zh/review.md",
            Some("https://ghfast.top"),
        );
        assert_eq!(
            mirrored,
            "https://ghfast.top/https://raw.githubusercontent.com/acme/prompts/main/zh/review.md"
        );
        // Critical security invariant: no token on mirror requests OR when mirror is active
        assert!(!should_send_github_token(&mirrored, None));
        assert!(!should_send_github_token(
            &mirrored,
            Some("https://ghfast.top")
        ));
        assert!(!should_send_github_token(
            "https://api.github.com/repos/acme/prompts/git/trees/main",
            Some("https://ghfast.top")
        ));
    }

    #[test]
    fn parses_markdown_with_frontmatter_and_fallbacks_and_skips_ignored_files() {
        assert!(should_skip_prompt_file("README.md"));
        assert!(should_skip_prompt_file("sub/readme.MD"));
        assert!(should_skip_prompt_file(".hidden/rule.md"));
        assert!(should_skip_prompt_file(".secret.md"));
        assert!(should_skip_prompt_file("notes.txt"));
        assert!(!should_skip_prompt_file("engineering/code-review.md"));

        let with_fm = "\u{feff}---\nid: custom-review\nname: Code Review Expert\ndescription: Strict review checklist\ntags:\n  - review\n  - quality\n---\n\nAlways inspect edge cases.\r\n";
        let parsed = parse_prompt_markdown(with_fm, "eng/review.md", "acme/prompts@main").unwrap();
        assert_eq!(parsed.id, "custom-review");
        assert_eq!(parsed.name, "Code Review Expert");
        assert_eq!(
            parsed.description.as_deref(),
            Some("Strict review checklist")
        );
        assert_eq!(parsed.tags, vec!["review", "quality"]);
        assert_eq!(parsed.content, "Always inspect edge cases.");

        let no_fm = "# Refactoring Guide\n\nKeep diffs small.";
        let fallback = parse_prompt_markdown(no_fm, "refactor-guide.md", "local").unwrap();
        assert_eq!(fallback.id, "refactor-guide");
        assert_eq!(fallback.name, "Refactoring Guide");
        assert!(fallback.tags.is_empty());

        let no_heading = "Just plain instructions.";
        let stem_only = parse_prompt_markdown(no_heading, "clean_code.md", "local").unwrap();
        assert_eq!(stem_only.id, "clean-code");
        assert_eq!(stem_only.name, "clean code");

        let empty_body = "---\nname: Empty\n---\n   \n";
        assert!(parse_prompt_markdown(empty_body, "empty.md", "local").is_none());
    }

    #[test]
    fn scans_local_directory_and_imports_with_skip_and_overwrite_strategies() {
        let state = test_state();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "# Ignore me").unwrap();
        std::fs::write(dir.path().join(".hidden.md"), "# Ignore hidden").unwrap();
        std::fs::write(dir.path().join("empty.md"), "   \n  ").unwrap();
        std::fs::write(
            dir.path().join("review.md"),
            "---\nid: code-review\nname: Code Review\ntags: review, quality\n---\nCheck tests.",
        )
        .unwrap();
        let nested = dir.path().join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("docs.md"), "# Docs Helper\nWrite clear docs.").unwrap();

        let scan = PromptImportService::scan_local_directory(&state, dir.path().to_str().unwrap())
            .unwrap();
        assert_eq!(scan.items.len(), 2);
        assert!(scan.skipped >= 2);
        assert!(scan
            .items
            .iter()
            .any(|i| i.id == "code-review" && i.tags == vec!["review", "quality"]));
        assert!(scan
            .items
            .iter()
            .any(|i| i.id == "nested-docs" && i.name == "Docs Helper"));

        let batch_items: Vec<PromptBatchImportItem> = scan
            .items
            .iter()
            .map(|c| PromptBatchImportItem {
                id: c.id.clone(),
                name: c.name.clone(),
                content: c.content.clone(),
                description: c.description.clone(),
                tags: c.tags.clone(),
            })
            .collect();

        let first = PromptImportService::import_batch(
            &state,
            batch_items.clone(),
            PromptImportConflictStrategy::Skip,
        )
        .unwrap();
        assert_eq!(
            first,
            PromptBatchImportResult {
                imported: 2,
                overwritten: 0,
                skipped: 0
            }
        );

        // Re-scan should now mark items as existing in library.
        let rescan =
            PromptImportService::scan_local_directory(&state, dir.path().to_str().unwrap())
                .unwrap();
        assert!(rescan.items.iter().all(|item| item.exists_in_library));

        // Skip strategy skips existing items.
        let second = PromptImportService::import_batch(
            &state,
            batch_items.clone(),
            PromptImportConflictStrategy::Skip,
        )
        .unwrap();
        assert_eq!(
            second,
            PromptBatchImportResult {
                imported: 0,
                overwritten: 0,
                skipped: 2
            }
        );

        // Overwrite strategy updates existing items.
        let mut updated_items = batch_items;
        updated_items[0].content = "Updated instructions.".into();
        let third = PromptImportService::import_batch(
            &state,
            updated_items,
            PromptImportConflictStrategy::Overwrite,
        )
        .unwrap();
        assert_eq!(
            third,
            PromptBatchImportResult {
                imported: 0,
                overwritten: 2,
                skipped: 0
            }
        );
        let stored = state.db.get_prompts().unwrap();
        assert_eq!(stored[&scan.items[0].id].content, "Updated instructions.");
    }

    #[test]
    fn prompt_repos_crud_round_trip() {
        let state = test_state();
        assert!(PromptImportService::list_repos(&state).unwrap().is_empty());

        let added = PromptImportService::add_repo(
            &state,
            "acme/prompt-pack@main/coding",
            None,
            None,
            Some("https://ghfast.top/"),
        )
        .unwrap();
        assert_eq!(added.owner, "acme");
        assert_eq!(added.name, "prompt-pack");
        assert_eq!(added.branch, "main");
        assert_eq!(added.subpath.as_deref(), Some("coding"));
        assert_eq!(added.mirror_url.as_deref(), Some("https://ghfast.top"));
        assert!(added.enabled);

        PromptImportService::toggle_repo(&state, &added.id, false).unwrap();
        let list = PromptImportService::list_repos(&state).unwrap();
        assert_eq!(list.len(), 1);
        assert!(!list[0].enabled);

        PromptImportService::remove_repo(&state, &added.id).unwrap();
        assert!(PromptImportService::list_repos(&state).unwrap().is_empty());
    }
}
