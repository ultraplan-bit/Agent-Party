//! GitHub Copilot CLI（`copilot`）：`copilot plugin list --json`、
//! `copilot plugin install|uninstall|enable|disable|update` 以及
//! `copilot plugin marketplace list|add|remove|browse|update`。
//!
//! - 目录条目按 `name@marketplace` 安装（`copilot plugin install <name@marketplace>`），
//!   装好后已安装列表以插件 `name` 为标识（`enable` / `disable` / `uninstall` / `update`
//!   均接受插件名），目录条目通过 `installed_id: Some(name)` 与已安装条目对齐。
//! - 内置官方市场 `awesome-copilot` 随运行时分发，不可移除（`isDefault: true`）。
//! - 环境变量 `COPILOT_HOME` 指向配置目录，保证 CLI 与 Agent Party 读写同一份状态。

use std::collections::HashSet;

use serde_json::Value;

use super::{
    author_field, clean_http_url, failure_detail, is_name_segment, run_action, run_cli, run_json,
    str_field, tags_field, u64_field, validate_plugin_id, PluginActionOutcome, PluginApp,
    PluginEntry, PluginMarketplace, LIST_TIMEOUT, NETWORK_TIMEOUT,
};

const BUILTIN_MARKETPLACE: &str = "awesome-copilot";

/// 安装参数必须是 `name@marketplace`。
pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    validate_plugin_id(id)
}

/// 已安装插件操作参数是插件名（也接受 `name@marketplace`）。
pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    if is_name_segment(id) || validate_plugin_id(id).is_ok() {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

/// `copilot plugin list --json`：扁平数组 `[{name, marketplace?, version?, enabled, source, installedFrom?}]`，
/// 同时兼容旧版 `{plugins: [...]}` 包装。
pub(super) fn parse_installed(value: &Value) -> Vec<PluginEntry> {
    let items = value
        .as_array()
        .or_else(|| value.get("plugins").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            let marketplace = str_field(item, "marketplace").unwrap_or_default();
            let managed = item
                .get("managed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let source_path = str_field(item, "installedFrom")
                .or_else(|| str_field(item, "installPath"))
                .or_else(|| str_field(item, "path"));
            Some(PluginEntry {
                id: name.clone(),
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
                scope: managed.then(|| "managed".to_string()),
                manageable: !managed,
                removable: !managed,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: source_path,
                updated_at: str_field(item, "updatedAt").or_else(|| str_field(item, "installedAt")),
                author: author_field(item, "author"),
                homepage: str_field(item, "homepage").and_then(|u| clean_http_url(&u)),
                repository_url: str_field(item, "repository").and_then(|u| clean_http_url(&u)),
                license: str_field(item, "license"),
                ..Default::default()
            })
        })
        .collect()
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    run_json(
        PluginApp::Copilot,
        &["plugin", "list", "--json"],
        LIST_TIMEOUT,
    )
    .map(|value| parse_installed(&value))
}

/// `copilot plugin marketplace list --json`：数组或 `{marketplaces: [...]}`，
/// 每项含 `{name, source|repository|url, isDefault?}`。
pub(super) fn parse_marketplaces(value: &Value) -> Vec<PluginMarketplace> {
    let items = value
        .as_array()
        .or_else(|| value.get("marketplaces").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            let is_default = item
                .get("isDefault")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || name == BUILTIN_MARKETPLACE;
            let source = str_field(item, "source")
                .or_else(|| str_field(item, "repository"))
                .or_else(|| str_field(item, "url"))
                .or_else(|| str_field(item, "path"));
            Some(PluginMarketplace {
                name,
                source,
                location: str_field(item, "location").or_else(|| str_field(item, "installLocation")),
                removable: !is_default,
            })
        })
        .collect()
}

pub(super) fn list_marketplaces() -> Result<Vec<PluginMarketplace>, String> {
    run_json(
        PluginApp::Copilot,
        &["plugin", "marketplace", "list", "--json"],
        LIST_TIMEOUT,
    )
    .map(|value| parse_marketplaces(&value))
}

/// `copilot plugin marketplace browse <name> --json`：数组或 `{plugins: [...]}`。
pub(super) fn parse_browse(value: &Value, marketplace: &str) -> Vec<PluginEntry> {
    let items = value
        .as_array()
        .or_else(|| value.get("plugins").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name").filter(|n| is_name_segment(n))?;
            let id = format!("{name}@{marketplace}");
            let display_name = str_field(item, "displayName").filter(|d| d != &name);
            let tags = {
                let t = tags_field(item, "tags", &[]);
                if !t.is_empty() {
                    t
                } else {
                    tags_field(item, "keywords", &[])
                }
            };
            Some(PluginEntry {
                id,
                installed_id: Some(name.clone()),
                name,
                marketplace: marketplace.to_string(),
                display_name,
                version: str_field(item, "version"),
                description: str_field(item, "description"),
                category: str_field(item, "category"),
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                installable: true,
                catalog_id: None,
                install_path: None,
                updated_at: str_field(item, "updatedAt"),
                author: author_field(item, "author"),
                downloads: u64_field(item, "downloads").or_else(|| u64_field(item, "installs")),
                stars: u64_field(item, "stars"),
                homepage: str_field(item, "homepage").and_then(|u| clean_http_url(&u)),
                repository_url: str_field(item, "repository")
                    .or_else(|| str_field(item, "url"))
                    .and_then(|u| clean_http_url(&u)),
                license: str_field(item, "license"),
                tags,
            })
        })
        .collect()
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    let markets = list_marketplaces()?;
    if markets.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for market in &markets {
        match run_json(
            PluginApp::Copilot,
            &["plugin", "marketplace", "browse", &market.name, "--json"],
            LIST_TIMEOUT,
        ) {
            Ok(value) => {
                for entry in parse_browse(&value, &market.name) {
                    if seen.insert(entry.id.clone()) {
                        entries.push(entry);
                    }
                }
            }
            Err(err) => {
                log::warn!("Copilot marketplace browse '{}' failed: {err}", market.name);
                errors.push(format!("{}: {err}", market.name));
            }
        }
    }
    if entries.is_empty() && !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(entries)
}

pub(super) fn update_changed(stdout: &str) -> bool {
    let lower = stdout.to_ascii_lowercase();
    !(lower.contains("already up to date")
        || lower.contains("already up-to-date")
        || lower.contains("up to date")
        || lower.contains("no updates"))
}

pub(super) fn update_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(PluginApp::Copilot, &["plugin", "update", id], NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    Ok(PluginActionOutcome {
        changed: update_changed(&out.stdout),
        ..Default::default()
    })
}

pub(super) fn refresh_marketplaces() -> Result<PluginActionOutcome, String> {
    run_action(
        PluginApp::Copilot,
        &["plugin", "marketplace", "update"],
        NETWORK_TIMEOUT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn installed_parses_flat_array_and_legacy_wrapper() {
        let flat = json!([
            {
                "name": "database-data-management",
                "marketplace": "awesome-copilot",
                "version": "1.2.0",
                "enabled": true,
                "source": "awesome-copilot"
            },
            {
                "name": "corp-guard",
                "marketplace": "corp-tools",
                "enabled": true,
                "managed": true
            }
        ]);
        let entries = parse_installed(&flat);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "database-data-management");
        assert_eq!(entries[0].marketplace, "awesome-copilot");
        assert!(entries[0].enabled && entries[0].manageable && entries[0].removable);
        assert!(!entries[1].manageable && !entries[1].removable);
        assert_eq!(entries[1].scope.as_deref(), Some("managed"));

        let legacy = json!({
            "plugins": [{ "name": "local-helper", "enabled": false }]
        });
        let legacy_entries = parse_installed(&legacy);
        assert_eq!(legacy_entries.len(), 1);
        assert_eq!(legacy_entries[0].id, "local-helper");
        assert!(!legacy_entries[0].enabled);
    }

    #[test]
    fn marketplaces_mark_builtin_default_unremovable() {
        let payload = json!({
            "marketplaces": [
                {
                    "name": "awesome-copilot",
                    "source": "GitHub: github/awesome-copilot",
                    "isDefault": true
                },
                {
                    "name": "claude-code",
                    "source": "GitHub: anthropics/claude-code",
                    "isDefault": false
                }
            ]
        });
        let markets = parse_marketplaces(&payload);
        assert_eq!(markets.len(), 2);
        assert!(!markets[0].removable);
        assert_eq!(
            markets[0].source.as_deref(),
            Some("GitHub: github/awesome-copilot")
        );
        assert!(markets[1].removable);
    }

    #[test]
    fn browse_builds_qualified_install_ids_with_installed_id_alignment() {
        let payload = json!({
            "plugins": [
                {
                    "name": "frontend-design",
                    "description": "Design UI",
                    "version": "2.1.0",
                    "category": "ui"
                }
            ]
        });
        let entries = parse_browse(&payload, "awesome-copilot");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "frontend-design@awesome-copilot");
        assert_eq!(
            entries[0].installed_id.as_deref(),
            Some("frontend-design")
        );
        assert_eq!(entries[0].marketplace, "awesome-copilot");
        assert_eq!(entries[0].version.as_deref(), Some("2.1.0"));
    }

    #[test]
    fn update_changed_detects_up_to_date_messages() {
        assert!(!update_changed("Plugin 'foo' is already up to date.\n"));
        assert!(!update_changed("No updates available."));
        assert!(update_changed("Updated plugin 'foo' to 2.0.0\n"));
    }
}
