use super::cli::{failure_detail, parse_json_payload, CliOutput};
use super::manifest::{read_manifest, resolve_cli_path};
use super::{
    split_id, str_field, PluginActionOutcome, PluginEntry, PluginListing, PluginMarketplace,
};
use crate::app_config::AppType;
use crate::database::Database;
use crate::live::engine::LiveFile;
use crate::live::patch::toml::TomlPatch;
use crate::live::patch::KeyPath;
use crate::mode::operation::{AppWrite, FileChange};
use crate::mode::state::{op, PendingTarget};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// `codex plugin marketplace add --json`：加过的再加一次 `alreadyAdded` 为 true。
pub(super) fn codex_marketplace_add_outcome(value: &Value) -> PluginActionOutcome {
    PluginActionOutcome {
        changed: value.get("alreadyAdded").and_then(Value::as_bool) != Some(true),
        message: str_field(value, "marketplaceName"),
        ..Default::default()
    }
}

pub(super) fn codex_action_result(out: &CliOutput) -> Result<Value, String> {
    if !out.success {
        return Err(failure_detail(out));
    }
    Ok(parse_json_payload(&out.stdout).unwrap_or(Value::Null))
}

// ───────────────────────────── Codex ─────────────────────────────

pub(super) fn parse_codex_entry(item: &Value, wsl_root: Option<&Path>) -> Option<PluginEntry> {
    let id = str_field(item, "pluginId")?;
    let (name, market) = split_id(&id);
    let source_path = item
        .get("source")
        .filter(|s| s.get("source").and_then(Value::as_str) == Some("local"))
        .and_then(|s| str_field(s, "path"));
    let manifest = source_path
        .as_deref()
        .and_then(|p| resolve_cli_path(p, wsl_root))
        .map(|p| read_manifest(&p, ".codex-plugin"))
        .unwrap_or_default();
    Some(PluginEntry {
        name: str_field(item, "name").unwrap_or(name),
        marketplace: str_field(item, "marketplaceName").unwrap_or(market),
        display_name: manifest.display_name,
        version: str_field(item, "version"),
        description: manifest.description,
        category: manifest.category,
        installed: item
            .get("installed")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        enabled: item
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        manageable: true,
        removable: true,
        installable: str_field(item, "installPolicy").as_deref() != Some("NOT_AVAILABLE"),
        installed_id: None,
        catalog_id: None,
        install_path: None,
        updated_at: None,
        scope: None,
        author: manifest.author,
        downloads: None,
        stars: None,
        homepage: manifest.homepage,
        repository_url: manifest.repository_url,
        license: manifest.license,
        tags: manifest.tags,
        id,
    })
}

pub(super) fn parse_codex_listing(value: &Value, wsl_root: Option<&Path>) -> PluginListing {
    let collect = |key: &str| -> Vec<PluginEntry> {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_codex_entry(item, wsl_root))
                    .collect()
            })
            .unwrap_or_default()
    };
    let installed = collect("installed");
    let mut available = collect("available");
    available.retain(|a| !a.installed && !installed.iter().any(|i| i.id == a.id));
    PluginListing {
        installed,
        available,
    }
}

pub(super) fn codex_configured_marketplaces(config_text: &str) -> toml_edit::DocumentMut {
    config_text.parse().unwrap_or_default()
}

pub(super) fn codex_marketplace_needs_upgrade(
    config_text: &str,
    name: &str,
) -> Result<bool, String> {
    let doc = config_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("Failed to parse config.toml: {e}"))?;
    Ok(doc
        .get("marketplaces")
        .and_then(|markets| markets.get(name))
        .and_then(|market| market.get("source_type"))
        .and_then(toml_edit::Item::as_str)
        == Some("git"))
}

pub(super) fn parse_codex_marketplaces(value: &Value, config_text: &str) -> Vec<PluginMarketplace> {
    let doc = codex_configured_marketplaces(config_text);
    let configured = doc.get("marketplaces").and_then(|m| m.as_table_like());
    value
        .get("marketplaces")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = str_field(item, "name")?;
                    let entry = configured.and_then(|t| t.get(&name));
                    let source = entry
                        .and_then(|e| e.get("source"))
                        .and_then(|s| s.as_str())
                        .map(|s| s.trim_start_matches(r"\\?\").to_string());
                    Some(PluginMarketplace {
                        removable: entry.is_some(),
                        source,
                        location: str_field(item, "root"),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `config.toml` 里 `[plugins."<id>"] enabled` 的值；没写或解析不了时为 `None`。
pub(super) fn codex_plugin_enabled_in_text(text: &str, id: &str) -> Option<bool> {
    let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    doc.get("plugins")?.get(id)?.get("enabled")?.as_bool()
}

/// 设置 `config.toml` 里 `[plugins."<id>"] enabled` 的补丁，其余内容原样保留。
pub(super) fn codex_plugin_enabled_patch(id: &str, enabled: bool) -> TomlPatch {
    TomlPatch {
        set: vec![(
            KeyPath::new(&["plugins", id, "enabled"]),
            toml_edit::value(enabled),
        )],
        ..TomlPatch::default()
    }
}

// ───────────────────────────── 对外接口 ─────────────────────────────

/// 记录每个 Codex 插件最近一次经 Agent Party 切换开关的序号和目标值。
/// 更新停用的 Codex 插件期间如果中途改过开关，装完按最新的意愿收尾，不再误把它停用回去。
static CODEX_TOGGLE_STATE: OnceLock<Mutex<HashMap<String, (u64, bool)>>> = OnceLock::new();

pub(super) fn codex_toggle_state() -> &'static Mutex<HashMap<String, (u64, bool)>> {
    CODEX_TOGGLE_STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn codex_toggle_epoch(id: &str) -> u64 {
    codex_toggle_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .map_or(0, |&(epoch, _)| epoch)
}

pub(super) fn record_codex_toggle(id: &str, enabled: bool) {
    let mut map = codex_toggle_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let next = map.get(id).map_or(1, |&(epoch, _)| epoch + 1);
    map.insert(id.to_string(), (next, enabled));
}

/// 按更新前后的开关记录决定 `codex plugin add` 结束后是否需要写回 `enabled = false`。
pub(super) fn should_restore_codex_disabled(
    was_disabled: bool,
    epoch_before: u64,
    current_toggle: Option<(u64, bool)>,
) -> bool {
    match current_toggle {
        Some((epoch, enabled)) if epoch != epoch_before => !enabled,
        _ => was_disabled,
    }
}

/// 改 `config.toml` 里这个插件的开关；返回文件是否有变化。
///
/// 插件管理里只有这一步是 Agent Party 自己写文件，和切换供应商写 `config.toml` 走同一条路：
/// 拿 Codex 的写锁、先补完上一次没做完的写入，经写入引擎按 0600 发布（文件里有第三方
/// Key）；发布前重读比对，CLI 或用户恰好改过就以新内容为底重算。
pub(super) fn write_codex_plugin_enabled(
    db: &Database,
    id: &str,
    enabled: bool,
) -> Result<bool, String> {
    let write = AppWrite::begin(db, AppType::Codex.as_str()).map_err(|e| e.to_string())?;
    let report = write
        .run(
            op::APPLY,
            &[FileChange {
                file: LiveFile::private(crate::codex_config::get_codex_config_path()),
                patch: &codex_plugin_enabled_patch(id, enabled),
            }],
            PendingTarget::default(),
        )
        .map_err(|e| e.to_string())?;
    record_codex_toggle(id, enabled);
    Ok(!report.changed.is_empty())
}

/// `codex plugin add` 结束后按需写回 `enabled = false`；在 Codex 写锁内复查期间是否被切换过。
pub(super) fn restore_codex_plugin_disabled_if_needed(
    db: &Database,
    id: &str,
    was_disabled: bool,
    epoch_before: u64,
) -> Result<(), String> {
    if !was_disabled && codex_toggle_epoch(id) == epoch_before {
        return Ok(());
    }
    let write = AppWrite::begin(db, AppType::Codex.as_str()).map_err(|e| e.to_string())?;
    let current = codex_toggle_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .copied();
    if !should_restore_codex_disabled(was_disabled, epoch_before, current) {
        return Ok(());
    }
    write
        .run(
            op::APPLY,
            &[FileChange {
                file: LiveFile::private(crate::codex_config::get_codex_config_path()),
                patch: &codex_plugin_enabled_patch(id, false),
            }],
            PendingTarget::default(),
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}
