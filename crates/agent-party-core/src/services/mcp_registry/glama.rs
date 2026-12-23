//! Glama MCP Directory API (`https://glama.ai/api/mcp/v1`).
//!
//! Requires a user-provided Glama API Key (BYOK, `Authorization: Bearer glm_...`).
//! Under Glama's API Data License, any view rendering results must carry visible credit
//! to Glama and link each item back to its Glama listing page.

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use super::{
    is_http_url, non_empty_trimmed, short_name, McpRegistryEntry, McpRegistrySearchResult,
    REQUEST_TIMEOUT,
};

const GLAMA_CONNECTORS_URL: &str = "https://glama.ai/api/mcp/v1/connectors";
const GLAMA_SERVERS_URL: &str = "https://glama.ai/api/mcp/v1/servers";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlamaPageInfo {
    #[serde(default)]
    end_cursor: Option<String>,
    #[serde(default)]
    has_next_page: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlamaConnectorsResponse {
    #[serde(default)]
    connectors: Vec<GlamaConnector>,
    #[serde(default)]
    page_info: Option<GlamaPageInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GlamaConnector {
    #[serde(default)]
    id: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    endpoint_url: String,
    #[serde(default)]
    listing_url: String,
    #[serde(default)]
    repository: Option<GlamaRepo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlamaServersResponse {
    #[serde(default)]
    servers: Vec<GlamaServer>,
    #[serde(default)]
    page_info: Option<GlamaPageInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlamaServer {
    #[serde(default)]
    id: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    repository: Option<GlamaRepo>,
    #[serde(default)]
    spdx_license: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
struct GlamaRepo {
    #[serde(default)]
    url: String,
}

pub(super) async fn search(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    api_key: Option<&str>,
) -> Result<McpRegistrySearchResult> {
    let token = api_key
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| {
            anyhow!(
                "Glama API key required. Create a key at https://glama.ai/settings/api-keys and configure it in Market Settings."
            )
        })?;

    let trimmed = query.trim();
    let first = limit.clamp(1, 50).to_string();

    // Prefer Glama's approved remote connectors (streamable HTTP) first; fall back to servers directory if empty.
    let mut params: Vec<(&str, &str)> = vec![("first", &first)];
    if !trimmed.is_empty() {
        params.push(("query", trimmed));
        params.push(("sort", "search-relevance:desc"));
    } else {
        params.push(("sort", "recommended:desc"));
    }
    if let Some(after) = cursor.map(str::trim).filter(|c| !c.is_empty()) {
        params.push(("after", after));
    }

    let connectors_url = Url::parse_with_params(GLAMA_CONNECTORS_URL, &params)
        .context("Failed to construct Glama connectors URL")?;

    let client = crate::proxy::http_client::get();
    let resp = client
        .get(connectors_url)
        .header("Accept", "application/json")
        .bearer_auth(token)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .context("Failed to connect to Glama MCP Directory")?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(anyhow!(
            "Glama rejected the API key (401 Unauthorized). Please verify your Glama API key."
        ));
    }

    if resp.status().is_success() {
        let body = resp
            .json::<GlamaConnectorsResponse>()
            .await
            .context("Failed to parse Glama connectors response")?;
        let entries: Vec<McpRegistryEntry> = body
            .connectors
            .into_iter()
            .filter_map(connector_to_entry)
            .collect();
        let next_cursor = body
            .page_info
            .filter(|p| p.has_next_page)
            .and_then(|p| p.end_cursor)
            .filter(|c| !c.trim().is_empty());

        if !entries.is_empty() || cursor.is_some() {
            return Ok(McpRegistrySearchResult {
                entries,
                query: trimmed.to_string(),
                source: "glama".to_string(),
                next_cursor,
                attribution: Some("Glama".to_string()),
            });
        }
    }

    // Fallback to open-source servers listing when connectors returned no matches.
    let mut server_params: Vec<(&str, &str)> = vec![("first", &first)];
    if !trimmed.is_empty() {
        server_params.push(("query", trimmed));
        server_params.push(("sort", "search-relevance:desc"));
    } else {
        server_params.push(("sort", "added-at:desc"));
    }
    if let Some(after) = cursor.map(str::trim).filter(|c| !c.is_empty()) {
        server_params.push(("after", after));
    }

    let servers_url = Url::parse_with_params(GLAMA_SERVERS_URL, &server_params)
        .context("Failed to construct Glama servers URL")?;
    let body = client
        .get(servers_url)
        .header("Accept", "application/json")
        .bearer_auth(token)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .context("Failed to connect to Glama MCP Directory")?
        .error_for_status()
        .context("Glama MCP Directory returned an error status")?
        .json::<GlamaServersResponse>()
        .await
        .context("Failed to parse Glama servers response")?;

    let entries: Vec<McpRegistryEntry> = body
        .servers
        .into_iter()
        .filter_map(server_to_entry)
        .collect();
    let next_cursor = body
        .page_info
        .filter(|p| p.has_next_page)
        .and_then(|p| p.end_cursor)
        .filter(|c| !c.trim().is_empty());

    Ok(McpRegistrySearchResult {
        entries,
        query: trimmed.to_string(),
        source: "glama".to_string(),
        next_cursor,
        attribution: Some("Glama".to_string()),
    })
}

pub(super) fn connector_to_entry(item: GlamaConnector) -> Option<McpRegistryEntry> {
    let endpoint = non_empty_trimmed(&item.endpoint_url)
        .or_else(|| non_empty_trimmed(&item.url).filter(|u| !u.contains("glama.ai/mcp/")))
        .filter(|u| u.starts_with("https://"))?;

    let slug = non_empty_trimmed(&item.slug).unwrap_or_else(|| item.id.trim().to_string());
    if slug.is_empty() {
        return None;
    }
    let id = short_name(&slug);
    let display_name = non_empty_trimmed(&item.name).unwrap_or_else(|| id.clone());
    let namespace = non_empty_trimmed(&item.namespace);
    let glama_url = non_empty_trimmed(&item.listing_url)
        .filter(|u| is_http_url(u))
        .unwrap_or_else(|| match &namespace {
            Some(ns) => format!("https://glama.ai/mcp/connectors/@{ns}/{slug}"),
            None => format!("https://glama.ai/mcp/connectors/{slug}"),
        });
    let repo_url = item
        .repository
        .and_then(|r| non_empty_trimmed(&r.url))
        .filter(|u| is_http_url(u));

    Some(McpRegistryEntry {
        id,
        registry_id: match &namespace {
            Some(ns) => format!("glama/{ns}/{slug}"),
            None => format!("glama/{slug}"),
        },
        name: display_name,
        source: "glama".to_string(),
        publisher: namespace,
        description: non_empty_trimmed(&item.description),
        transport: "http".to_string(),
        runtime: None,
        server: json!({
            "type": "http",
            "url": endpoint,
        }),
        required_env: Vec::new(),
        required_headers: Vec::new(),
        homepage: Some(glama_url.clone()),
        repo_url: repo_url.or_else(|| Some(glama_url.clone())),
        attribution_url: Some(glama_url),
        verified: true,
        needs_detail: false,
        usage_count: None,
    })
}

fn server_to_entry(item: GlamaServer) -> Option<McpRegistryEntry> {
    let repo_url = item
        .repository
        .and_then(|r| non_empty_trimmed(&r.url))
        .filter(|u| is_http_url(u))?;
    let slug = non_empty_trimmed(&item.slug).unwrap_or_else(|| item.id.trim().to_string());
    if slug.is_empty() {
        return None;
    }
    let id = short_name(&slug);
    let display_name = non_empty_trimmed(&item.name).unwrap_or_else(|| id.clone());
    let namespace = non_empty_trimmed(&item.namespace);
    let glama_url = non_empty_trimmed(&item.url)
        .filter(|u| is_http_url(u))
        .unwrap_or_else(|| match &namespace {
            Some(ns) => format!("https://glama.ai/mcp/servers/@{ns}/{slug}"),
            None => format!("https://glama.ai/mcp/servers/{slug}"),
        });

    Some(McpRegistryEntry {
        id,
        registry_id: match &namespace {
            Some(ns) => format!("glama/{ns}/{slug}"),
            None => format!("glama/{slug}"),
        },
        name: display_name,
        source: "glama".to_string(),
        publisher: namespace,
        description: non_empty_trimmed(&item.description),
        transport: "stdio".to_string(),
        runtime: Some("npx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", &slug],
        }),
        required_env: Vec::new(),
        required_headers: Vec::new(),
        homepage: Some(glama_url.clone()),
        repo_url: Some(repo_url),
        attribution_url: Some(glama_url),
        verified: item.spdx_license.is_some(),
        needs_detail: false,
        usage_count: None,
    })
}
