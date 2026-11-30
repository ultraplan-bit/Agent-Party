//! 供应商跨profile一致性检查与凭据/配置的一次提交。

use super::credentials::credential_document_from;
use super::entries;
use super::file_transaction::edit_files_and_commit;
use super::providers::{ensure_providers_not_shadowed, native_provider, provider_entry};
use super::yaml_patch::replace_entry;
use super::{config_path, credentials_path, home_patch_path, profile_name, target_paths};
use crate::error::AppError;
use serde_json::json;
use serde_json::Value;
use serde_yaml::Value as Yaml;
use std::path::Path;
use std::path::PathBuf;

pub(super) fn update_provider(
    text: &str,
    id: &str,
    config: Option<Value>,
    create: bool,
) -> Result<String, AppError> {
    let mut entry = provider_entry(text)?;
    let providers = entry["config"]["providers"].as_mapping_mut().unwrap();
    if config.is_none() && !providers.contains_key(Yaml::from(id)) {
        return Ok(text.to_owned());
    }
    if create && providers.contains_key(Yaml::from(id)) {
        return Err(AppError::Conflict(format!(
            "DeepSeek Harness provider '{id}' already exists"
        )));
    }
    if let Some(config) = config {
        providers.insert(
            id.into(),
            serde_yaml::to_value(config).map_err(|error| AppError::Config(error.to_string()))?,
        );
    } else {
        providers.remove(Yaml::from(id));
    }
    replace_entry(text, "llm-pi-ai", Some(entry))
}

/// The shipped `headless` profile disables the managed credential store and resolves keys only
/// from the launch environment and `.env` files, so a node whose key lives only in
/// `.credentials.yaml` fails with `MISSING_CREDENTIAL` there. Restore the store with the row
/// DSH's headless README documents, unless the profile already decides about `credentials`.
/// Restoring it makes stored keys outrank exported variables in headless, as in every other
/// profile.
pub(super) fn restore_headless_credentials(
    path: &Path,
    text: &str,
    native: &Value,
    credentials_text: &str,
) -> Result<String, AppError> {
    let stored = native
        .get("apiKeyEnv")
        .and_then(Value::as_str)
        .is_some_and(|reference| {
            credential_document_from(credentials_text)
                .is_ok_and(|credentials| credentials["refs"][reference].is_string())
        });
    if profile_name(path) != "headless"
        || !stored
        || entries(text)?
            .iter()
            .any(|entry| entry["id"].as_str() == Some("credentials"))
    {
        return Ok(text.to_owned());
    }
    let row = serde_yaml::to_value(json!({"id":"credentials","disabled":false})).unwrap();
    replace_entry(text, "credentials", Some(row))
}

/// Add, edit or remove one provider in every target profile together with its credential, as
/// one change ([`edit_files_and_commit`]).
pub(crate) fn save_and_commit<T>(
    id: &str,
    config: Option<Value>,
    create: bool,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    if config.is_some() {
        ensure_providers_not_shadowed(&home_patch_path())?;
    }
    save_paths_and_commit(
        &target_paths(),
        &credentials_path(),
        id,
        config,
        create,
        commit,
    )
}

pub(super) fn save_paths_and_commit<T>(
    paths: &[PathBuf],
    credentials_path: &Path,
    id: &str,
    config: Option<Value>,
    create: bool,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let Some(config) = config else {
        let existing: Vec<_> = paths.iter().filter(|path| path.exists()).cloned().collect();
        if existing.is_empty() {
            return commit();
        }
        // 删除也只和“真正存在的这些文件”比，索引必须按这批文件重算
        let authoritative = authoritative_index(&existing);
        return edit_files_and_commit(
            &existing,
            |texts| {
                ensure_provider_copies_agree(&existing, authoritative, texts, id)?;
                texts
                    .iter()
                    .map(|text| update_provider(text, id, None, false))
                    .collect()
            },
            commit,
        );
    };
    let mut files = vec![credentials_path.to_path_buf()];
    files.extend(paths.iter().cloned());
    let authoritative = authoritative_index(paths);
    edit_files_and_commit(
        &files,
        |texts| {
            let profile_texts = &texts[1..];
            if create {
                ensure_provider_key_is_free(paths, profile_texts, id)?;
            } else {
                ensure_provider_copies_agree(paths, authoritative, profile_texts, id)?;
            }
            let (credentials, native) = native_provider(id, &config, &texts[0])?;
            let mut next = vec![];
            for (path, text) in paths.iter().zip(profile_texts) {
                let text = update_provider(text, id, Some(native.clone()), create)?;
                next.push(restore_headless_credentials(
                    path,
                    &text,
                    &native,
                    &credentials,
                )?);
            }
            next.insert(0, credentials);
            Ok(next)
        },
        commit,
    )
}

/// Position of the authoritative profile ([`config_path`]) among `paths`.
///
/// Every target profile is written, but only the authoritative one defines what Agent Party shows,
/// so its copy is the reference the others are compared against. Tests that pass a single
/// arbitrary path fall back to it.
pub(super) fn authoritative_index(paths: &[PathBuf]) -> usize {
    let authoritative = config_path();
    paths
        .iter()
        .position(|path| *path == authoritative)
        .unwrap_or(0)
}

/// The `llm-pi-ai` provider node stored under `id` in one profile, if any.
pub(super) fn existing_provider_node(text: &str, id: &str) -> Result<Option<Yaml>, AppError> {
    Ok(provider_entry(text)?["config"]["providers"]
        .get(id)
        .cloned())
}

/// Refuse to write when another profile holds a *different* version of the same provider.
///
/// Agent Party only knows the authoritative copy, so rewriting the others would silently discard
/// whatever the user changed natively in DSH (a different endpoint, models or credential
/// reference). Refuse instead, and name the profile that has to be reconciled.
pub(super) fn ensure_provider_copies_agree(
    paths: &[PathBuf],
    authoritative: usize,
    texts: &[String],
    id: &str,
) -> Result<(), AppError> {
    let Some(source) = texts
        .get(authoritative)
        .map(|text| existing_provider_node(text, id))
        .transpose()?
        .flatten()
    else {
        return Ok(());
    };
    for (index, text) in texts.iter().enumerate() {
        if index == authoritative {
            continue;
        }
        if existing_provider_node(text, id)?.is_some_and(|copy| copy != source) {
            return Err(diverged_provider_error(
                id,
                paths.get(index),
                paths.get(authoritative),
            ));
        }
    }
    Ok(())
}

pub(super) fn diverged_provider_error(
    id: &str,
    other: Option<&PathBuf>,
    source: Option<&PathBuf>,
) -> AppError {
    let other = other.map(|path| profile_name(path)).unwrap_or_default();
    let source = source.map(|path| profile_name(path)).unwrap_or_default();
    AppError::localized(
        "dsh.provider_diverged",
        format!(
            "供应商 '{id}' 在 profile '{other}' 里的内容与 '{source}' 不同；Agent Party 只认得 '{source}' 的那份，改写会覆盖你在 DeepSeek Harness 里对 '{other}' 做的修改。请先在 DeepSeek Harness 里把两者改成一致，或手动编辑 profiles/{other}/cordis.patch.yml。"
        ),
        format!(
            "Provider '{id}' differs between the '{other}' and '{source}' profiles; Agent Party only knows the '{source}' copy, so writing would discard your changes in '{other}'. Make them identical in DeepSeek Harness, or edit profiles/{other}/cordis.patch.yml directly."
        ),
    )
}

/// Refuse to add a provider whose key is already used by any profile, naming which one.
pub(super) fn ensure_provider_key_is_free(
    paths: &[PathBuf],
    texts: &[String],
    id: &str,
) -> Result<(), AppError> {
    for (index, text) in texts.iter().enumerate() {
        if existing_provider_node(text, id)?.is_some() {
            let name = paths
                .get(index)
                .map(|path| profile_name(path))
                .unwrap_or_default();
            return Err(AppError::localized(
                "dsh.provider_key_taken",
                format!("供应商 key '{id}' 已经在 profile '{name}' 里被占用；请改用一个新 key，或先在那个 profile 里移除它。"),
                format!("Provider key '{id}' is already used by the '{name}' profile; choose another key, or remove it from that profile first."),
            ));
        }
    }
    Ok(())
}

pub(crate) fn set_provider(id: &str, config: Value) -> Result<(), AppError> {
    save_and_commit(id, Some(config), false, || Ok(()))
}
