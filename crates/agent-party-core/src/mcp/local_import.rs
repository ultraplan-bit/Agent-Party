//! Local MCP discovery & import from arbitrary config files (`.mcp.json`,
//! `config.toml`, `config.yaml`, `opencode.json`, `.vscode/mcp.json`, etc.),
//! project/workspace directories, and common external local AI clients.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::app_config::{AppType, McpApps, McpServer};
use crate::error::AppError;
use crate::services::McpService;
use crate::store::AppState;

use super::validation::validate_server_spec;

/// Guard against accidentally reading huge files when scanning local configs.
const MAX_LOCAL_CONFIG_BYTES: u64 = 8 * 1024 * 1024;

/// A candidate MCP server discovered from a local config file or client.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScannedMcpServer {
    pub id: String,
    pub spec: Value,
    pub source_label: String,
    pub source_path: String,
    pub format: String,
    pub exists: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled_in_source: bool,
}

/// Result of scanning a file, project directory, or external local clients.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpScanResult {
    pub servers: Vec<ScannedMcpServer>,
    pub scanned_files: Vec<String>,
    pub warnings: Vec<String>,
}

/// One user-selected MCP server to import.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMcpImportItem {
    pub id: String,
    pub spec: Value,
    #[serde(default)]
    pub overwrite: bool,
}

/// Summary returned after importing selected local MCP entries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpLocalImportResult {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

/// Relative paths checked when scanning a project or custom folder for MCP configs.
const FOLDER_CANDIDATE_FILES: &[&str] = &[
    ".mcp.json",
    "mcp.json",
    "mcp-config.json",
    "mcp_config.json",
    "claude_desktop_config.json",
    ".claude/.mcp.json",
    ".claude/mcp.json",
    ".claude/settings.json",
    ".cursor/mcp.json",
    ".vscode/mcp.json",
    ".codex/config.toml",
    ".gemini/settings.json",
    ".grok/config.toml",
    "opencode.json",
    "opencode.jsonc",
    ".opencode/opencode.json",
    ".opencode/opencode.jsonc",
    ".windsurf/mcp.json",
    ".windsurf/mcp_config.json",
    ".roo/mcp.json",
    ".kilocode/mcp.json",
    ".zed/settings.json",
    ".mcp.yaml",
    ".mcp.yml",
    "mcp.yaml",
    "mcp.yml",
    "config.toml",
    "config.yaml",
    "config.yml",
];

fn read_bounded_text(path: &Path) -> Result<String, AppError> {
    let meta = fs::metadata(path).map_err(|e| AppError::io(path, e))?;
    if !meta.is_file() {
        return Err(AppError::InvalidInput(format!(
            "路径不是文件: {}",
            path.display()
        )));
    }
    if meta.len() > MAX_LOCAL_CONFIG_BYTES {
        return Err(AppError::Config(format!(
            "配置文件过大（超过 8 MiB）: {}",
            path.display()
        )));
    }
    fs::read_to_string(path).map_err(|e| AppError::io(path, e))
}

fn looks_like_server_spec(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    obj.get("command").is_some_and(|v| {
        v.is_string()
            || v.is_array()
            || v.as_object()
                .and_then(|o| o.get("path"))
                .and_then(Value::as_str)
                .is_some()
    }) || obj.get("url").and_then(Value::as_str).is_some()
        || obj.get("serverUrl").and_then(Value::as_str).is_some()
        || obj.get("server_url").and_then(Value::as_str).is_some()
}

fn string_map_from_value(value: &Value) -> Option<Map<String, Value>> {
    let obj = value.as_object()?;
    let mut out = Map::new();
    for (k, v) in obj {
        let s = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => String::new(),
            _ => continue,
        };
        out.insert(k.clone(), Value::String(s));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Normalize heterogeneous MCP server definitions (Claude `.mcp.json`, VS Code,
/// OpenCode `local`/`remote`, Codex TOML, Hermes YAML, Zed `context_servers`)
/// into Agent Party's unified server spec format.
///
/// Returns `(normalized_spec, disabled_in_source)`.
pub fn normalize_mcp_spec(raw: &Value) -> Result<(Value, bool), AppError> {
    let Some(obj) = raw.as_object() else {
        return Err(AppError::McpValidation(
            "MCP 服务器连接定义必须为 JSON 对象".into(),
        ));
    };

    let disabled_in_source = obj.get("disabled").and_then(Value::as_bool) == Some(true)
        || obj.get("enabled").and_then(Value::as_bool) == Some(false);

    let mut spec = Map::new();

    // 1. Handle Zed nested `command: { path, args, env }`
    if let Some(cmd_obj) = obj.get("command").and_then(Value::as_object) {
        if let Some(path) = cmd_obj.get("path").and_then(Value::as_str) {
            spec.insert("type".into(), json!("stdio"));
            spec.insert("command".into(), json!(path));
            if let Some(args) = cmd_obj.get("args").and_then(Value::as_array) {
                let arr: Vec<Value> = args
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| json!(s)))
                    .collect();
                if !arr.is_empty() {
                    spec.insert("args".into(), Value::Array(arr));
                }
            }
            if let Some(env) = cmd_obj.get("env").and_then(string_map_from_value) {
                spec.insert("env".into(), Value::Object(env));
            }
            validate_server_spec(&Value::Object(spec.clone()))?;
            return Ok((Value::Object(spec), disabled_in_source));
        }
    }

    // 2. Handle OpenCode `type: "local" | "remote"` or array `command: ["npx", ...]`
    let raw_type = obj
        .get("type")
        .or_else(|| obj.get("transport"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let is_opencode = matches!(raw_type, Some("local" | "remote"))
        || obj.get("command").is_some_and(Value::is_array);

    if is_opencode {
        if raw_type == Some("remote")
            || (obj.get("url").and_then(Value::as_str).is_some() && obj.get("command").is_none())
        {
            let url = obj
                .get("url")
                .or_else(|| obj.get("serverUrl"))
                .or_else(|| obj.get("server_url"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            spec.insert("type".into(), json!("http"));
            spec.insert("url".into(), json!(url));
            if let Some(headers) = obj
                .get("headers")
                .or_else(|| obj.get("http_headers"))
                .and_then(string_map_from_value)
            {
                spec.insert("headers".into(), Value::Object(headers));
            }
        } else {
            spec.insert("type".into(), json!("stdio"));
            if let Some(arr) = obj.get("command").and_then(Value::as_array) {
                let parts: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
                if let Some((cmd, rest)) = parts.split_first() {
                    spec.insert("command".into(), json!(cmd));
                    if !rest.is_empty() {
                        spec.insert(
                            "args".into(),
                            Value::Array(rest.iter().map(|s| json!(s)).collect()),
                        );
                    }
                }
            } else if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
                spec.insert("command".into(), json!(cmd));
            }
            if let Some(env) = obj
                .get("environment")
                .or_else(|| obj.get("env"))
                .and_then(string_map_from_value)
            {
                spec.insert("env".into(), Value::Object(env));
            }
        }
        let normalized = Value::Object(spec);
        validate_server_spec(&normalized)?;
        return Ok((normalized, disabled_in_source));
    }

    // 3. Standard JSON / TOML / YAML / VS Code specs
    let url_value = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .or_else(|| obj.get("server_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cmd_value = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let normalized_type = match raw_type {
        Some("streamable-http" | "streamableHttp" | "streamable_http" | "http") => "http",
        Some("sse") => "sse",
        Some("stdio") => {
            if cmd_value.is_none() && url_value.is_some() {
                "http"
            } else {
                "stdio"
            }
        }
        Some(other) => other,
        None => {
            if cmd_value.is_none() && url_value.is_some() {
                "http"
            } else {
                "stdio"
            }
        }
    };

    spec.insert("type".into(), json!(normalized_type));

    if normalized_type == "stdio" {
        if let Some(cmd) = cmd_value {
            spec.insert("command".into(), json!(cmd));
        }
        if let Some(args) = obj.get("args").and_then(Value::as_array) {
            let arr: Vec<Value> = args
                .iter()
                .filter_map(|v| match v {
                    Value::String(s) => Some(json!(s)),
                    Value::Number(n) => Some(json!(n.to_string())),
                    Value::Bool(b) => Some(json!(b.to_string())),
                    _ => None,
                })
                .collect();
            if !arr.is_empty() {
                spec.insert("args".into(), Value::Array(arr));
            }
        }
        if let Some(env) = obj
            .get("env")
            .or_else(|| obj.get("environment"))
            .and_then(string_map_from_value)
        {
            spec.insert("env".into(), Value::Object(env));
        }
        if let Some(cwd) = obj
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            spec.insert("cwd".into(), json!(cwd));
        }
    } else {
        if let Some(url) = url_value {
            spec.insert("url".into(), json!(url));
        }
        if let Some(headers) = obj
            .get("headers")
            .or_else(|| obj.get("http_headers"))
            .and_then(string_map_from_value)
        {
            spec.insert("headers".into(), Value::Object(headers));
        }
    }

    // Preserve extra non-wrapper fields (e.g., timeout, bearer_token_env_var) without
    // leaking status wrapper keys or already-mapped aliases.
    const HANDLED_KEYS: &[&str] = &[
        "type",
        "transport",
        "command",
        "args",
        "env",
        "environment",
        "cwd",
        "url",
        "serverUrl",
        "server_url",
        "headers",
        "http_headers",
        "enabled",
        "disabled",
    ];
    for (k, v) in obj {
        if !HANDLED_KEYS.contains(&k.as_str()) && !v.is_null() {
            spec.insert(k.clone(), v.clone());
        }
    }

    let normalized = Value::Object(spec);
    validate_server_spec(&normalized)?;
    Ok((normalized, disabled_in_source))
}

fn parse_document(path: &Path, text: &str) -> Result<(Value, &'static str), AppError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "toml" => {
            let table: toml::Value = toml::from_str(text)
                .map_err(|e| AppError::Config(format!("解析 TOML 失败 ({}): {e}", path.display())))?;
            let value = serde_json::to_value(table)
                .map_err(|e| AppError::Config(format!("转换 TOML 失败: {e}")))?;
            Ok((value, "codexToml"))
        }
        "yaml" | "yml" => {
            let value: Value = serde_yaml::from_str(text)
                .map_err(|e| AppError::Config(format!("解析 YAML 失败 ({}): {e}", path.display())))?;
            Ok((value, "yaml"))
        }
        "json" | "jsonc" | "json5" => {
            let value = serde_json::from_str::<Value>(text)
                .or_else(|_| json5::from_str::<Value>(text))
                .map_err(|e| AppError::Config(format!("解析 JSON 失败 ({}): {e}", path.display())))?;
            Ok((value, "json"))
        }
        _ => {
            if let Ok(v) = serde_json::from_str::<Value>(text).or_else(|_| json5::from_str::<Value>(text)) {
                return Ok((v, "json"));
            }
            if let Ok(table) = toml::from_str::<toml::Value>(text) {
                if let Ok(v) = serde_json::to_value(table) {
                    return Ok((v, "codexToml"));
                }
            }
            if let Ok(v) = serde_yaml::from_str::<Value>(text) {
                if v.is_object() {
                    return Ok((v, "yaml"));
                }
            }
            Err(AppError::Config(format!(
                "无法识别配置文件格式: {}",
                path.display()
            )))
        }
    }
}

fn fallback_id_from_path(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("mcp-server")
        .trim_start_matches('.')
        .trim();
    if stem.is_empty() || stem.eq_ignore_ascii_case("mcp") {
        "mcp-server".to_string()
    } else {
        stem.chars()
            .map(|c| if c.is_whitespace() { '-' } else { c })
            .collect()
    }
}

/// Parse one MCP config file and return `(servers, warnings)`.
/// Does NOT write anything to DB or disk.
pub fn parse_mcp_file(
    path: &Path,
    source_label: &str,
    existing_ids: &HashSet<String>,
) -> Result<(Vec<ScannedMcpServer>, Vec<String>), AppError> {
    let text = read_bounded_text(path)?;
    if text.trim().is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let (doc, parser_hint) = parse_document(path, &text)?;
    let Some(root) = doc.as_object() else {
        return Err(AppError::Config(format!(
            "配置文件顶层必须是对象: {}",
            path.display()
        )));
    };

    // Determine container map and format tag
    let extracted: Vec<(&Map<String, Value>, &str)> = {
        let mut containers = Vec::new();
        if let Some(m) = root.get("mcpServers").and_then(Value::as_object) {
            containers.push((m, "mcpServers"));
        }
        if let Some(m) = root.get("servers").and_then(Value::as_object) {
            containers.push((m, "vscode"));
        }
        if let Some(m) = root.get("mcp_servers").and_then(Value::as_object) {
            let fmt = if parser_hint == "codexToml" {
                "codexToml"
            } else if parser_hint == "yaml" {
                "yaml"
            } else {
                "codex"
            };
            containers.push((m, fmt));
        }
        if let Some(m) = root.get("context_servers").and_then(Value::as_object) {
            containers.push((m, "zed"));
        }
        if let Some(mcp_obj) = root.get("mcp").and_then(Value::as_object) {
            if let Some(nested) = mcp_obj.get("servers").and_then(Value::as_object) {
                let fmt = if parser_hint == "codexToml" {
                    "codexToml"
                } else {
                    "mcpServers"
                };
                containers.push((nested, fmt));
            } else if mcp_obj.values().any(looks_like_server_spec) {
                containers.push((mcp_obj, "opencode"));
            }
        }
        containers
    };

    // Continue-style array containers (`mcpServers: [...]` in YAML, or
    // `experimental.modelContextProtocolServers: [...]` in JSON).
    let extracted_arrays: Vec<(&[Value], &str)> = {
        let mut arrays = Vec::new();
        if let Some(arr) = root.get("mcpServers").and_then(Value::as_array) {
            arrays.push((arr.as_slice(), "continue"));
        }
        if let Some(arr) = root
            .get("experimental")
            .and_then(Value::as_object)
            .and_then(|exp| exp.get("modelContextProtocolServers"))
            .and_then(Value::as_array)
        {
            arrays.push((arr.as_slice(), "continue"));
        }
        arrays
    };

    let mut results = Vec::new();
    let mut warnings = Vec::new();
    let mut seen_in_file = HashSet::new();
    let source_path = path.display().to_string();

    if !extracted.is_empty() || !extracted_arrays.is_empty() {
        for (map, format) in extracted {
            for (id, raw_spec) in map {
                if id.trim().is_empty() || crate::codex_config::is_codex_unmanaged_mcp_server(id) {
                    continue;
                }
                if !raw_spec.is_object() {
                    continue;
                }
                match normalize_mcp_spec(raw_spec) {
                    Ok((spec, disabled_in_source)) => {
                        if seen_in_file.insert(id.clone()) {
                            results.push(ScannedMcpServer {
                                id: id.clone(),
                                spec,
                                source_label: source_label.to_string(),
                                source_path: source_path.clone(),
                                format: format.to_string(),
                                exists: existing_ids.contains(id),
                                disabled_in_source,
                            });
                        }
                    }
                    Err(err) => {
                        warnings.push(format!("{source_label} · {id}: {err}"));
                    }
                }
            }
        }
        for (arr, format) in extracted_arrays {
            for (idx, item) in arr.iter().enumerate() {
                let Some(item_obj) = item.as_object() else {
                    continue;
                };
                let id = item_obj
                    .get("name")
                    .or_else(|| item_obj.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{}-{}", fallback_id_from_path(path), idx + 1));
                let raw_spec = item_obj
                    .get("transport")
                    .filter(|v| v.is_object())
                    .unwrap_or(item);
                match normalize_mcp_spec(raw_spec) {
                    Ok((spec, disabled_in_source)) => {
                        if seen_in_file.insert(id.clone()) {
                            results.push(ScannedMcpServer {
                                id: id.clone(),
                                spec,
                                source_label: source_label.to_string(),
                                source_path: source_path.clone(),
                                format: format.to_string(),
                                exists: existing_ids.contains(&id),
                                disabled_in_source,
                            });
                        }
                    }
                    Err(err) => {
                        warnings.push(format!("{source_label} · {id}: {err}"));
                    }
                }
            }
        }
        return Ok((results, warnings));
    }

    // Fallback: single server object or bare named map
    if looks_like_server_spec(&doc) {
        let id = fallback_id_from_path(path);
        match normalize_mcp_spec(&doc) {
            Ok((spec, disabled_in_source)) => {
                results.push(ScannedMcpServer {
                    id: id.clone(),
                    spec,
                    source_label: source_label.to_string(),
                    source_path,
                    format: "single".to_string(),
                    exists: existing_ids.contains(&id),
                    disabled_in_source,
                });
            }
            Err(err) => warnings.push(format!("{source_label}: {err}")),
        }
        return Ok((results, warnings));
    }

    if !root.is_empty() && root.values().all(looks_like_server_spec) {
        for (id, raw_spec) in root {
            if id.trim().is_empty() {
                continue;
            }
            match normalize_mcp_spec(raw_spec) {
                Ok((spec, disabled_in_source)) => {
                    results.push(ScannedMcpServer {
                        id: id.clone(),
                        spec,
                        source_label: source_label.to_string(),
                        source_path: source_path.clone(),
                        format: "named".to_string(),
                        exists: existing_ids.contains(id),
                        disabled_in_source,
                    });
                }
                Err(err) => warnings.push(format!("{source_label} · {id}: {err}")),
            }
        }
    }

    Ok((results, warnings))
}

fn collect_existing_mcp_ids(state: &AppState) -> Result<HashSet<String>, AppError> {
    let (readable, unreadable) = state
        .db
        .get_mcp_server_rows()?
        .into_readable_and_unreadable_ids();
    let mut ids: HashSet<String> = readable.into_keys().collect();
    ids.extend(unreadable);
    Ok(ids)
}

/// Scan either a single local MCP config file OR a directory (project / workspace / custom folder).
pub fn scan_mcp_from_path(state: &AppState, path: &Path) -> Result<McpScanResult, AppError> {
    if !path.exists() {
        return Err(AppError::InvalidInput(format!(
            "路径不存在: {}",
            path.display()
        )));
    }
    let existing_ids = collect_existing_mcp_ids(state)?;
    let mut result = McpScanResult::default();

    if path.is_file() {
        let label = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        result.scanned_files.push(path.display().to_string());
        let (servers, warnings) = parse_mcp_file(path, &label, &existing_ids)?;
        result.servers = servers;
        result.warnings = warnings;
        return Ok(result);
    }

    if !path.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "路径既不是文件也不是目录: {}",
            path.display()
        )));
    }

    let mut seen_files: HashSet<PathBuf> = HashSet::new();
    for rel in FOLDER_CANDIDATE_FILES {
        let candidate = path.join(rel);
        if !candidate.is_file() {
            continue;
        }
        let canonical = candidate.canonicalize().unwrap_or_else(|_| candidate.clone());
        if !seen_files.insert(canonical) {
            continue;
        }
        result.scanned_files.push(candidate.display().to_string());
        match parse_mcp_file(&candidate, rel, &existing_ids) {
            Ok((servers, warnings)) => {
                result.servers.extend(servers);
                result.warnings.extend(warnings);
            }
            Err(err) => {
                result.warnings.push(format!("{rel}: {err}"));
            }
        }
    }

    Ok(result)
}

fn platform_user_config_dir(home: &Path) -> PathBuf {
    // Respect test home isolation so unit tests never touch real host configs.
    if std::env::var_os("AGENT_PARTY_TEST_HOME").is_some() {
        #[cfg(target_os = "windows")]
        return home.join("AppData").join("Roaming");
        #[cfg(target_os = "macos")]
        return home.join("Library").join("Application Support");
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        return home.join(".config");
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let p = PathBuf::from(appdata);
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
        home.join("AppData").join("Roaming")
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library").join("Application Support")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Flatpak 沙盒会把 XDG_CONFIG_HOME 重写到 ~/.var/app/<id>/config，
        // 扫描宿主机编辑器/客户端配置时需回退到 ~/.config。
        if !Path::new("/.flatpak-info").exists() {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                let p = PathBuf::from(xdg);
                if !p.as_os_str().is_empty() && p.is_absolute() {
                    return p;
                }
            }
        }
        home.join(".config")
    }
}

/// Well-known MCP config files from popular external AI clients / IDEs
/// (clients not directly synced by Agent Party's "Import from apps").
fn external_mcp_sources() -> Vec<(&'static str, PathBuf)> {
    let home = crate::config::get_home_dir();
    let cfg = platform_user_config_dir(&home);

    let mut sources = vec![
        ("~/.mcp.json", home.join(".mcp.json")),
        (
            "Claude Desktop",
            cfg.join("Claude").join("claude_desktop_config.json"),
        ),
        ("Cursor", home.join(".cursor").join("mcp.json")),
        (
            "Windsurf",
            home.join(".codeium")
                .join("windsurf")
                .join("mcp_config.json"),
        ),
        ("Windsurf", home.join(".windsurf").join("mcp_config.json")),
        ("VS Code", cfg.join("Code").join("User").join("mcp.json")),
        (
            "VS Code Insiders",
            cfg.join("Code - Insiders").join("User").join("mcp.json"),
        ),
    ];

    // Cline / Roo Code / Kilo Code 可能装在 VS Code、VS Code Insiders 或 Cursor 下
    for (host_dir, cline_label, roo_label, kilo_label) in [
        (
            "Code",
            "Cline (VS Code)",
            "Roo Code (VS Code)",
            "Kilo Code (VS Code)",
        ),
        (
            "Code - Insiders",
            "Cline (VS Code Insiders)",
            "Roo Code (VS Code Insiders)",
            "Kilo Code (VS Code Insiders)",
        ),
        (
            "Cursor",
            "Cline (Cursor)",
            "Roo Code (Cursor)",
            "Kilo Code (Cursor)",
        ),
    ] {
        let storage = cfg.join(host_dir).join("User").join("globalStorage");
        sources.push((
            cline_label,
            storage
                .join("saoudrizwan.claude-dev")
                .join("settings")
                .join("cline_mcp_settings.json"),
        ));
        sources.push((
            roo_label,
            storage
                .join("rooveterinaryinc.roo-cline")
                .join("settings")
                .join("mcp_settings.json"),
        ));
        sources.push((
            kilo_label,
            storage
                .join("kilocode.kilo-code")
                .join("settings")
                .join("mcp_settings.json"),
        ));
    }

    #[cfg(target_os = "windows")]
    if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_local_dir)
    {
        let packages_dir = local_appdata.join("Packages");
        if let Ok(entries) = fs::read_dir(&packages_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("Claude_") {
                    sources.push((
                        "Claude Desktop (Store)",
                        entry
                            .path()
                            .join("LocalCache")
                            .join("Roaming")
                            .join("Claude")
                            .join("claude_desktop_config.json"),
                    ));
                }
            }
        }
    }

    sources.extend([
        ("Trae", home.join(".trae").join("mcp.json")),
        ("Trae", cfg.join("Trae").join("User").join("mcp.json")),
        ("Zed", home.join(".config").join("zed").join("settings.json")),
        ("Zed", cfg.join("zed").join("settings.json")),
        ("Zed", cfg.join("Zed").join("settings.json")),
        (
            "Amazon Q",
            home.join(".aws").join("amazonq").join("mcp.json"),
        ),
        ("Kiro", home.join(".kiro").join("settings").join("mcp.json")),
        ("Continue", home.join(".continue").join("config.json")),
        ("Continue", home.join(".continue").join("config.yaml")),
    ]);

    sources
}

/// Scan popular external local AI clients / IDEs for MCP server definitions.
pub fn scan_external_mcp_configs(state: &AppState) -> Result<McpScanResult, AppError> {
    let existing_ids = collect_existing_mcp_ids(state)?;
    let mut result = McpScanResult::default();
    let mut seen_files: HashSet<PathBuf> = HashSet::new();

    for (label, path) in external_mcp_sources() {
        if !path.is_file() {
            continue;
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !seen_files.insert(canonical) {
            continue;
        }
        result.scanned_files.push(path.display().to_string());
        match parse_mcp_file(&path, label, &existing_ids) {
            Ok((servers, warnings)) => {
                result.servers.extend(servers);
                result.warnings.extend(warnings);
            }
            Err(err) => {
                result.warnings.push(format!("{label}: {err}"));
            }
        }
    }

    Ok(result)
}

/// Import user-selected MCP servers from a local scan into the shared library
/// (and optionally enable them for the chosen target apps).
pub fn import_local_mcp_entries(
    state: &AppState,
    items: Vec<LocalMcpImportItem>,
    target_apps: McpApps,
) -> Result<McpLocalImportResult, AppError> {
    let (mut existing, unreadable) = state
        .db
        .get_mcp_server_rows()?
        .into_readable_and_unreadable_ids();
    let mut result = McpLocalImportResult::default();
    let mut seen_ids: HashMap<String, usize> = HashMap::new();

    for item in items {
        let id = item.id.trim().to_string();
        if id.is_empty() || id.chars().any(char::is_whitespace) {
            result.errors.push(format!("无效的 MCP 服务器名称: '{}'", item.id));
            continue;
        }
        if seen_ids.contains_key(&id) {
            result.skipped.push(id);
            continue;
        }
        seen_ids.insert(id.clone(), 1);

        if unreadable.contains(&id) {
            result
                .errors
                .push(format!("{id}: 数据库中存在同名但无法解析的条目"));
            continue;
        }

        let normalized = match normalize_mcp_spec(&item.spec) {
            Ok((spec, _)) => spec,
            Err(err) => {
                result.errors.push(format!("{id}: {err}"));
                continue;
            }
        };

        let is_existing = existing.contains_key(&id);
        if is_existing && !item.overwrite {
            result.skipped.push(id);
            continue;
        }

        let server = if let Some(prev) = existing.get(&id) {
            let mut merged_apps = prev.apps.clone();
            for app in AppType::all() {
                if target_apps.is_enabled_for(&app) {
                    merged_apps.set_enabled_for(&app, true);
                }
            }
            McpServer {
                id: id.clone(),
                name: prev.name.clone(),
                server: normalized,
                apps: merged_apps,
                description: prev.description.clone(),
                homepage: prev.homepage.clone(),
                docs: prev.docs.clone(),
                tags: prev.tags.clone(),
            }
        } else {
            McpServer {
                id: id.clone(),
                name: id.clone(),
                server: normalized,
                apps: target_apps.clone(),
                description: None,
                homepage: None,
                docs: None,
                tags: Vec::new(),
            }
        };

        match McpService::upsert_server(state, server.clone()) {
            Ok(()) => {
                existing.insert(id.clone(), server);
                if is_existing {
                    result.updated.push(id);
                } else {
                    result.added.push(id);
                }
            }
            Err(err) => {
                result.errors.push(format!("{id}: {err}"));
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn test_state() -> AppState {
        AppState::new(Arc::new(Database::memory().unwrap()))
    }

    #[test]
    fn parses_dot_mcp_json_and_jsonc_comments() {
        let dir = tempdir().unwrap();
        let file = dir.path().join(".mcp.json");
        fs::write(
            &file,
            r#"{
              // project MCP servers
              "mcpServers": {
                "filesystem": {
                  "command": "npx",
                  "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
                  "env": { "NODE_ENV": "production" },
                },
                "remote-docs": {
                  "type": "streamable-http",
                  "url": "https://docs.example.com/mcp",
                  "headers": { "Authorization": "Bearer tok" },
                }
              }
            }"#,
        )
        .unwrap();

        let state = test_state();
        let scan = scan_mcp_from_path(&state, &file).unwrap();
        assert_eq!(scan.servers.len(), 2);
        assert!(scan.warnings.is_empty());

        let fs_srv = scan.servers.iter().find(|s| s.id == "filesystem").unwrap();
        assert_eq!(fs_srv.format, "mcpServers");
        assert_eq!(fs_srv.spec["type"], "stdio");
        assert_eq!(fs_srv.spec["command"], "npx");

        let docs_srv = scan.servers.iter().find(|s| s.id == "remote-docs").unwrap();
        assert_eq!(docs_srv.spec["type"], "http");
        assert_eq!(docs_srv.spec["url"], "https://docs.example.com/mcp");
    }

    #[test]
    fn parses_vscode_zed_opencode_toml_and_yaml_in_project_folder() {
        let dir = tempdir().unwrap();

        // VS Code .vscode/mcp.json
        fs::create_dir_all(dir.path().join(".vscode")).unwrap();
        fs::write(
            dir.path().join(".vscode/mcp.json"),
            r#"{"servers":{"vscode-gh":{"type":"http","url":"https://api.githubcopilot.com/mcp/"}}}"#,
        )
        .unwrap();

        // Zed .zed/settings.json
        fs::create_dir_all(dir.path().join(".zed")).unwrap();
        fs::write(
            dir.path().join(".zed/settings.json"),
            r#"{"context_servers":{"zed-sqlite":{"command":{"path":"uvx","args":["mcp-server-sqlite"],"env":{"DB":"1"}}}}}"#,
        )
        .unwrap();

        // OpenCode opencode.json
        fs::write(
            dir.path().join("opencode.json"),
            r#"{"mcp":{"oc-local":{"type":"local","command":["npx","-y","pkg"],"environment":{"K":"V"}},"oc-remote":{"type":"remote","url":"https://oc.example.com/mcp"}}}"#,
        )
        .unwrap();

        // Codex .codex/config.toml
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        fs::write(
            dir.path().join(".codex/config.toml"),
            r#"
[mcp_servers.codex-fetch]
command = "uvx"
args = ["mcp-server-fetch"]

[mcp_servers.codex-http]
url = "https://codex.example.com/mcp"
http_headers = { Authorization = "Bearer abc" }
"#,
        )
        .unwrap();

        // YAML .mcp.yaml
        fs::write(
            dir.path().join(".mcp.yaml"),
            "mcp_servers:\n  yaml-srv:\n    command: python\n    args: ['-m', 'srv']\n    enabled: false\n",
        )
        .unwrap();

        let state = test_state();
        let scan = scan_mcp_from_path(&state, dir.path()).unwrap();
        let ids: HashSet<&str> = scan.servers.iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains("vscode-gh"));
        assert!(ids.contains("zed-sqlite"));
        assert!(ids.contains("oc-local"));
        assert!(ids.contains("oc-remote"));
        assert!(ids.contains("codex-fetch"));
        assert!(ids.contains("codex-http"));
        assert!(ids.contains("yaml-srv"));

        let zed = scan.servers.iter().find(|s| s.id == "zed-sqlite").unwrap();
        assert_eq!(zed.spec["command"], "uvx");
        assert_eq!(zed.spec["args"], json!(["mcp-server-sqlite"]));
        assert_eq!(zed.spec["env"]["DB"], "1");

        let codex_http = scan.servers.iter().find(|s| s.id == "codex-http").unwrap();
        assert_eq!(codex_http.spec["type"], "http");
        assert_eq!(codex_http.spec["headers"]["Authorization"], "Bearer abc");

        let yaml_srv = scan.servers.iter().find(|s| s.id == "yaml-srv").unwrap();
        assert!(yaml_srv.disabled_in_source);
        assert!(yaml_srv.spec.get("enabled").is_none());
    }

    #[test]
    fn imports_entries_with_skip_and_overwrite_semantics() {
        let state = test_state();

        // Seed an existing server
        let existing = McpServer {
            id: "alpha".into(),
            name: "Alpha Server".into(),
            server: json!({"type": "stdio", "command": "old-cmd"}),
            apps: McpApps::default(),
            description: Some("keep me".into()),
            homepage: None,
            docs: None,
            tags: vec!["core".into()],
        };
        state.db.save_mcp_server(&existing).unwrap();

        // Import alpha (skip) + beta (new)
        let res1 = import_local_mcp_entries(
            &state,
            vec![
                LocalMcpImportItem {
                    id: "alpha".into(),
                    spec: json!({"command": "new-cmd"}),
                    overwrite: false,
                },
                LocalMcpImportItem {
                    id: "beta".into(),
                    spec: json!({"url": "https://beta.example.com/mcp"}),
                    overwrite: false,
                },
            ],
            McpApps::default(),
        )
        .unwrap();
        assert_eq!(res1.added, vec!["beta"]);
        assert_eq!(res1.skipped, vec!["alpha"]);
        assert!(res1.updated.is_empty());
        assert!(res1.errors.is_empty());

        // Overwrite alpha preserves metadata (name, description, tags)
        let res2 = import_local_mcp_entries(
            &state,
            vec![LocalMcpImportItem {
                id: "alpha".into(),
                spec: json!({"command": "updated-cmd"}),
                overwrite: true,
            }],
            McpApps::default(),
        )
        .unwrap();
        assert_eq!(res2.updated, vec!["alpha"]);
        let saved = state.db.get_all_mcp_servers().unwrap();
        assert_eq!(saved["alpha"].server["command"], "updated-cmd");
        assert_eq!(saved["alpha"].name, "Alpha Server");
        assert_eq!(saved["alpha"].description.as_deref(), Some("keep me"));
        assert_eq!(saved["alpha"].tags, vec!["core".to_string()]);
    }

    #[test]
    #[serial_test::serial]
    fn scans_external_clients_from_isolated_test_home() {
        let temp = tempdir().unwrap();
        let prev = std::env::var_os("AGENT_PARTY_TEST_HOME");
        std::env::set_var("AGENT_PARTY_TEST_HOME", temp.path());

        let cursor_dir = temp.path().join(".cursor");
        fs::create_dir_all(&cursor_dir).unwrap();
        fs::write(
            cursor_dir.join("mcp.json"),
            r#"{"mcpServers":{"cursor-tool":{"command":"npx","args":["cursor-mcp"]}}}"#,
        )
        .unwrap();

        let claude_desktop_dir = platform_user_config_dir(temp.path()).join("Claude");
        fs::create_dir_all(&claude_desktop_dir).unwrap();
        fs::write(
            claude_desktop_dir.join("claude_desktop_config.json"),
            r#"{"mcpServers":{"desktop-tool":{"url":"https://desktop.example.com/mcp"}}}"#,
        )
        .unwrap();

        let state = test_state();
        let scan = scan_external_mcp_configs(&state).unwrap();

        match prev {
            Some(v) => std::env::set_var("AGENT_PARTY_TEST_HOME", v),
            None => std::env::remove_var("AGENT_PARTY_TEST_HOME"),
        }

        let ids: HashSet<&str> = scan.servers.iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains("cursor-tool"));
        assert!(ids.contains("desktop-tool"));
    }
}
