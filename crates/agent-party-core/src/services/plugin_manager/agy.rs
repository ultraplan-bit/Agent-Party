//! Antigravity CLI（`agy`）：`agy plugin list --json` 和
//! `agy plugin install|uninstall|enable|disable`（实测 agy 1.5.14）。
//!
//! - 安装目录是 `~/.gemini/config/plugins/<dir>`，启用开关由 `agy` 写在
//!   `~/.gemini/config/config.json`（不手改它，避免与语言服务器或桌面端状态冲突）。
//! - 已安装列表按目录名识别（`name` 字段即目录名），`enable` / `disable` / `uninstall`
//!   都必须传目录名；传入 `name@marketplace` 时 `disable` 会报找不到、`uninstall` 会空转。
//! - CLI 没有 `--available` 列表命令，也没有自定义市场管理；官方（`antigravity-plugins-official`）
//!   和合作伙伴（`antigravity-plugins-partners`）两个目录托管在 `www.gstatic.com`，
//!   「发现」直接拉取这两份 `marketplace.json`（走 Agent Party 的全局代理），安装时传
//!   `<name>@<marketplace>`，并把 `installed_id` 设为 `<name>` 与已安装列表对齐。
//! - CLI 没有独立的 `plugin update` 命令，对市场来源先比对远端目录版本号，已是最新则直接返回，
//!   避免无意义的覆盖安装触发 Windows 目录占用报错；有新版本（或无法确认远端版本）时再执行
//!   `agy plugin install <name>@<marketplace>` 原地更新，同时保留 `config.json` 里的停用状态和其它键；
//!   本地/导入的插件没有远端市场，直接视为无需更新。
//! - `plugin list --json` 不带 `displayName` / `description` / `category`，从安装目录的
//!   `plugin.json`（支持 JSONC 注释与尾随逗号）补读。

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::{
    author_field, clean_http_url, failure_detail, is_name_segment, resolve_cli_path, run_cli,
    run_json, str_field, tags_field, validate_plugin_id, wsl_root_for_app, CliOutput,
    PluginActionOutcome, PluginApp, PluginEntry, LIST_TIMEOUT, NETWORK_TIMEOUT, PLUGIN_IN_USE,
    TOGGLE_TIMEOUT, UPDATE_NEEDS_REINSTALL,
};

const OFFICIAL_MARKETPLACE: &str = "antigravity-plugins-official";
const PARTNERS_MARKETPLACE: &str = "antigravity-plugins-partners";

const OFFICIAL_CATALOG_URL: &str = "https://www.gstatic.com/antigravity/plugins/marketplace.json";
const PARTNERS_CATALOG_URL: &str =
    "https://www.gstatic.com/antigravity/plugins-partners/marketplace.json";

const CATALOG_TIMEOUT: Duration = Duration::from_secs(30);

/// 插件清单可能放的位置：原生根目录、`.antigravity-plugin`、`.gemini-plugin`、`.claude-plugin`。
const MANIFEST_DIRS: [&str; 4] = [
    "",
    ".antigravity-plugin",
    ".gemini-plugin",
    ".claude-plugin",
];

/// 本地安装或从其它工具导入时 `agy plugin list --json` 填入的 `source`（不是市场名）。
const NON_MARKETPLACE_SOURCES: [&str; 3] = ["antigravity", "claude", "gemini"];

// ───────────────────────────── 参数校验 ─────────────────────────────

/// 旧版 Antigravity App 安装的市场插件可能落在纯数字（可带负号）的目录里，例如 `-1870732469773246571`。
fn is_legacy_numeric_dir(id: &str) -> bool {
    id.strip_prefix('-')
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

/// 安装参数必须是 `<name>@<marketplace>`：合作伙伴插件只传名字会默认去官方市场找而失败。
pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    validate_plugin_id(id)
}

/// 启停、卸载、更新参数是已安装目录名（拒绝 `name@marketplace` 和 `-flag`）。
pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    if is_name_segment(id) || is_legacy_numeric_dir(id) {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

// ───────────────────────────── 插件清单（JSONC） ─────────────────────────────

#[derive(Default)]
struct AgyManifest {
    name: Option<String>,
    display_name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    category: Option<String>,
    author: Option<String>,
    homepage: Option<String>,
    repository_url: Option<String>,
    license: Option<String>,
}

fn read_manifest_file(path: &Path) -> Option<AgyManifest> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    // Antigravity 的 plugin.json 允许 JSONC 注释与尾随逗号；常规 JSON 走快路径，失败时退回 json5。
    let value = serde_json::from_str::<Value>(text)
        .or_else(|_| json5::from_str::<Value>(text))
        .ok()?;
    let interface = value.get("interface").cloned().unwrap_or(Value::Null);
    let repository_url = value
        .get("repository")
        .and_then(|r| r.as_str().or_else(|| r.get("url").and_then(Value::as_str)))
        .and_then(clean_http_url);
    Some(AgyManifest {
        name: str_field(&value, "name"),
        display_name: str_field(&value, "displayName")
            .or_else(|| str_field(&interface, "displayName")),
        version: str_field(&value, "version"),
        description: str_field(&value, "description")
            .or_else(|| str_field(&interface, "shortDescription")),
        category: str_field(&value, "category").or_else(|| str_field(&interface, "category")),
        author: author_field(&value, "author"),
        homepage: str_field(&value, "homepage").and_then(|u| clean_http_url(&u)),
        repository_url,
        license: str_field(&value, "license"),
    })
}

fn read_manifest(dir: &Path) -> AgyManifest {
    MANIFEST_DIRS
        .iter()
        .find_map(|manifest_dir| read_manifest_file(&dir.join(manifest_dir).join("plugin.json")))
        .unwrap_or_default()
}

/// 内置插件位于 `/builtin/plugins/`（只能开关，不能卸载）。
fn is_builtin_path(path: Option<&str>) -> bool {
    path.is_some_and(|p| {
        p.replace('\\', "/")
            .to_ascii_lowercase()
            .contains("/builtin/plugins/")
    })
}

fn marketplace_from_source(source: Option<String>) -> String {
    source
        .filter(|s| !NON_MARKETPLACE_SOURCES.contains(&s.as_str()))
        .unwrap_or_default()
}

// ───────────────────────────── 已安装 ─────────────────────────────

/// `agy plugin list --json`：`[{name, enabled, version, source?, path?, skills?, …}]`
pub(super) fn parse_installed(value: &Value, wsl_root: Option<&Path>) -> Vec<PluginEntry> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = str_field(item, "name")?;
                    let install_path = str_field(item, "path");
                    let manifest = install_path
                        .as_deref()
                        .and_then(|p| resolve_cli_path(p, wsl_root))
                        .map(|p| read_manifest(&p))
                        .unwrap_or_default();
                    let marketplace = marketplace_from_source(str_field(item, "source"));
                    let display_name = manifest
                        .display_name
                        .or_else(|| manifest.name.clone())
                        .filter(|label| label != &id);
                    // 目录名和清单名不同时（例如旧版数字目录 `-1870…`），用清单名与目录条目的 installed_id 对齐。
                    let catalog_id = manifest.name.filter(|manifest_name| {
                        manifest_name != &id && is_name_segment(manifest_name)
                    });
                    let removable = !is_builtin_path(install_path.as_deref());
                    Some(PluginEntry {
                        name: id.clone(),
                        marketplace,
                        display_name,
                        version: str_field(item, "version").or(manifest.version),
                        description: str_field(item, "description").or(manifest.description),
                        category: str_field(item, "category").or(manifest.category),
                        installed: true,
                        enabled: item
                            .get("enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        scope: None,
                        manageable: true,
                        removable,
                        installable: true,
                        installed_id: None,
                        catalog_id,
                        install_path,
                        updated_at: None,
                        author: manifest.author,
                        downloads: None,
                        stars: None,
                        homepage: manifest.homepage,
                        repository_url: manifest.repository_url,
                        license: manifest.license,
                        tags: Vec::new(),
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let value = run_json(PluginApp::Agy, &["plugin", "list", "--json"], LIST_TIMEOUT)?;
    let wsl_root = wsl_root_for_app(PluginApp::Agy);
    Ok(parse_installed(&value, wsl_root.as_deref()))
}

// ───────────────────────────── 目录 ─────────────────────────────

/// 解析单份 `marketplace.json`：`{name, description, plugins: [{name, displayName, version, description, category, …}]}`
pub(super) fn parse_catalog_document(value: &Value, default_marketplace: &str) -> Vec<PluginEntry> {
    let marketplace = str_field(value, "name")
        .filter(|m| is_name_segment(m))
        .unwrap_or_else(|| default_marketplace.to_string());
    value
        .get("plugins")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = str_field(item, "name").filter(|n| is_name_segment(n))?;
                    let id = format!("{name}@{marketplace}");
                    let display_name = str_field(item, "displayName").filter(|d| d != &name);
                    let repository_url = item
                        .get("repository")
                        .and_then(|r| r.as_str().or_else(|| r.get("url").and_then(Value::as_str)))
                        .and_then(clean_http_url);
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
                        marketplace: marketplace.clone(),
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
                        updated_at: None,
                        author: author_field(item, "author"),
                        downloads: None,
                        stars: None,
                        homepage: str_field(item, "homepage").and_then(|u| clean_http_url(&u)),
                        repository_url,
                        license: str_field(item, "license"),
                        tags,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn fetch_marketplace(
    url: &str,
    default_marketplace: &str,
) -> Result<Vec<PluginEntry>, String> {
    let client = crate::proxy::http_client::get_for_url(url);
    let response = client
        .get(url)
        .timeout(CATALOG_TIMEOUT)
        .send()
        .await
        .map_err(|e| {
            format!("Failed to fetch Antigravity marketplace ({default_marketplace}): {e}")
        })?
        .error_for_status()
        .map_err(|e| {
            format!("Failed to fetch Antigravity marketplace ({default_marketplace}): {e}")
        })?;
    let value: Value = response.json().await.map_err(|e| {
        format!("Unexpected Antigravity marketplace response ({default_marketplace}): {e}")
    })?;
    Ok(parse_catalog_document(&value, default_marketplace))
}

fn dedup_entries(entries: impl IntoIterator<Item = PluginEntry>) -> Vec<PluginEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in entries {
        if seen.insert(entry.id.clone()) {
            out.push(entry);
        }
    }
    out
}

/// 合并官方与合作伙伴目录：两者都成功则合并去重；单边失败但另一边有有效条目时降级返回可用部分并记告警；
/// 两者都失败（或成功侧为空）时返回错误，让前端展示重试入口。
fn merge_catalog_results(
    official: Result<Vec<PluginEntry>, String>,
    partners: Result<Vec<PluginEntry>, String>,
) -> Result<Vec<PluginEntry>, String> {
    match (official, partners) {
        (Ok(official), Ok(partners)) => Ok(dedup_entries(official.into_iter().chain(partners))),
        (Ok(official), Err(err)) if !official.is_empty() => {
            log::warn!("Antigravity partners catalog unavailable, showing official only: {err}");
            Ok(dedup_entries(official))
        }
        (Ok(_), Err(err)) => Err(err),
        (Err(err), Ok(partners)) if !partners.is_empty() => {
            log::warn!("Antigravity official catalog unavailable, showing partners only: {err}");
            Ok(dedup_entries(partners))
        }
        (Err(err), Ok(_)) => Err(err),
        (Err(official_err), Err(partners_err)) => Err(format!("{official_err}\n{partners_err}")),
    }
}

async fn fetch_catalog() -> Result<Vec<PluginEntry>, String> {
    let (official, partners) = tokio::join!(
        fetch_marketplace(OFFICIAL_CATALOG_URL, OFFICIAL_MARKETPLACE),
        fetch_marketplace(PARTNERS_CATALOG_URL, PARTNERS_MARKETPLACE),
    );
    merge_catalog_results(official, partners)
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    crate::runtime::block_on(fetch_catalog())
}

// ───────────────────────────── 安装与更新 ─────────────────────────────

/// `agy` 在 Windows 上替换或移除插件目录时，若目录正被其它 Antigravity 进程（`agy` 会话、
/// Antigravity Hub、remote-control 守护进程）占用，会输出 `plugin is in use by another process`。
pub(super) fn is_plugin_in_use_error(detail: &str) -> bool {
    detail
        .to_ascii_lowercase()
        .contains("plugin is in use by another process")
}

pub(super) fn map_cli_error(out: &CliOutput) -> String {
    let detail = failure_detail(out);
    if is_plugin_in_use_error(&detail) {
        PLUGIN_IN_USE.to_string()
    } else {
        detail
    }
}

/// 声明了必填 MCP 变量的插件（如 `arize-skills`）安装后会保持停用，CLI 在首行打印
/// `"It is disabled until its MCP servers are configured: open /plugin …"`。
pub(super) fn install_needs_configuration(stdout: &str) -> bool {
    stdout
        .lines()
        .next()
        .is_some_and(|first_line| first_line.to_ascii_lowercase().contains("disabled until"))
}

pub(super) fn install_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(PluginApp::Agy, &["plugin", "install", id], NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(map_cli_error(&out));
    }
    Ok(PluginActionOutcome {
        changed: true,
        needs_configuration: install_needs_configuration(&out.stdout),
        ..Default::default()
    })
}

pub(super) fn uninstall_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    let out = run_cli(PluginApp::Agy, &["plugin", "uninstall", id], TOGGLE_TIMEOUT)?;
    if !out.success {
        return Err(map_cli_error(&out));
    }
    Ok(PluginActionOutcome {
        changed: true,
        ..Default::default()
    })
}

/// 市场来源的插件用 `<name>@<marketplace>` 重装即更新；本地 / 导入插件和旧版数字目录不走这条路。
fn update_target(entry: &PluginEntry) -> Option<String> {
    if !is_name_segment(&entry.id)
        || entry.marketplace.is_empty()
        || !is_name_segment(&entry.marketplace)
    {
        return None;
    }
    Some(format!("{}@{}", entry.id, entry.marketplace))
}

fn catalog_url_for_marketplace(marketplace: &str) -> Option<&'static str> {
    match marketplace {
        OFFICIAL_MARKETPLACE => Some(OFFICIAL_CATALOG_URL),
        PARTNERS_MARKETPLACE => Some(PARTNERS_CATALOG_URL),
        _ => None,
    }
}

fn fetch_remote_version(marketplace: &str, name: &str) -> Option<String> {
    let url = catalog_url_for_marketplace(marketplace)?;
    match crate::runtime::block_on(fetch_marketplace(url, marketplace)) {
        Ok(entries) => entries
            .into_iter()
            .find(|entry| entry.name == name)
            .and_then(|entry| entry.version),
        Err(err) => {
            log::warn!(
                "Failed to check remote Antigravity plugin version for {name}@{marketplace}: {err}"
            );
            None
        }
    }
}

fn is_up_to_date(local: Option<&str>, remote: Option<&str>) -> bool {
    matches!((local, remote), (Some(a), Some(b)) if a == b)
}

/// 旧版 Antigravity App 从市场装进数字目录的插件：重装时 `agy` 按清单名建目录，
/// 不一定原地覆盖这个数字目录，可能另装一份，所以不代为更新，让用户卸载后重装。
fn needs_reinstall_to_update(entry: &PluginEntry) -> bool {
    is_legacy_numeric_dir(&entry.id) && !entry.marketplace.is_empty()
}

fn version_changed(before: Option<&str>, after: Option<&str>) -> bool {
    match (before, after) {
        (Some(a), Some(b)) => a != b,
        _ => true,
    }
}

fn update_plugin_with(
    id: &str,
    list_installed: impl Fn() -> Result<Vec<PluginEntry>, String>,
    remote_version: impl FnOnce(&str, &str) -> Option<String>,
    run_install: impl FnOnce(&str) -> Result<(), String>,
) -> Result<PluginActionOutcome, String> {
    let installed = list_installed()?;
    let entry = installed
        .into_iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("Plugin not found: {id}"))?;
    if needs_reinstall_to_update(&entry) {
        return Err(UPDATE_NEEDS_REINSTALL.to_string());
    }
    let Some(target) = update_target(&entry) else {
        // 本地 / 导入插件没有远端市场来源，无需更新。
        return Ok(PluginActionOutcome {
            changed: false,
            ..Default::default()
        });
    };
    let before_version = entry.version;
    if let Some(local) = before_version.as_deref() {
        let remote = remote_version(&entry.marketplace, &entry.id);
        if is_up_to_date(Some(local), remote.as_deref()) {
            return Ok(PluginActionOutcome {
                changed: false,
                ..Default::default()
            });
        }
    }
    run_install(&target)?;
    let after_version = list_installed()
        .ok()
        .and_then(|entries| entries.into_iter().find(|e| e.id == id))
        .and_then(|e| e.version);
    Ok(PluginActionOutcome {
        changed: version_changed(before_version.as_deref(), after_version.as_deref()),
        ..Default::default()
    })
}

pub(super) fn update_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    update_plugin_with(id, list_installed, fetch_remote_version, |target| {
        let out = run_cli(
            PluginApp::Agy,
            &["plugin", "install", target],
            NETWORK_TIMEOUT,
        )?;
        if !out.success {
            return Err(map_cli_error(&out));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
