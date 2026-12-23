//! Smithery MCP Registry (`https://registry.smithery.ai`).
//!
//! Supports semantic search and optional Bearer API Key authentication.
//! Note: Public listing pagination stops at page 5 (500 records); use search keywords
//! for deeper discovery.

use std::collections::HashSet;

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use super::{
    is_http_url, non_empty_trimmed, secret_key_re, short_name, McpRegistryEntry, McpRegistryInput,
    McpRegistrySearchResult, REQUEST_TIMEOUT,
};

const SMITHERY_SERVERS_URL: &str = "https://registry.smithery.ai/servers";
const SMITHERY_WEB_BASE: &str = "https://smithery.ai/server";
const SMITHERY_MAX_PAGE: usize = 5;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmitheryListResponse {
    #[serde(default)]
    servers: Vec<SmitheryListItem>,
    #[serde(default)]
    pagination: Option<SmitheryPagination>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmitheryPagination {
    #[serde(default)]
    current_page: usize,
    #[serde(default)]
    total_pages: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmitheryListItem {
    #[serde(default)]
    qualified_name: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    use_count: u64,
    #[serde(default)]
    is_deployed: bool,
    #[serde(default)]
    remote: bool,
    #[serde(default)]
    verified: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SmitheryDetailResponse {
    #[serde(default)]
    qualified_name: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    deployment_url: String,
    #[serde(default)]
    connections: Vec<SmitheryConnection>,
    #[serde(default)]
    verified: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmitheryConnection {
    #[serde(rename = "type", default)]
    conn_type: String,
    #[serde(default)]
    deployment_url: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    config_schema: Option<Value>,
}

pub(super) async fn search(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    api_key: Option<&str>,
) -> Result<McpRegistrySearchResult> {
    let trimmed = query.trim();
    let page = cursor
        .and_then(|c| c.trim().parse::<usize>().ok())
        .filter(|&p| p >= 1)
        .unwrap_or(1);
    if page > SMITHERY_MAX_PAGE {
        return Ok(McpRegistrySearchResult {
            entries: Vec::new(),
            query: trimmed.to_string(),
            source: "smithery".to_string(),
            next_cursor: None,
            attribution: Some("Smithery".to_string()),
        });
    }

    let page_size = limit.clamp(1, 50).to_string();
    let page_str = page.to_string();
    let mut params: Vec<(&str, &str)> = vec![("page", &page_str), ("pageSize", &page_size)];
    if !trimmed.is_empty() {
        params.push(("q", trimmed));
    }

    let url = Url::parse_with_params(SMITHERY_SERVERS_URL, &params)
        .context("Failed to construct Smithery Registry URL")?;

    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let body = req
        .send()
        .await
        .context("Failed to connect to Smithery Registry")?
        .error_for_status()
        .context("Smithery Registry returned an error status")?
        .json::<SmitheryListResponse>()
        .await
        .context("Failed to parse Smithery Registry response")?;

    let entries: Vec<McpRegistryEntry> = body
        .servers
        .into_iter()
        .filter_map(list_item_to_entry)
        .collect();

    let total_pages = body
        .pagination
        .as_ref()
        .map(|p| p.total_pages.min(SMITHERY_MAX_PAGE))
        .unwrap_or(page);
    let current_page = body
        .pagination
        .as_ref()
        .map(|p| p.current_page)
        .filter(|&p| p >= 1)
        .unwrap_or(page);

    let next_cursor = if !entries.is_empty() && current_page < total_pages {
        Some((current_page + 1).to_string())
    } else {
        None
    };

    Ok(McpRegistrySearchResult {
        entries,
        query: trimmed.to_string(),
        source: "smithery".to_string(),
        next_cursor,
        attribution: Some("Smithery".to_string()),
    })
}

fn list_item_to_entry(item: SmitheryListItem) -> Option<McpRegistryEntry> {
    let qname = item.qualified_name.trim().to_string();
    if qname.is_empty() {
        return None;
    }
    let id = short_name(&qname);
    let display_name = non_empty_trimmed(&item.display_name).unwrap_or_else(|| id.clone());
    let publisher = qname
        .split_once('/')
        .map(|(owner, _)| owner.trim_start_matches('@').to_string())
        .filter(|s| !s.is_empty());
    let page_url = format!("{SMITHERY_WEB_BASE}/{qname}");
    let homepage = non_empty_trimmed(&item.homepage)
        .filter(|u| is_http_url(u))
        .or_else(|| Some(page_url.clone()));

    let transport = if item.remote || item.is_deployed {
        "http"
    } else {
        "stdio"
    };

    // Default stdio launch via @smithery/cli; `resolve_detail` upgrades to direct remote URL when available.
    let spec = if transport == "stdio" {
        json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "@smithery/cli@latest", "run", &qname],
        })
    } else {
        json!({
            "type": "http",
            "url": format!("https://server.smithery.ai/{qname}/mcp"),
        })
    };

    Some(McpRegistryEntry {
        id,
        registry_id: qname,
        name: display_name,
        source: "smithery".to_string(),
        publisher,
        description: non_empty_trimmed(&item.description),
        transport: transport.to_string(),
        runtime: if transport == "stdio" {
            Some("npx".to_string())
        } else {
            None
        },
        server: spec,
        required_env: Vec::new(),
        required_headers: Vec::new(),
        homepage,
        repo_url: Some(page_url.clone()),
        attribution_url: Some(page_url),
        verified: item.verified,
        needs_detail: true,
        usage_count: if item.use_count > 0 {
            Some(item.use_count)
        } else {
            None
        },
    })
}

pub(super) async fn resolve_detail(
    qualified_name: &str,
    api_key: Option<&str>,
) -> Result<McpRegistryEntry> {
    let clean = qualified_name.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('?') {
        return Err(anyhow!("Invalid Smithery qualified name"));
    }

    let url = format!("{SMITHERY_SERVERS_URL}/{clean}");
    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let detail = req
        .send()
        .await
        .context("Failed to fetch Smithery server details")?
        .error_for_status()
        .context("Smithery detail endpoint returned an error status")?
        .json::<SmitheryDetailResponse>()
        .await
        .context("Failed to parse Smithery detail response")?;

    detail_to_entry(detail, clean)
}

pub(super) fn detail_to_entry(
    detail: SmitheryDetailResponse,
    fallback_qname: &str,
) -> Result<McpRegistryEntry> {
    let qname = non_empty_trimmed(&detail.qualified_name)
        .unwrap_or_else(|| fallback_qname.to_string());
    let id = short_name(&qname);
    let display_name = non_empty_trimmed(&detail.display_name).unwrap_or_else(|| id.clone());
    let publisher = qname
        .split_once('/')
        .map(|(owner, _)| owner.trim_start_matches('@').to_string())
        .filter(|s| !s.is_empty());
    let page_url = format!("{SMITHERY_WEB_BASE}/{qname}");
    let homepage = non_empty_trimmed(&detail.homepage)
        .filter(|u| is_http_url(u))
        .or_else(|| Some(page_url.clone()));

    let mut required_env = Vec::new();

    // 1. Prefer HTTPS remote connection if published.
    for conn in &detail.connections {
        let candidate_url = non_empty_trimmed(&conn.deployment_url)
            .or_else(|| non_empty_trimmed(&conn.url));
        if let Some(u) = candidate_url.filter(|u| u.starts_with("https://")) {
            let transport = if conn.conn_type.eq_ignore_ascii_case("sse") {
                "sse"
            } else {
                "http"
            };
            return Ok(McpRegistryEntry {
                id,
                registry_id: qname,
                name: display_name,
                source: "smithery".to_string(),
                publisher,
                description: non_empty_trimmed(&detail.description),
                transport: transport.to_string(),
                runtime: None,
                server: json!({
                    "type": transport,
                    "url": u,
                }),
                required_env: Vec::new(),
                required_headers: Vec::new(),
                homepage,
                repo_url: Some(page_url.clone()),
                attribution_url: Some(page_url),
                verified: detail.verified,
                needs_detail: false,
                usage_count: None,
            });
        }
        if required_env.is_empty() {
            required_env = extract_config_schema_inputs(conn.config_schema.as_ref());
        }
    }

    if detail.deployment_url.trim().starts_with("https://") {
        return Ok(McpRegistryEntry {
            id,
            registry_id: qname,
            name: display_name,
            source: "smithery".to_string(),
            publisher,
            description: non_empty_trimmed(&detail.description),
            transport: "http".to_string(),
            runtime: None,
            server: json!({
                "type": "http",
                "url": detail.deployment_url.trim(),
            }),
            required_env: Vec::new(),
            required_headers: Vec::new(),
            homepage,
            repo_url: Some(page_url.clone()),
            attribution_url: Some(page_url),
            verified: detail.verified,
            needs_detail: false,
            usage_count: None,
        });
    }

    // 2. Fallback to @smithery/cli stdio launcher.
    Ok(McpRegistryEntry {
        id,
        registry_id: qname.clone(),
        name: display_name,
        source: "smithery".to_string(),
        publisher,
        description: non_empty_trimmed(&detail.description),
        transport: "stdio".to_string(),
        runtime: Some("npx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "@smithery/cli@latest", "run", qname],
        }),
        required_env,
        required_headers: Vec::new(),
        homepage,
        repo_url: Some(page_url.clone()),
        attribution_url: Some(page_url),
        verified: detail.verified,
        needs_detail: false,
        usage_count: None,
    })
}

fn extract_config_schema_inputs(schema: Option<&Value>) -> Vec<McpRegistryInput> {
    let Some(obj) = schema.and_then(Value::as_object) else {
        return Vec::new();
    };
    let required_set: HashSet<&str> = obj
        .get("required")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let Some(props) = obj.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    props
        .iter()
        .filter_map(|(k, v)| {
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            Some(McpRegistryInput {
                key: key.to_string(),
                description: v
                    .get("description")
                    .and_then(Value::as_str)
                    .and_then(non_empty_trimmed),
                secret: secret_key_re().is_match(key),
                required: required_set.contains(key),
                placeholder: v
                    .get("default")
                    .and_then(Value::as_str)
                    .and_then(non_empty_trimmed),
            })
        })
        .collect()
}
