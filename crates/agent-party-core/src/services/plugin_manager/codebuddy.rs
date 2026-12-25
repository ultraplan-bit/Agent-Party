//! WorkBuddy Code's CLI-driven plugin and marketplace management.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{
    author_field, clean_http_url, failure_detail, is_name_segment, run_action, run_cli, run_json,
    str_field, tags_field, u64_field, validate_marketplace_name, validate_marketplace_source,
    validate_plugin_id, PluginActionOutcome, PluginApp, PluginEntry, PluginMarketplace,
    LIST_TIMEOUT, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};

const BUILTIN_MARKETPLACE: &str = "codebuddy-plugins-official";

pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    validate_plugin_id(id)
}

pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    if is_name_segment(id) || validate_plugin_id(id).is_ok() {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

fn list_items(value: &Value) -> Option<&[Value]> {
    value
        .as_array()
        .or_else(|| value.get("plugins").and_then(Value::as_array))
        .map(Vec::as_slice)
}

pub(super) fn parse_installed(value: &Value) -> Vec<PluginEntry> {
    list_items(value)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = str_field(item, "name").or_else(|| str_field(item, "plugin"))?;
            let marketplace = str_field(item, "marketplace").unwrap_or_default();
            let id = if marketplace.is_empty() {
                name.clone()
            } else {
                format!("{name}@{marketplace}")
            };
            let managed = item
                .get("managed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || str_field(item, "scope").as_deref() == Some("managed");
            Some(PluginEntry {
                id,
                name,
                marketplace,
                display_name: str_field(item, "displayName"),
                version: str_field(item, "version"),
                description: str_field(item, "description"),
                category: str_field(item, "category"),
                installed: true,
                enabled: item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                scope: str_field(item, "scope"),
                manageable: !managed,
                removable: !managed,
                installable: true,
                install_path: str_field(item, "installPath").or_else(|| str_field(item, "path")),
                updated_at: str_field(item, "updatedAt").or_else(|| str_field(item, "installedAt")),
                author: author_field(item, "author"),
                homepage: str_field(item, "homepage").and_then(|url| clean_http_url(&url)),
                repository_url: str_field(item, "repository").and_then(|url| clean_http_url(&url)),
                license: str_field(item, "license"),
                ..Default::default()
            })
        })
        .collect()
}

fn enabled_plugins_from_settings(text: &str) -> Option<std::collections::HashMap<String, bool>> {
    let value = json5_value(text)?;
    let object = value.get("enabledPlugins")?.as_object()?;
    Some(
        object
            .iter()
            .filter_map(|(id, value)| value.as_bool().map(|enabled| (id.clone(), enabled)))
            .collect(),
    )
}

fn apply_enabled_plugins_from_settings(entries: &mut [PluginEntry], data_dir: &Path) {
    let mut states = std::collections::HashMap::<String, bool>::new();
    for file in ["settings.json", "settings.local.json"] {
        let Ok(text) = std::fs::read_to_string(data_dir.join(file)) else {
            continue;
        };
        let Some(enabled) = enabled_plugins_from_settings(&text) else {
            continue;
        };
        states.extend(enabled);
    }
    for entry in entries {
        if let Some(enabled) = states.get(&entry.id) {
            entry.enabled = *enabled;
        } else if entry.marketplace.is_empty() {
            // Some CLI versions omit the marketplace in `plugin list`. Match
            // unqualified setting keys to the installed name in that case.
            if let Some(enabled) = states.get(&entry.name) {
                entry.enabled = *enabled;
            }
        }
    }
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let mut entries = run_json(
        PluginApp::CodeBuddy,
        &["plugin", "list", "--json"],
        LIST_TIMEOUT,
    )
    .map(|value| parse_installed(&value))?;
    apply_enabled_plugins_from_settings(&mut entries, &crate::codebuddy_config::data_dir());
    Ok(entries)
}

fn json5_value(text: &str) -> Option<Value> {
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text)
        .or_else(|_| json5::from_str(text))
        .ok()
}

fn marketplace_source(value: &Value) -> Option<String> {
    let source = value.get("source")?;
    if let Some(text) = source.as_str() {
        return Some(text.to_string());
    }
    let kind = str_field(source, "source");
    match kind.as_deref() {
        Some("github") => {
            str_field(source, "repo").map(|repo| format!("https://github.com/{repo}"))
        }
        Some("url") => str_field(source, "url"),
        Some("directory" | "local") => str_field(source, "path"),
        _ => str_field(source, "repo")
            .or_else(|| str_field(source, "url"))
            .or_else(|| str_field(source, "path")),
    }
}

fn marketplace_location(value: &Value, data_dir: &Path, name: &str) -> PathBuf {
    value
        .get("installLocation")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| data_dir.join("plugins").join("marketplaces").join(name))
}

fn parse_marketplaces_from_settings(value: &Value, data_dir: &Path) -> Vec<PluginMarketplace> {
    let Some(marketplaces) = value
        .get("extraKnownMarketplaces")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    marketplaces
        .iter()
        .map(|(name, entry)| PluginMarketplace {
            name: name.clone(),
            source: marketplace_source(entry),
            location: Some(
                marketplace_location(entry, data_dir, name)
                    .to_string_lossy()
                    .into_owned(),
            ),
            removable: name != BUILTIN_MARKETPLACE,
        })
        .collect()
}

pub(super) fn parse_marketplace_settings(text: &str, data_dir: &Path) -> Vec<PluginMarketplace> {
    json5_value(text)
        .as_ref()
        .map(|value| parse_marketplaces_from_settings(value, data_dir))
        .unwrap_or_default()
}

pub(super) fn list_marketplaces() -> Result<Vec<PluginMarketplace>, String> {
    let data_dir = crate::codebuddy_config::data_dir();
    let mut marketplaces = Vec::new();
    for file in ["settings.json", "settings.local.json"] {
        let path = data_dir.join(file);
        if let Ok(text) = std::fs::read_to_string(&path) {
            marketplaces.extend(parse_marketplace_settings(&text, &data_dir));
        }
    }
    // The official market is bundled with the CLI and may not be persisted in settings.
    marketplaces.push(PluginMarketplace {
        name: BUILTIN_MARKETPLACE.into(),
        source: None,
        location: None,
        removable: false,
    });
    marketplaces.sort_by(|left, right| left.name.cmp(&right.name));
    marketplaces.dedup_by(|left, right| left.name == right.name);
    Ok(marketplaces)
}

fn manifest_path(marketplace: &PluginMarketplace, data_dir: &Path) -> PathBuf {
    let root = marketplace
        .location
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            data_dir
                .join("plugins")
                .join("marketplaces")
                .join(&marketplace.name)
        });
    if root.is_file() {
        return root;
    }
    [
        root.join(".codebuddy-plugin").join("marketplace.json"),
        root.join("marketplace.json"),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .unwrap_or_else(|| root.join(".codebuddy-plugin").join("marketplace.json"))
}

fn source_display(source: &Value) -> Option<String> {
    if let Some(source) = source.as_str() {
        return Some(source.to_string());
    }
    let kind = str_field(source, "source");
    match kind.as_deref() {
        Some("github") => {
            str_field(source, "repo").map(|repo| format!("https://github.com/{repo}"))
        }
        Some("url") => str_field(source, "url"),
        Some("directory" | "local") => str_field(source, "path"),
        _ => str_field(source, "repo")
            .or_else(|| str_field(source, "url"))
            .or_else(|| str_field(source, "path")),
    }
}

fn parse_catalog(value: &Value, marketplace: &str) -> Vec<PluginEntry> {
    let Some(items) = value.get("plugins").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            if !is_name_segment(&name) {
                return None;
            }
            let source = item.get("source");
            let repo = source.and_then(source_display);
            let keywords = tags_field(item, "keywords", &[]);
            Some(PluginEntry {
                id: format!("{name}@{marketplace}"),
                name: name.clone(),
                marketplace: marketplace.to_string(),
                display_name: str_field(item, "displayName"),
                version: str_field(item, "version"),
                description: str_field(item, "description"),
                category: str_field(item, "category"),
                installed: false,
                enabled: false,
                manageable: true,
                removable: true,
                installable: source.is_some(),
                installed_id: Some(name),
                updated_at: None,
                author: author_field(item, "author"),
                downloads: u64_field(item, "downloads"),
                stars: u64_field(item, "stars"),
                homepage: str_field(item, "homepage").and_then(|url| clean_http_url(&url)),
                repository_url: repo.and_then(|url| clean_http_url(&url)),
                license: str_field(item, "license"),
                tags: keywords,
                ..Default::default()
            })
        })
        .collect()
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    let data_dir = crate::codebuddy_config::data_dir();
    let marketplaces = list_marketplaces()?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut failures = Vec::new();
    for marketplace in marketplaces {
        let path = manifest_path(&marketplace, &data_dir);
        let Some(value) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| json5_value(&text))
        else {
            if marketplace.name != BUILTIN_MARKETPLACE {
                failures.push(format!(
                    "{}: marketplace manifest is unavailable",
                    marketplace.name
                ));
            }
            continue;
        };
        for entry in parse_catalog(&value, &marketplace.name) {
            if seen.insert(entry.id.clone()) {
                entries.push(entry);
            }
        }
    }
    if entries.is_empty() && !failures.is_empty() {
        return Err(failures.join("\n"));
    }
    Ok(entries)
}

pub(super) fn add_marketplace(source: &str) -> Result<PluginActionOutcome, String> {
    let source = validate_marketplace_source(source)?;
    run_action(
        PluginApp::CodeBuddy,
        &["plugin", "marketplace", "add", &source],
        NETWORK_TIMEOUT,
    )
}

pub(super) fn remove_marketplace(name: &str) -> Result<PluginActionOutcome, String> {
    validate_marketplace_name(name)?;
    if name == BUILTIN_MARKETPLACE {
        return Err("The built-in CodeBuddy marketplace cannot be removed".into());
    }
    run_action(
        PluginApp::CodeBuddy,
        &["plugin", "marketplace", "remove", name],
        TOGGLE_TIMEOUT,
    )
}

pub(super) fn refresh_marketplaces() -> Result<PluginActionOutcome, String> {
    let marketplaces = list_marketplaces()?;
    let mut changed = false;
    let mut failures = Vec::new();
    for marketplace in marketplaces.iter().filter(|market| market.removable) {
        match run_action(
            PluginApp::CodeBuddy,
            &["plugin", "marketplace", "update", &marketplace.name],
            NETWORK_TIMEOUT,
        ) {
            Ok(_) => changed = true,
            Err(error) => failures.push(format!("{}: {error}", marketplace.name)),
        }
    }
    if failures.is_empty() {
        Ok(PluginActionOutcome {
            changed,
            ..Default::default()
        })
    } else {
        Err(failures.join("\n"))
    }
}

pub(super) fn update_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    let output = run_cli(
        PluginApp::CodeBuddy,
        &["plugin", "update", id],
        NETWORK_TIMEOUT,
    )?;
    if !output.success {
        return Err(failure_detail(&output));
    }
    let text = output.stdout.to_ascii_lowercase();
    Ok(PluginActionOutcome {
        changed: !(text.contains("already up to date")
            || text.contains("already up-to-date")
            || text.contains("no updates")),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let text = match name {
            "plugin-list.json" => {
                include_str!("fixtures/codebuddy-2.191.9/plugin-list.json")
            }
            "marketplace.json" => {
                include_str!("fixtures/codebuddy-2.191.9/marketplace.json")
            }
            _ => unreachable!(),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn documented_cli_and_marketplace_fixtures_keep_plugin_metadata() {
        let installed = parse_installed(&fixture("plugin-list.json"));
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, "review-helper@team-tools");
        assert!(installed[0].enabled && installed[0].manageable && installed[0].removable);
        let catalog = parse_catalog(&fixture("marketplace.json"), "team-tools");
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].id, "review-helper@team-tools");
        assert_eq!(catalog[0].version.as_deref(), Some("1.0.0"));
    }

    #[test]
    fn installed_list_parses_documented_plugin_fields() {
        let listing = serde_json::json!({
            "plugins": [{
                "name": "code-review",
                "marketplace": "team-tools",
                "version": "1.2.0",
                "enabled": true,
                "scope": "user",
                "installPath": "/home/user/.codebuddy/plugins/cache/team-tools/code-review/1.2.0"
            }]
        });
        let entries = parse_installed(&listing);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "code-review@team-tools");
        assert!(entries[0].enabled && entries[0].manageable && entries[0].removable);
        assert_eq!(entries[0].scope.as_deref(), Some("user"));
    }

    #[test]
    fn enabled_plugins_settings_override_cli_enabled_state() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("settings.json"),
            r#"{
                // JSONC is accepted by CodeBuddy settings
                "enabledPlugins": {
                    "review-helper@team-tools": false,
                    "other-plugin": true
                }
            }"#,
        )
        .unwrap();
        let mut entries = parse_installed(&serde_json::json!([
            {"name": "review-helper", "marketplace": "team-tools", "enabled": true},
            {"name": "other-plugin", "enabled": false}
        ]));
        apply_enabled_plugins_from_settings(&mut entries, root.path());
        assert!(!entries[0].enabled);
        assert!(entries[1].enabled);
    }

    #[test]
    fn settings_marketplaces_support_jsonc_and_source_objects() {
        let root = Path::new("/home/example/.codebuddy");
        let markets = parse_marketplace_settings(
            r#"{
                // user marketplace
                "extraKnownMarketplaces": {
                    "my-tools": { "source": { "source": "github", "repo": "acme/tools" } },
                    "codebuddy-plugins-official": { "source": { "source": "github", "repo": "tencent/official" } },
                },
            }"#,
            root,
        );
        assert_eq!(markets.len(), 2);
        let builtin = markets
            .iter()
            .find(|market| market.name == BUILTIN_MARKETPLACE)
            .unwrap();
        assert!(!builtin.removable);
        let custom = markets
            .iter()
            .find(|market| market.name == "my-tools")
            .unwrap();
        assert_eq!(
            custom.source.as_deref(),
            Some("https://github.com/acme/tools")
        );
        assert_eq!(
            custom
                .location
                .as_deref()
                .map(|path| path.replace('\\', "/")),
            Some("/home/example/.codebuddy/plugins/marketplaces/my-tools".to_string())
        );
    }

    #[test]
    fn catalog_manifest_entries_are_qualified_and_keep_metadata() {
        let manifest = serde_json::json!({
            "name": "team-tools",
            "plugins": [{
                "name": "code-review",
                "source": { "source": "github", "repo": "acme/review" },
                "description": "Review code",
                "version": "1.0.0",
                "keywords": ["review", "quality"]
            }]
        });
        let entries = parse_catalog(&manifest, "team-tools");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "code-review@team-tools");
        assert!(entries[0].installable);
        assert_eq!(
            entries[0].repository_url.as_deref(),
            Some("https://github.com/acme/review")
        );
        assert_eq!(entries[0].tags, ["review", "quality"]);
    }
}
