//! Gemini CLI（`gemini`）：`gemini extensions list -o json`、
//! `gemini extensions install|uninstall|enable|disable|update`。
//!
//! - Gemini CLI 把扩展（Extensions）存放在 `~/.gemini/extensions/<name>`，启停状态由
//!   `gemini extensions enable|disable <name> --scope user` 维护。
//! - 官方没有自定义多市场增删命令，但公开维护了画廊目录 `https://geminicli.com/extensions.json`
//!   （即 Gemini CLI 内置 `ExtensionRegistryClient` 拉取的地址）。目录条目以 GitHub 仓库 URL
//!   作为安装参数（`id`），装好后以 `extensionName` 出现在已安装列表里（`installed_id`）。
//! - 安装传 `--consent --skip-settings`（前端先弹确认框让用户同意风险）；更新时若扩展新增
//!   了权限/钩子等能力，非交互下会因需要二次同意而失败，转成 `NEEDS_TERMINAL_CONFIRM`。

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::manifest::{resolve_cli_path, wsl_root_for_app};
use super::{
    clean_http_url, failure_detail, is_name_segment, run_action, run_cli, run_json, str_field,
    u64_field, PluginActionOutcome, PluginApp, PluginEntry, LIST_TIMEOUT, MAX_SOURCE_LEN,
    NEEDS_TERMINAL_CONFIRM, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};

const OFFICIAL_CATALOG_URL: &str = "https://geminicli.com/extensions.json";
const CATALOG_TIMEOUT: Duration = Duration::from_secs(30);

/// 已安装扩展的操作 id：扩展名。
pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    if is_name_segment(id) {
        Ok(())
    } else {
        Err(format!("Invalid extension name: {id}"))
    }
}

/// 安装参数：公开画廊给出的 HTTPS 仓库 URL（拒绝控制字符、参数注入和非法字符）。
pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed != id
        || trimmed.is_empty()
        || trimmed.len() > MAX_SOURCE_LEN
        || trimmed.starts_with('-')
        || !trimmed.starts_with("https://")
        || !crate::tool_runtime::process::is_safe_tool_command_arg(trimmed)
    {
        return Err(format!("Invalid extension source: {id}"));
    }
    Ok(())
}

/// 从 `<extension_dir>/gemini-extension.json` 补读描述（`list -o json` 序列化的是
/// `GeminiCLIExtension`，不一定含 `description`）。
fn read_extension_description(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("gemini-extension.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    str_field(&value, "description")
}

/// 解析 `gemini extensions list -o json`：`GeminiCLIExtension[]`。
pub(super) fn parse_installed(value: &Value, wsl_root: Option<&Path>) -> Vec<PluginEntry> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            let install_path = str_field(item, "path");
            let description = str_field(item, "description").or_else(|| {
                install_path
                    .as_deref()
                    .and_then(|p| resolve_cli_path(p, wsl_root))
                    .and_then(|p| read_extension_description(&p))
            });
            Some(PluginEntry {
                id: name.clone(),
                name,
                marketplace: String::new(),
                display_name: None,
                version: str_field(item, "version"),
                description,
                category: None,
                installed: true,
                enabled: item
                    .get("isActive")
                    .and_then(Value::as_bool)
                    .or_else(|| item.get("enabled").and_then(Value::as_bool))
                    .unwrap_or(true),
                scope: None,
                manageable: true,
                removable: true,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path,
                updated_at: None,
                ..Default::default()
            })
        })
        .collect()
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let value = run_json(
        PluginApp::Gemini,
        &["extensions", "list", "-o", "json"],
        LIST_TIMEOUT,
    )?;
    let wsl_root = wsl_root_for_app(PluginApp::Gemini);
    Ok(parse_installed(&value, wsl_root.as_deref()))
}

fn extension_category(item: &Value) -> Option<String> {
    let mut tags = Vec::new();
    for (key, label) in [
        ("hasMCP", "MCP"),
        ("hasSkills", "Skills"),
        ("hasHooks", "Hooks"),
        ("hasCustomCommands", "Commands"),
        ("hasContext", "Context"),
    ] {
        if item.get(key).and_then(Value::as_bool) == Some(true) {
            tags.push(label);
        }
    }
    (!tags.is_empty()).then(|| tags.join(" · "))
}

/// 解析 `https://geminicli.com/extensions.json`（`RegistryExtension[]`）。
pub(super) fn parse_catalog(value: &Value) -> Vec<PluginEntry> {
    let items = value
        .as_array()
        .or_else(|| value.get("extensions").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    let mut seen_urls = HashSet::new();
    let mut seen_names = HashSet::new();
    items
        .iter()
        .filter_map(|item| {
            let url = str_field(item, "url")?;
            validate_install_id(&url).ok()?;
            let name = str_field(item, "extensionName").filter(|n| is_name_segment(n))?;
            if !seen_urls.insert(url.clone()) || !seen_names.insert(name.clone()) {
                return None;
            }
            let is_google = item
                .get("isGoogleOwned")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let marketplace = if is_google { "google" } else { "gallery" };
            let description =
                str_field(item, "extensionDescription").or_else(|| str_field(item, "repoDescription"));
            let author = str_field(item, "fullName")
                .and_then(|full| full.split_once('/').map(|(owner, _)| owner.to_string()))
                .filter(|owner| !owner.is_empty());
            let license = str_field(item, "licenseKey")
                .filter(|l| !l.eq_ignore_ascii_case("other") && !l.eq_ignore_ascii_case("none"))
                .map(|l| l.to_ascii_uppercase());
            let repository_url = clean_http_url(&url);
            Some(PluginEntry {
                id: url,
                installed_id: Some(name.clone()),
                name,
                marketplace: marketplace.to_string(),
                display_name: None,
                version: str_field(item, "extensionVersion"),
                description,
                category: extension_category(item),
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                installable: true,
                catalog_id: None,
                install_path: None,
                updated_at: str_field(item, "lastUpdated"),
                author,
                downloads: u64_field(item, "downloads"),
                stars: u64_field(item, "stars"),
                homepage: None,
                repository_url,
                license,
                tags: Vec::new(),
            })
        })
        .collect()
}

async fn fetch_catalog() -> Result<Vec<PluginEntry>, String> {
    let client = crate::proxy::http_client::get_for_url(OFFICIAL_CATALOG_URL);
    let response = client
        .get(OFFICIAL_CATALOG_URL)
        .timeout(CATALOG_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Gemini extensions gallery: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Failed to fetch Gemini extensions gallery: {e}"))?;
    let value: Value = response
        .json()
        .await
        .map_err(|e| format!("Unexpected Gemini extensions gallery response: {e}"))?;
    Ok(parse_catalog(&value))
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    crate::runtime::block_on(fetch_catalog())
}

pub(super) fn install_plugin(source: &str) -> Result<PluginActionOutcome, String> {
    run_action(
        PluginApp::Gemini,
        &[
            "extensions",
            "install",
            source,
            "--consent",
            "--skip-settings",
        ],
        NETWORK_TIMEOUT,
    )
}

pub(super) fn uninstall_plugin(name: &str) -> Result<PluginActionOutcome, String> {
    run_action(
        PluginApp::Gemini,
        &["extensions", "uninstall", name],
        TOGGLE_TIMEOUT,
    )
}

pub(super) fn set_plugin_enabled(name: &str, enabled: bool) -> Result<PluginActionOutcome, String> {
    let verb = if enabled { "enable" } else { "disable" };
    run_action(
        PluginApp::Gemini,
        &["extensions", verb, name, "--scope", "user"],
        TOGGLE_TIMEOUT,
    )
}

fn needs_consent_detail(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("consent")
        || lower.contains("not trusted")
        || lower.contains("cancelled")
        || lower.contains("aborted")
}

pub(super) fn update_plugin(name: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(
        PluginApp::Gemini,
        &["extensions", "update", name],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        let detail = failure_detail(&out);
        if needs_consent_detail(&detail) {
            return Err(NEEDS_TERMINAL_CONFIRM.to_string());
        }
        return Err(detail);
    }
    let lower_stdout = out.stdout.to_ascii_lowercase();
    let lower_stderr = out.stderr.to_ascii_lowercase();
    // `gemini extensions update` 在 catch 分支只打 error 日志，进程可能仍 exit 0。
    if !lower_stdout.contains("successfully updated")
        && !lower_stdout.contains("already up to date")
        && (lower_stderr.contains("not found")
            || lower_stderr.contains("failed")
            || lower_stderr.contains("error")
            || needs_consent_detail(&out.stderr)
            || needs_consent_detail(&out.stdout))
    {
        let detail = failure_detail(&out);
        if needs_consent_detail(&detail) {
            return Err(NEEDS_TERMINAL_CONFIRM.to_string());
        }
        return Err(detail);
    }
    Ok(PluginActionOutcome {
        changed: !lower_stdout.contains("already up to date"),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn installed_reads_is_active_and_manifest_description() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("gemini-extension.json"),
            r#"{"name":"workspace","version":"1.2.0","description":"Google Workspace tools"}"#,
        )
        .unwrap();
        let value = json!([
            {
                "name": "workspace",
                "version": "1.2.0",
                "isActive": true,
                "path": dir.path().to_string_lossy()
            },
            {
                "name": "disabled-ext",
                "version": "0.1.0",
                "isActive": false,
                "path": "/nonexistent"
            }
        ]);
        let entries = parse_installed(&value, None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "workspace");
        assert!(entries[0].enabled);
        assert_eq!(
            entries[0].description.as_deref(),
            Some("Google Workspace tools")
        );
        assert!(!entries[1].enabled);
    }

    #[test]
    fn catalog_maps_github_url_and_installed_name() {
        let value = json!([
            {
                "id": "1",
                "rank": 1,
                "url": "https://github.com/gemini-cli-extensions/workspace",
                "fullName": "gemini-cli-extensions/workspace",
                "extensionName": "workspace",
                "extensionVersion": "1.0.0",
                "extensionDescription": "Workspace integration",
                "hasMCP": true,
                "hasSkills": true,
                "isGoogleOwned": true,
                "lastUpdated": "2026-10-01T00:00:00Z"
            },
            {
                "id": "2",
                "rank": 2,
                "url": "https://github.com/user/bad;rm",
                "extensionName": "bad",
                "isGoogleOwned": false
            }
        ]);
        let entries = parse_catalog(&value);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].id,
            "https://github.com/gemini-cli-extensions/workspace"
        );
        assert_eq!(entries[0].installed_id.as_deref(), Some("workspace"));
        assert_eq!(entries[0].marketplace, "google");
        assert_eq!(entries[0].category.as_deref(), Some("MCP · Skills"));
    }

    #[test]
    fn validates_install_urls_and_extension_names() {
        assert!(validate_install_id("https://github.com/owner/repo").is_ok());
        assert!(validate_install_id("http://insecure.example.com/repo").is_err());
        assert!(validate_install_id("--consent").is_err());
        assert!(validate_install_id("https://github.com/a/b;rm").is_err());
        assert!(validate_installed_id("workspace-tools").is_ok());
        assert!(validate_installed_id("a/b").is_err());
    }
}
