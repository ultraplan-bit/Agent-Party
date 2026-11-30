//! 按原生profile收据首次同步已管理的供应商和MCP。

use super::file_transaction::edit_files_and_commit;
use super::mcp::{existing_mcp_entry, insert_mcp_entry, mcp_edit, validate_mcp_spec};
use super::provider_sync::{existing_provider_node, restore_headless_credentials, update_provider};
use super::providers::native_provider;
use super::{credentials_path, data_dir, profile_name, read_text, target_paths};
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::Value;
use std::path::PathBuf;

/// Seed a newly encountered profile once. Keep the receipt beside the native profiles, rather
/// than in the cloud-synced database: deleting every managed node in DSH must not cause a later
/// startup to restore it. Profiles, credentials and the receipt are committed together.
pub(crate) fn initialize_profiles(
    providers: &IndexMap<String, Value>,
    servers: &IndexMap<String, Value>,
) -> Result<(), AppError> {
    initialize_profiles_and_commit(providers, servers, || Ok(()))
}

/// Whether some target profile has not been seeded yet. Lets a caller that can't build the full
/// seed (an unreadable managed row) defer only when there is a profile it would actually miss.
pub(crate) fn has_uninitialized_profiles() -> Result<bool, AppError> {
    let initialized = parse_profile_receipt(&read_text(&profile_receipt_path())?)?;
    Ok(target_paths()
        .iter()
        .any(|path| !initialized.contains(&profile_name(path))))
}

pub(super) fn profile_receipt_path() -> PathBuf {
    data_dir().join(".agent-party-profile-sync.json")
}

pub(super) fn parse_profile_receipt(text: &str) -> Result<Vec<String>, AppError> {
    if text.trim().is_empty() {
        Ok(vec![])
    } else {
        serde_json::from_str(text)
            .map_err(|_| AppError::Config("Invalid DeepSeek Harness profile sync receipt".into()))
    }
}

pub(super) fn initialize_profiles_and_commit<T>(
    providers: &IndexMap<String, Value>,
    servers: &IndexMap<String, Value>,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    if providers.is_empty() && servers.is_empty() {
        return commit();
    }
    let profiles = target_paths();
    let receipt = profile_receipt_path();
    let parse_receipt = parse_profile_receipt;
    let initialized = parse_receipt(&read_text(&receipt)?)?;
    if profiles
        .iter()
        .all(|path| initialized.contains(&profile_name(path)))
    {
        return commit();
    }
    let mut files = vec![credentials_path()];
    files.extend(profiles.iter().cloned());
    // Write the receipt last, after every native file has been written successfully.
    files.push(receipt);
    edit_files_and_commit(
        &files,
        |texts| {
            let mut initialized = parse_receipt(&texts[profiles.len() + 1])?;
            let mut next = texts.to_vec();
            for (index, path) in profiles.iter().enumerate() {
                let name = profile_name(path);
                if initialized.contains(&name) {
                    continue;
                }
                let text = &texts[index + 1];
                let has_providers = providers.keys().try_fold(false, |found, id| {
                    Ok::<_, AppError>(found || existing_provider_node(text, id)?.is_some())
                })?;
                let has_servers = servers.keys().try_fold(false, |found, id| {
                    Ok::<_, AppError>(found || existing_mcp_entry(text, id)?.is_some())
                })?;
                if !has_providers && !providers.is_empty() {
                    // Copying managed nodes into a new profile is not a user edit: a home-level
                    // llm-pi-ai config hides them until it is removed, but refusing here would
                    // fail every startup without ever writing the receipt.
                    for (id, config) in providers {
                        // Prefer the existing native node, including its credential reference.
                        // A stale database row must not overwrite a key edited in DSH.
                        let mut native = None;
                        for source in &texts[1..=profiles.len()] {
                            if let Some(node) = existing_provider_node(source, id)? {
                                let node = serde_json::to_value(node).map_err(|_| {
                                    AppError::Config(format!(
                                        "Provider '{id}' contains dynamic YAML; edit it in DeepSeek Harness"
                                    ))
                                })?;
                                // Validate the original text too: serde_yaml can drop !!js tags.
                                update_provider(source, id, Some(node.clone()), false)?;
                                native = Some(node);
                                break;
                            }
                        }
                        let native = match native {
                            Some(native) => native,
                            None => {
                                let (credentials, native) = native_provider(id, config, &next[0])?;
                                next[0] = credentials;
                                native
                            }
                        };
                        let text =
                            update_provider(&next[index + 1], id, Some(native.clone()), true)?;
                        next[index + 1] =
                            restore_headless_credentials(path, &text, &native, &next[0])?;
                    }
                }
                if !has_servers {
                    for (id, spec) in servers {
                        validate_mcp_spec(id, spec)?;
                        let mut source = None;
                        for text in &texts[1..=profiles.len()] {
                            if let Some(entry) = existing_mcp_entry(text, id)? {
                                // Apply the same tag/anchor checks as an explicit native edit.
                                mcp_edit(text, id, Some(spec))?;
                                source = Some(entry);
                                break;
                            }
                        }
                        next[index + 1] = match source {
                            Some(source) => insert_mcp_entry(&next[index + 1], &source)?,
                            None => mcp_edit(&next[index + 1], id, Some(spec))?,
                        };
                    }
                }
                initialized.push(name);
            }
            next[profiles.len() + 1] = serde_json::to_string(&initialized)
                .map_err(|error| AppError::Config(error.to_string()))?;
            Ok(next)
        },
        commit,
    )
}
