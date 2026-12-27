//! Native Agent behavior owned by Profiles. Connection/authentication stays in providers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use toml_edit::{DocumentMut, Item};

use super::{profile_model_keys, AppType, ProfilePayload};
use crate::error::AppError;
use crate::live::floor;
use crate::live::patch::{json::JsonPatch, toml::TomlPatch, KeyPath, LivePatch, LiveWriteError};

pub(crate) fn claude_connection_env(key: &str) -> bool {
    floor::claude_floor_env(key)
        && !super::CLAUDE_PROFILE_MODEL_KEYS.contains(&key)
        && !matches!(key, "ANTHROPIC_MODEL" | "ANTHROPIC_SMALL_FAST_MODEL")
}

pub(crate) fn claude_connection_top(key: &str) -> bool {
    matches!(
        key,
        "apiKeyHelper"
            | "apiBaseUrl"
            | "apiKey"
            | "awsAuthRefresh"
            | "awsCredentialExport"
            | "gcpAuthRefresh"
    )
}

pub(crate) fn codex_connection_top(key: &str) -> bool {
    matches!(
        key,
        "model_provider"
            | "openai_base_url"
            | "chatgpt_base_url"
            | "model_providers"
            | "apps_mcp_product_sku"
            | "notify"
            | "profile"
            | "profiles"
            | "experimental_realtime_ws_base_url"
            | "otel"
            | "experimental_bearer_token"
            | "base_url"
            | "wire_api"
            | "auth"
    )
}

fn agent_global_preference(app: &AppType, path: &[String]) -> bool {
    match (app, path) {
        (AppType::Claude, [parent, key]) => {
            parent == "env"
                && crate::live::floor::CLAUDE_PROVIDER_PREFERENCE_ENV.contains(&key.as_str())
        }
        (AppType::Codex, [parent, key]) => {
            parent == "features" && key == "local_thread_store_compression"
        }
        _ => false,
    }
}

fn global_preference_error(app: &AppType, fields: &std::collections::BTreeSet<String>) -> AppError {
    AppError::InvalidInput(format!(
        "[PROFILE_AGENT_GLOBAL_PREFERENCE] {} 的以下字段仅属于 Agent 全局偏好，不能保存在方案中：{}。请在 Agent 设置中调整这些偏好，并手动从方案原生配置中移除这些字段后重试；原有数据未修改",
        app.as_str(),
        fields.iter().cloned().collect::<Vec<_>>().join(", ")
    ))
}

pub(crate) fn validate_preference_paths<'a>(
    app: &AppType,
    paths: impl IntoIterator<Item = &'a [String]>,
) -> Result<(), AppError> {
    let mut fields = std::collections::BTreeSet::new();
    for path in paths {
        for length in 1..=path.len() {
            if agent_global_preference(app, &path[..length]) {
                fields.insert(path[..length].join("."));
                break;
            }
        }
    }
    if !fields.is_empty() {
        return Err(global_preference_error(app, &fields));
    }
    Ok(())
}

/// Validate saved payloads without filtering or rewriting any user values.
pub(crate) fn validate_global_preferences(app: &AppType, text: &str) -> Result<(), AppError> {
    let entries = NativeDocument::parse(app, text)?.entries()?;
    validate_preference_paths(app, entries.values().map(|entry| entry.path.as_slice()))
}

fn reserved(app: &AppType, path: &[String]) -> bool {
    let Some(first) = path.first().map(String::as_str) else {
        return false;
    };
    match app {
        AppType::Claude => match path {
            [first, key] if first == "env" => {
                claude_connection_env(key)
                    || floor::CLAUDE_PROVIDER_PREFERENCE_ENV.contains(&key.as_str())
                    || key == "ANTHROPIC_MODEL"
                    || profile_model_keys(app).contains(&key.as_str())
            }
            [_] => {
                claude_connection_top(first)
                    || first == "autoUpdatesChannel"
                    || matches!(
                        first,
                        "model"
                            | "mcpServers"
                            | "skillOverrides"
                            | "deniedMcpServers"
                            | "enabledMcpjsonServers"
                            | "disabledMcpjsonServers"
                            | "enableAllProjectMcpServers"
                            | "api_format"
                            | "apiFormat"
                    )
            }
            _ => false,
        },
        AppType::Codex => {
            let joined = path.join(".");
            path.len() == 1
                && (codex_connection_top(first)
                    || matches!(
                        first,
                        "model" | "model_catalog_json" | "mcp_servers" | "mcp" | "skills"
                    )
                    || profile_model_keys(app).contains(&first))
                || path.len() == 2 && profile_model_keys(app).contains(&joined.as_str())
        }
        AppType::ClaudeDesktop => {
            path.len() == 1 && (floor::desktop_profile_floor(first) || claude_connection_top(first))
                || matches!(path, [first, key] if first == "env" && floor::claude_floor_env(key))
        }
        _ => true,
    }
}

#[derive(Clone)]
pub(crate) enum NativeDocument {
    Json(Value),
    Toml(DocumentMut),
}

#[derive(Clone)]
pub(crate) struct NativeEntry {
    pub path: Vec<String>,
    pub value: Value,
    pub toml: Option<Item>,
}

pub(crate) type NativeEntries = BTreeMap<String, NativeEntry>;

impl NativeDocument {
    pub(crate) fn entry(&self, path: &[String]) -> Result<Option<NativeEntry>, AppError> {
        match self {
            Self::Json(value) => {
                let mut value = value;
                for key in path {
                    let Some(next) = value.as_object().and_then(|object| object.get(key)) else {
                        return Ok(None);
                    };
                    value = next;
                }
                Ok(Some(NativeEntry {
                    path: path.to_vec(),
                    value: value.clone(),
                    toml: None,
                }))
            }
            Self::Toml(document) => {
                let Some((last, parents)) = path.split_last() else {
                    return Ok(None);
                };
                let mut table: &dyn toml_edit::TableLike = document.as_table();
                for key in parents {
                    let Some(next) = table.get(key).and_then(Item::as_table_like) else {
                        return Ok(None);
                    };
                    table = next;
                }
                let Some(item) = table.get(last) else {
                    return Ok(None);
                };
                let mut wrapper = DocumentMut::new();
                wrapper["value"] = item.clone();
                let value: toml::Value = toml::from_str(&wrapper.to_string())
                    .map_err(|error| AppError::Config(error.to_string()))?;
                Ok(Some(NativeEntry {
                    path: path.to_vec(),
                    value: serde_json::to_value(&value["value"])
                        .map_err(|error| AppError::Config(error.to_string()))?,
                    toml: Some(item.clone()),
                }))
            }
        }
    }
    pub(crate) fn parse(app: &AppType, text: &str) -> Result<Self, AppError> {
        if text.len() > 16 * 1024 * 1024 {
            return Err(AppError::InvalidInput("原生配置超过 16 MiB".into()));
        }
        if app == &AppType::Codex {
            Ok(Self::Toml(text.parse().map_err(|error| {
                AppError::Config(format!("原生 TOML 无效: {error}"))
            })?))
        } else {
            let value: Value =
                serde_json::from_str(if text.trim().is_empty() { "{}" } else { text })
                    .map_err(|error| AppError::Config(format!("原生 JSON 无效: {error}")))?;
            if !value.is_object() {
                return Err(AppError::InvalidInput("原生配置必须是对象".into()));
            }
            Ok(Self::Json(value))
        }
    }

    pub(crate) fn text(&self) -> Result<String, AppError> {
        match self {
            Self::Json(value) => serde_json::to_string_pretty(value)
                .map_err(|error| AppError::Config(error.to_string())),
            Self::Toml(document) => Ok(document.to_string()),
        }
    }

    pub(crate) fn entries(&self) -> Result<NativeEntries, AppError> {
        let mut entries = NativeEntries::new();
        fn json(value: &Value, path: Vec<String>, entries: &mut NativeEntries) {
            if let Some(object) = value.as_object().filter(|object| !object.is_empty()) {
                for (key, value) in object {
                    let mut next = path.clone();
                    next.push(key.clone());
                    json(value, next, entries);
                }
            } else if !path.is_empty() {
                entries.insert(
                    serde_json::to_string(&path).expect("path serializes"),
                    NativeEntry {
                        path,
                        value: value.clone(),
                        toml: None,
                    },
                );
            }
        }
        fn toml(
            table: &dyn toml_edit::TableLike,
            path: Vec<String>,
            entries: &mut NativeEntries,
        ) -> Result<(), AppError> {
            for (key, item) in table.iter() {
                let mut next = path.clone();
                next.push(key.to_string());
                if let Some(children) = item.as_table_like().filter(|table| !table.is_empty()) {
                    toml(children, next, entries)?;
                } else {
                    let mut wrapper = DocumentMut::new();
                    wrapper["value"] = item.clone();
                    let value: toml::Value = toml::from_str(&wrapper.to_string())
                        .map_err(|error| AppError::Config(error.to_string()))?;
                    entries.insert(
                        serde_json::to_string(&next).expect("path serializes"),
                        NativeEntry {
                            path: next,
                            value: serde_json::to_value(&value["value"])
                                .map_err(|error| AppError::Config(error.to_string()))?,
                            toml: Some(item.clone()),
                        },
                    );
                }
            }
            Ok(())
        }
        match self {
            Self::Json(value) => json(value, vec![], &mut entries),
            Self::Toml(document) => toml(document.as_table(), vec![], &mut entries)?,
        }
        Ok(entries)
    }

    pub(crate) fn set(
        &mut self,
        path: &Path,
        key: Vec<String>,
        entry: Option<&NativeEntry>,
    ) -> Result<(), AppError> {
        match self {
            Self::Json(value) => {
                let mut patch = JsonPatch::default();
                if let Some(entry) = entry {
                    patch.set.push((KeyPath(key), entry.value.clone()));
                } else {
                    patch.remove.push(KeyPath(key));
                }
                patch.apply_to(path, value)?;
            }
            Self::Toml(document) => {
                let mut patch = TomlPatch::default();
                if let Some(entry) = entry {
                    patch.set.push((
                        KeyPath(key),
                        entry
                            .toml
                            .clone()
                            .ok_or_else(|| AppError::Config("缺少 TOML 配置值".into()))?,
                    ));
                } else {
                    patch.remove.push(KeyPath(key));
                }
                patch.apply_to(path, document)?;
            }
        }
        Ok(())
    }
}

/// Extraction removes protected fields. Explicit editing rejects them so users
/// cannot believe a connection/typed field was saved while it was discarded.
pub(crate) fn normalize(app: &AppType, text: &str, strict: bool) -> Result<String, AppError> {
    let mut document = NativeDocument::parse(app, text)?;
    let shared_containers: &[&str] = match app {
        AppType::Claude => &["env", "attribution"],
        AppType::Codex => &["agents", "features"],
        _ => &["env"],
    };
    for container in shared_containers {
        let valid = match &document {
            NativeDocument::Json(value) => value.get(*container).is_none_or(Value::is_object),
            NativeDocument::Toml(value) => value
                .get(container)
                .is_none_or(|item| item.as_table_like().is_some()),
        };
        if !valid {
            return Err(AppError::InvalidInput(format!(
                "{container} 必须是对象或表，不能覆盖连接、模型或 Agent 全局偏好容器"
            )));
        }
    }
    let entries = document.entries()?;
    if strict {
        validate_preference_paths(app, entries.values().map(|entry| entry.path.as_slice()))?;
    }
    let mut removed = BTreeMap::new();
    for entry in entries.values() {
        for length in 1..=entry.path.len() {
            let prefix = &entry.path[..length];
            if reserved(app, prefix) || agent_global_preference(app, prefix) {
                removed.insert(
                    serde_json::to_string(prefix).expect("path serializes"),
                    prefix.to_vec(),
                );
                break;
            }
        }
    }
    if strict && !removed.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "以下字段由供应商、模型或资源配置管理，不能写入原生行为配置：{}",
            removed
                .values()
                .map(|path| path.join("."))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    for path in removed.into_values() {
        document.set(Path::new("profile-native-config"), path, None)?;
    }
    // Empty shared containers cannot replace connection, model or global
    // preference children after extraction removes their last protected key.
    for container in shared_containers {
        let empty = match &document {
            NativeDocument::Json(value) => value
                .get(*container)
                .and_then(Value::as_object)
                .is_some_and(|value| value.is_empty()),
            NativeDocument::Toml(value) => value
                .get(container)
                .and_then(Item::as_table_like)
                .is_some_and(|value| value.is_empty()),
        };
        if empty {
            document.set(
                Path::new("profile-native-config"),
                vec![(*container).into()],
                None,
            )?;
        }
    }
    document.text()
}

pub(crate) fn from_provider(app: &AppType, settings: &Value) -> Result<String, AppError> {
    if app == &AppType::ClaudeDesktop {
        // Desktop provider rows are Agent Party's env/model-mapping schema, not a
        // native configLibrary document. Only native policy fields are transferable.
        let mut policy = serde_json::Map::new();
        for key in floor::DESKTOP_PROFILE_SEED {
            if let Some(value) = settings.get(*key) {
                policy.insert((*key).into(), value.clone());
            }
        }
        return serde_json::to_string_pretty(&policy)
            .map_err(|error| AppError::Config(error.to_string()));
    }
    let text = if app == &AppType::Codex {
        settings
            .get("config")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        serde_json::to_string(settings).map_err(|error| AppError::Config(error.to_string()))?
    };
    normalize(app, &text, false)
}

/// Only behavior that the original provider projector actually writes. Shared
/// inactive fields in a provider row are not its property and must not be removed.
pub(crate) fn projected_provider_behavior(
    app: &AppType,
    settings: &Value,
) -> Result<NativeEntries, AppError> {
    let native = from_provider(app, settings)?;
    let mut entries = NativeDocument::parse(app, &native)?.entries()?;
    entries.retain(|_, entry| match app {
        AppType::Claude => match entry.path.as_slice() {
            [parent, key, ..] if parent == "env" => {
                floor::claude_floor_env(key) || floor::claude_exclusive_env(key)
            }
            [key, ..] => floor::claude_floor_top(key),
            _ => false,
        },
        AppType::Codex => {
            entry.path.first().is_some_and(|key| {
                floor::CODEX_FLOOR_TOP.contains(&key.as_str())
                    || floor::CODEX_EXCLUSIVE_TOP.contains(&key.as_str())
            }) || floor::CODEX_FLOOR_NESTED.iter().any(|path| {
                entry
                    .path
                    .iter()
                    .map(String::as_str)
                    .eq(path.iter().copied())
            })
        }
        _ => false,
    });
    Ok(entries)
}

pub(crate) fn overlay_provider_behavior(
    app: &AppType,
    settings: &Value,
    native: &str,
    document: &mut NativeDocument,
) -> Result<(), AppError> {
    let safe = normalize(app, native, true)?;
    let desired = NativeDocument::parse(app, &safe)?.entries()?;
    for (key, entry) in projected_provider_behavior(app, settings)? {
        if !desired.contains_key(&key) {
            document.set(Path::new("profile-effective"), entry.path, None)?;
        }
    }
    for entry in desired.values() {
        document.set(
            Path::new("profile-effective"),
            entry.path.clone(),
            Some(entry),
        )?;
    }
    Ok(())
}

pub(crate) fn global_path(app: &AppType) -> Result<PathBuf, AppError> {
    match app {
        AppType::Claude => Ok(crate::config::get_claude_settings_path()),
        AppType::Codex => Ok(crate::codex_config::get_codex_config_path()),
        AppType::ClaudeDesktop => Ok(crate::claude_desktop_config::get_config_library_path()?
            .join(format!("{}.json", crate::claude_desktop_config::PROFILE_ID))),
        _ => Err(AppError::InvalidInput("此 Agent 不支持 Profile".into())),
    }
}

pub(crate) fn capture(app: &AppType) -> Result<String, AppError> {
    let path = global_path(app)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(AppError::io(&path, error)),
    };
    normalize(app, &text, false)
}

/// Refuse unsupported saved ownership before a Profile changes connections or models.
pub(crate) fn validate_global_ownership(app: &AppType) -> Result<(), AppError> {
    let path = crate::live::engine::DeviceStore::for_device()
        .file(&format!("profile-native-{}.config", app.as_str()));
    match std::fs::read_to_string(&path) {
        Ok(text) => match validate_global_preferences(app, &text) {
            Err(AppError::InvalidInput(message)) => Err(AppError::InvalidInput(format!(
                "{message}；请检查方案归属记录：{}",
                path.display()
            ))),
            result => result,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::io(&path, error)),
    }
}

struct NativeGlobalPatch {
    app: AppType,
    expected: NativeEntries,
    desired: NativeEntries,
    previous: NativeEntries,
}

impl LivePatch for NativeGlobalPatch {
    fn apply(&self, path: &Path, bytes: Option<&[u8]>) -> Result<Vec<u8>, LiveWriteError> {
        let run = || -> Result<Vec<u8>, AppError> {
            let text = std::str::from_utf8(bytes.unwrap_or_default())
                .map_err(|error| AppError::Config(error.to_string()))?;
            let mut document = NativeDocument::parse(&self.app, text)?;
            let observed = document.clone();
            let mut operations = BTreeMap::<String, Option<&NativeEntry>>::new();
            for (key, entry) in &self.desired {
                operations.insert(key.clone(), Some(entry));
            }
            for key in self.previous.keys() {
                operations.entry(key.clone()).or_insert(None);
            }
            // Remove old leaf paths before replacing an ancestor with a scalar.
            let mut operations = operations.into_iter().collect::<Vec<_>>();
            operations.sort_by_key(|(_, desired)| desired.is_some());
            for (key, desired) in operations {
                let before = self.expected.get(&key).map(|entry| &entry.value);
                let reference = desired
                    .or_else(|| self.previous.get(&key))
                    .expect("planned entry");
                let actual = observed.entry(&reference.path)?;
                let now = actual.as_ref().map(|entry| &entry.value);
                if now != before && now != desired.map(|entry| &entry.value) {
                    return Err(AppError::Config(format!(
                        "原生配置在应用期间被修改：{}",
                        key
                    )));
                }
                if desired.is_none() && now != self.previous.get(&key).map(|entry| &entry.value) {
                    continue;
                }
                let entry = desired
                    .or_else(|| self.previous.get(&key))
                    .expect("planned entry");
                document.set(path, entry.path.clone(), desired)?;
            }
            Ok(document.text()?.into_bytes())
        };
        run().map_err(|error| LiveWriteError::Parse {
            path: path.to_path_buf(),
            line: 1,
            column: 1,
            message: error.to_string(),
        })
    }
}

pub(crate) fn apply_global(
    state: &crate::store::AppState,
    payload: &ProfilePayload,
    app: &AppType,
) -> Result<(), AppError> {
    let Some(text) = payload.native_config.get(app).and_then(Option::as_deref) else {
        return Ok(());
    };
    let text = normalize(app, text, true)?;
    let current_provider =
        crate::mode::current::provider_for(&state.db, app, crate::mode::current::Purpose::InUse)?
            .map(|id| state.db.read_provider(app, &id))
            .transpose()?
            .flatten()
            .and_then(Result::ok);
    let operation = crate::mode::operation::AppWrite::begin(&state.db, app.as_str())?;
    let path = global_path(app)?;
    let current = crate::live::engine::read_current(&path)?;
    let current_text = std::str::from_utf8(current.as_deref().unwrap_or_default())
        .map_err(|error| AppError::Config(error.to_string()))?;
    let current_document = NativeDocument::parse(app, current_text)?;
    // Store applied ownership in the same recoverable file operation as the
    // native file; a separate database write after publishing could lose it.
    let ledger_path = operation
        .store
        .file(&format!("profile-native-{}.config", app.as_str()));
    let prior_bytes = crate::live::engine::read_current(&ledger_path)?;
    let prior = std::str::from_utf8(prior_bytes.as_deref().unwrap_or_default())
        .map_err(|error| AppError::Config(error.to_string()))?;
    let prior = normalize(app, prior, true)?;
    let desired = NativeDocument::parse(app, &text)?.entries()?;
    let mut previous = NativeDocument::parse(app, &prior)?.entries()?;
    // A first application has no ledger, but switching the referenced provider
    // just projected its provider defaults. Honor explicit Profile removals of
    // those defaults without treating inactive/shared row data as owned.
    if let Some(provider) = current_provider {
        for (key, entry) in projected_provider_behavior(app, &provider.settings_config)? {
            if current_document
                .entry(&entry.path)?
                .is_some_and(|current| current.value == entry.value)
            {
                previous.insert(key, entry);
            }
        }
    }
    let mut expected = current_document.entries()?;
    for (key, entry) in desired.iter().chain(previous.iter()) {
        if let Some(value) = current_document.entry(&entry.path)? {
            expected.insert(key.clone(), value);
        }
    }
    let patch = NativeGlobalPatch {
        app: app.clone(),
        expected,
        desired,
        previous,
    };
    let ledger = crate::live::patch::Guarded {
        expected_pre: crate::live::engine::digest(prior_bytes.as_deref()),
        then: crate::live::patch::WholeFile::Write(text.into_bytes()),
    };
    operation.run(
        "profile-native-config",
        &[
            crate::mode::operation::FileChange {
                file: crate::live::engine::LiveFile::private(path),
                patch: &patch,
            },
            crate::mode::operation::FileChange {
                file: crate::live::engine::LiveFile::private(ledger_path),
                patch: &ledger,
            },
        ],
        crate::mode::state::PendingTarget::default(),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
