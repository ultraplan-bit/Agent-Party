//! Oh My Pi（`omp`，`can1357/oh-my-pi`）：
//! `omp plugin list --json`、`omp plugin install|uninstall|enable|disable|upgrade`、
//! `omp plugin marketplace list|add|remove|update` 与 `omp plugin discover [marketplace]`。
//!
//! - `omp plugin list --json` 返回 `{npm: InstalledPlugin[], marketplace: InstalledPluginSummary[]}`。
//!   市场插件带 `scope`（`user` / `project`），Agent Party 只管 `user` 范围；npm 插件都是全局的。
//! - `omp plugin marketplace list` 和 `omp plugin discover <market>` 在官方 CLI 中没有 `--json`，
//!   输出带 ANSI 颜色的文本，按行解析；逐市场调用 `discover <market>` 以准确拼出
//!   `name@marketplace`。
//! - 环境变量 `PI_CODING_AGENT_DIR` 对齐 `omp_config::get_omp_agent_dir()`。

use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

use super::cli::strip_ansi;
use super::manifest::{read_manifest_any, resolve_cli_path, wsl_root_for_app};
use super::{
    failure_detail, is_name_segment, is_package_name, parse_json_payload, run_action, run_cli,
    run_json, split_id, str_field, validate_plugin_id, PluginActionOutcome, PluginApp,
    PluginEntry, PluginMarketplace, LIST_TIMEOUT, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};

const OMP_MANIFEST_DIRS: [&str; 3] = [".omp-plugin", ".claude-plugin", ""];

/// 市场插件是 `name@marketplace`（不以 `@` 开头）；npm 插件是 `pkg` 或 `@scope/pkg`。
pub(super) fn is_marketplace_plugin_id(id: &str) -> bool {
    !id.starts_with('@') && validate_plugin_id(id).is_ok()
}

pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    if is_marketplace_plugin_id(id) || is_package_name(id) {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    validate_install_id(id)
}

/// 解析 `omp plugin list --json`：`{ npm: [...], marketplace: [...] }`。
pub(super) fn parse_installed(value: &Value, wsl_root: Option<&Path>) -> Vec<PluginEntry> {
    let mut result = Vec::new();

    if let Some(items) = value.get("marketplace").and_then(Value::as_array) {
        for item in items {
            let Some(id) = str_field(item, "id") else {
                continue;
            };
            let (name, marketplace) = split_id(&id);
            let scope = str_field(item, "scope");
            let entry = item
                .get("entries")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first());
            let install_path = entry.and_then(|e| str_field(e, "installPath"));
            let manifest = install_path
                .as_deref()
                .and_then(|p| resolve_cli_path(p, wsl_root))
                .map(|p| read_manifest_any(&p, &OMP_MANIFEST_DIRS))
                .unwrap_or_default();
            let enabled = entry
                .and_then(|e| e.get("enabled").and_then(Value::as_bool))
                .unwrap_or(true);
            let is_user = scope.as_deref().is_none_or(|s| s == "user");
            result.push(PluginEntry {
                id,
                name,
                marketplace,
                display_name: manifest.display_name,
                version: entry.and_then(|e| str_field(e, "version")),
                description: manifest.description,
                category: manifest.category,
                installed: true,
                enabled,
                scope,
                manageable: is_user,
                removable: is_user,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path,
                updated_at: entry.and_then(|e| {
                    str_field(e, "lastUpdated").or_else(|| str_field(e, "installedAt"))
                }),
                author: manifest.author,
                homepage: manifest.homepage,
                repository_url: manifest.repository_url,
                license: manifest.license,
                tags: manifest.tags,
                ..Default::default()
            });
        }
    }

    if let Some(items) = value.get("npm").and_then(Value::as_array) {
        for item in items {
            let Some(name) = str_field(item, "name") else {
                continue;
            };
            let manifest = item.get("manifest");
            let display_name = manifest
                .and_then(|m| str_field(m, "name"))
                .filter(|label| label != &name);
            let description = manifest.and_then(|m| str_field(m, "description"));
            result.push(PluginEntry {
                id: name.clone(),
                name,
                marketplace: String::new(),
                display_name,
                version: str_field(item, "version")
                    .or_else(|| manifest.and_then(|m| str_field(m, "version"))),
                description,
                category: None,
                installed: true,
                enabled: item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                scope: Some("user".to_string()),
                manageable: true,
                removable: true,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: str_field(item, "path"),
                updated_at: None,
                ..Default::default()
            });
        }
    }

    result
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let value = run_json(PluginApp::Omp, &["plugin", "list", "--json"], LIST_TIMEOUT)?;
    let wsl_root = wsl_root_for_app(PluginApp::Omp);
    Ok(parse_installed(&value, wsl_root.as_deref()))
}

/// 解析 `omp plugin marketplace list` 文本输出：
///
/// ```text
/// Configured Marketplaces:
///
///   claude-plugins-official anthropics/claude-plugins-official
/// ```
pub(super) fn parse_marketplaces_text(stdout: &str) -> Vec<PluginMarketplace> {
    let text = strip_ansi(stdout);
    let mut markets = Vec::new();
    for line in text.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            continue;
        }
        let indent = trimmed_end.len() - trimmed_end.trim_start().len();
        if indent == 0 {
            continue;
        }
        let content = trimmed_end.trim_start();
        let mut parts = content.splitn(2, char::is_whitespace);
        let Some(name) = parts.next().filter(|n| is_name_segment(n)) else {
            continue;
        };
        let source = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        markets.push(PluginMarketplace {
            name: name.to_string(),
            source,
            location: None,
            removable: true,
        });
    }
    markets
}

pub(super) fn list_marketplaces() -> Result<Vec<PluginMarketplace>, String> {
    let out = run_cli(
        PluginApp::Omp,
        &["plugin", "marketplace", "list"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    Ok(parse_marketplaces_text(&out.stdout))
}

/// 解析 `omp plugin discover <marketplace>` 文本输出：
///
/// ```text
/// Available Plugins (claude-plugins-official):
///
///   code-review@1.0.0
///     Automated code review
///   plain-plugin
/// ```
pub(super) fn parse_discover_text(stdout: &str, marketplace: &str) -> Vec<PluginEntry> {
    let text = strip_ansi(stdout);
    let mut entries: Vec<PluginEntry> = Vec::new();
    let mut header_seen = false;
    for line in text.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            continue;
        }
        let indent = trimmed_end.len() - trimmed_end.trim_start().len();
        let content = trimmed_end.trim_start();
        if indent == 0 {
            header_seen = content.starts_with("Available Plugins");
            continue;
        }
        if !header_seen {
            continue;
        }
        if indent >= 4 {
            if let Some(last) = entries.last_mut() {
                if last.description.is_none() {
                    last.description = Some(content.to_string());
                }
            }
        } else {
            let (raw_name, version) = match content.split_once('@') {
                Some((n, v)) if !v.trim().is_empty() => (n.trim(), Some(v.trim().to_string())),
                _ => (content.trim(), None),
            };
            if !is_name_segment(raw_name) {
                continue;
            }
            entries.push(PluginEntry {
                id: format!("{raw_name}@{marketplace}"),
                name: raw_name.to_string(),
                marketplace: marketplace.to_string(),
                display_name: None,
                version,
                description: None,
                category: None,
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                ..Default::default()
            });
        }
    }
    entries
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
        match run_cli(
            PluginApp::Omp,
            &["plugin", "discover", &market.name],
            LIST_TIMEOUT,
        ) {
            Ok(out) if out.success => {
                for entry in parse_discover_text(&out.stdout, &market.name) {
                    if seen.insert(entry.id.clone()) {
                        entries.push(entry);
                    }
                }
            }
            Ok(out) => {
                let err = failure_detail(&out);
                log::warn!("Oh My Pi discover '{}' failed: {err}", market.name);
                errors.push(format!("{}: {err}", market.name));
            }
            Err(err) => {
                log::warn!("Oh My Pi discover '{}' failed: {err}", market.name);
                errors.push(format!("{}: {err}", market.name));
            }
        }
    }
    if entries.is_empty() && !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(entries)
}

pub(super) fn install_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    if is_marketplace_plugin_id(id) {
        run_action(
            PluginApp::Omp,
            &["plugin", "install", id, "--scope", "user"],
            NETWORK_TIMEOUT,
        )
    } else {
        run_action(PluginApp::Omp, &["plugin", "install", id], NETWORK_TIMEOUT)
    }
}

pub(super) fn uninstall_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    if is_marketplace_plugin_id(id) {
        run_action(
            PluginApp::Omp,
            &["plugin", "uninstall", id, "--scope", "user"],
            TOGGLE_TIMEOUT,
        )
    } else {
        run_action(
            PluginApp::Omp,
            &["plugin", "uninstall", id],
            NETWORK_TIMEOUT,
        )
    }
}

pub(super) fn set_plugin_enabled(id: &str, enabled: bool) -> Result<PluginActionOutcome, String> {
    let verb = if enabled { "enable" } else { "disable" };
    if is_marketplace_plugin_id(id) {
        run_action(
            PluginApp::Omp,
            &["plugin", verb, id, "--scope", "user"],
            TOGGLE_TIMEOUT,
        )
    } else {
        run_action(PluginApp::Omp, &["plugin", verb, id], TOGGLE_TIMEOUT)
    }
}

pub(super) fn update_changed(stdout: &str) -> bool {
    if let Some(value) = parse_json_payload(stdout) {
        if let Some(changed) = value.get("changed").and_then(Value::as_bool) {
            return changed;
        }
    }
    let lower = strip_ansi(stdout).to_ascii_lowercase();
    !(lower.contains("is up to date") || lower.contains("up to date"))
}

pub(super) fn update_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    let args: Vec<&str> = if is_marketplace_plugin_id(id) {
        vec!["plugin", "upgrade", id, "--scope", "user"]
    } else {
        vec!["plugin", "upgrade", id, "--json"]
    };
    let out = run_cli(PluginApp::Omp, &args, NETWORK_TIMEOUT)?;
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
        PluginApp::Omp,
        &["plugin", "marketplace", "update"],
        NETWORK_TIMEOUT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn installed_parses_marketplace_and_npm_entries() {
        let value = json!({
            "npm": [
                {
                    "name": "@oh-my-pi/exa",
                    "version": "1.2.3",
                    "path": "/home/me/.omp/plugins/node_modules/@oh-my-pi/exa",
                    "manifest": {
                        "name": "Exa Search",
                        "version": "1.2.3",
                        "description": "Web search tool"
                    },
                    "enabled": false
                }
            ],
            "marketplace": [
                {
                    "id": "code-review@claude-plugins-official",
                    "scope": "user",
                    "entries": [
                        {
                            "scope": "user",
                            "installPath": "/nonexistent/code-review",
                            "version": "0.5.0",
                            "installedAt": "2026-10-01T00:00:00Z",
                            "lastUpdated": "2026-10-02T00:00:00Z",
                            "enabled": true
                        }
                    ]
                },
                {
                    "id": "proj-only@team",
                    "scope": "project",
                    "entries": [
                        {
                            "scope": "project",
                            "installPath": "/repo/.omp/plugins/proj-only",
                            "version": "0.1.0"
                        }
                    ]
                }
            ]
        });
        let entries = parse_installed(&value, None);
        assert_eq!(entries.len(), 3);

        let user_mkt = &entries[0];
        assert_eq!(user_mkt.id, "code-review@claude-plugins-official");
        assert_eq!(user_mkt.name, "code-review");
        assert_eq!(user_mkt.marketplace, "claude-plugins-official");
        assert!(user_mkt.enabled && user_mkt.manageable && user_mkt.removable);
        assert_eq!(user_mkt.updated_at.as_deref(), Some("2026-10-02T00:00:00Z"));

        let proj_mkt = &entries[1];
        assert_eq!(proj_mkt.scope.as_deref(), Some("project"));
        assert!(!proj_mkt.manageable && !proj_mkt.removable);

        let npm = &entries[2];
        assert_eq!(npm.id, "@oh-my-pi/exa");
        assert_eq!(npm.display_name.as_deref(), Some("Exa Search"));
        assert_eq!(npm.description.as_deref(), Some("Web search tool"));
        assert!(!npm.enabled && npm.manageable && npm.removable);
    }

    #[test]
    fn marketplaces_text_strips_ansi_and_reads_sources() {
        let stdout = "\u{1b}[1mConfigured Marketplaces:\u{1b}[0m\n\n  \u{1b}[36mclaude-plugins-official\u{1b}[0m \u{1b}[2manthropics/claude-plugins-official\u{1b}[0m\n  team-tools https://github.com/org/plugins.git\n";
        let markets = parse_marketplaces_text(stdout);
        assert_eq!(markets.len(), 2);
        assert_eq!(markets[0].name, "claude-plugins-official");
        assert_eq!(
            markets[0].source.as_deref(),
            Some("anthropics/claude-plugins-official")
        );
        assert_eq!(markets[1].name, "team-tools");
        assert_eq!(
            markets[1].source.as_deref(),
            Some("https://github.com/org/plugins.git")
        );
        assert!(parse_marketplaces_text("No marketplaces configured\n").is_empty());
    }

    #[test]
    fn discover_text_parses_versions_and_descriptions() {
        let stdout = "\u{1b}[1mAvailable Plugins (official):\u{1b}[0m\n\n  \u{1b}[36mcode-review\u{1b}[0m@1.0.0\n    \u{1b}[2mAutomated PR review\u{1b}[0m\n  simple-tool\n";
        let entries = parse_discover_text(stdout, "official");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "code-review@official");
        assert_eq!(entries[0].version.as_deref(), Some("1.0.0"));
        assert_eq!(
            entries[0].description.as_deref(),
            Some("Automated PR review")
        );
        assert_eq!(entries[1].id, "simple-tool@official");
        assert_eq!(entries[1].version, None);
    }

    #[test]
    fn update_changed_reads_json_or_text() {
        assert!(!update_changed(r#"{"upgraded":"@oh-my-pi/exa","changed":false}"#));
        assert!(update_changed(r#"{"upgraded":"@oh-my-pi/exa","changed":true}"#));
        assert!(!update_changed("All marketplace plugins are up to date.\n"));
        assert!(update_changed("Upgraded code-review@official (user) to 1.1.0\n"));
    }
}
