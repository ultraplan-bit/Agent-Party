use super::cli::{failure_detail, parse_json_payload, CliOutput};
use super::manifest::{read_manifest, resolve_cli_path};
use super::{
    author_field, clean_http_url, split_id, str_field, tags_field, u64_field, PluginActionOutcome,
    PluginEntry, PluginListing, PluginMarketplace, NEEDS_TERMINAL_CONFIRM,
};
use serde_json::Value;
use std::path::Path;

/// Claude 的 `--json` 结果行：`{"outcome":"ok"|"failed","message":…}`。
///
/// 要确认命令时失败结果里带 `shownCommand`（stdin 不是终端，CLI 只显示不执行，立刻返回）。
pub(super) fn claude_action_result(out: &CliOutput) -> Result<Value, String> {
    let payload = parse_json_payload(&out.stdout);
    if let Some(value) = payload.as_ref() {
        if value.get("outcome").and_then(Value::as_str) == Some("ok") && out.success {
            return Ok(value.clone());
        }
        if value.get("shownCommand").is_some_and(Value::is_object) {
            return Err(NEEDS_TERMINAL_CONFIRM.to_string());
        }
        if let Some(message) = str_field(value, "message") {
            return Err(message);
        }
    }
    Err(failure_detail(out))
}

/// `claude plugin update --json`：已是最新版时 `updateOutcome` 为 `up_to_date`。
pub(super) fn claude_update_outcome(value: &Value) -> PluginActionOutcome {
    PluginActionOutcome {
        changed: value.get("updateOutcome").and_then(Value::as_str) != Some("up_to_date"),
        message: str_field(value, "message"),
        ..Default::default()
    }
}

// ───────────────────────────── Claude Code ─────────────────────────────

pub(super) fn parse_claude_listing(value: &Value, wsl_root: Option<&Path>) -> PluginListing {
    // 不带 --available 时是数组；带了是 {installed, available}
    let (installed_raw, available_raw) = match value {
        Value::Array(items) => (items.clone(), Vec::new()),
        _ => (
            value
                .get("installed")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            value
                .get("available")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        ),
    };

    let mut available: Vec<PluginEntry> = available_raw
        .iter()
        .filter_map(|item| {
            let id = str_field(item, "pluginId")?;
            let (name, market) = split_id(&id);
            let source_url = item
                .get("source")
                .and_then(|s| str_field(s, "url"))
                .and_then(|u| clean_http_url(&u));
            let repository_url = item
                .get("repository")
                .and_then(|r| r.as_str().or_else(|| r.get("url").and_then(Value::as_str)))
                .and_then(clean_http_url)
                .or(source_url);
            let tags = {
                let t = tags_field(item, "tags", &[]);
                if !t.is_empty() {
                    t
                } else {
                    tags_field(item, "keywords", &[])
                }
            };
            Some(PluginEntry {
                name: str_field(item, "name").unwrap_or(name),
                marketplace: str_field(item, "marketplaceName").unwrap_or(market),
                version: str_field(item, "version"),
                description: str_field(item, "description"),
                category: str_field(item, "category"),
                installable: true,
                author: author_field(item, "author"),
                downloads: u64_field(item, "installCount")
                    .or_else(|| u64_field(item, "downloads")),
                stars: u64_field(item, "stars"),
                homepage: str_field(item, "homepage").and_then(|u| clean_http_url(&u)),
                repository_url,
                license: str_field(item, "license"),
                tags,
                id,
                ..Default::default()
            })
        })
        .collect();

    let installed: Vec<PluginEntry> = installed_raw
        .iter()
        .filter_map(|item| {
            let id = str_field(item, "id").or_else(|| str_field(item, "pluginId"))?;
            let (name, market) = split_id(&id);
            let scope = str_field(item, "scope");
            let install_path = str_field(item, "installPath");
            let manifest = install_path
                .as_deref()
                .and_then(|p| resolve_cli_path(p, wsl_root))
                .map(|p| read_manifest(&p, ".claude-plugin"))
                .unwrap_or_default();
            let catalog_match = available.iter().find(|a| a.id == id);
            Some(PluginEntry {
                name,
                marketplace: market,
                display_name: manifest.display_name,
                version: str_field(item, "version"),
                description: manifest
                    .description
                    .or_else(|| catalog_match.and_then(|a| a.description.clone())),
                category: manifest
                    .category
                    .or_else(|| catalog_match.and_then(|a| a.category.clone())),
                installed: true,
                enabled: item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                manageable: scope.as_deref().is_none_or(|s| s == "user"),
                removable: scope.as_deref().is_none_or(|s| s == "user"),
                installable: true,
                installed_id: None,
                catalog_id: None,
                scope,
                install_path,
                updated_at: str_field(item, "lastUpdated")
                    .or_else(|| str_field(item, "installedAt")),
                author: manifest
                    .author
                    .or_else(|| catalog_match.and_then(|a| a.author.clone())),
                downloads: catalog_match.and_then(|a| a.downloads),
                stars: catalog_match.and_then(|a| a.stars),
                homepage: manifest
                    .homepage
                    .or_else(|| catalog_match.and_then(|a| a.homepage.clone())),
                repository_url: manifest
                    .repository_url
                    .or_else(|| catalog_match.and_then(|a| a.repository_url.clone())),
                license: manifest
                    .license
                    .or_else(|| catalog_match.and_then(|a| a.license.clone())),
                tags: if !manifest.tags.is_empty() {
                    manifest.tags
                } else {
                    catalog_match.map(|a| a.tags.clone()).unwrap_or_default()
                },
                id,
            })
        })
        .collect();

    available.retain(|a| !installed.iter().any(|i| i.id == a.id));
    PluginListing {
        installed,
        available,
    }
}

pub(super) fn parse_claude_marketplaces(value: &Value) -> Vec<PluginMarketplace> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = str_field(item, "name")?;
                    let source = str_field(item, "repo")
                        .or_else(|| str_field(item, "url"))
                        .or_else(|| str_field(item, "path"))
                        .or_else(|| str_field(item, "source"));
                    Some(PluginMarketplace {
                        name,
                        source,
                        location: str_field(item, "installLocation"),
                        removable: true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
