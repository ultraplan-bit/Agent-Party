//! Codex 配置路径和 auth/config 原生文件读写。

use super::{validate_config_toml, AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME};
use crate::config::{
    atomic_write, delete_file, get_home_dir, read_json_file, write_json_file_private,
    write_text_file_private,
};
use crate::error::AppError;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use toml_edit::DocumentMut;

const CODEX_UNMANAGED_MCP_SERVERS: &[&str] = &["node_repl", "computer-use"];

/// Codex 自己生成和更新的 MCP 条目（如 `node_repl`、`computer-use`），不能由数据库快照接管。
pub fn is_codex_unmanaged_mcp_server(id: &str) -> bool {
    CODEX_UNMANAGED_MCP_SERVERS.contains(&id)
}

/// 整文件重写 `config.toml` 时保留 Codex 自管 MCP 的 live 状态。
pub fn preserve_codex_unmanaged_mcp_servers(
    live_text: &str,
    proposed_text: &str,
) -> Result<String, AppError> {
    let mut proposed = proposed_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::McpValidation(format!("解析 proposed config.toml 失败: {e}")))?;
    let live = if live_text.trim().is_empty() {
        DocumentMut::new()
    } else {
        live_text
            .parse::<DocumentMut>()
            .map_err(|e| AppError::McpValidation(format!("解析 live config.toml 失败: {e}")))?
    };

    for id in CODEX_UNMANAGED_MCP_SERVERS {
        remove_mcp_entry_from_doc(&mut proposed, id);
        if let Some(entry) = live
            .get("mcp_servers")
            .and_then(|servers| servers.get(id))
            .cloned()
        {
            let servers = ensure_mcp_table(proposed.as_table_mut(), "mcp_servers");
            servers.insert(id, entry);
        }
        if let Some(entry) = live
            .get("mcp")
            .and_then(|mcp| mcp.get("servers"))
            .and_then(|servers| servers.get(id))
            .cloned()
        {
            let mcp = ensure_mcp_table(proposed.as_table_mut(), "mcp");
            let servers = ensure_mcp_table(mcp, "servers");
            servers.insert(id, entry);
        }
    }

    Ok(proposed.to_string())
}

fn remove_mcp_entry_from_doc(doc: &mut DocumentMut, id: &str) {
    if let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        servers.remove(id);
    }
    if let Some(servers) = doc
        .get_mut("mcp")
        .and_then(|mcp| mcp.get_mut("servers"))
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        servers.remove(id);
    }
}

fn ensure_mcp_table<'a>(
    parent: &'a mut dyn toml_edit::TableLike,
    key: &str,
) -> &'a mut dyn toml_edit::TableLike {
    if parent
        .get(key)
        .and_then(toml_edit::Item::as_table_like)
        .is_none()
    {
        parent.insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
    }
    parent
        .get_mut(key)
        .and_then(toml_edit::Item::as_table_like_mut)
        .expect("MCP table was normalized above")
}

/// 获取 Codex 配置目录路径
pub fn get_codex_config_dir() -> PathBuf {
    if let Some(custom) = crate::settings::get_override_dir(&crate::app_config::AppType::Codex) {
        return custom;
    }

    get_home_dir().join(".codex")
}

/// 获取 Codex auth.json 路径
pub fn get_codex_auth_path() -> PathBuf {
    get_codex_config_dir().join("auth.json")
}

/// 获取 Codex config.toml 路径
pub fn get_codex_config_path() -> PathBuf {
    get_codex_config_dir().join("config.toml")
}

pub fn get_codex_model_catalog_path() -> PathBuf {
    get_codex_config_dir().join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME)
}

/// 原子写 Codex 的 `auth.json` 与 `config.toml`，在第二步失败时回滚第一步
pub fn write_codex_live_atomic(
    auth: &Value,
    config_text_opt: Option<&str>,
) -> Result<(), AppError> {
    let auth_path = get_codex_auth_path();
    let config_path = get_codex_config_path();

    if let Some(parent) = auth_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    // 读取旧内容用于回滚
    let old_auth = if auth_path.exists() {
        Some(fs::read(&auth_path).map_err(|e| AppError::io(&auth_path, e))?)
    } else {
        None
    };
    let _old_config = if config_path.exists() {
        Some(fs::read(&config_path).map_err(|e| AppError::io(&config_path, e))?)
    } else {
        None
    };

    // 准备写入内容。整文件写入口也必须保留 Codex 自管 MCP，避免覆盖 node_repl、computer-use。
    let cfg_text = match config_text_opt {
        Some(s) => s.to_string(),
        None => String::new(),
    };
    let cfg_text = if let Some(old_bytes) = &_old_config {
        let old_text = std::str::from_utf8(old_bytes).map_err(|e| {
            AppError::io(
                &config_path,
                std::io::Error::new(std::io::ErrorKind::InvalidData, e),
            )
        })?;
        preserve_codex_unmanaged_mcp_servers(old_text, &cfg_text)?
    } else {
        cfg_text
    };
    if !cfg_text.trim().is_empty() {
        toml::from_str::<toml::Table>(&cfg_text).map_err(|e| AppError::toml(&config_path, e))?;
    }

    // 第一步：写 auth.json
    write_json_file_private(&auth_path, auth)?;

    // 第二步：写 config.toml（失败则回滚 auth.json）
    if let Err(e) = write_text_file_private(&config_path, &cfg_text) {
        // 回滚 auth.json
        if let Some(bytes) = old_auth {
            let _ = atomic_write(&auth_path, &bytes);
        } else {
            let _ = delete_file(&auth_path);
        }
        return Err(e);
    }

    Ok(())
}

/// 读取 `~/.codex/config.toml`，若不存在返回空字符串
pub fn read_codex_config_text() -> Result<String, AppError> {
    let path = get_codex_config_path();
    if path.exists() {
        std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))
    } else {
        Ok(String::new())
    }
}

/// 读取并校验 `~/.codex/config.toml`，返回文本（可能为空）
pub fn read_and_validate_codex_config_text() -> Result<String, AppError> {
    let s = read_codex_config_text()?;
    validate_config_toml(&s)?;
    Ok(s)
}

/// Read the current Codex live settings as a `{ auth, config }` object.
///
/// Missing `auth.json` collapses to `{}` so a config-only third-party install
/// is still importable; both files missing is treated as "no live install".
/// A `config.toml` that exists but is empty is a valid state — e.g. the
/// official seed after stale-auth cleanup — and must stay readable.
pub fn read_codex_live_settings() -> Result<Value, AppError> {
    let auth_path = get_codex_auth_path();
    let auth_present = auth_path.exists();
    let auth: Value = if auth_present {
        read_json_file(&auth_path)?
    } else {
        json!({})
    };
    let cfg_text = read_and_validate_codex_config_text()?;
    if !auth_present && !get_codex_config_path().exists() {
        return Err(AppError::localized(
            "codex.live.missing",
            "Codex 配置文件不存在",
            "Codex configuration is missing",
        ));
    }
    Ok(json!({ "auth": auth, "config": cfg_text }))
}
