//! OpenCode（`opencode`，`anomalyco/opencode`）：
//! `opencode plugin list`、`opencode plugin add|remove|update <spec>`，以及通过
//! `opencode.json(c)` 的 `plugins` 数组（`"-<id>"` 否定项）控制启停。
//!
//! - OpenCode 没有官方插件市场或中央目录（前端隐藏「发现」和「市场」页，不做残缺的第三方爬取），
//!   只提供已安装插件的完整生命周期管理（列表、启停、更新、卸载；后端也完整支持 `add`）。
//! - `opencode plugin list` 输出对齐表格 `ID  VERSION  SOURCE`，且只列出当前已启用的插件；
//!   因此已安装列表结合 `opencode plugin list`（运行期真实版本与 id）和全局 `opencode.json(c)`
//!   的 `plugins` 数组（包含被 `"-<id>"` 停用的配置项），保证停用后条目不消失且可再启用。
//! - 启停通过 `opencode_config::edit_opencode_config` 原位编辑 JSONC（保留注释与格式）。

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use super::cli::strip_ansi;
use super::{
    failure_detail, run_action, run_cli, PluginActionOutcome, PluginApp, PluginEntry, LIST_TIMEOUT,
    MAX_SOURCE_LEN, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};

/// 记录运行期观测到的 `spec -> runtime_id`，用于在插件被 `"-<runtime_id>"` 停用后
/// （此时 `opencode plugin list` 不再返回它）仍能识别并重新启用。
fn runtime_id_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remember_runtime_id(spec: &str, runtime_id: &str) {
    if runtime_id.is_empty() || runtime_id == "-" {
        return;
    }
    if let Ok(mut map) = runtime_id_cache().lock() {
        map.insert(spec.to_string(), runtime_id.to_string());
    }
}

fn cached_runtime_id(spec: &str) -> Option<String> {
    runtime_id_cache()
        .lock()
        .ok()
        .and_then(|map| map.get(spec).cloned())
}

pub(super) fn validate_source(source: &str) -> Result<(), String> {
    if source.trim().is_empty()
        || source != source.trim()
        || source.len() > MAX_SOURCE_LEN
        || source.starts_with('-')
        || source.chars().any(char::is_control)
    {
        return Err(format!("Invalid plugin id: {source}"));
    }
    Ok(())
}

pub(super) fn can_pass_to_cli(source: &str) -> bool {
    !source.starts_with('-') && crate::tool_runtime::process::is_safe_tool_command_arg(source)
}

fn terminal_hint(command: &str, source: &str) -> String {
    format!("This plugin specifier can't be passed safely from Agent Party. Run `opencode plugin {command} {source}` in a terminal instead.")
}

/// 从配置项中提取包名（去掉 npm 版本/tag 后缀）：`@scope/pkg@1.2.0` -> `@scope/pkg`。
fn package_name_of(spec: &str) -> String {
    let trimmed = spec.trim();
    if trimmed.starts_with("github:")
        || trimmed.starts_with("git+")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file:")
        || trimmed.starts_with('.')
        || trimmed.starts_with('/')
    {
        let without_ref = trimmed.split('#').next().unwrap_or(trimmed);
        let tail = without_ref
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(without_ref)
            .trim_end_matches(".git");
        return if tail.is_empty() {
            trimmed.to_string()
        } else {
            tail.to_string()
        };
    }
    let version_at = if let Some(rest) = trimmed.strip_prefix('@') {
        rest.find('@').map(|i| i + 1)
    } else {
        trimmed.find('@')
    };
    version_at
        .map_or(trimmed, |i| &trimmed[..i])
        .to_string()
}

/// 若配置项是固定 npm 版本（如 `pkg@1.2.0`），提取版本号作为停用时的兜底显示。
fn pinned_version_of(spec: &str) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.contains("://")
        || trimmed.starts_with("github:")
        || trimmed.starts_with('.')
        || trimmed.starts_with('/')
    {
        return None;
    }
    let version_at = if let Some(rest) = trimmed.strip_prefix('@') {
        rest.find('@').map(|i| i + 1)
    } else {
        trimmed.find('@')
    }?;
    let ver = trimmed[version_at + 1..].trim();
    (!ver.is_empty()).then(|| ver.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ListedRow {
    id: String,
    version: Option<String>,
    source: String,
}

/// 解析 `opencode plugin list` 的输出：
///
/// ```text
/// ID                     VERSION  SOURCE
/// opencode-coding-quota  0.2.2    opencode-coding-quota
/// ```
fn parse_list_output(stdout: &str) -> Vec<ListedRow> {
    let text = strip_ansi(stdout);
    let mut rows = Vec::new();
    let mut header_seen = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("no plugins found") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if !header_seen {
            if cols.len() >= 3
                && cols[0].eq_ignore_ascii_case("id")
                && cols[1].eq_ignore_ascii_case("version")
                && cols[2].eq_ignore_ascii_case("source")
            {
                header_seen = true;
            }
            continue;
        }
        if cols.len() < 3 {
            continue;
        }
        let id = cols[0].to_string();
        let version = (cols[1] != "-").then(|| cols[1].to_string());
        // 第三列 SOURCE 可能含空格（例如本地路径），按前两列后的剩余部分提取
        let source = extract_third_column(trimmed).unwrap_or_else(|| cols[2..].join(" "));
        rows.push(ListedRow {
            id,
            version,
            source,
        });
    }
    rows
}

fn extract_third_column(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    for _ in 0..2 {
        let ws = rest.find(char::is_whitespace)?;
        rest = rest[ws..].trim_start();
    }
    (!rest.is_empty()).then(|| rest.to_string())
}

fn entry_spec(entry: &Value) -> Option<&str> {
    match entry {
        Value::String(s) => Some(s.as_str()),
        Value::Object(map) => map.get("package").and_then(Value::as_str),
        _ => None,
    }
}

fn is_control_or_builtin(spec: &str) -> bool {
    spec.starts_with('-')
        || spec == "*"
        || spec.ends_with(".*")
        || spec.starts_with("opencode.")
}

fn is_local_plugin_spec(spec: &str) -> bool {
    if spec.starts_with('.') || spec.starts_with('/') || spec.starts_with("file:") {
        return true;
    }
    let bytes = spec.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// 从 `opencode.json(c)` 的 `plugins` / `plugin` 数组提取（配置顺序的插件 spec 列表, 每个 id/spec 的最终启用态）。
fn parse_config_plugins(config: &Value) -> (Vec<String>, HashMap<String, bool>) {
    let mut specs = Vec::new();
    let mut seen_specs = HashSet::new();
    let mut disabled_state: HashMap<String, bool> = HashMap::new();

    for key in ["plugin", "plugins"] {
        let Some(items) = config.get(key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let Some(raw) = entry_spec(item).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if let Some(negated) = raw.strip_prefix('-') {
                let target = negated.trim();
                if !target.is_empty() {
                    disabled_state.insert(target.to_string(), false);
                }
                continue;
            }
            if is_control_or_builtin(raw) {
                continue;
            }
            if seen_specs.insert(raw.to_string()) {
                specs.push(raw.to_string());
            }
            disabled_state.insert(raw.to_string(), true);
            disabled_state.insert(package_name_of(raw), true);
        }
    }

    (specs, disabled_state)
}

fn is_disabled_in_map(
    disabled_state: &HashMap<String, bool>,
    spec: &str,
    runtime_id: Option<&str>,
) -> bool {
    let pkg = package_name_of(spec);
    if let Some(rid) = runtime_id {
        if disabled_state.get(rid) == Some(&false) {
            return true;
        }
    }
    disabled_state.get(spec) == Some(&false) || disabled_state.get(&pkg) == Some(&false)
}

fn merge_installed(listed: Vec<ListedRow>, config: &Value) -> Vec<PluginEntry> {
    let (configured_specs, enabled_map) = parse_config_plugins(config);
    let mut by_source: HashMap<String, ListedRow> = HashMap::new();
    for row in &listed {
        by_source.insert(row.source.clone(), row.clone());
    }

    let mut entries = Vec::new();
    let mut matched_sources = HashSet::new();

    for spec in configured_specs {
        let live = by_source.get(&spec);
        if let Some(row) = live {
            matched_sources.insert(row.source.clone());
            if row.id != "-" {
                remember_runtime_id(&spec, &row.id);
            }
        }
        let cached_rid = cached_runtime_id(&spec);
        let runtime_id = live
            .map(|r| r.id.as_str())
            .filter(|id| *id != "-")
            .or(cached_rid.as_deref());
        let enabled = !is_disabled_in_map(&enabled_map, &spec, runtime_id);
        let name = package_name_of(&spec);
        let display_name = runtime_id
            .filter(|id| *id != name && *id != spec)
            .map(str::to_string);
        let version = live
            .and_then(|r| r.version.clone())
            .or_else(|| pinned_version_of(&spec));
        let is_local = is_local_plugin_spec(&spec);
        entries.push(PluginEntry {
            id: spec.clone(),
            name,
            marketplace: String::new(),
            display_name,
            version,
            description: None,
            category: None,
            installed: true,
            enabled,
            scope: None,
            manageable: true,
            removable: !is_local,
            installable: true,
            installed_id: None,
            catalog_id: None,
            install_path: is_local.then_some(spec),
            updated_at: None,
            ..Default::default()
        });
    }

    // 补充仅通过 `.opencode/plugins/` 自动发现、或配置在 `cli.json` 里的已加载插件
    for row in listed {
        if matched_sources.contains(&row.source) {
            continue;
        }
        let id = if row.source.is_empty() {
            row.id.clone()
        } else {
            row.source.clone()
        };
        let is_local = row.version.as_deref() == Some("local");
        let name = if row.id != "-" {
            row.id.clone()
        } else {
            package_name_of(&id)
        };
        let enabled = !is_disabled_in_map(
            &enabled_map,
            &id,
            (row.id != "-").then_some(row.id.as_str()),
        );
        entries.push(PluginEntry {
            id: id.clone(),
            name,
            marketplace: String::new(),
            display_name: None,
            version: row.version,
            description: None,
            category: None,
            installed: true,
            enabled,
            scope: None,
            manageable: true,
            removable: !is_local,
            installable: true,
            installed_id: None,
            catalog_id: None,
            install_path: is_local.then_some(id),
            updated_at: None,
            ..Default::default()
        });
    }

    entries
}

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    let out = run_cli(PluginApp::Opencode, &["plugin", "list"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    let listed = parse_list_output(&out.stdout);
    let config = crate::opencode_config::read_opencode_config().unwrap_or(Value::Null);
    Ok(merge_installed(listed, &config))
}

fn disable_tokens_for(spec: &str, runtime_id: Option<&str>) -> Vec<String> {
    let mut tokens = Vec::new();
    let push_unique = |list: &mut Vec<String>, item: String| {
        if !item.is_empty() && !list.contains(&item) {
            list.push(item);
        }
    };
    if let Some(rid) = runtime_id.filter(|id| !id.is_empty() && *id != "-") {
        push_unique(&mut tokens, format!("-{rid}"));
    }
    push_unique(&mut tokens, format!("-{}", package_name_of(spec)));
    push_unique(&mut tokens, format!("-{spec}"));
    tokens
}

/// 原位编辑 `config["plugins"]`（若原配置仅使用单数 `config["plugin"]` 则沿用该键）里的否定项。
fn apply_enabled_in_config(
    config: &mut Value,
    spec: &str,
    runtime_id: Option<&str>,
    enabled: bool,
) {
    let tokens = disable_tokens_for(spec, runtime_id);
    let primary_disable = tokens[0].clone();
    let target_key = if config.get("plugins").is_some_and(Value::is_array) {
        "plugins"
    } else if config.get("plugin").is_some_and(Value::is_array) {
        "plugin"
    } else {
        if enabled {
            return;
        }
        config["plugins"] = Value::Array(Vec::new());
        "plugins"
    };

    // 启用时同时清理两个键里可能残留的否定项，避免跨键冲突
    if enabled {
        for key in ["plugin", "plugins"] {
            if let Some(arr) = config.get_mut(key).and_then(Value::as_array_mut) {
                arr.retain(|item| {
                    item.as_str()
                        .map(str::trim)
                        .is_none_or(|s| !tokens.iter().any(|t| t == s))
                });
            }
        }
        return;
    }

    let Some(arr) = config.get_mut(target_key).and_then(Value::as_array_mut) else {
        return;
    };

    // 先清除旧的匹配否定项，保持数组干净无重复
    arr.retain(|item| {
        item.as_str()
            .map(str::trim)
            .is_none_or(|s| !tokens.iter().any(|t| t == s))
    });

    arr.push(Value::String(primary_disable));
}

pub(super) fn set_plugin_enabled(spec: &str, enabled: bool) -> Result<PluginActionOutcome, String> {
    // 优先使用已缓存的运行期 ID；禁用时若未缓存则向 CLI 查一次（已启用插件会出现在 list 里）。
    let runtime_id = cached_runtime_id(spec).or_else(|| {
        if enabled {
            return None;
        }
        run_cli(PluginApp::Opencode, &["plugin", "list"], LIST_TIMEOUT)
            .ok()
            .filter(|out| out.success)
            .and_then(|out| {
                parse_list_output(&out.stdout)
                    .into_iter()
                    .find(|row| row.source == spec || row.id == spec)
                    .map(|row| row.id)
                    .filter(|id| id != "-")
            })
            .inspect(|rid| remember_runtime_id(spec, rid))
    });

    let changed = crate::opencode_config::edit_opencode_config(|config| {
        apply_enabled_in_config(config, spec, runtime_id.as_deref(), enabled);
    })
    .map_err(|e| e.to_string())?;

    Ok(PluginActionOutcome {
        changed,
        ..Default::default()
    })
}

pub(super) fn install_plugin(spec: &str) -> Result<PluginActionOutcome, String> {
    if !can_pass_to_cli(spec) {
        return Err(terminal_hint("add", spec));
    }
    run_action(PluginApp::Opencode, &["plugin", "add", spec], NETWORK_TIMEOUT)
}

pub(super) fn uninstall_plugin(spec: &str) -> Result<PluginActionOutcome, String> {
    if !can_pass_to_cli(spec) {
        return Err(terminal_hint("remove", spec));
    }
    let outcome = run_action(
        PluginApp::Opencode,
        &["plugin", "remove", spec],
        TOGGLE_TIMEOUT,
    )?;
    // 卸载后顺手清理 opencode.json(c) 里可能残留的 `"-<id>"` 禁用条目
    let cached_rid = cached_runtime_id(spec);
    let _ = crate::opencode_config::edit_opencode_config(|config| {
        apply_enabled_in_config(config, spec, cached_rid.as_deref(), true);
    });
    Ok(outcome)
}

pub(super) fn update_changed(stdout: &str) -> bool {
    let lower = strip_ansi(stdout).to_ascii_lowercase();
    !(lower.contains("no plugin updates available")
        || lower.contains("already up to date")
        || lower.contains("up to date"))
}

pub(super) fn update_plugin(spec: &str) -> Result<PluginActionOutcome, String> {
    if !can_pass_to_cli(spec) {
        return Err(terminal_hint("update", spec));
    }
    let out = run_cli(
        PluginApp::Opencode,
        &["plugin", "update", spec],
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
    fn parses_opencode_plugin_list_table() {
        let stdout = "ID                     VERSION  SOURCE\n\
                      opencode-coding-quota  0.2.2    opencode-coding-quota\n\
                      acme-reviewer          1.2.0    @acme/opencode-plugin@1.2.0\n\
                      local-helper           local    /home/me/.config/opencode/plugins/local-helper\n";
        let rows = parse_list_output(stdout);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "opencode-coding-quota");
        assert_eq!(rows[0].version.as_deref(), Some("0.2.2"));
        assert_eq!(rows[1].source, "@acme/opencode-plugin@1.2.0");
        assert_eq!(rows[2].version.as_deref(), Some("local"));
        assert!(parse_list_output("No plugins found\n").is_empty());
    }

    #[test]
    fn merges_live_and_disabled_configured_plugins() {
        let listed = vec![ListedRow {
            id: "acme".into(),
            version: Some("1.2.0".into()),
            source: "@acme/opencode-plugin@1.2.0".into(),
        }];
        let config = json!({
            "plugins": [
                "@acme/opencode-plugin@1.2.0",
                "opencode-disabled-pkg@0.5.0",
                "-opencode-disabled-pkg"
            ]
        });
        let entries = merge_installed(listed, &config);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "@acme/opencode-plugin@1.2.0");
        assert_eq!(entries[0].name, "@acme/opencode-plugin");
        assert_eq!(entries[0].display_name.as_deref(), Some("acme"));
        assert!(entries[0].enabled && entries[0].removable);

        assert_eq!(entries[1].id, "opencode-disabled-pkg@0.5.0");
        assert_eq!(entries[1].version.as_deref(), Some("0.5.0"));
        assert!(!entries[1].enabled && entries[1].removable);
    }

    #[test]
    fn toggle_adds_and_removes_negation_entry_cleanly() {
        let mut config = json!({
            "plugins": ["@acme/opencode-plugin@1.2.0"]
        });
        apply_enabled_in_config(&mut config, "@acme/opencode-plugin@1.2.0", Some("acme"), false);
        assert_eq!(
            config["plugins"],
            json!(["@acme/opencode-plugin@1.2.0", "-acme"])
        );

        apply_enabled_in_config(&mut config, "@acme/opencode-plugin@1.2.0", Some("acme"), true);
        assert_eq!(config["plugins"], json!(["@acme/opencode-plugin@1.2.0"]));
    }

    #[test]
    fn update_changed_detects_no_updates_message() {
        assert!(!update_changed("No plugin updates available\n"));
        assert!(update_changed("Updated Server plugin \"acme\"\n"));
    }
}
