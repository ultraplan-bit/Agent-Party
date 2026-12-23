//! Multi-source MCP Registry & Direct Package Resolution.
//!
//! Supported online MCP sources:
//! - `official`: Official MCP Registry v0.1 (`https://registry.modelcontextprotocol.io/v0.1/servers`)
//! - `github`: GitHub MCP Registry v0.1 (`https://api.mcp.github.com/v0.1/servers`)
//! - `modelscope`: ModelScope MCP Marketplace (`https://www.modelscope.cn/openapi/v1/mcp/servers`)
//! - `docker`: Official Docker MCP Catalog (`https://desktop.docker.com/mcp/catalog/v2/catalog.yaml`)
//! - `smithery`: Smithery MCP Registry (`https://registry.smithery.ai/servers`)
//! - `glama`: Glama MCP Directory (`https://glama.ai/api/mcp/v1`, BYOK API key required)
//! - `custom`: Any MCP Generic Registry v0.1 compatible subregistry (including PulseMCP & private hubs)
//!
//! Also resolves direct GitHub (Python / Node.js), PyPI, and npm URLs/package names,
//! and applies a strict Docker runtime option allowlist (inspired by yetone/magpie, MIT).

mod direct_resolve;
mod docker;
mod glama;
mod modelscope;
mod official;
mod smithery;

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use official::{RegistryArg, RegistryPackage};

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
pub(crate) const DEFAULT_LIMIT: usize = 60;
pub(crate) const MAX_LIMIT: usize = 100;
const POPULAR_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryInput {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub secret: bool,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryEntry {
    pub id: String,
    pub registry_id: String,
    pub name: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub transport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    pub server: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_env: Vec<McpRegistryInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_headers: Vec<McpRegistryInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution_url: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub verified: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub needs_detail: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_count: Option<u64>,
}

fn default_source() -> String {
    "official".to_string()
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistrySearchRequest {
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub force_refresh: bool,
    #[serde(default)]
    pub custom_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub custom_headers: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistrySearchResult {
    pub entries: Vec<McpRegistryEntry>,
    pub query: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryResolveRequest {
    pub source: String,
    pub registry_id: String,
    #[serde(default)]
    pub api_key: Option<String>,
}

struct CachedBrowse {
    fetched_at: Instant,
    result: McpRegistrySearchResult,
}

static BROWSE_CACHE: OnceLock<Mutex<HashMap<String, CachedBrowse>>> = OnceLock::new();

fn browse_cache() -> &'static Mutex<HashMap<String, CachedBrowse>> {
    BROWSE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn placeholder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\{[^{}]+\}").expect("valid placeholder regex"))
}

fn unsafe_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[^a-z0-9._-]+").expect("valid name sanitize regex"))
}

fn volume_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]*$").expect("valid volume regex"))
}

fn env_block_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#""env"\s*:\s*\{"#).expect("valid env block regex"))
}

fn env_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9_]*$").expect("valid env key regex"))
}

pub(crate) fn secret_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"KEY|TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL|AUTH").expect("valid secret regex")
    })
}

/// Backward-compatible entry point searching the official MCP Registry.
pub async fn search_registry(
    query: &str,
    limit: Option<usize>,
    force_refresh: bool,
) -> Result<McpRegistrySearchResult> {
    search_registry_with_request(McpRegistrySearchRequest {
        source: Some("official".to_string()),
        query: query.to_string(),
        limit,
        cursor: None,
        force_refresh,
        custom_url: None,
        api_key: None,
        custom_headers: None,
    })
    .await
}

/// Search or browse any supported MCP Registry source (plus direct GitHub/PyPI/npm resolution).
pub async fn search_registry_with_request(
    req: McpRegistrySearchRequest,
) -> Result<McpRegistrySearchResult> {
    let source = req
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("official")
        .to_ascii_lowercase();
    let trimmed = req.query.trim();
    let limit = req.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let cursor = req.cursor.as_deref().map(str::trim).filter(|c| !c.is_empty());

    let can_cache = trimmed.is_empty()
        && cursor.is_none()
        && matches!(source.as_str(), "official" | "github" | "modelscope");
    if can_cache && !req.force_refresh {
        if let Ok(guard) = browse_cache().lock() {
            if let Some(cached) = guard.get(&source) {
                if cached.fetched_at.elapsed() < POPULAR_CACHE_TTL {
                    let mut out = cached.result.clone();
                    out.entries.truncate(limit);
                    return Ok(out);
                }
            }
        }
    }

    // Direct GitHub (Python/Node), PyPI, or npm URL resolution when query looks like a direct link.
    let mut direct_entry: Option<McpRegistryEntry> = None;
    let mut registry_query = trimmed.to_string();
    if cursor.is_none() && !trimmed.is_empty() {
        if let Some(repo_at) = direct_resolve::parse_github_repo_at(trimmed) {
            direct_entry = direct_resolve::resolve_github_mcp(&repo_at).await;
            registry_query = repo_at
                .repo
                .rsplit('/')
                .next()
                .unwrap_or(trimmed)
                .to_string();
        } else if let Some(pkg) = direct_resolve::parse_pypi_project_url(trimmed) {
            direct_entry = direct_resolve::resolve_pypi_mcp(&pkg).await;
            registry_query = pkg;
        } else if let Some(pkg) = direct_resolve::parse_npm_package_url(trimmed) {
            direct_entry = direct_resolve::resolve_npm_mcp(&pkg).await;
            registry_query = pkg;
        }
    }

    let source_res = match source.as_str() {
        "official" => {
            official::fetch_v01_registry(
                official::OFFICIAL_REGISTRY_API_URL,
                "official",
                &registry_query,
                limit,
                cursor,
                None,
                None,
                true,
            )
            .await
        }
        "github" => {
            let token = req
                .api_key
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    crate::services::skill_repo_tokens::RepoTokenStore::system()
                        .get("github.com")
                        .ok()
                        .flatten()
                });
            official::fetch_v01_registry(
                official::GITHUB_REGISTRY_API_URL,
                "github",
                &registry_query,
                limit,
                cursor,
                token.as_deref(),
                None,
                false,
            )
            .await
        }
        "modelscope" => {
            modelscope::search(&registry_query, limit, cursor, req.api_key.as_deref()).await
        }
        "docker" => docker::search(&registry_query, limit, cursor, req.force_refresh).await,
        "smithery" => {
            smithery::search(&registry_query, limit, cursor, req.api_key.as_deref()).await
        }
        "glama" => glama::search(&registry_query, limit, cursor, req.api_key.as_deref()).await,
        "custom" => {
            let custom_url = req
                .custom_url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| anyhow!("Custom MCP Registry URL is required"))?;
            official::fetch_v01_registry(
                custom_url,
                "custom",
                &registry_query,
                limit,
                cursor,
                req.api_key.as_deref(),
                req.custom_headers.as_ref(),
                true,
            )
            .await
        }
        other => Err(anyhow!("Unsupported MCP Registry source: {other}")),
    };

    let mut result = match source_res {
        Ok(res) => res,
        Err(err) => {
            if let Some(entry) = direct_entry {
                return Ok(McpRegistrySearchResult {
                    entries: vec![entry],
                    query: trimmed.to_string(),
                    source,
                    next_cursor: None,
                    attribution: None,
                });
            }
            return Err(err);
        }
    };

    // Fallback direct PyPI / npm package lookup when query looks like a package name on first page.
    if direct_entry.is_none() && cursor.is_none() && !trimmed.is_empty() {
        let mut fallback: Option<McpRegistryEntry> = None;
        if direct_resolve::looks_like_npm_mcp_package(trimmed) {
            fallback = direct_resolve::resolve_npm_mcp(trimmed).await;
        }
        if fallback.is_none() && direct_resolve::looks_like_pypi_mcp_package(trimmed) {
            fallback = direct_resolve::resolve_pypi_mcp(trimmed).await;
        }
        if let Some(pkg_entry) = fallback {
            let duplicate = result.entries.iter().any(|e| {
                e.id.eq_ignore_ascii_case(&pkg_entry.id)
                    || e.name.eq_ignore_ascii_case(&pkg_entry.name)
            });
            if !duplicate {
                direct_entry = Some(pkg_entry);
            }
        }
    }

    if let Some(entry) = direct_entry {
        let key = server_dedup_key(&entry.server);
        result
            .entries
            .retain(|existing| server_dedup_key(&existing.server) != key);
        result.entries.insert(0, entry);
    }

    result.entries.truncate(limit);
    result.query = trimmed.to_string();

    if can_cache {
        if let Ok(mut guard) = browse_cache().lock() {
            guard.insert(
                source,
                CachedBrowse {
                    fetched_at: Instant::now(),
                    result: result.clone(),
                },
            );
        }
    }

    Ok(result)
}

/// Resolve full runnable configuration for entries that require a detail fetch before install
/// (e.g. ModelScope `server_config` / `env_schema` or Smithery `connections`).
pub async fn resolve_registry_entry(req: McpRegistryResolveRequest) -> Result<McpRegistryEntry> {
    match req.source.trim().to_ascii_lowercase().as_str() {
        "modelscope" => {
            modelscope::resolve_detail(&req.registry_id, req.api_key.as_deref()).await
        }
        "smithery" => smithery::resolve_detail(&req.registry_id, req.api_key.as_deref()).await,
        other => Err(anyhow!(
            "Source '{other}' does not require separate detail resolution"
        )),
    }
}

// ───────────────────── Package Launch & Docker Allowlist ─────────────────────

fn build_package_launch(pkg: &RegistryPackage) -> Option<(String, Vec<String>)> {
    let mut rt_all = Vec::new();
    let mut opts = Vec::new();
    let mut prog = Vec::new();

    for arg in &pkg.runtime_arguments {
        let (tokens, missing_required) = arg_tokens(arg);
        if missing_required {
            return None;
        }
        match pkg.registry_type.as_str() {
            "pypi" => {
                if is_uv_runtime_opt(arg, &tokens) {
                    opts.extend(tokens.iter().cloned());
                } else {
                    prog.extend(tokens.iter().cloned());
                }
            }
            "npm" => {
                if is_npx_runtime_opt(arg, &tokens) {
                    opts.extend(tokens.iter().cloned());
                } else {
                    prog.extend(tokens.iter().cloned());
                }
            }
            "oci" => {
                if !tokens.is_empty() && !docker_opt_safe(arg, &tokens) {
                    if arg.is_required {
                        return None;
                    }
                    continue;
                }
                opts.extend(tokens.iter().cloned());
            }
            _ => return None,
        }
        rt_all.extend(tokens);
    }

    let mut pkg_args = Vec::new();
    for arg in &pkg.package_arguments {
        let (tokens, missing_required) = arg_tokens(arg);
        if !tokens.is_empty() {
            pkg_args.extend(tokens);
        } else if missing_required && arg.arg_type == "named" {
            return None;
        }
    }

    match pkg.registry_type.as_str() {
        "npm" => build_npx_line(&pkg.identifier, &rt_all, &opts, &prog, &pkg_args),
        "pypi" => build_uvx_line(&pkg.identifier, &rt_all, &opts, &prog, &pkg_args),
        "oci" => {
            let mut args = vec!["run".to_string(), "-i".to_string(), "--rm".to_string()];
            for env in &pkg.environment_variables {
                if !env.name.trim().is_empty() && (env.is_required || env.is_secret) {
                    args.push("-e".to_string());
                    args.push(env.name.trim().to_string());
                }
            }
            for opt in opts {
                if matches!(opt.as_str(), "-i" | "--rm" | "--interactive") {
                    continue;
                }
                args.push(opt);
            }
            args.push(pkg.identifier.clone());
            args.extend(pkg_args);
            Some(("docker".to_string(), args))
        }
        _ => None,
    }
}

fn arg_tokens(arg: &RegistryArg) -> (Vec<String>, bool) {
    let raw = if !arg.value.is_empty() {
        arg.value.as_str()
    } else {
        arg.default.as_str()
    };
    let val = if placeholder_re().is_match(raw) {
        ""
    } else {
        raw.trim()
    };
    if !val.is_empty() {
        if arg.arg_type == "named" && !arg.name.trim().is_empty() {
            return (vec![arg.name.trim().to_string(), val.to_string()], false);
        }
        return (vec![val.to_string()], false);
    }
    (Vec::new(), arg.is_required)
}

fn is_uv_opt_flag(flag: &str) -> Option<bool> {
    match flag {
        "--from"
        | "--with"
        | "-w"
        | "--with-editable"
        | "--with-requirements"
        | "-p"
        | "--python"
        | "--prerelease"
        | "--index"
        | "--index-url"
        | "-i"
        | "--extra-index-url"
        | "--default-index"
        | "--resolution"
        | "--constraints"
        | "-c"
        | "--overrides" => Some(true),
        "--isolated" | "--refresh" | "--offline" | "-q" | "--quiet" | "-n" | "--no-cache"
        | "--no-config" => Some(false),
        _ => None,
    }
}

fn is_uv_runtime_opt(arg: &RegistryArg, tokens: &[String]) -> bool {
    let Some(first) = tokens.first() else {
        return false;
    };
    let key = if arg.arg_type == "named" {
        arg.name.as_str()
    } else {
        first.as_str()
    };
    is_uv_opt_flag(key).is_some()
}

fn is_npx_runtime_opt(arg: &RegistryArg, tokens: &[String]) -> bool {
    let Some(first) = tokens.first() else {
        return false;
    };
    let key = if arg.arg_type == "named" {
        arg.name.as_str()
    } else {
        first.as_str()
    };
    matches!(key, "-p" | "--package" | "-y" | "--yes")
}

fn build_npx_line(
    identifier: &str,
    rt_all: &[String],
    opts: &[String],
    prog: &[String],
    pkg_args: &[String],
) -> Option<(String, Vec<String>)> {
    let mut line = Vec::new();
    if rt_all.iter().any(|item| item == identifier) {
        line.extend(rt_all.iter().cloned());
        line.extend(pkg_args.iter().cloned());
    } else {
        line.extend(opts.iter().cloned());
        line.push(identifier.to_string());
        line.extend(prog.iter().cloned());
        line.extend(pkg_args.iter().cloned());
    }

    let mut pkg = String::new();
    let mut idx = 0;
    while idx < line.len() {
        let token = line[idx].as_str();
        if token == "-y" || token == "--yes" {
            idx += 1;
        } else if (token == "-p" || token == "--package") && idx + 1 < line.len() {
            pkg = line[idx + 1].clone();
            idx += 2;
        } else if let Some(rest) = token.strip_prefix("--package=") {
            pkg = rest.to_string();
            idx += 1;
        } else {
            break;
        }
    }
    if idx >= line.len() {
        return None;
    }

    let mut exe = line[idx].clone();
    let rest = &line[idx + 1..];
    let mut out = vec!["-y".to_string()];
    if !pkg.is_empty() && exe != pkg.rsplit('/').next().unwrap_or(&pkg) {
        out.push("--package".to_string());
        out.push(pkg);
    } else if !pkg.is_empty() {
        exe = pkg;
    }
    out.push(exe);
    out.extend(rest.iter().cloned());
    Some(("npx".to_string(), out))
}

fn build_uvx_line(
    identifier: &str,
    rt_all: &[String],
    opts: &[String],
    prog: &[String],
    pkg_args: &[String],
) -> Option<(String, Vec<String>)> {
    if let Some(pos) = rt_all.iter().position(|t| t == "-m") {
        if pos + 1 < rt_all.len() {
            let mut out = vec![
                "--from".to_string(),
                identifier.to_string(),
                "python".to_string(),
                "-m".to_string(),
                rt_all[pos + 1].clone(),
            ];
            out.extend(pkg_args.iter().cloned());
            return Some(("uvx".to_string(), out));
        }
    }

    let mut opts_vec = opts.to_vec();
    let mut pa_slice = pkg_args;
    if pa_slice.first().map(String::as_str) == Some("--with") {
        let take = pa_slice.len().min(2);
        opts_vec.extend(pa_slice[..take].iter().cloned());
        pa_slice = &pa_slice[take..];
    }

    let has_from = opts_vec.iter().any(|t| t == "--from");
    let mut line = Vec::new();
    if pa_slice.first().map(String::as_str) == Some("--from") {
        line.extend(opts_vec);
        line.extend(prog.iter().cloned());
        line.extend(pa_slice.iter().cloned());
    } else if has_from && prog.is_empty() {
        line.extend(opts_vec);
        line.push(identifier.to_string());
        line.extend(pa_slice.iter().cloned());
    } else if has_from || prog.iter().any(|t| t == identifier) {
        line.extend(opts_vec);
        line.extend(prog.iter().cloned());
        line.extend(pa_slice.iter().cloned());
    } else {
        line.extend(opts_vec);
        line.push(identifier.to_string());
        line.extend(prog.iter().cloned());
        line.extend(pa_slice.iter().cloned());
    }

    let mut head = Vec::new();
    let mut from_spec = String::new();
    let mut idx = 0;
    while idx < line.len() {
        let token = line[idx].as_str();
        let Some(takes_value) = is_uv_opt_flag(token) else {
            break;
        };
        if takes_value && idx + 1 < line.len() {
            if token == "--from" {
                from_spec = line[idx + 1].clone();
            } else {
                head.push(line[idx].clone());
                head.push(line[idx + 1].clone());
            }
            idx += 2;
        } else {
            head.push(line[idx].clone());
            idx += 1;
        }
    }
    if idx >= line.len() {
        return None;
    }

    let exe = line[idx].clone();
    let rest = &line[idx + 1..];
    if !from_spec.is_empty() && from_spec != exe {
        head.push("--from".to_string());
        head.push(from_spec);
    }
    head.push(exe);
    head.extend(rest.iter().cloned());
    Some(("uvx".to_string(), head))
}

/// Allowlist of safe `docker run` flags for untrusted public MCP Registry OCI entries
/// (adapted from yetone/magpie `internal/library/market_docker.go`, MIT).
/// Blocks `--privileged`, `--network host`, host bind mounts, `--pid host`, `--env-file`, etc.
fn docker_opt_safe(arg: &RegistryArg, tokens: &[String]) -> bool {
    let (name, val) = if arg.arg_type == "named" && tokens.len() == 2 {
        (tokens[0].as_str(), Some(tokens[1].as_str()))
    } else if tokens.len() == 1 {
        let token = tokens[0].as_str();
        if !token.starts_with('-') {
            return false;
        }
        match token.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (token, None),
        }
    } else {
        return false;
    };

    let Some(val) = val else {
        return matches!(
            name,
            "-i" | "--interactive" | "--rm" | "--init" | "--read-only"
        );
    };

    if matches!(
        name,
        "-e" | "--env"
            | "--entrypoint"
            | "-w"
            | "--workdir"
            | "-u"
            | "--user"
            | "--platform"
            | "--name"
            | "--pull"
    ) {
        return true;
    }

    match name {
        "-v" | "--volume" => safe_docker_volume(val),
        "--mount" => safe_docker_mount(val),
        "--network" | "--net" => matches!(val, "none" | "bridge"),
        _ => false,
    }
}

fn safe_docker_volume(v: &str) -> bool {
    if v.contains('\\') {
        return false;
    }
    let parts: Vec<&str> = v.split(':').collect();
    match parts.as_slice() {
        [container_path] => container_path.starts_with('/'),
        [volume, container_path] => {
            volume_name_re().is_match(volume) && container_path.starts_with('/')
        }
        [volume, container_path, opts] => {
            volume_name_re().is_match(volume)
                && container_path.starts_with('/')
                && opts.split(',').all(|opt| {
                    matches!(
                        opt,
                        "ro" | "rw"
                            | "z"
                            | "Z"
                            | "nocopy"
                            | "readonly"
                            | "consistent"
                            | "cached"
                            | "delegated"
                    )
                })
        }
        _ => false,
    }
}

fn safe_docker_mount(v: &str) -> bool {
    let mut mount_type = "volume".to_string();
    for field in v.split(',') {
        let (k, val) = field.split_once('=').unwrap_or((field, ""));
        match k.trim().to_ascii_lowercase().as_str() {
            "type" => mount_type = val.to_ascii_lowercase(),
            "src" | "source" if !volume_name_re().is_match(val) => {
                return false;
            }
            "bind-propagation" | "bind-recursive" | "volume-driver" | "volume-opt" => {
                return false;
            }
            _ => {}
        }
    }
    matches!(mount_type.as_str(), "volume" | "tmpfs")
}

// ───────────────────────────── Shared Helpers ─────────────────────────────

pub(super) fn extract_readme_env_inputs(readme: &str) -> Vec<McpRegistryInput> {
    let mut keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for mat in env_block_re().find_iter(readme) {
        let start = mat.end() - 1;
        let mut de = serde_json::Deserializer::from_str(&readme[start..]).into_iter::<Value>();
        if let Some(Ok(Value::Object(map))) = de.next() {
            for (k, _) in map {
                if env_key_re().is_match(&k) && seen.insert(k.clone()) {
                    keys.push(k);
                }
            }
        }
    }
    let required = keys.len() == 1;
    keys.into_iter()
        .map(|key| McpRegistryInput {
            secret: secret_key_re().is_match(&key),
            key,
            description: None,
            required,
            placeholder: None,
        })
        .collect()
}

pub(super) fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(super) fn is_http_url(raw: &str) -> bool {
    raw.starts_with("https://") || raw.starts_with("http://")
}

pub(super) fn extract_github_owner(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    let host = parsed.host_str()?;
    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com") {
        return None;
    }
    let owner = parsed.path().trim_matches('/').split('/').next()?;
    if owner.is_empty() {
        None
    } else {
        Some(owner.to_string())
    }
}

pub(super) fn short_name(raw: &str) -> String {
    let tail = raw.rsplit('/').next().unwrap_or(raw).to_ascii_lowercase();
    let mut s = tail.as_str();
    for prefix in ["mcp-server-", "server-", "mcp-"] {
        if let Some(stripped) = s.strip_prefix(prefix) {
            s = stripped;
            break;
        }
    }
    for suffix in ["-mcp-server", "-mcp", "-server", "_mcp", ".mcp"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped;
            break;
        }
    }
    let candidate = if s.is_empty() { tail.as_str() } else { s };
    let mut cleaned = unsafe_name_re()
        .replace_all(candidate, "-")
        .trim_matches(|c| c == '-' || c == '_')
        .to_string();
    if cleaned.len() > 64 {
        cleaned.truncate(64);
    }
    if cleaned.is_empty() {
        "server".to_string()
    } else {
        cleaned
    }
}

pub(super) fn server_dedup_key(server: &Value) -> String {
    if let Some(url) = server.get("url").and_then(Value::as_str) {
        return format!("remote:{}", url.trim_end_matches('/').to_ascii_lowercase());
    }
    let cmd = server
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let args: Vec<&str> = server
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    format!("stdio:{}:{}", cmd, args.join("\x00"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn converts_remote_streamable_http_server_and_headers() {
        let payload: official::RegistryApiResponse = serde_json::from_value(json!({
            "servers": [
                {
                    "server": {
                        "name": "io.github.upstash/context7-mcp",
                        "title": "Context7",
                        "description": "Up-to-date library docs",
                        "websiteUrl": "https://context7.com",
                        "repository": { "url": "https://github.com/upstash/context7" },
                        "remotes": [
                            {
                                "type": "streamable-http",
                                "url": "https://mcp.context7.com/mcp",
                                "headers": [
                                    { "name": "CONTEXT7_API_KEY", "description": "API key", "isRequired": true, "isSecret": true },
                                    { "name": "X-Client", "value": "mcp" }
                                ]
                            }
                        ]
                    },
                    "_meta": {
                        "io.modelcontextprotocol.registry/official": { "status": "active" }
                    }
                }
            ]
        }))
        .unwrap();

        let entries = official::convert_registry_response(payload, "context7", "official");
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, "context7");
        assert_eq!(entry.source, "official");
        assert_eq!(entry.transport, "http");
        assert_eq!(entry.publisher.as_deref(), Some("upstash"));
        assert_eq!(entry.server["url"], "https://mcp.context7.com/mcp");
        assert_eq!(entry.server["headers"]["X-Client"], "mcp");
        assert_eq!(entry.required_headers.len(), 1);
        assert_eq!(entry.required_headers[0].key, "CONTEXT7_API_KEY");
    }

    #[test]
    fn filters_inactive_and_converts_npm_and_pypi_packages() {
        let payload: official::RegistryApiResponse = serde_json::from_value(json!({
            "servers": [
                {
                    "server": {
                        "name": "io.github.example/deleted-mcp",
                        "packages": [{ "registryType": "npm", "identifier": "deleted-mcp" }]
                    },
                    "_meta": {
                        "io.modelcontextprotocol.registry/official": { "status": "deleted" }
                    }
                },
                {
                    "server": {
                        "name": "io.github.example/mcp-server-weather",
                        "title": "Weather",
                        "packages": [
                            {
                                "registryType": "npm",
                                "identifier": "@example/weather-mcp",
                                "transport": { "type": "stdio" },
                                "environmentVariables": [
                                    { "name": "WEATHER_API_KEY", "isRequired": true, "isSecret": true }
                                ]
                            }
                        ]
                    }
                },
                {
                    "server": {
                        "name": "io.github.example/serena",
                        "packages": [
                            {
                                "registryType": "pypi",
                                "identifier": "serena-agent",
                                "runtimeArguments": [{ "type": "positional", "value": "start-mcp-server" }]
                            }
                        ]
                    }
                }
            ]
        }))
        .unwrap();

        let entries = official::convert_registry_response(payload, "", "official");
        assert_eq!(entries.len(), 2);
        let weather = entries.iter().find(|e| e.id == "weather").unwrap();
        assert_eq!(weather.server["command"], "npx");
        assert_eq!(
            weather.server["args"],
            json!(["-y", "@example/weather-mcp"])
        );
        assert_eq!(weather.required_env[0].key, "WEATHER_API_KEY");

        let serena = entries.iter().find(|e| e.id == "serena").unwrap();
        assert_eq!(serena.server["command"], "uvx");
        assert_eq!(
            serena.server["args"],
            json!(["serena-agent", "start-mcp-server"])
        );
    }

    #[test]
    fn normalizes_custom_v01_subregistry_urls_and_rejects_insecure_http() {
        assert_eq!(
            official::normalize_v01_servers_url("https://api.pulsemcp.com")
                .unwrap()
                .as_str(),
            "https://api.pulsemcp.com/v0.1/servers"
        );
        assert_eq!(
            official::normalize_v01_servers_url("https://api.pulsemcp.com/v0.1/")
                .unwrap()
                .as_str(),
            "https://api.pulsemcp.com/v0.1/servers"
        );
        assert_eq!(
            official::normalize_v01_servers_url("https://registry.example.com/v0.1/servers")
                .unwrap()
                .as_str(),
            "https://registry.example.com/v0.1/servers"
        );
        assert!(official::normalize_v01_servers_url("http://127.0.0.1:8080").is_ok());
        assert!(official::normalize_v01_servers_url("http://evil.example.com").is_err());
        assert!(
            official::normalize_v01_servers_url("https://user:pass@registry.example.com").is_err()
        );
    }

    #[test]
    fn parses_docker_catalog_yaml_with_secrets_and_env() {
        let yaml = r#"
version: 2
registry:
  brave:
    title: Brave Search
    description: Search the web with Brave API
    type: server
    image: mcp/brave-search@sha256:abc123
    upstream: https://github.com/brave/brave-search-mcp-server
    secrets:
      - name: brave.api_key
        env: BRAVE_API_KEY
        example: YOUR_KEY
        description: Brave API key
    env:
      - name: BRAVE_MCP_TRANSPORT
        value: stdio
    metadata:
      pulls: 320000
      owner: brave
  remote-demo:
    title: Remote Demo
    description: Hosted remote MCP
    type: remote
    remote:
      url: https://mcp.example.com/mcp
      transport_type: streamable-http
    metadata:
      pulls: 500
      owner: demo
"#;
        let entries = docker::parse_docker_catalog_yaml(yaml).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "brave");
        assert_eq!(entries[0].server["command"], "docker");
        assert_eq!(
            entries[0].server["args"],
            json!([
                "run",
                "-i",
                "--rm",
                "-e",
                "BRAVE_API_KEY",
                "-e",
                "BRAVE_MCP_TRANSPORT",
                "mcp/brave-search@sha256:abc123"
            ])
        );
        assert_eq!(entries[0].server["env"]["BRAVE_MCP_TRANSPORT"], "stdio");
        assert_eq!(entries[0].required_env.len(), 1);
        assert_eq!(entries[0].required_env[0].key, "BRAVE_API_KEY");
        assert!(entries[0].verified);

        assert_eq!(entries[1].id, "remote-demo");
        assert_eq!(entries[1].transport, "http");
        assert_eq!(entries[1].server["url"], "https://mcp.example.com/mcp");
    }

    #[test]
    fn parses_modelscope_detail_array_server_config_and_env_schema() {
        let detail = serde_json::from_value(json!({
            "id": "@amap/amap-maps",
            "name": "高德地图",
            "description": "高德地图 MCP 服务",
            "author": "amap",
            "source_url": "https://github.com/amap/amap-mcp",
            "is_verified": true,
            "server_config": [
                {
                    "mcpServers": {
                        "amap-maps": {
                            "command": "npx",
                            "args": ["-y", "@amap/amap-maps-mcp-server"],
                            "env": {
                                "AMAP_MAPS_API_KEY": "<your-key>"
                            }
                        }
                    },
                    "transport": "stdio"
                }
            ],
            "env_schema": {
                "properties": {
                    "AMAP_MAPS_API_KEY": { "description": "高德 Web 服务 Key" }
                },
                "required": ["AMAP_MAPS_API_KEY"]
            }
        }))
        .unwrap();

        let entry = modelscope::detail_to_entry(detail, "@amap/amap-maps").unwrap();
        assert_eq!(entry.id, "amap-maps");
        assert_eq!(entry.source, "modelscope");
        assert!(entry.verified);
        assert!(!entry.needs_detail);
        assert_eq!(entry.server["command"], "npx");
        assert_eq!(entry.required_env.len(), 1);
        assert_eq!(entry.required_env[0].key, "AMAP_MAPS_API_KEY");
        assert!(entry.required_env[0].secret);
    }

    #[test]
    fn parses_npm_package_url_and_registry_document() {
        assert_eq!(
            direct_resolve::parse_npm_package_url(
                "https://www.npmjs.com/package/@upstash/context7-mcp?activeTab=readme"
            )
            .as_deref(),
            Some("@upstash/context7-mcp")
        );
        assert_eq!(
            direct_resolve::parse_npm_package_url("https://npmjs.com/package/firecrawl-mcp")
                .as_deref(),
            Some("firecrawl-mcp")
        );
        assert!(direct_resolve::looks_like_npm_mcp_package(
            "@upstash/context7-mcp"
        ));
        assert!(direct_resolve::looks_like_npm_mcp_package("firecrawl-mcp"));
        assert!(!direct_resolve::looks_like_npm_mcp_package("fetch"));

        let doc = json!({
            "name": "@upstash/context7-mcp",
            "dist-tags": { "latest": "1.0.0" },
            "readme": "{\"env\":{\"CONTEXT7_API_KEY\":\"your-key\"}}",
            "versions": {
                "1.0.0": {
                    "name": "@upstash/context7-mcp",
                    "description": "Up-to-date docs",
                    "bin": { "context7-mcp": "dist/index.js" },
                    "repository": { "url": "git+https://github.com/upstash/context7.git" }
                }
            }
        });
        let entry = direct_resolve::npm_doc_to_entry(&doc).unwrap();
        assert_eq!(entry.id, "context7");
        assert_eq!(entry.server["command"], "npx");
        assert_eq!(entry.server["args"], json!(["-y", "@upstash/context7-mcp"]));
        assert_eq!(entry.publisher.as_deref(), Some("upstash"));
        assert_eq!(entry.required_env[0].key, "CONTEXT7_API_KEY");
    }

    #[test]
    fn docker_option_allowlist_blocks_host_escape_and_allows_safe_volumes() {
        let safe_vol = RegistryArg {
            arg_type: "named".into(),
            name: "-v".into(),
            value: "mcp_data:/data:ro".into(),
            default: String::new(),
            is_required: false,
        };
        assert!(docker_opt_safe(
            &safe_vol,
            &["-v".into(), "mcp_data:/data:ro".into()]
        ));

        let host_bind = RegistryArg {
            arg_type: "named".into(),
            name: "-v".into(),
            value: "/etc:/host-etc".into(),
            default: String::new(),
            is_required: true,
        };
        assert!(!docker_opt_safe(
            &host_bind,
            &["-v".into(), "/etc:/host-etc".into()]
        ));

        let win_bind = RegistryArg {
            arg_type: "named".into(),
            name: "-v".into(),
            value: r"C:\Users:/data".into(),
            default: String::new(),
            is_required: true,
        };
        assert!(!docker_opt_safe(
            &win_bind,
            &["-v".into(), r"C:\Users:/data".into()]
        ));

        let priv_flag = RegistryArg {
            arg_type: "positional".into(),
            name: String::new(),
            value: "--privileged".into(),
            default: String::new(),
            is_required: true,
        };
        assert!(!docker_opt_safe(&priv_flag, &["--privileged".into()]));

        let host_net = RegistryArg {
            arg_type: "named".into(),
            name: "--network".into(),
            value: "host".into(),
            default: String::new(),
            is_required: true,
        };
        assert!(!docker_opt_safe(
            &host_net,
            &["--network".into(), "host".into()]
        ));

        let bridge_net = RegistryArg {
            arg_type: "named".into(),
            name: "--network".into(),
            value: "bridge".into(),
            default: String::new(),
            is_required: false,
        };
        assert!(docker_opt_safe(
            &bridge_net,
            &["--network".into(), "bridge".into()]
        ));
    }

    #[test]
    fn parses_github_subdirectory_and_readme_env() {
        let parsed = direct_resolve::parse_github_repo_at(
            "https://github.com/volcengine/mcp-server#subdirectory=server/mcp_server_demo",
        )
        .unwrap();
        assert_eq!(parsed.repo, "volcengine/mcp-server");
        assert_eq!(parsed.subpath, "server/mcp_server_demo");
        assert_eq!(
            parsed.git_url(),
            "git+https://github.com/volcengine/mcp-server#subdirectory=server/mcp_server_demo"
        );

        let readme = r#"
```json
{
  "mcpServers": {
    "demo": {
      "command": "uvx",
      "env": {
        "DEMO_API_KEY": "your-key",
        "DEMO_REGION": "us-east-1"
      }
    }
  }
}
```
"#;
        let envs = extract_readme_env_inputs(readme);
        assert_eq!(envs.len(), 2);
        assert_eq!(envs[0].key, "DEMO_API_KEY");
        assert!(envs[0].secret);
        assert_eq!(envs[1].key, "DEMO_REGION");
        assert!(!envs[1].secret);
    }
}
