//! Generic MCP Registry v0.1 client supporting:
//! - Official MCP Registry (`https://registry.modelcontextprotocol.io/v0.1/servers`)
//! - GitHub MCP Registry (`https://api.mcp.github.com/v0.1/servers`)
//! - Any user-configured v0.1 Subregistry (e.g. enterprise registries or PulseMCP)

use std::collections::{HashMap, HashSet};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use url::Url;

use super::{
    build_package_launch, extract_github_owner, is_http_url, non_empty_trimmed, placeholder_re,
    server_dedup_key, short_name, McpRegistryEntry, McpRegistryInput, McpRegistrySearchResult,
    DEFAULT_LIMIT, MAX_LIMIT, REQUEST_TIMEOUT,
};

pub(super) const OFFICIAL_REGISTRY_API_URL: &str =
    "https://registry.modelcontextprotocol.io/v0.1/servers";
pub(super) const GITHUB_REGISTRY_API_URL: &str = "https://api.mcp.github.com/v0.1/servers";

#[derive(Debug, Deserialize)]
pub(super) struct RegistryApiResponse {
    #[serde(default)]
    pub(super) servers: Vec<RegistryApiItem>,
    #[serde(default)]
    pub(super) metadata: Option<RegistryMetadata>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegistryMetadata {
    #[serde(default, alias = "next_cursor")]
    pub(super) next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RegistryApiItem {
    pub(super) server: RegistryServer,
    #[serde(rename = "_meta", default)]
    pub(super) meta: HashMap<String, RegistryMeta>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct RegistryMeta {
    #[serde(default)]
    pub(super) status: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegistryServer {
    pub(super) name: String,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default)]
    pub(super) website_url: String,
    #[serde(default)]
    pub(super) repository: RegistryRepo,
    #[serde(default)]
    pub(super) icons: Vec<RegistryIcon>,
    #[serde(default)]
    pub(super) remotes: Vec<RegistryRemote>,
    #[serde(default)]
    pub(super) packages: Vec<RegistryPackage>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct RegistryRepo {
    #[serde(default)]
    pub(super) url: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct RegistryIcon {}

#[derive(Debug, Deserialize)]
pub(super) struct RegistryRemote {
    #[serde(rename = "type", default)]
    pub(super) transport_type: String,
    #[serde(default)]
    pub(super) url: String,
    #[serde(default)]
    pub(super) headers: Vec<RegistryVar>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegistryPackage {
    #[serde(default, alias = "registry_type", alias = "registry_name")]
    pub(super) registry_type: String,
    #[serde(default)]
    pub(super) identifier: String,
    #[serde(default)]
    pub(super) transport: RegistryTransport,
    #[serde(default, alias = "environment_variables")]
    pub(super) environment_variables: Vec<RegistryVar>,
    #[serde(default, alias = "runtime_arguments")]
    pub(super) runtime_arguments: Vec<RegistryArg>,
    #[serde(default, alias = "package_arguments")]
    pub(super) package_arguments: Vec<RegistryArg>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct RegistryTransport {
    #[serde(rename = "type", default)]
    pub(super) transport_type: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegistryVar {
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) value: String,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default, alias = "is_required")]
    pub(super) is_required: bool,
    #[serde(default, alias = "is_secret")]
    pub(super) is_secret: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegistryArg {
    #[serde(rename = "type", default)]
    pub(super) arg_type: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) value: String,
    #[serde(default)]
    pub(super) default: String,
    #[serde(default, alias = "is_required")]
    pub(super) is_required: bool,
}

/// Normalize a user-supplied custom v0.1 subregistry URL into its `/v0.1/servers` endpoint.
pub(super) fn normalize_v01_servers_url(raw: &str) -> Result<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Custom MCP Registry URL is required"));
    }
    let parsed = Url::parse(trimmed).context("Invalid custom MCP Registry URL")?;
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let is_local = host == "localhost" || host == "127.0.0.1" || host == "::1";
    match parsed.scheme() {
        "https" => {}
        "http" if is_local => {}
        _ => {
            return Err(anyhow!(
                "Custom MCP Registry URL must use https:// (http:// is only allowed for localhost)"
            ));
        }
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(anyhow!(
            "Custom MCP Registry URL must not contain embedded credentials"
        ));
    }

    let path = parsed.path().trim_end_matches('/');
    let mut normalized = parsed.clone();
    if path.ends_with("/v0.1/servers") || path.ends_with("/v0/servers") {
        normalized.set_path(path);
    } else if path.ends_with("/v0.1") || path.ends_with("/v0") {
        normalized.set_path(&format!("{path}/servers"));
    } else if path.is_empty() {
        normalized.set_path("/v0.1/servers");
    } else {
        normalized.set_path(&format!("{path}/v0.1/servers"));
    }
    normalized.set_query(None);
    normalized.set_fragment(None);
    Ok(normalized)
}

pub(super) async fn fetch_v01_registry(
    base_url: &str,
    source_id: &str,
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    bearer_token: Option<&str>,
    custom_headers: Option<&HashMap<String, String>>,
    supports_remote_search: bool,
) -> Result<McpRegistrySearchResult> {
    let trimmed = query.trim();
    let char_count = trimmed.chars().count();
    // Official MCP Registry v0.1 rejects non-empty search queries shorter than 3 Unicode chars with 422.
    let send_remote_search = supports_remote_search && char_count >= 3;
    let local_filter = !trimmed.is_empty() && !send_remote_search;

    let fetch_limit = if local_filter {
        MAX_LIMIT
    } else {
        limit.clamp(DEFAULT_LIMIT, MAX_LIMIT)
    };
    let fetch_limit_str = fetch_limit.to_string();

    let mut params: Vec<(&str, &str)> = vec![("limit", &fetch_limit_str), ("version", "latest")];
    if send_remote_search {
        params.push(("search", trimmed));
    }
    if let Some(c) = cursor.map(str::trim).filter(|c| !c.is_empty()) {
        params.push(("cursor", c));
    }

    let endpoint = if source_id == "custom" {
        normalize_v01_servers_url(base_url)?
    } else {
        Url::parse(base_url).context("Invalid MCP Registry URL")?
    };
    let url = Url::parse_with_params(endpoint.as_str(), &params)
        .context("Failed to construct MCP Registry URL")?;

    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT);

    if let Some(token) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }
    if let Some(headers) = custom_headers {
        for (k, v) in headers {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                req = req.header(key, val);
            }
        }
    }

    let body = req
        .send()
        .await
        .with_context(|| format!("Failed to connect to MCP Registry ({source_id})"))?
        .error_for_status()
        .with_context(|| format!("MCP Registry ({source_id}) returned an error status"))?
        .json::<RegistryApiResponse>()
        .await
        .with_context(|| format!("Failed to parse MCP Registry ({source_id}) response"))?;

    let next_cursor = body
        .metadata
        .as_ref()
        .and_then(|m| m.next_cursor.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut entries = convert_registry_response(body, trimmed, source_id);
    if local_filter {
        let needle = trimmed.to_lowercase();
        entries.retain(|entry| matches_local_query(entry, &needle));
    }
    entries.truncate(limit.clamp(1, MAX_LIMIT));

    Ok(McpRegistrySearchResult {
        entries,
        query: trimmed.to_string(),
        source: source_id.to_string(),
        next_cursor,
        attribution: None,
    })
}

fn matches_local_query(entry: &McpRegistryEntry, needle: &str) -> bool {
    entry.id.to_lowercase().contains(needle)
        || entry.name.to_lowercase().contains(needle)
        || entry.registry_id.to_lowercase().contains(needle)
        || entry
            .description
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains(needle))
        || entry
            .publisher
            .as_deref()
            .is_some_and(|p| p.to_lowercase().contains(needle))
}

pub(super) fn convert_registry_response(
    body: RegistryApiResponse,
    query: &str,
    source_id: &str,
) -> Vec<McpRegistryEntry> {
    let q_lower = query.trim().to_lowercase();
    let mut seen_keys = HashSet::new();
    let mut scored: Vec<(i32, McpRegistryEntry)> = Vec::new();

    for item in body.servers {
        if let Some(meta) = item.meta.get("io.modelcontextprotocol.registry/official") {
            if !meta.status.is_empty() && meta.status != "active" {
                continue;
            }
        }
        let Some(entry) = from_registry_server(&item.server, source_id) else {
            continue;
        };
        let key = server_dedup_key(&entry.server);
        if key.is_empty() || !seen_keys.insert(key) {
            continue;
        }
        let score = score_registry_entry(&item.server, &entry, &q_lower);
        scored.push((score, entry));
    }

    scored.sort_by_key(|b| std::cmp::Reverse(b.0));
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

pub(super) fn from_registry_server(
    server: &RegistryServer,
    source_id: &str,
) -> Option<McpRegistryEntry> {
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
                source: source_id.to_string(),
                publisher,
                description,
                transport: mapped_transport.to_string(),
                runtime: None,
                server: Value::Object(spec),
                required_env: Vec::new(),
                required_headers,
                homepage,
                repo_url,
                attribution_url: None,
                verified: false,
                needs_detail: false,
                usage_count: None,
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
                source: source_id.to_string(),
                publisher,
                description,
                transport: "stdio".to_string(),
                runtime: Some(cmd),
                server: spec,
                required_env,
                required_headers: Vec::new(),
                homepage,
                repo_url,
                attribution_url: None,
                verified: false,
                needs_detail: false,
                usage_count: None,
            });
        }
    }

    None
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
