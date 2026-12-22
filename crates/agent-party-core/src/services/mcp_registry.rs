//! Official MCP Registry search & GitHub/PyPI MCP resolution.
//!
//! Fetches active servers from `https://registry.modelcontextprotocol.io/v0/servers`,
//! converts remote HTTP/SSE and npm/PyPI/OCI stdio packages into ready-to-install specs,
//! and applies a strict Docker runtime option allowlist (inspired by yetone/magpie, MIT).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use url::Url;

const REGISTRY_API_URL: &str = "https://registry.modelcontextprotocol.io/v0/servers";
const PYPI_API_URL: &str = "https://pypi.org/pypi";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const DEFAULT_LIMIT: usize = 60;
const MAX_LIMIT: usize = 100;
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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistrySearchResult {
    pub entries: Vec<McpRegistryEntry>,
    pub query: String,
}

#[derive(Debug, Deserialize)]
struct RegistryApiResponse {
    #[serde(default)]
    servers: Vec<RegistryApiItem>,
}

#[derive(Debug, Deserialize)]
struct RegistryApiItem {
    server: RegistryServer,
    #[serde(rename = "_meta", default)]
    meta: HashMap<String, RegistryMeta>,
}

#[derive(Debug, Deserialize)]
struct RegistryMeta {
    #[serde(default)]
    status: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryServer {
    name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    website_url: String,
    #[serde(default)]
    repository: RegistryRepo,
    #[serde(default)]
    icons: Vec<RegistryIcon>,
    #[serde(default)]
    remotes: Vec<RegistryRemote>,
    #[serde(default)]
    packages: Vec<RegistryPackage>,
}

#[derive(Debug, Default, Deserialize)]
struct RegistryRepo {
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
struct RegistryIcon {}

#[derive(Debug, Deserialize)]
struct RegistryRemote {
    #[serde(rename = "type", default)]
    transport_type: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: Vec<RegistryVar>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryPackage {
    #[serde(default)]
    registry_type: String,
    #[serde(default)]
    identifier: String,
    #[serde(default)]
    transport: RegistryTransport,
    #[serde(default)]
    environment_variables: Vec<RegistryVar>,
    #[serde(default)]
    runtime_arguments: Vec<RegistryArg>,
    #[serde(default)]
    package_arguments: Vec<RegistryArg>,
}

#[derive(Debug, Default, Deserialize)]
struct RegistryTransport {
    #[serde(rename = "type", default)]
    transport_type: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryVar {
    #[serde(default)]
    name: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    is_required: bool,
    #[serde(default)]
    is_secret: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryArg {
    #[serde(rename = "type", default)]
    arg_type: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    default: String,
    #[serde(default)]
    is_required: bool,
}

struct CachedBrowse {
    fetched_at: Instant,
    entries: Vec<McpRegistryEntry>,
}

static BROWSE_CACHE: OnceLock<Mutex<Option<CachedBrowse>>> = OnceLock::new();

fn browse_cache() -> &'static Mutex<Option<CachedBrowse>> {
    BROWSE_CACHE.get_or_init(|| Mutex::new(None))
}

fn placeholder_re() -> &'static Regex {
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

fn pypi_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").expect("valid pypi regex"))
}

fn gh_repo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9_.-]+$").expect("valid repo regex")
    })
}

fn env_block_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#""env"\s*:\s*\{"#).expect("valid env block regex"))
}

fn env_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9_]*$").expect("valid env key regex"))
}

fn secret_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"KEY|TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL|AUTH").expect("valid secret regex")
    })
}

/// Search or browse the official MCP Registry (and optionally resolve GitHub Python / PyPI URLs).
pub async fn search_registry(
    query: &str,
    limit: Option<usize>,
    force_refresh: bool,
) -> Result<McpRegistrySearchResult> {
    let trimmed = query.trim();
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    if trimmed.is_empty() && !force_refresh {
        if let Ok(guard) = browse_cache().lock() {
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < POPULAR_CACHE_TTL {
                    return Ok(McpRegistrySearchResult {
                        entries: cached.entries.iter().take(limit).cloned().collect(),
                        query: String::new(),
                    });
                }
            }
        }
    }

    // Direct GitHub subdirectory or PyPI URL/package resolution when appropriate.
    let mut direct_entry: Option<McpRegistryEntry> = None;
    let mut registry_query = trimmed.to_string();
    if let Some(repo_at) = parse_github_repo_at(trimmed) {
        if let Some(entry) = resolve_github_python_mcp(&repo_at).await {
            direct_entry = Some(entry);
        }
        registry_query = repo_at
            .repo
            .rsplit('/')
            .next()
            .unwrap_or(trimmed)
            .to_string();
    } else if let Some(pkg) = parse_pypi_project_url(trimmed) {
        if let Some(entry) = resolve_pypi_mcp(&pkg).await {
            direct_entry = Some(entry);
        }
        registry_query = pkg;
    }

    let registry_res = fetch_registry_entries(&registry_query, limit).await;

    let mut entries = match registry_res {
        Ok(list) => list,
        Err(err) => {
            if let Some(entry) = direct_entry {
                return Ok(McpRegistrySearchResult {
                    entries: vec![entry],
                    query: trimmed.to_string(),
                });
            }
            return Err(err);
        }
    };

    // Fallback to PyPI lookup for single package-like MCP queries not found in registry.
    if direct_entry.is_none() && looks_like_pypi_mcp_package(trimmed) {
        if let Some(pkg_entry) = resolve_pypi_mcp(trimmed).await {
            let duplicate = entries.iter().any(|e| {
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
        entries.retain(|existing| server_dedup_key(&existing.server) != key);
        entries.insert(0, entry);
    }

    entries.truncate(limit);

    if trimmed.is_empty() {
        if let Ok(mut guard) = browse_cache().lock() {
            *guard = Some(CachedBrowse {
                fetched_at: Instant::now(),
                entries: entries.clone(),
            });
        }
    }

    Ok(McpRegistrySearchResult {
        entries,
        query: trimmed.to_string(),
    })
}

async fn fetch_registry_entries(query: &str, limit: usize) -> Result<Vec<McpRegistryEntry>> {
    let fetch_limit = limit.clamp(DEFAULT_LIMIT, MAX_LIMIT).to_string();
    let mut params: Vec<(&str, &str)> = vec![("limit", &fetch_limit), ("version", "latest")];
    if !query.is_empty() {
        params.push(("search", query));
    }
    let url = Url::parse_with_params(REGISTRY_API_URL, &params)
        .context("Failed to construct MCP Registry URL")?;

    let client = crate::proxy::http_client::get();
    let body = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .context("Failed to connect to the official MCP Registry")?
        .error_for_status()
        .context("Official MCP Registry returned an error status")?
        .json::<RegistryApiResponse>()
        .await
        .context("Failed to parse MCP Registry response")?;

    Ok(convert_registry_response(body, query))
}

fn convert_registry_response(body: RegistryApiResponse, query: &str) -> Vec<McpRegistryEntry> {
    let q_lower = query.trim().to_lowercase();
    let mut seen_keys = HashSet::new();
    let mut scored: Vec<(i32, McpRegistryEntry)> = Vec::new();

    for item in body.servers {
        if let Some(meta) = item.meta.get("io.modelcontextprotocol.registry/official") {
            if !meta.status.is_empty() && meta.status != "active" {
                continue;
            }
        }
        let Some(entry) = from_registry_server(&item.server) else {
            continue;
        };
        let key = server_dedup_key(&entry.server);
        if key.is_empty() || !seen_keys.insert(key) {
            continue;
        }
        let score = score_registry_entry(&item.server, &entry, &q_lower);
        scored.push((score, entry));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().map(|(_, entry)| entry).collect()
}

fn score_registry_entry(server: &RegistryServer, entry: &McpRegistryEntry, q_lower: &str) -> i32 {
    let mut score = 0;
    if !q_lower.is_empty() {
        let short = server
            .name
            .rsplit('/')
            .next()
            .unwrap_or(&server.name)
            .to_lowercase();
        let title_lower = server.title.to_lowercase();
        if entry.id == q_lower || title_lower == q_lower || short == q_lower {
            score += 100;
        } else if short.contains(q_lower) {
            score += 40;
        }
        if title_lower.contains(q_lower) {
            score += 20;
        }
        if server.description.to_lowercase().contains(q_lower) {
            score += 10;
        }
    }
    if !server.icons.is_empty() {
        score += 8;
    }
    if !server.repository.url.is_empty() {
        score += 5;
    }
    if server.name.starts_with("ai.smithery/") {
        score -= 60;
    }
    score
}

fn from_registry_server(server: &RegistryServer) -> Option<McpRegistryEntry> {
    let id = short_name(&server.name);
    let display_name = if server.title.trim().is_empty() {
        id.clone()
    } else {
        server.title.trim().to_string()
    };
    let description = non_empty_trimmed(&server.description);
    let repo_url = non_empty_trimmed(&server.repository.url).filter(|u| is_http_url(u));
    let homepage = non_empty_trimmed(&server.website_url)
        .filter(|u| is_http_url(u))
        .or_else(|| repo_url.clone());

    let publisher = extract_publisher(server);

    // 1. Prefer HTTPS remote servers (streamable-http first, then sse).
    for (want_type, mapped_transport) in [("streamable-http", "http"), ("sse", "sse")] {
        for remote in &server.remotes {
            if remote.transport_type != want_type
                || remote.url.contains('{')
                || !remote.url.starts_with("https://")
            {
                continue;
            }
            let mut static_headers = Map::new();
            let mut required_headers = Vec::new();

            for header in &remote.headers {
                let key = header.name.trim();
                if key.is_empty() {
                    continue;
                }
                if !header.value.is_empty() && !placeholder_re().is_match(&header.value) {
                    static_headers.insert(key.to_string(), Value::String(header.value.clone()));
                } else if header.is_required || header.is_secret {
                    required_headers.push(McpRegistryInput {
                        key: key.to_string(),
                        description: non_empty_trimmed(&header.description),
                        secret: header.is_secret,
                        required: header.is_required,
                        placeholder: non_empty_trimmed(&header.value)
                            .filter(|v| placeholder_re().is_match(v)),
                    });
                }
            }

            let mut spec = Map::new();
            spec.insert(
                "type".to_string(),
                Value::String(mapped_transport.to_string()),
            );
            spec.insert("url".to_string(), Value::String(remote.url.clone()));
            if !static_headers.is_empty() {
                spec.insert("headers".to_string(), Value::Object(static_headers));
            }

            return Some(McpRegistryEntry {
                id,
                registry_id: server.name.clone(),
                name: display_name,
                publisher,
                description,
                transport: mapped_transport.to_string(),
                runtime: None,
                server: Value::Object(spec),
                required_env: Vec::new(),
                required_headers,
                homepage,
                repo_url,
            });
        }
    }

    // 2. Fall back to stdio packages (npm, pypi, oci).
    for want_registry in ["npm", "pypi", "oci"] {
        for pkg in &server.packages {
            if pkg.registry_type != want_registry || pkg.identifier.trim().is_empty() {
                continue;
            }
            if !pkg.transport.transport_type.is_empty() && pkg.transport.transport_type != "stdio" {
                continue;
            }
            let Some((cmd, args)) = build_package_launch(pkg) else {
                continue;
            };
            let required_env: Vec<McpRegistryInput> = pkg
                .environment_variables
                .iter()
                .filter(|env| !env.name.trim().is_empty() && (env.is_required || env.is_secret))
                .map(|env| McpRegistryInput {
                    key: env.name.trim().to_string(),
                    description: non_empty_trimmed(&env.description),
                    secret: env.is_secret,
                    required: env.is_required,
                    placeholder: None,
                })
                .collect();

            let spec = json!({
                "type": "stdio",
                "command": cmd,
                "args": args,
            });

            return Some(McpRegistryEntry {
                id,
                registry_id: server.name.clone(),
                name: display_name,
                publisher,
                description,
                transport: "stdio".to_string(),
                runtime: Some(cmd),
                server: spec,
                required_env,
                required_headers: Vec::new(),
                homepage,
                repo_url,
            });
        }
    }

    None
}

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
            "src" | "source" => {
                if !volume_name_re().is_match(val) {
                    return false;
                }
            }
            "bind-propagation" | "bind-recursive" | "volume-driver" | "volume-opt" => {
                return false;
            }
            _ => {}
        }
    }
    matches!(mount_type.as_str(), "volume" | "tmpfs")
}

// ───────────────────── GitHub Python / PyPI Direct Resolution ─────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
struct GithubRepoAt {
    repo: String,
    git_ref: String,
    subpath: String,
}

impl GithubRepoAt {
    fn git_url(&self) -> String {
        let mut out = format!("git+https://github.com/{}", self.repo);
        if !self.git_ref.is_empty() {
            out.push('@');
            out.push_str(&self.git_ref);
        }
        if !self.subpath.is_empty() {
            out.push_str("#subdirectory=");
            out.push_str(&self.subpath);
        }
        out
    }

    fn raw_url(&self, file_name: &str) -> String {
        let branch = if self.git_ref.is_empty() {
            "HEAD"
        } else {
            self.git_ref.as_str()
        };
        if self.subpath.is_empty() {
            format!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                self.repo, branch, file_name
            )
        } else {
            format!(
                "https://raw.githubusercontent.com/{}/{}/{}/{}",
                self.repo, branch, self.subpath, file_name
            )
        }
    }

    fn web_url(&self) -> String {
        if self.subpath.is_empty() {
            format!("https://github.com/{}", self.repo)
        } else {
            let branch = if self.git_ref.is_empty() {
                "HEAD"
            } else {
                self.git_ref.as_str()
            };
            format!(
                "https://github.com/{}/tree/{}/{}",
                self.repo, branch, self.subpath
            )
        }
    }
}

fn parse_github_repo_at(raw: &str) -> Option<GithubRepoAt> {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_prefix("git+") {
        s = stripped;
    }
    let (before_frag, frag) = match s.split_once('#') {
        Some((a, b)) => (a, b),
        None => (s, ""),
    };
    let mut cleaned = before_frag.split_once('?').map_or(before_frag, |(a, _)| a);
    for prefix in ["https://", "http://", "ssh://git@", "git@"] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest;
            break;
        }
    }
    if let Some(rest) = cleaned.strip_prefix("www.") {
        cleaned = rest;
    }
    let (host, rest) = if let Some(rest) = cleaned.strip_prefix("github.com:") {
        ("github.com", rest)
    } else {
        cleaned.split_once('/')?
    };
    if !host.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    let raw_name = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
    let (name, mut git_ref) = match raw_name.split_once('@') {
        Some((n, r)) => (n.strip_suffix(".git").unwrap_or(n), r.to_string()),
        None => (raw_name, String::new()),
    };
    let repo = format!("{}/{}", parts[0], name);
    if !gh_repo_re().is_match(&repo) {
        return None;
    }

    let mut subpath = String::new();
    if parts.len() >= 4 && matches!(parts[2], "tree" | "blob") {
        git_ref = parts[3].to_string();
        let mut sub = &parts[4..];
        if parts[2] == "blob" && !sub.is_empty() {
            sub = &sub[..sub.len() - 1];
        }
        subpath = sub.join("/");
    }
    for pair in frag.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "subdirectory" && !v.is_empty() {
                subpath = v.to_string();
            }
        }
    }
    subpath = subpath.trim_matches('/').to_string();
    if subpath.contains("..") {
        return None;
    }
    Some(GithubRepoAt {
        repo,
        git_ref,
        subpath,
    })
}

#[derive(Debug, Deserialize)]
struct PyProject {
    #[serde(default)]
    project: PyProjectSection,
}

#[derive(Debug, Default, Deserialize)]
struct PyProjectSection {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    scripts: HashMap<String, String>,
}

impl PyProjectSection {
    fn pick_script(&self) -> Option<String> {
        let mut names: Vec<&String> = self.scripts.keys().collect();
        names.sort();
        if names.is_empty() {
            return None;
        }
        if names.len() == 1 {
            return Some(names[0].clone());
        }
        if let Some(exact) = names.iter().find(|n| n.as_str() == self.name) {
            return Some((*exact).clone());
        }
        if let Some(mcp_one) = names
            .iter()
            .find(|n| n.to_ascii_lowercase().contains("mcp"))
        {
            return Some((*mcp_one).clone());
        }
        Some(names[0].clone())
    }
}

async fn resolve_github_python_mcp(repo_at: &GithubRepoAt) -> Option<McpRegistryEntry> {
    let client = crate::proxy::http_client::get();
    let pyproject_text = client
        .get(repo_at.raw_url("pyproject.toml"))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let parsed: PyProject = toml::from_str(&pyproject_text).ok()?;
    let script = parsed.project.pick_script()?;
    let readme = client
        .get(repo_at.raw_url("README.md"))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()
        .and_then(|r| {
            if r.status().is_success() {
                Some(r)
            } else {
                None
            }
        });
    let readme_text = match readme {
        Some(resp) => resp.text().await.unwrap_or_default(),
        None => String::new(),
    };

    let display_name = if parsed.project.name.trim().is_empty() {
        script.clone()
    } else {
        parsed.project.name.trim().to_string()
    };
    let owner = repo_at.repo.split('/').next().map(str::to_string);
    let web_url = repo_at.web_url();
    let id = short_name(&display_name);
    let required_env = extract_readme_env_inputs(&readme_text);

    Some(McpRegistryEntry {
        id,
        registry_id: format!("github.com/{}", repo_at.repo),
        name: display_name,
        publisher: owner,
        description: non_empty_trimmed(&parsed.project.description),
        transport: "stdio".to_string(),
        runtime: Some("uvx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "uvx",
            "args": ["--from", repo_at.git_url(), script],
        }),
        required_env,
        required_headers: Vec::new(),
        homepage: Some(web_url.clone()),
        repo_url: Some(web_url),
    })
}

fn parse_pypi_project_url(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    let idx = lower.find("pypi.org/project/")?;
    let rest = &raw.trim()[idx + "pypi.org/project/".len()..];
    let pkg = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    if pypi_name_re().is_match(pkg) {
        Some(pkg.to_string())
    } else {
        None
    }
}

fn looks_like_pypi_mcp_package(q: &str) -> bool {
    let lower = q.to_ascii_lowercase();
    lower.contains("mcp")
        && (q.contains('-') || q.contains('_') || q.contains('.'))
        && pypi_name_re().is_match(q)
}

#[derive(Debug, Deserialize)]
struct PyPiResponse {
    info: PyPiInfo,
}

#[derive(Debug, Deserialize)]
struct PyPiInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    home_page: String,
    #[serde(default)]
    project_urls: Option<HashMap<String, String>>,
}

async fn resolve_pypi_mcp(package: &str) -> Option<McpRegistryEntry> {
    if !pypi_name_re().is_match(package) {
        return None;
    }
    let url = format!("{}/{}/json", PYPI_API_URL, package);
    let client = crate::proxy::http_client::get();
    let body = client
        .get(url)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<PyPiResponse>()
        .await
        .ok()?;
    let info = body.info;
    if info.name.trim().is_empty() {
        return None;
    }
    let mut homepage = non_empty_trimmed(&info.home_page).filter(|u| is_http_url(u));
    if homepage.is_none() {
        if let Some(urls) = info.project_urls.as_ref() {
            for key in ["Repository", "Source", "Homepage", "Source Code", "Code"] {
                if let Some(val) = urls.get(key).filter(|u| is_http_url(u)) {
                    homepage = Some(val.clone());
                    break;
                }
            }
        }
    }
    let homepage = homepage.unwrap_or_else(|| format!("https://pypi.org/project/{}/", info.name));
    let publisher = extract_github_owner(&homepage);

    Some(McpRegistryEntry {
        id: short_name(&info.name),
        registry_id: format!("pypi.org/project/{}", info.name.to_ascii_lowercase()),
        name: info.name.clone(),
        publisher,
        description: non_empty_trimmed(&info.summary),
        transport: "stdio".to_string(),
        runtime: Some("uvx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "uvx",
            "args": [info.name],
        }),
        required_env: extract_readme_env_inputs(&info.description),
        required_headers: Vec::new(),
        homepage: Some(homepage.clone()),
        repo_url: Some(homepage),
    })
}

fn extract_readme_env_inputs(readme: &str) -> Vec<McpRegistryInput> {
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

// ───────────────────────────── Helpers ─────────────────────────────

fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn is_http_url(raw: &str) -> bool {
    raw.starts_with("https://") || raw.starts_with("http://")
}

fn extract_github_owner(raw_url: &str) -> Option<String> {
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

fn extract_publisher(server: &RegistryServer) -> Option<String> {
    if let Some(owner) = extract_github_owner(&server.repository.url) {
        return Some(owner);
    }
    if let Some(rest) = server.name.strip_prefix("io.github.") {
        if let Some((owner, _)) = rest.split_once('/') {
            if !owner.is_empty() {
                return Some(owner.to_string());
            }
        }
    }
    let (ns, _) = server.name.split_once('/')?;
    let mut parts: Vec<&str> = ns.split('.').collect();
    parts.reverse();
    non_empty_trimmed(&parts.join("."))
}

fn short_name(raw: &str) -> String {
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

fn server_dedup_key(server: &Value) -> String {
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

    #[test]
    fn converts_remote_streamable_http_server_and_headers() {
        let payload: RegistryApiResponse = serde_json::from_value(json!({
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

        let entries = convert_registry_response(payload, "context7");
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, "context7");
        assert_eq!(entry.transport, "http");
        assert_eq!(entry.publisher.as_deref(), Some("upstash"));
        assert_eq!(entry.server["url"], "https://mcp.context7.com/mcp");
        assert_eq!(entry.server["headers"]["X-Client"], "mcp");
        assert_eq!(entry.required_headers.len(), 1);
        assert_eq!(entry.required_headers[0].key, "CONTEXT7_API_KEY");
    }

    #[test]
    fn filters_inactive_and_converts_npm_and_pypi_packages() {
        let payload: RegistryApiResponse = serde_json::from_value(json!({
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

        let entries = convert_registry_response(payload, "");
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
        let parsed = parse_github_repo_at(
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
