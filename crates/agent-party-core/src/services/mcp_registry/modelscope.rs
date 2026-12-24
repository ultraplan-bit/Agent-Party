//! ModelScope MCP Marketplace (`https://www.modelscope.cn/openapi/v1/mcp/servers`).
//!
//! Public listing and detail endpoints work without authentication; supplying an optional
//! ModelScope Access Token (`ms-...`) also unlocks hosted `operational_urls`.

use std::collections::HashSet;

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{
    extract_readme_env_inputs, is_http_url, non_empty_trimmed, secret_key_re, short_name,
    McpRegistryEntry, McpRegistryInput, McpRegistrySearchResult, REQUEST_TIMEOUT,
};

const MODELSCOPE_LIST_URL: &str = "https://www.modelscope.cn/openapi/v1/mcp/servers";
const MODELSCOPE_DETAIL_BASE: &str = "https://www.modelscope.cn/openapi/v1/mcp/servers";
const MODELSCOPE_WEB_BASE: &str = "https://www.modelscope.cn/mcp/servers";
const MODELSCOPE_PAGE_SIZE: usize = 20;
/// ModelScope enforces `page_number * page_size <= 100`.
const MODELSCOPE_MAX_WINDOW: usize = 100;

#[derive(Debug, Deserialize)]
struct ModelScopeListEnvelope {
    #[serde(default)]
    data: Option<ModelScopeListData>,
}

#[derive(Debug, Default, Deserialize)]
struct ModelScopeListData {
    #[serde(default)]
    total_count: usize,
    #[serde(default)]
    mcp_server_list: Vec<ModelScopeListItem>,
}

#[derive(Debug, Deserialize)]
struct ModelScopeListItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    chinese_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    view_count: u64,
    #[serde(default)]
    is_verified: bool,
    #[serde(default)]
    source_url: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModelScopeDetailEnvelope {
    #[serde(default)]
    data: Option<ModelScopeDetailData>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ModelScopeDetailData {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    chinese_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    source_url: String,
    #[serde(default)]
    is_verified: bool,
    #[serde(default)]
    readme: String,
    #[serde(default)]
    server_config: Option<Value>,
    #[serde(default)]
    env_schema: Option<Value>,
    #[serde(default)]
    operational_urls: Vec<ModelScopeOperationalUrl>,
}

#[derive(Debug, Deserialize)]
struct ModelScopeOperationalUrl {
    #[serde(default)]
    url: String,
    #[serde(rename = "type", default)]
    transport_type: String,
}

pub(super) async fn search(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    api_key: Option<&str>,
) -> Result<McpRegistrySearchResult> {
    let trimmed = query.trim();
    let page_number = cursor
        .and_then(|c| c.trim().parse::<usize>().ok())
        .filter(|&p| p >= 1)
        .unwrap_or(1);
    let page_size = limit.clamp(1, MODELSCOPE_PAGE_SIZE);
    if page_number.saturating_mul(page_size) > MODELSCOPE_MAX_WINDOW {
        return Ok(McpRegistrySearchResult {
            entries: Vec::new(),
            query: trimmed.to_string(),
            source: "modelscope".to_string(),
            next_cursor: None,
            attribution: Some("ModelScope".to_string()),
        });
    }

    let client = crate::proxy::http_client::get();
    let mut req = client
        .put(MODELSCOPE_LIST_URL)
        .header("Accept", "application/json")
        .json(&json!({
            "page_number": page_number,
            "page_size": page_size,
            "search": trimmed,
        }))
        .timeout(REQUEST_TIMEOUT);

    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let envelope = req
        .send()
        .await
        .context("Failed to connect to ModelScope MCP Marketplace")?
        .error_for_status()
        .context("ModelScope MCP Marketplace returned an error status")?
        .json::<ModelScopeListEnvelope>()
        .await
        .context("Failed to parse ModelScope MCP Marketplace response")?;

    let data = envelope.data.unwrap_or_default();
    let entries: Vec<McpRegistryEntry> = data
        .mcp_server_list
        .into_iter()
        .filter_map(list_item_to_entry)
        .collect();

    let fetched_so_far = page_number.saturating_mul(page_size);
    let next_cursor = if !entries.is_empty()
        && fetched_so_far < data.total_count
        && (page_number + 1).saturating_mul(page_size) <= MODELSCOPE_MAX_WINDOW
    {
        Some((page_number + 1).to_string())
    } else {
        None
    };

    Ok(McpRegistrySearchResult {
        entries,
        query: trimmed.to_string(),
        source: "modelscope".to_string(),
        next_cursor,
        attribution: Some("ModelScope".to_string()),
    })
}

fn list_item_to_entry(item: ModelScopeListItem) -> Option<McpRegistryEntry> {
    let registry_id = item.id.trim().to_string();
    if registry_id.is_empty() {
        return None;
    }
    let id = short_name(&registry_id);
    let display_name = non_empty_trimmed(&item.name)
        .or_else(|| non_empty_trimmed(&item.chinese_name))
        .unwrap_or_else(|| id.clone());
    let publisher = extract_modelscope_publisher(&item.publisher, &registry_id);
    let page_url = format!("{MODELSCOPE_WEB_BASE}/{registry_id}");
    let repo_url = non_empty_trimmed(&item.source_url).filter(|u| is_http_url(u));

    Some(McpRegistryEntry {
        id,
        registry_id,
        name: display_name,
        source: "modelscope".to_string(),
        publisher,
        description: non_empty_trimmed(&item.description),
        transport: "stdio".to_string(),
        runtime: None,
        // Placeholder until resolved via `resolve_detail` on install.
        server: json!({
            "type": "stdio",
            "command": "",
            "args": [],
        }),
        required_env: Vec::new(),
        required_headers: Vec::new(),
        homepage: Some(page_url.clone()),
        repo_url: repo_url.or_else(|| Some(page_url.clone())),
        attribution_url: Some(page_url),
        verified: item.is_verified,
        needs_detail: true,
        usage_count: if item.view_count > 0 {
            Some(item.view_count)
        } else {
            None
        },
        category: item.categories.iter().find_map(|c| non_empty_trimmed(c)),
        tags: item
            .tags
            .iter()
            .filter_map(|t| non_empty_trimmed(t))
            .take(5)
            .collect(),
        ..Default::default()
    })
}

pub(super) async fn resolve_detail(
    registry_id: &str,
    api_key: Option<&str>,
) -> Result<McpRegistryEntry> {
    let clean_id = registry_id.trim().trim_start_matches('/');
    if clean_id.is_empty() || clean_id.contains("..") || clean_id.contains('?') {
        return Err(anyhow!("Invalid ModelScope MCP server ID"));
    }

    let has_token = api_key.is_some_and(|t| !t.trim().is_empty());
    let mut url = format!("{MODELSCOPE_DETAIL_BASE}/{clean_id}");
    if has_token {
        url.push_str("?get_operational_url=true");
    }

    let client = crate::proxy::http_client::get();
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT);
    if let Some(token) = api_key.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let envelope = req
        .send()
        .await
        .context("Failed to fetch ModelScope MCP server details")?
        .error_for_status()
        .context("ModelScope MCP detail endpoint returned an error status")?
        .json::<ModelScopeDetailEnvelope>()
        .await
        .context("Failed to parse ModelScope MCP detail response")?;

    let detail = envelope
        .data
        .ok_or_else(|| anyhow!("ModelScope MCP server detail was empty"))?;
    detail_to_entry(detail, clean_id)
}

pub(super) fn detail_to_entry(
    detail: ModelScopeDetailData,
    fallback_id: &str,
) -> Result<McpRegistryEntry> {
    let registry_id = non_empty_trimmed(&detail.id).unwrap_or_else(|| fallback_id.to_string());
    let id = short_name(&registry_id);
    let display_name = non_empty_trimmed(&detail.name)
        .or_else(|| non_empty_trimmed(&detail.chinese_name))
        .unwrap_or_else(|| id.clone());
    let publisher = non_empty_trimmed(&detail.author)
        .or_else(|| non_empty_trimmed(&detail.owner).map(|o| o.trim_start_matches('@').to_string()))
        .or_else(|| extract_modelscope_publisher("", &registry_id));
    let page_url = format!("{MODELSCOPE_WEB_BASE}/{registry_id}");
    let repo_url = non_empty_trimmed(&detail.source_url).filter(|u| is_http_url(u));

    let mut required_env = extract_env_from_schema(detail.env_schema.as_ref());

    // 1. Prefer hosted operational URL if the user has one active.
    for op in &detail.operational_urls {
        let u = op.url.trim();
        if u.starts_with("https://") {
            let transport = if op.transport_type.eq_ignore_ascii_case("sse") {
                "sse"
            } else {
                "http"
            };
            return Ok(McpRegistryEntry {
                id,
                registry_id,
                name: display_name,
                source: "modelscope".to_string(),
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
                homepage: Some(page_url.clone()),
                repo_url: repo_url.or_else(|| Some(page_url.clone())),
                attribution_url: Some(page_url),
                verified: detail.is_verified,
                needs_detail: false,
                usage_count: None,
                ..Default::default()
            });
        }
    }

    // 2. Extract first valid server spec from `server_config` (ModelScope returns an array of config objects).
    let (transport, runtime, spec, config_envs) = extract_server_config(detail.server_config.as_ref())
        .ok_or_else(|| {
            anyhow!(
                "No runnable MCP configuration found in ModelScope details for {registry_id}"
            )
        })?;

    merge_env_inputs(&mut required_env, config_envs);
    if required_env.is_empty() && !detail.readme.is_empty() {
        merge_env_inputs(&mut required_env, extract_readme_env_inputs(&detail.readme));
    }

    Ok(McpRegistryEntry {
        id,
        registry_id,
        name: display_name,
        source: "modelscope".to_string(),
        publisher,
        description: non_empty_trimmed(&detail.description),
        transport,
        runtime,
        server: spec,
        required_env,
        required_headers: Vec::new(),
        homepage: Some(page_url.clone()),
        repo_url: repo_url.or_else(|| Some(page_url.clone())),
        attribution_url: Some(page_url),
        verified: detail.is_verified,
        needs_detail: false,
        usage_count: None,
        ..Default::default()
    })
}

fn extract_server_config(
    raw: Option<&Value>,
) -> Option<(String, Option<String>, Value, Vec<McpRegistryInput>)> {
    let raw = raw?;
    let candidates: Vec<&Value> = match raw {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(_) => vec![raw],
        _ => return None,
    };

    for item in candidates {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let server_obj = if let Some(servers) = obj.get("mcpServers").and_then(Value::as_object) {
            servers.values().find_map(Value::as_object)
        } else {
            Some(obj)
        };
        let Some(spec) = server_obj else {
            continue;
        };

        if let Some(url) = spec
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|u| u.starts_with("https://"))
        {
            let hint = spec
                .get("type")
                .or_else(|| obj.get("transport"))
                .and_then(Value::as_str)
                .unwrap_or("http");
            let transport = if hint.eq_ignore_ascii_case("sse") {
                "sse"
            } else {
                "http"
            };
            return Some((
                transport.to_string(),
                None,
                json!({
                    "type": transport,
                    "url": url,
                }),
                Vec::new(),
            ));
        }

        if let Some(cmd) = spec
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            let args: Vec<String> = spec
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();

            let mut env_inputs = Vec::new();
            let mut static_env = Map::new();
            if let Some(env_map) = spec.get("env").and_then(Value::as_object) {
                for (k, v) in env_map {
                    let key = k.trim();
                    if key.is_empty() {
                        continue;
                    }
                    let val_str = v.as_str().unwrap_or_default().trim();
                    let looks_placeholder = val_str.is_empty()
                        || val_str.contains('<')
                        || val_str.contains('{')
                        || val_str.to_ascii_lowercase().contains("your");
                    if looks_placeholder || secret_key_re().is_match(key) {
                        env_inputs.push(McpRegistryInput {
                            key: key.to_string(),
                            description: None,
                            secret: secret_key_re().is_match(key),
                            required: true,
                            placeholder: non_empty_trimmed(val_str),
                        });
                    } else {
                        static_env.insert(key.to_string(), Value::String(val_str.to_string()));
                    }
                }
            }

            let mut out = Map::new();
            out.insert("type".to_string(), Value::String("stdio".to_string()));
            out.insert("command".to_string(), Value::String(cmd.to_string()));
            out.insert("args".to_string(), json!(args));
            if !static_env.is_empty() {
                out.insert("env".to_string(), Value::Object(static_env));
            }

            return Some((
                "stdio".to_string(),
                Some(cmd.to_string()),
                Value::Object(out),
                env_inputs,
            ));
        }
    }

    None
}

fn extract_env_from_schema(schema: Option<&Value>) -> Vec<McpRegistryInput> {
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
            let desc = v
                .get("description")
                .and_then(Value::as_str)
                .and_then(non_empty_trimmed);
            let default_val = v
                .get("default")
                .and_then(Value::as_str)
                .and_then(non_empty_trimmed);
            Some(McpRegistryInput {
                key: key.to_string(),
                description: desc,
                secret: secret_key_re().is_match(key),
                required: required_set.contains(key),
                placeholder: default_val,
            })
        })
        .collect()
}

fn merge_env_inputs(target: &mut Vec<McpRegistryInput>, incoming: Vec<McpRegistryInput>) {
    let mut seen: HashSet<String> = target.iter().map(|i| i.key.clone()).collect();
    for item in incoming {
        if seen.insert(item.key.clone()) {
            target.push(item);
        }
    }
}

fn extract_modelscope_publisher(publisher: &str, id: &str) -> Option<String> {
    let candidate = if !publisher.trim().is_empty() {
        publisher.trim()
    } else {
        id.trim()
    };
    let head = candidate.split('/').next().unwrap_or(candidate);
    non_empty_trimmed(head.trim_start_matches('@'))
}
