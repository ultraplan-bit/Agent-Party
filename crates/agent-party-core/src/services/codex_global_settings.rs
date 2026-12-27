//! Structured user-level Codex runtime settings.
//!
//! This service edits only the named keys in `~/.codex/config.toml` through the live
//! TOML patch engine. It never reads or writes project `.codex/config.toml` files.

use std::collections::BTreeMap;
#[cfg(test)]
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item};

use crate::app_config::AppType;
use crate::codex_config::{get_codex_config_path, read_codex_config_text};
use crate::database::Database;
use crate::error::AppError;
use crate::live::engine::LiveFile;
use crate::live::patch::KeyPath;
use crate::live::patch::toml::TomlPatch;
use crate::mode::operation::{AppWrite, FileChange};
use crate::mode::state::{PendingTarget, op};

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodexGlobalSettings {
    /// Simple `on-request` / `never` policies. Granular TOML values are returned separately.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<String>,
    /// A native TOML value for an advanced granular approval policy, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_policy_raw_toml: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_concurrent_threads_per_session: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy_max_threads: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub features: BTreeMap<String, bool>,
}

/// Supported JSON scalar values accepted by the settings patch endpoint.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum CodexGlobalSettingValue {
    String(String),
    Boolean(bool),
    Integer(i64),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexGlobalSettingChange {
    /// A TOML path such as `["approval_policy"]`, `["agents", "enabled"]`, or
    /// `["features", "my_feature"]`. Only explicitly supported paths are accepted.
    pub path: Vec<String>,
    /// `null` removes the path. Set one scalar value otherwise.
    #[serde(default)]
    pub value: Option<CodexGlobalSettingValue>,
}

pub fn get_settings() -> Result<CodexGlobalSettings, AppError> {
    settings_from_text(&read_codex_config_text()?)
}

pub fn set_settings(
    db: &Database,
    changes: &[CodexGlobalSettingChange],
) -> Result<CodexGlobalSettings, AppError> {
    if changes.is_empty() {
        return get_settings();
    }
    let patch = build_patch(changes)?;
    AppWrite::begin(db, AppType::Codex.as_str())?.run(
        op::APPLY,
        &[FileChange {
            file: LiveFile::private(get_codex_config_path()),
            patch: &patch,
        }],
        PendingTarget::default(),
    )?;
    get_settings()
}

fn parse_config(text: &str) -> Result<DocumentMut, AppError> {
    if text.trim().is_empty() {
        return Ok(DocumentMut::new());
    }
    text.parse::<DocumentMut>()
        .map_err(|error| AppError::Config(format!("Invalid Codex config.toml: {error}")))
}

fn setting_item<'a>(doc: &'a DocumentMut, path: &[&str]) -> Option<&'a Item> {
    let (last, parents) = path.split_last()?;
    let mut current: &dyn toml_edit::TableLike = doc.as_table();
    for parent in parents {
        current = current.get(parent)?.as_table_like()?;
    }
    current.get(last)
}

fn settings_from_text(text: &str) -> Result<CodexGlobalSettings, AppError> {
    let doc = parse_config(text)?;
    let approval = setting_item(&doc, &["approval_policy"]);
    let approval_policy = approval
        .and_then(Item::as_value)
        .and_then(toml_edit::Value::as_str)
        .map(str::to_string);
    let approval_policy_raw_toml = approval
        .filter(|item| item.as_value().and_then(toml_edit::Value::as_str).is_none())
        .map(|item| {
            let mut item = item.clone();
            if let Item::Value(value) = &mut item {
                value.decor_mut().clear();
            }
            item.to_string().trim().to_string()
        });
    let agents = setting_item(&doc, &["agents"]).and_then(Item::as_table_like);
    let features = setting_item(&doc, &["features"])
        .and_then(Item::as_table_like)
        .map(|table| {
            table
                .iter()
                .filter_map(|(key, item)| {
                    item.as_value()
                        .and_then(toml_edit::Value::as_bool)
                        .map(|enabled| (key.to_string(), enabled))
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(CodexGlobalSettings {
        approval_policy,
        approval_policy_raw_toml,
        sandbox_mode: string_at(&doc, &["sandbox_mode"]),
        personality: string_at(&doc, &["personality"]),
        service_tier: string_at(&doc, &["service_tier"]),
        agents_enabled: agents
            .and_then(|table| table.get("enabled"))
            .and_then(Item::as_value)
            .and_then(toml_edit::Value::as_bool),
        max_concurrent_threads_per_session: agents
            .and_then(|table| table.get("max_concurrent_threads_per_session"))
            .and_then(Item::as_value)
            .and_then(toml_edit::Value::as_integer),
        legacy_max_threads: agents
            .and_then(|table| table.get("max_threads"))
            .and_then(Item::as_value)
            .and_then(toml_edit::Value::as_integer),
        features,
    })
}

fn string_at(doc: &DocumentMut, path: &[&str]) -> Option<String> {
    setting_item(doc, path)
        .and_then(Item::as_value)
        .and_then(toml_edit::Value::as_str)
        .map(str::to_string)
}

fn build_patch(changes: &[CodexGlobalSettingChange]) -> Result<TomlPatch, AppError> {
    let mut patch = TomlPatch::default();
    for change in changes {
        if change.path.is_empty() {
            return Err(AppError::InvalidInput(
                "Codex setting path cannot be empty".into(),
            ));
        }
        let path = change.path.iter().map(String::as_str).collect::<Vec<_>>();
        let key_path = KeyPath::new(&path);
        let expected_kind = match path.as_slice() {
            ["approval_policy"] => "string",
            ["sandbox_mode" | "personality" | "service_tier"] => "string",
            ["agents", "enabled"] => "boolean",
            [
                "agents",
                "max_concurrent_threads_per_session" | "max_threads",
            ] => "integer",
            ["features", feature] if valid_feature_key(feature) => "boolean",
            _ => {
                return Err(AppError::InvalidInput(format!(
                    "Unsupported Codex global setting path: {}",
                    change.path.join(".")
                )));
            }
        };

        let item = change
            .value
            .as_ref()
            .map(|value| match (expected_kind, value) {
                ("string", CodexGlobalSettingValue::String(value))
                    if valid_string_value(&path, value) =>
                {
                    Ok(toml_edit::value(value))
                }
                ("string", CodexGlobalSettingValue::String(_)) => {
                    Err(AppError::InvalidInput(format!(
                        "Unsupported value for Codex setting {}",
                        change.path.join(".")
                    )))
                }
                ("boolean", CodexGlobalSettingValue::Boolean(value)) => {
                    Ok(toml_edit::value(*value))
                }
                ("integer", CodexGlobalSettingValue::Integer(value)) if *value > 0 => {
                    Ok(toml_edit::value(*value))
                }
                ("integer", CodexGlobalSettingValue::Integer(_)) => Err(AppError::InvalidInput(
                    "Agent concurrency values must be positive integers".into(),
                )),
                _ => Err(AppError::InvalidInput(format!(
                    "Invalid value type for Codex setting {}",
                    change.path.join(".")
                ))),
            })
            .transpose()?;

        if let Some(item) = item {
            patch.set.push((key_path, item));
        } else {
            patch.remove.push(key_path);
        }
    }
    Ok(patch)
}

fn valid_feature_key(key: &str) -> bool {
    !key.trim().is_empty()
        && key.trim() == key
        && key.len() <= 128
        && !key
            .chars()
            .any(|character| character == '\0' || character == '\n' || character == '\r')
}

fn valid_string_value(path: &[&str], value: &str) -> bool {
    let allowed: &[&str] = match path {
        ["approval_policy"] => &["on-request", "never"],
        ["sandbox_mode"] => &["read-only", "workspace-write", "danger-full-access"],
        ["personality"] => &["none", "friendly", "pragmatic"],
        ["service_tier"] => &["fast"],
        _ => return false,
    };
    allowed.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::patch::LivePatch;

    fn change(path: &[&str], value: Option<CodexGlobalSettingValue>) -> CodexGlobalSettingChange {
        CodexGlobalSettingChange {
            path: path.iter().map(|segment| (*segment).to_string()).collect(),
            value,
        }
    }

    fn apply(before: &str, changes: &[CodexGlobalSettingChange]) -> String {
        let patch = build_patch(changes).expect("valid patch");
        let bytes = patch
            .apply(Path::new("config.toml"), Some(before.as_bytes()))
            .expect("apply patch");
        String::from_utf8(bytes).expect("utf8")
    }

    #[test]
    fn reads_only_structured_global_fields_and_keeps_advanced_policy_value() {
        let settings = settings_from_text(
            "# local note\napproval_policy = { reject = { mcp = true } }\nmodel = \"gpt-5\"\n[agents]\nenabled = false\nmax_concurrent_threads_per_session = 5\nmax_threads = 3\n[features]\nweb_search = true\nunknown_feature = false\ncustom = { enabled = true }\n[model_providers.private]\nexperimental_bearer_token = \"secret\"\n",
        )
        .unwrap();
        assert_eq!(settings.approval_policy, None);
        assert_eq!(
            settings.approval_policy_raw_toml.as_deref(),
            Some("{ reject = { mcp = true } }")
        );
        assert_eq!(settings.agents_enabled, Some(false));
        assert_eq!(settings.max_concurrent_threads_per_session, Some(5));
        assert_eq!(settings.legacy_max_threads, Some(3));
        assert_eq!(settings.features["web_search"], true);
        assert_eq!(settings.features["unknown_feature"], false);
        assert!(!serde_json::to_string(&settings).unwrap().contains("secret"));
    }

    #[test]
    fn structured_updates_preserve_unrelated_toml_and_comments() {
        let before = "# Keep this note\nmodel = \"gpt-5\"\napproval_policy = \"never\" # user policy\n\n[features]\nold_flag = true # keep flag\ncustom = { enabled = true }\n\n[agents]\nenabled = true\nmax_threads = 2\n\n[model_providers.custom]\nexperimental_bearer_token = \"private-token\"\n";
        let after = apply(
            before,
            &[
                change(
                    &["sandbox_mode"],
                    Some(CodexGlobalSettingValue::String("workspace-write".into())),
                ),
                change(
                    &["agents", "enabled"],
                    Some(CodexGlobalSettingValue::Boolean(false)),
                ),
                change(
                    &["agents", "max_concurrent_threads_per_session"],
                    Some(CodexGlobalSettingValue::Integer(4)),
                ),
                change(
                    &["features", "new_flag"],
                    Some(CodexGlobalSettingValue::Boolean(true)),
                ),
            ],
        );
        assert!(after.starts_with(
            "# Keep this note\nmodel = \"gpt-5\"\napproval_policy = \"never\" # user policy\n"
        ));
        assert!(after.contains("old_flag = true # keep flag"));
        assert!(after.contains("custom = { enabled = true }"));
        assert!(after.contains("experimental_bearer_token = \"private-token\""));
        assert!(after.contains("sandbox_mode = \"workspace-write\""));
        assert!(after.contains("enabled = false"));
        assert!(after.contains("max_concurrent_threads_per_session = 4"));
        assert!(after.contains("new_flag = true"));
    }

    #[test]
    fn removing_optional_fields_keeps_other_features_and_legacy_agents_fields() {
        let before = "approval_policy = \"on-request\"\npersonality = \"friendly\"\n[agents]\nenabled = true\nmax_threads = 2\n[features]\nkeep = true\nremove_me = false\n";
        let after = apply(
            before,
            &[
                change(&["approval_policy"], None),
                change(&["personality"], None),
                change(&["features", "remove_me"], None),
            ],
        );
        assert!(!after.contains("approval_policy"));
        assert!(!after.contains("personality"));
        assert!(!after.contains("remove_me"));
        assert!(after.contains("keep = true"));
        assert!(after.contains("max_threads = 2"));
    }

    #[test]
    fn rejects_provider_and_project_scoped_paths() {
        for path in [
            ["model_providers", "custom"].as_slice(),
            ["profiles", "work"].as_slice(),
        ] {
            let result = build_patch(&[change(
                path,
                Some(CodexGlobalSettingValue::String("bad".into())),
            )]);
            assert!(result.is_err());
        }
    }

    #[test]
    fn rejects_unsupported_simple_enum_values() {
        for (path, value) in [
            (&["approval_policy"][..], "granular"),
            (&["sandbox_mode"][..], "unknown-sandbox"),
            (&["personality"][..], "unknown-personality"),
            (&["service_tier"][..], "default"),
        ] {
            assert!(
                build_patch(&[change(
                    path,
                    Some(CodexGlobalSettingValue::String(value.into()))
                )])
                .is_err()
            );
        }
    }
}
