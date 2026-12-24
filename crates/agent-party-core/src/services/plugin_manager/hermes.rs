//! Hermes Agent（`hermes`，`NousResearch/hermes-agent`）：
//! `hermes plugins list --json`、`hermes plugins search --json`、
//! `hermes plugins install|remove|enable|disable|update`。
//!
//! - 已安装列表含随程序自带的插件（`source == "bundled"`），它们只能开关，不能卸载或更新；
//!   `status` 为 `"enabled"` / `"disabled"` / `"not enabled"`。
//! - 发现目录取自 Hermes 官方审核的 SHA-pinned 目录（`hermes plugins search --json`），
//!   按 `tier`（`official` / `verified` / `community`）标示来源。
//! - 安装传 `--enable`（前端已先弹确认框）；不代传 `--yes-deps`，需要安装额外 Python 依赖
//!   或覆盖内置工具权限的插件由 CLI 返回说明，提示用户在终端中确认。
//! - 环境变量 `HERMES_HOME` 对齐 `hermes_config::get_hermes_dir()`。

use std::collections::HashSet;

use serde_json::Value;

use super::cli::strip_ansi;
use super::{
    author_field, clean_http_url, failure_detail, is_name_segment, parse_json_payload, run_action,
    run_cli, run_json, str_field, tags_field, u64_field, PluginActionOutcome, PluginApp,
    PluginEntry, LIST_TIMEOUT, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};

/// Hermes 插件名：目录/配置名（`spotify`、`my-plugin`），或内置平台名（`platforms/photon`）。
pub(super) fn validate_plugin_id(id: &str) -> Result<(), String> {
    let ok = match id.split_once('/') {
        Some((dir, name)) => !name.contains('/') && is_name_segment(dir) && is_name_segment(name),
        None => is_name_segment(id),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

fn marketplace_from_source(source: Option<&str>) -> String {
    let Some(source) = source else {
        return String::new();
    };
    if let Some(rest) = source.strip_prefix("catalog:") {
        let tier = rest.split('@').next().unwrap_or(rest).trim();
        if !tier.is_empty() {
            return tier.to_string();
        }
    }
    String::new()
}

/// 解析 `hermes plugins list --json`：`[{name, status, version, description, source, removed?}]`。
pub(super) fn parse_installed(value: &Value) -> Vec<PluginEntry> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            let status = str_field(item, "status").unwrap_or_default();
            let source = str_field(item, "source");
            let is_bundled = source.as_deref() == Some("bundled");
            let version = str_field(item, "version").filter(|v| v != "unknown" && v != "-");
            Some(PluginEntry {
                id: name.clone(),
                name,
                marketplace: marketplace_from_source(source.as_deref()),
                display_name: None,
                version,
                description: str_field(item, "description"),
                category: None,
                installed: true,
                enabled: status.eq_ignore_ascii_case("enabled"),
                scope: None,
                manageable: true,
                removable: !is_bundled,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                author: author_field(item, "author"),
                ..Default::default()
            })
        })
        .collect()
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let out = run_cli(PluginApp::Hermes, &["plugins", "list", "--json"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    if let Some(value) = parse_json_payload(&out.stdout) {
        return Ok(parse_installed(&value));
    }
    // Hermes 在没有任何已装插件时，某些版本直接打印 "No plugins installed." 而非 `[]`。
    let plain = strip_ansi(&out.stdout).to_ascii_lowercase();
    if plain.trim().is_empty() || plain.contains("no plugins installed") {
        return Ok(Vec::new());
    }
    Err("Unexpected CLI output (expected JSON)".to_string())
}

/// 解析 `hermes plugins search --json`：`{query, results: [PluginCatalogEntry...]}` 或数组。
pub(super) fn parse_catalog(value: &Value) -> Vec<PluginEntry> {
    let items = value
        .get("results")
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name").filter(|n| validate_plugin_id(n).is_ok())?;
            if !seen.insert(name.clone()) {
                return None;
            }
            let display_name = str_field(item, "title").filter(|title| title != &name);
            let version = str_field(item, "version").or_else(|| {
                str_field(item, "sha").map(|sha| sha.chars().take(8).collect::<String>())
            });
            let tier = str_field(item, "tier").unwrap_or_else(|| "community".to_string());
            let repository_url = str_field(item, "repo_url")
                .or_else(|| str_field(item, "repository"))
                .or_else(|| str_field(item, "url"))
                .and_then(|u| clean_http_url(&u));
            let tags = {
                let t = tags_field(item, "tags", &[]);
                if !t.is_empty() {
                    t
                } else {
                    tags_field(item, "keywords", &[])
                }
            };
            Some(PluginEntry {
                id: name.clone(),
                name,
                marketplace: tier,
                display_name,
                version,
                description: str_field(item, "description"),
                category: str_field(item, "category"),
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: None,
                updated_at: str_field(item, "updated_at").or_else(|| str_field(item, "updatedAt")),
                author: author_field(item, "author"),
                downloads: u64_field(item, "downloads").or_else(|| u64_field(item, "installs")),
                stars: u64_field(item, "stars"),
                homepage: str_field(item, "homepage").and_then(|u| clean_http_url(&u)),
                repository_url,
                license: str_field(item, "license"),
                tags,
            })
        })
        .collect()
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    run_json(
        PluginApp::Hermes,
        &["plugins", "search", "--json"],
        LIST_TIMEOUT,
    )
    .map(|value| parse_catalog(&value))
}

pub(super) fn install_plugin(name: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(
        PluginApp::Hermes,
        &["plugins", "install", name, "--enable"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    let lower = strip_ansi(&out.stdout).to_ascii_lowercase();
    let needs_configuration =
        lower.contains("installed disabled") || lower.contains("not enabled");
    Ok(PluginActionOutcome {
        changed: true,
        needs_configuration,
        ..Default::default()
    })
}

pub(super) fn uninstall_plugin(name: &str) -> Result<PluginActionOutcome, String> {
    run_action(PluginApp::Hermes, &["plugins", "remove", name], TOGGLE_TIMEOUT)
}

pub(super) fn set_plugin_enabled(name: &str, enabled: bool) -> Result<PluginActionOutcome, String> {
    let verb = if enabled { "enable" } else { "disable" };
    run_action(PluginApp::Hermes, &["plugins", verb, name], TOGGLE_TIMEOUT)
}

pub(super) fn update_changed(stdout: &str) -> bool {
    let lower = strip_ansi(stdout).to_ascii_lowercase();
    !(lower.contains("already up to date")
        || lower.contains("already up-to-date")
        || lower.contains("up to date")
        || lower.contains("no update")
        || lower.contains("is pinned"))
}

pub(super) fn update_plugin(name: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(
        PluginApp::Hermes,
        &["plugins", "update", name],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    Ok(PluginActionOutcome {
        changed: update_changed(&out.stdout),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn installed_marks_bundled_non_removable_and_parses_catalog_tier() {
        let value = json!([
            {
                "name": "platforms/photon",
                "status": "enabled",
                "version": "1.0.0",
                "description": "Bundled platform",
                "source": "bundled"
            },
            {
                "name": "spotify",
                "status": "not enabled",
                "version": "1.4.0",
                "description": "Spotify control",
                "source": "catalog:official@abcdef12"
            },
            {
                "name": "custom-tool",
                "status": "disabled",
                "version": "unknown",
                "description": "User plugin",
                "source": "user"
            }
        ]);
        let entries = parse_installed(&value);
        assert_eq!(entries.len(), 3);
        assert!(entries[0].enabled && !entries[0].removable && entries[0].manageable);
        assert!(!entries[1].enabled && entries[1].removable);
        assert_eq!(entries[1].marketplace, "official");
        assert!(!entries[2].enabled && entries[2].removable);
        assert_eq!(entries[2].version, None);
    }

    #[test]
    fn catalog_parses_results_and_falls_back_to_short_sha() {
        let value = json!({
            "query": "",
            "results": [
                {
                    "name": "spotify",
                    "title": "Spotify",
                    "version": "1.4.0",
                    "sha": "0123456789abcdef0123456789abcdef01234567",
                    "description": "Play and search Spotify",
                    "tier": "official",
                    "category": "desktop"
                },
                {
                    "name": "git-helper",
                    "title": "",
                    "version": "",
                    "sha": "fedcba9876543210fedcba9876543210fedcba98",
                    "description": "Git workflow helper",
                    "tier": "community",
                    "category": "tools"
                }
            ]
        });
        let entries = parse_catalog(&value);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].display_name.as_deref(), Some("Spotify"));
        assert_eq!(entries[0].version.as_deref(), Some("1.4.0"));
        assert_eq!(entries[0].marketplace, "official");
        assert_eq!(entries[1].display_name, None);
        assert_eq!(entries[1].version.as_deref(), Some("fedcba98"));
        assert_eq!(entries[1].marketplace, "community");
    }

    #[test]
    fn validates_single_and_platform_plugin_ids() {
        assert!(validate_plugin_id("spotify").is_ok());
        assert!(validate_plugin_id("platforms/photon").is_ok());
        for bad in ["", "-x", "a/b/c", "../etc", "a b", "a@b"] {
            assert!(validate_plugin_id(bad).is_err(), "{bad}");
        }
    }
}
