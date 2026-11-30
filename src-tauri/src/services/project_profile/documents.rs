//! 项目原生文档的解析、字段编辑与比较后写入。

use super::files::{
    ensure_project_parent, ensure_regular_target, read_optional, write_if_unchanged,
};
use super::CLAUDE_PROJECT_SETTINGS;
use crate::app_config::AppType;
use crate::error::AppError;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub(super) enum ProjectMcpDocument {
    Claude {
        path: PathBuf,
        root: Value,
        initial_hash: Option<String>,
        changed: bool,
    },
    Codex {
        path: PathBuf,
        document: toml_edit::DocumentMut,
        initial_hash: Option<String>,
        changed: bool,
    },
}

pub(super) struct ClaudeSettingsDocument {
    pub(super) path: PathBuf,
    pub(super) root: Value,
    pub(super) initial_hash: Option<String>,
    pub(super) changed: bool,
}

impl ClaudeSettingsDocument {
    pub(super) fn open(root: &Path) -> Result<Self, AppError> {
        let relative = Path::new(".claude");
        ensure_project_parent(root, relative, false)?;
        let path = root.join(CLAUDE_PROJECT_SETTINGS);
        ensure_regular_target(&path)?;
        let bytes = read_optional(&path)?;
        let value = match &bytes {
            Some(bytes) => serde_json::from_slice::<Value>(bytes).map_err(|err| {
                AppError::Config(format!("解析 Claude 项目 settings.local.json 失败: {err}"))
            })?,
            None => Value::Object(Map::new()),
        };
        if !value.is_object() {
            return Err(AppError::Config(
                "Claude 项目 settings.local.json 根值必须是 JSON 对象".to_string(),
            ));
        }
        if value.get("model").is_some_and(|model| !model.is_string()) {
            return Err(AppError::Config(
                "Claude 项目 settings.local.json 的 model 必须是字符串".to_string(),
            ));
        }
        if value.get("env").is_some_and(|env| !env.is_object())
            || value
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_MODEL"))
                .is_some_and(|model| !model.is_string())
        {
            return Err(AppError::Config(
                "Claude 项目 settings.local.json 的 env 必须是对象，env.ANTHROPIC_MODEL 必须是字符串"
                    .to_string(),
            ));
        }
        Ok(Self {
            path,
            root: value,
            initial_hash: bytes.as_deref().map(crate::live::engine::sha256_hex),
            changed: false,
        })
    }

    pub(super) fn model(&self) -> Option<String> {
        self.root.get("model")?.as_str().map(str::to_string)
    }

    pub(super) fn env_model(&self) -> Option<String> {
        self.root
            .get("env")?
            .get("ANTHROPIC_MODEL")?
            .as_str()
            .map(str::to_string)
    }

    pub(super) fn env_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        let Some(value) = self.root.get("env").and_then(|env| env.get(key)) else {
            return Ok(None);
        };
        value
            .as_str()
            .map(|value| Some(value.to_string()))
            .ok_or_else(|| {
                AppError::Config(format!(
                    "Claude 项目 settings.local.json 的 env.{key} 必须是字符串"
                ))
            })
    }

    pub(super) fn set_env_model(&mut self, model: Option<&str>) -> Result<(), AppError> {
        self.set_env_setting("ANTHROPIC_MODEL", model)
    }

    pub(super) fn set_env_setting(
        &mut self,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), AppError> {
        let root = self.root.as_object_mut().ok_or_else(|| {
            AppError::Config("Claude 项目 settings.local.json 根值必须是 JSON 对象".to_string())
        })?;
        if value.is_none() && !root.contains_key("env") {
            return Ok(());
        }
        let env = root
            .entry("env")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| {
                AppError::Config("Claude 项目 settings.local.json 的 env 必须是对象".into())
            })?;
        match value {
            Some(value) => {
                env.insert(key.into(), Value::String(value.into()));
                self.changed = true;
            }
            None => self.changed |= env.remove(key).is_some(),
        }
        Ok(())
    }

    pub(super) fn set_model(&mut self, model: Option<&str>) -> Result<(), AppError> {
        let root = self.root.as_object_mut().ok_or_else(|| {
            AppError::Config("Claude 项目 settings.local.json 根值必须是 JSON 对象".to_string())
        })?;
        match model {
            Some(model) => {
                root.insert("model".to_string(), Value::String(model.to_string()));
                self.changed = true;
            }
            None => self.changed |= root.remove("model").is_some(),
        }
        Ok(())
    }

    pub(super) fn save(&mut self, root: &Path) -> Result<Option<String>, AppError> {
        if !self.changed {
            return Ok(None);
        }
        ensure_project_parent(root, Path::new(".claude"), true)?;
        let bytes = serde_json::to_vec_pretty(&self.root).map_err(|err| {
            AppError::Config(format!("生成 Claude 项目 settings.local.json 失败: {err}"))
        })?;
        write_if_unchanged(&self.path, self.initial_hash.as_deref(), &bytes)?;
        let hash = crate::live::engine::sha256_hex(&bytes);
        self.initial_hash = Some(hash.clone());
        self.changed = false;
        Ok(Some(hash))
    }
}

impl ProjectMcpDocument {
    pub(super) fn open(root: &Path, app: &AppType) -> Result<Self, AppError> {
        match app {
            AppType::Claude => {
                let path = root.join(".mcp.json");
                ensure_regular_target(&path)?;
                let bytes = read_optional(&path)?;
                let root_value = match &bytes {
                    Some(bytes) => serde_json::from_slice::<Value>(bytes).map_err(|err| {
                        AppError::Config(format!("解析项目 .mcp.json 失败: {err}"))
                    })?,
                    None => Value::Object(Map::new()),
                };
                let Some(root_obj) = root_value.as_object() else {
                    return Err(AppError::Config(
                        "项目 .mcp.json 根值必须是 JSON 对象".to_string(),
                    ));
                };
                if root_obj
                    .get("mcpServers")
                    .is_some_and(|value| !value.is_object())
                {
                    return Err(AppError::Config(
                        "项目 .mcp.json 的 mcpServers 必须是对象".to_string(),
                    ));
                }
                Ok(Self::Claude {
                    path,
                    root: root_value,
                    initial_hash: bytes.as_deref().map(crate::live::engine::sha256_hex),
                    changed: false,
                })
            }
            AppType::Codex => {
                let path = root.join(".codex").join("config.toml");
                ensure_project_parent(root, Path::new(".codex"), false)?;
                ensure_regular_target(&path)?;
                let bytes = read_optional(&path)?;
                let document = match &bytes {
                    Some(bytes) => std::str::from_utf8(bytes)
                        .map_err(|err| {
                            AppError::Config(format!("Codex 项目 config.toml 不是 UTF-8: {err}"))
                        })?
                        .parse::<toml_edit::DocumentMut>()
                        .map_err(|err| {
                            AppError::Config(format!("解析 Codex 项目 config.toml 失败: {err}"))
                        })?,
                    None => toml_edit::DocumentMut::new(),
                };
                if document
                    .get("mcp_servers")
                    .is_some_and(|item| item.as_table_like().is_none())
                {
                    return Err(AppError::Config(
                        "Codex 项目 config.toml 的 mcp_servers 必须是表".to_string(),
                    ));
                }
                if document
                    .get("model")
                    .is_some_and(|model| model.as_str().is_none())
                {
                    return Err(AppError::Config(
                        "Codex 项目 config.toml 的 model 必须是字符串".to_string(),
                    ));
                }
                Ok(Self::Codex {
                    path,
                    document,
                    initial_hash: bytes.as_deref().map(crate::live::engine::sha256_hex),
                    changed: false,
                })
            }
            _ => Err(AppError::InvalidInput(
                "项目部署仅支持 Claude Code 和 Codex".to_string(),
            )),
        }
    }

    pub(super) fn entry_hash(&self, id: &str) -> Result<Option<String>, AppError> {
        let value = match self {
            Self::Claude { root, .. } => root
                .get("mcpServers")
                .and_then(Value::as_object)
                .and_then(|servers| servers.get(id))
                .cloned(),
            Self::Codex { document, .. } => {
                return codex_entry_hash(document, id);
            }
        };
        value
            .map(|value| {
                serde_json::to_vec(&value)
                    .map(|bytes| crate::live::engine::sha256_hex(&bytes))
                    .map_err(|err| {
                        AppError::Config(format!("计算 MCP 条目 '{id}' 指纹失败: {err}"))
                    })
            })
            .transpose()
    }

    pub(super) fn hash_after_set(&self, id: &str, value: &Value) -> Result<String, AppError> {
        let mut clone = self.clone_document()?;
        clone.set_entry(id, value)?;
        clone
            .entry_hash(id)?
            .ok_or_else(|| AppError::Config(format!("生成 MCP 条目 '{id}' 失败")))
    }

    fn clone_document(&self) -> Result<Self, AppError> {
        match self {
            Self::Claude {
                path,
                root,
                initial_hash,
                changed,
            } => Ok(Self::Claude {
                path: path.clone(),
                root: root.clone(),
                initial_hash: initial_hash.clone(),
                changed: *changed,
            }),
            Self::Codex {
                path,
                document,
                initial_hash,
                changed,
            } => Ok(Self::Codex {
                path: path.clone(),
                document: document.clone(),
                initial_hash: initial_hash.clone(),
                changed: *changed,
            }),
        }
    }

    pub(super) fn set_entry(&mut self, id: &str, value: &Value) -> Result<(), AppError> {
        match self {
            Self::Claude { root, changed, .. } => {
                let root = root.as_object_mut().ok_or_else(|| {
                    AppError::Config("项目 .mcp.json 根值必须是 JSON 对象".to_string())
                })?;
                let servers = root
                    .entry("mcpServers")
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                    .ok_or_else(|| {
                        AppError::Config("项目 .mcp.json 的 mcpServers 必须是对象".to_string())
                    })?;
                servers.insert(id.to_string(), value.clone());
                *changed = true;
            }
            Self::Codex {
                document, changed, ..
            } => {
                let table = crate::mcp::codex::json_server_to_codex_toml_table(value)?;
                crate::mcp::codex::upsert_mcp_server_table(document, id, table)?;
                *changed = true;
            }
        }
        Ok(())
    }

    pub(super) fn remove_entry(&mut self, id: &str) {
        match self {
            Self::Claude { root, changed, .. } => {
                if let Some(servers) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
                    *changed |= servers.remove(id).is_some();
                }
            }
            Self::Codex {
                document, changed, ..
            } => {
                let before = codex_entry_hash(document, id).ok().flatten();
                crate::mcp::codex::remove_mcp_server_from_doc(document, id);
                let after = codex_entry_hash(document, id).ok().flatten();
                *changed |= before != after;
            }
        }
    }

    pub(super) fn model(&self) -> Option<String> {
        match self {
            Self::Claude { .. } => None,
            Self::Codex { document, .. } => document
                .get("model")
                .and_then(toml_edit::Item::as_str)
                .map(str::to_string),
        }
    }

    pub(super) fn model_setting(&self, path: &str) -> Result<Option<String>, AppError> {
        let Self::Codex { document, .. } = self else {
            return Ok(None);
        };
        let item = if let Some((section, key)) = path.split_once('.') {
            document
                .get(section)
                .and_then(toml_edit::Item::as_table_like)
                .and_then(|table| table.get(key))
        } else {
            document.get(path)
        };
        let Some(item) = item else {
            return Ok(None);
        };
        let value = if crate::services::profile::is_codex_integer_model_setting(path) {
            item.as_integer().map(|value| value.to_string())
        } else {
            item.as_str().map(str::to_string)
        };
        value.map(Some).ok_or_else(|| {
            AppError::Config(format!("Codex 项目 config.toml 的模型设置 {path} 类型无效"))
        })
    }

    pub(super) fn model_catalog_pointer(&self) -> Option<String> {
        let Self::Codex { document, .. } = self else {
            return None;
        };
        document
            .get("model_catalog_json")
            .and_then(toml_edit::Item::as_str)
            .map(str::to_string)
    }

    pub(super) fn set_model(&mut self, model: Option<&str>) -> Result<(), AppError> {
        match self {
            Self::Claude { .. } => Err(AppError::InvalidInput(
                "Claude Code model must be written to settings.local.json".to_string(),
            )),
            Self::Codex {
                document, changed, ..
            } => {
                match model {
                    Some(model) => {
                        document["model"] = toml_edit::value(model);
                        *changed = true;
                    }
                    None => *changed |= document.remove("model").is_some(),
                }
                Ok(())
            }
        }
    }

    pub(super) fn set_model_setting(
        &mut self,
        path: &str,
        value: Option<&String>,
    ) -> Result<(), AppError> {
        match self {
            Self::Claude { .. } => Err(AppError::InvalidInput(
                "Claude Code model settings must be written to settings.local.json".to_string(),
            )),
            Self::Codex {
                document, changed, ..
            } => {
                crate::services::profile::set_codex_model_setting(document, path, value)?;
                *changed = true;
                Ok(())
            }
        }
    }

    pub(super) fn set_model_catalog_pointer(
        &mut self,
        value: Option<&str>,
    ) -> Result<(), AppError> {
        match self {
            Self::Claude { .. } => Err(AppError::InvalidInput(
                "Codex model catalog pointer cannot be written to Claude config".to_string(),
            )),
            Self::Codex {
                path,
                document,
                changed,
                ..
            } => {
                match value {
                    Some(value) => {
                        let config_dir = path.parent().ok_or_else(|| {
                            AppError::InvalidInput("Codex project config path invalid".into())
                        })?;
                        let pointer =
                            crate::live::project::codex::catalog_pointer_for(config_dir, document);
                        if value != pointer {
                            return Err(AppError::InvalidInput(
                                "Codex project model catalog pointer changed while planning".into(),
                            ));
                        }
                        document["model_catalog_json"] = toml_edit::value(value);
                        *changed = true;
                    }
                    None => *changed |= document.remove("model_catalog_json").is_some(),
                }
                Ok(())
            }
        }
    }

    pub(super) fn save(self, root: &Path) -> Result<bool, AppError> {
        match self {
            Self::Claude {
                path,
                root: value,
                initial_hash,
                changed,
            } => {
                if !changed {
                    return Ok(false);
                }
                ensure_project_parent(root, Path::new("."), true)?;
                let bytes = serde_json::to_vec_pretty(&value)
                    .map_err(|err| AppError::Config(format!("生成项目 .mcp.json 失败: {err}")))?;
                write_if_unchanged(&path, initial_hash.as_deref(), &bytes)?;
                Ok(true)
            }
            Self::Codex {
                path,
                document,
                initial_hash,
                changed,
            } => {
                if !changed {
                    return Ok(false);
                }
                ensure_project_parent(root, Path::new(".codex"), true)?;
                write_if_unchanged(
                    &path,
                    initial_hash.as_deref(),
                    document.to_string().as_bytes(),
                )?;
                Ok(true)
            }
        }
    }
}

pub(super) fn codex_entry_hash(
    document: &toml_edit::DocumentMut,
    id: &str,
) -> Result<Option<String>, AppError> {
    let Some(item) = document
        .get("mcp_servers")
        .and_then(toml_edit::Item::as_table_like)
        .and_then(|servers| servers.get(id))
    else {
        return Ok(None);
    };
    let mut wrapper = toml_edit::DocumentMut::new();
    wrapper["mcp_servers"] = toml_edit::table();
    wrapper["mcp_servers"][id] = item.clone();
    let parsed: toml::Value = toml::from_str(&wrapper.to_string())
        .map_err(|err| AppError::Config(format!("解析 Codex MCP 条目 '{id}' 失败: {err}")))?;
    let value = parsed
        .get("mcp_servers")
        .and_then(toml::Value::as_table)
        .and_then(|servers| servers.get(id))
        .ok_or_else(|| AppError::Config(format!("Codex MCP 条目 '{id}' 丢失")))?;
    let bytes = serde_json::to_vec(value)
        .map_err(|err| AppError::Config(format!("序列化 Codex MCP 条目 '{id}' 失败: {err}")))?;
    Ok(Some(crate::live::engine::sha256_hex(&bytes)))
}

pub(super) fn codex_entry_value(
    document: &toml_edit::DocumentMut,
    id: &str,
) -> Result<Option<Value>, AppError> {
    let Some(item) = document
        .get("mcp_servers")
        .and_then(toml_edit::Item::as_table_like)
        .and_then(|servers| servers.get(id))
    else {
        return Ok(None);
    };
    let mut wrapper = toml_edit::DocumentMut::new();
    wrapper["mcp_servers"] = toml_edit::table();
    wrapper["mcp_servers"][id] = item.clone();
    let parsed: toml::Value = toml::from_str(&wrapper.to_string())
        .map_err(|err| AppError::Config(format!("解析 Codex MCP 条目 '{id}' 失败: {err}")))?;
    parsed
        .get("mcp_servers")
        .and_then(toml::Value::as_table)
        .and_then(|servers| servers.get(id))
        .map(|value| {
            serde_json::to_value(value)
                .map_err(|err| AppError::Config(format!("转换 Codex MCP 条目 '{id}' 失败: {err}")))
        })
        .transpose()
}
