//! Official Docker MCP Catalog (`https://desktop.docker.com/mcp/catalog/v2/catalog.yaml`).
//!
//! Fetches and caches Docker's curated MCP catalog YAML, converting entries into safe
//! `docker run -i --rm ...` stdio specs (or HTTPS remote specs) with required secret/env metadata.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{
    is_http_url, non_empty_trimmed, secret_key_re, short_name, McpRegistryEntry, McpRegistryInput,
    McpRegistrySearchResult, DEFAULT_LIMIT, MAX_LIMIT, REQUEST_TIMEOUT,
};

const DOCKER_CATALOG_URL: &str = "https://desktop.docker.com/mcp/catalog/v2/catalog.yaml";
const DOCKER_CATALOG_CACHE_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Deserialize)]
struct DockerCatalogYaml {
    #[serde(default)]
    registry: BTreeMap<String, DockerCatalogItem>,
}

#[derive(Debug, Deserialize)]
struct DockerCatalogItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(rename = "type", default)]
    item_type: String,
    #[serde(default)]
    image: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    upstream: String,
    #[serde(default)]
    secrets: Vec<DockerSecret>,
    #[serde(default)]
    env: Vec<DockerEnv>,
    #[serde(default)]
    remote: Option<DockerRemote>,
    #[serde(default, rename = "dateAdded")]
    date_added: String,
    #[serde(default)]
    tools: Vec<Value>,
    #[serde(default)]
    metadata: DockerMetadata,
}

#[derive(Debug, Deserialize)]
struct DockerSecret {
    #[serde(default)]
    env: String,
    #[serde(default)]
    example: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
struct DockerEnv {
    #[serde(default)]
    name: String,
    #[serde(default)]
    value: String,
}

#[derive(Debug, Deserialize)]
struct DockerRemote {
    #[serde(default)]
    url: String,
    #[serde(default)]
    transport_type: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DockerMetadata {
    #[serde(default)]
    pulls: u64,
    #[serde(default)]
    stars: u64,
    #[serde(default)]
    github_stars: u64,
    #[serde(default)]
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    license: String,
    #[serde(default)]
    owner: String,
}

struct CachedDockerCatalog {
    fetched_at: Instant,
    entries: Vec<McpRegistryEntry>,
}

static DOCKER_CACHE: OnceLock<Mutex<Option<CachedDockerCatalog>>> = OnceLock::new();

fn docker_cache() -> &'static Mutex<Option<CachedDockerCatalog>> {
    DOCKER_CACHE.get_or_init(|| Mutex::new(None))
}

pub(super) async fn search(
    query: &str,
    limit: usize,
    cursor: Option<&str>,
    force_refresh: bool,
) -> Result<McpRegistrySearchResult> {
    let entries = load_catalog(force_refresh).await?;
    let trimmed = query.trim();
    let needle = trimmed.to_lowercase();
    let page_size = limit.clamp(1, MAX_LIMIT);
    let offset = cursor
        .and_then(|c| c.trim().parse::<usize>().ok())
        .unwrap_or(0);

    let filtered: Vec<McpRegistryEntry> = if needle.is_empty() {
        entries
    } else {
        entries
            .into_iter()
            .filter(|entry| {
                entry.id.to_lowercase().contains(&needle)
                    || entry.name.to_lowercase().contains(&needle)
                    || entry
                        .description
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(&needle))
                    || entry
                        .publisher
                        .as_deref()
                        .is_some_and(|p| p.to_lowercase().contains(&needle))
            })
            .collect()
    };

    let total = filtered.len();
    let page: Vec<McpRegistryEntry> = filtered
        .into_iter()
        .skip(offset)
        .take(page_size)
        .collect();
    let next_cursor = if offset + page.len() < total {
        Some((offset + page.len()).to_string())
    } else {
        None
    };

    Ok(McpRegistrySearchResult {
        entries: page,
        query: trimmed.to_string(),
        source: "docker".to_string(),
        next_cursor,
        attribution: Some("Docker MCP Catalog".to_string()),
    })
}

async fn load_catalog(force_refresh: bool) -> Result<Vec<McpRegistryEntry>> {
    if !force_refresh {
        if let Ok(guard) = docker_cache().lock() {
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < DOCKER_CATALOG_CACHE_TTL {
                    return Ok(cached.entries.clone());
                }
            }
        }
    }

    let client = crate::proxy::http_client::get();
    let yaml_text = client
        .get(DOCKER_CATALOG_URL)
        .header("Accept", "application/yaml, text/yaml, text/plain")
        .timeout(REQUEST_TIMEOUT + Duration::from_secs(6))
        .send()
        .await
        .context("Failed to fetch Official Docker MCP Catalog")?
        .error_for_status()
        .context("Docker MCP Catalog returned an error status")?
        .text()
        .await
        .context("Failed to read Docker MCP Catalog response")?;

    let entries = parse_docker_catalog_yaml(&yaml_text)?;
    if let Ok(mut guard) = docker_cache().lock() {
        *guard = Some(CachedDockerCatalog {
            fetched_at: Instant::now(),
            entries: entries.clone(),
        });
    }
    Ok(entries)
}

pub(super) fn parse_docker_catalog_yaml(yaml_text: &str) -> Result<Vec<McpRegistryEntry>> {
    let parsed: DockerCatalogYaml =
        serde_yaml::from_str(yaml_text).context("Failed to parse Docker MCP Catalog YAML")?;

    let mut items: Vec<(u64, McpRegistryEntry)> = Vec::new();
    for (slug, item) in parsed.registry {
        let pulls = item.metadata.pulls;
        if let Some(entry) = convert_docker_item(&slug, item) {
            items.push((pulls, entry));
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    Ok(items.into_iter().map(|(_, entry)| entry).collect())
}

fn convert_docker_item(slug: &str, item: DockerCatalogItem) -> Option<McpRegistryEntry> {
    let id = short_name(slug);
    let display_name = non_empty_trimmed(&item.title).unwrap_or_else(|| id.clone());
    let description = non_empty_trimmed(&item.description);
    let publisher = non_empty_trimmed(&item.metadata.owner);
    let repo_url = non_empty_trimmed(&item.source)
        .filter(|u| is_http_url(u))
        .or_else(|| non_empty_trimmed(&item.upstream).filter(|u| is_http_url(u)));
    let hub_url = format!("https://hub.docker.com/mcp/server/{slug}/overview");
    let usage_count = if item.metadata.pulls > 0 {
        Some(item.metadata.pulls)
    } else {
        None
    };
    let stars = if item.metadata.github_stars > 0 {
        Some(item.metadata.github_stars)
    } else if item.metadata.stars > 0 {
        Some(item.metadata.stars)
    } else {
        None
    };
    let category = non_empty_trimmed(&item.metadata.category);
    let license = non_empty_trimmed(&item.metadata.license);
    let updated_at = non_empty_trimmed(&item.date_added);
    let tool_count = (!item.tools.is_empty()).then_some(item.tools.len());
    let mut tags = Vec::new();
    let mut seen_tags = std::collections::HashSet::new();
    for t in &item.metadata.tags {
        let trimmed = t.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(slug) {
            continue;
        }
        if seen_tags.insert(trimmed.to_ascii_lowercase()) && tags.len() < 5 {
            tags.push(trimmed.to_string());
        }
    }

    // Remote Docker catalog item
    if item.item_type == "remote" {
        let remote = item.remote?;
        if !remote.url.starts_with("https://") {
            return None;
        }
        let transport = if remote.transport_type.eq_ignore_ascii_case("sse") {
            "sse"
        } else {
            "http"
        };
        return Some(McpRegistryEntry {
            id,
            registry_id: format!("docker/{slug}"),
            name: display_name,
            source: "docker".to_string(),
            publisher,
            description,
            transport: transport.to_string(),
            runtime: None,
            server: json!({
                "type": transport,
                "url": remote.url,
            }),
            required_env: Vec::new(),
            required_headers: Vec::new(),
            homepage: Some(hub_url.clone()),
            repo_url: repo_url.or_else(|| Some(hub_url.clone())),
            attribution_url: Some(hub_url),
            verified: true,
            needs_detail: false,
            usage_count,
            stars,
            category,
            tags,
            license,
            updated_at,
            tool_count,
            ..Default::default()
        });
    }

    // Standard container image item: build safe `docker run -i --rm` command.
    let image = item.image.trim();
    if image.is_empty() || image.starts_with('-') || image.chars().any(char::is_whitespace) {
        return None;
    }

    let mut args = vec!["run".to_string(), "-i".to_string(), "--rm".to_string()];
    let mut static_env = Map::new();
    let mut required_env = Vec::new();

    for secret in &item.secrets {
        let env_key = secret.env.trim();
        if env_key.is_empty() || env_key.chars().any(char::is_whitespace) {
            continue;
        }
        args.push("-e".to_string());
        args.push(env_key.to_string());
        required_env.push(McpRegistryInput {
            key: env_key.to_string(),
            description: non_empty_trimmed(&secret.description),
            secret: true,
            required: true,
            placeholder: non_empty_trimmed(&secret.example),
        });
    }

    for env_entry in &item.env {
        let key = env_entry.name.trim();
        if key.is_empty() || key.chars().any(char::is_whitespace) {
            continue;
        }
        args.push("-e".to_string());
        args.push(key.to_string());
        let val = env_entry.value.trim();
        if val.is_empty() {
            required_env.push(McpRegistryInput {
                key: key.to_string(),
                description: None,
                secret: secret_key_re().is_match(key),
                required: false,
                placeholder: None,
            });
        } else {
            static_env.insert(key.to_string(), Value::String(val.to_string()));
        }
    }

    args.push(image.to_string());

    let mut spec = Map::new();
    spec.insert("type".to_string(), Value::String("stdio".to_string()));
    spec.insert("command".to_string(), Value::String("docker".to_string()));
    spec.insert("args".to_string(), json!(args));
    if !static_env.is_empty() {
        spec.insert("env".to_string(), Value::Object(static_env));
    }

    Some(McpRegistryEntry {
        id,
        registry_id: format!("docker/{slug}"),
        name: display_name,
        source: "docker".to_string(),
        publisher,
        description,
        transport: "stdio".to_string(),
        runtime: Some("docker".to_string()),
        server: Value::Object(spec),
        required_env,
        required_headers: Vec::new(),
        homepage: Some(hub_url.clone()),
        repo_url: repo_url.or_else(|| Some(hub_url.clone())),
        attribution_url: Some(hub_url),
        verified: true,
        needs_detail: false,
        usage_count,
        stars,
        category,
        tags,
        license,
        updated_at,
        tool_count,
        ..Default::default()
    })
}

#[allow(dead_code)]
pub(super) const _KEEP_DEFAULT_LIMIT: usize = DEFAULT_LIMIT;
