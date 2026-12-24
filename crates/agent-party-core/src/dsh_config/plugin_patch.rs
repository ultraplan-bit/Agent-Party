//! 原子挂载/卸载 DeepSeek Harness 运行时 Cordis 插件（`- insert:` 节点）。
//!
//! 复用 `dsh_config` 原生 `FileLock` 与 `yaml_patch` 事务层，确保与 Provider/MCP
//! 写入共享同一把锁，且不破坏用户已有的 `!!js` 标签、锚点与注释。

use super::file_transaction::edit_files_and_commit;
use super::mcp::plugin_entries;
use super::yaml_patch::{replace_entry, replace_patch};
use super::{entries, path_identity, profile_dir, profile_path, read_text};
use crate::error::AppError;
use serde_json::Value as JsonValue;
use serde_yaml::{Mapping, Value as Yaml};
use std::path::PathBuf;

/// 检查的 DSH profile 列表：兼容 Agent Party 管理的 4 个 profile 与 SDK profile。
const PLUGIN_PROFILES: [&str; 5] = ["web", "desktop", "headless", "acp", "sdk"];

/// 返回本机已实际初始化（存在 `package.json`）的 DSH profile 名称。
pub fn live_profile_names() -> Vec<&'static str> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut names = Vec::new();
    for name in PLUGIN_PROFILES {
        let dir = profile_dir(name);
        if !dir.join("package.json").exists() {
            continue;
        }
        let identity = path_identity(&profile_path(name));
        if seen.contains(&identity) {
            continue;
        }
        seen.push(identity);
        names.push(name);
    }
    names
}

fn live_profile_patch_paths() -> Vec<PathBuf> {
    live_profile_names().into_iter().map(profile_path).collect()
}

fn existing_profile_patch_paths() -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut paths = Vec::new();
    for name in PLUGIN_PROFILES {
        let path = profile_path(name);
        if !path.exists() {
            continue;
        }
        let identity = path_identity(&path);
        if seen.contains(&identity) {
            continue;
        }
        seen.push(identity);
        paths.push(path);
    }
    paths
}

/// 检测是否至少有一个已初始化的 DSH profile 挂载了指定 `plugin_id` 且指向 `expected_specifier`。
pub fn has_runtime_plugin(plugin_id: &str, expected_specifier: &str) -> bool {
    let paths = live_profile_patch_paths();
    if paths.is_empty() {
        return false;
    }
    paths.iter().any(|path| {
        let Ok(text) = read_text(path) else {
            return false;
        };
        let Ok(parsed) = entries(&text) else {
            return false;
        };
        let found = plugin_entries(&parsed).any(|(_, _, entry)| {
            entry["id"].as_str() == Some(plugin_id)
                && entry["name"].as_str() == Some(expected_specifier)
        });
        found
    })
}

/// 原子挂载（`Some(specifier)`）或卸载（`None`）一个运行时 Cordis 插件条目。
/// 返回实际更新的 profile 名称列表。
pub fn sync_runtime_plugin(
    plugin_id: &str,
    specifier: Option<&str>,
) -> Result<Vec<String>, AppError> {
    let paths = if specifier.is_some() {
        let live = live_profile_patch_paths();
        if live.is_empty() {
            return Err(AppError::localized(
                "dsh.no_live_profiles",
                "未找到已初始化的 DeepSeek Harness profile（~/.dsh/profiles/*/package.json），请先启动一次 DeepSeek Harness 后再启用",
                "No initialized DeepSeek Harness profile found (~/.dsh/profiles/*/package.json). Launch DeepSeek Harness once before enabling.",
            ));
        }
        live
    } else {
        existing_profile_patch_paths()
    };

    if paths.is_empty() {
        return Ok(Vec::new());
    }

    let updated_names: Vec<String> = paths.iter().map(|path| super::profile_name(path)).collect();

    edit_files_and_commit(
        &paths,
        |texts| {
            texts
                .iter()
                .map(|text| edit_plugin_entry(text, plugin_id, specifier))
                .collect()
        },
        || Ok(()),
    )?;

    Ok(updated_names)
}

#[cfg(test)]
pub fn sync_runtime_plugin_for_test_edit(
    text: &str,
    plugin_id: &str,
    specifier: Option<&str>,
) -> String {
    edit_plugin_entry(text, plugin_id, specifier).expect("edit_plugin_entry")
}

pub fn edit_plugin_entry(
    text: &str,
    plugin_id: &str,
    specifier: Option<&str>,
) -> Result<String, AppError> {
    let parsed = entries(text)?;
    let matches: Vec<(usize, Option<usize>)> = plugin_entries(&parsed)
        .filter(|(_, _, entry)| entry["id"].as_str() == Some(plugin_id))
        .map(|(patch_idx, insert_idx, _)| (patch_idx, insert_idx))
        .collect();

    let Some(specifier) = specifier else {
        if matches.is_empty() {
            return Ok(text.to_owned());
        }
        // 从后往前删除，保证索引稳定
        let mut current = text.to_owned();
        for (patch_idx, insert_idx) in matches.into_iter().rev() {
            let latest = entries(&current)?;
            current = remove_at(&current, &latest, patch_idx, insert_idx)?;
        }
        return Ok(current);
    };

    let mut entry_map = Mapping::new();
    entry_map.insert(Yaml::from("id"), Yaml::from(plugin_id));
    entry_map.insert(Yaml::from("name"), Yaml::from(specifier));
    let new_entry = Yaml::Mapping(entry_map);

    if let Some(&(patch_idx, insert_idx)) = matches.first() {
        // 如果已存在多个重复条目，先删掉多余的，再就地更新第一条
        let mut current = text.to_owned();
        for (extra_patch, extra_insert) in matches.into_iter().skip(1).rev() {
            let latest = entries(&current)?;
            current = remove_at(&current, &latest, extra_patch, extra_insert)?;
        }
        let latest = entries(&current)?;
        return replace_at(&current, &latest, patch_idx, insert_idx, new_entry);
    }

    let mut patch_map = Mapping::new();
    patch_map.insert(Yaml::from("insert"), Yaml::Sequence(vec![new_entry]));
    replace_patch(text, &parsed, None, Some(Yaml::Mapping(patch_map)))
}

fn replace_at(
    text: &str,
    parsed: &[Yaml],
    patch_idx: usize,
    insert_idx: Option<usize>,
    entry: Yaml,
) -> Result<String, AppError> {
    match insert_idx {
        None => replace_patch(text, parsed, Some(patch_idx), Some(entry)),
        Some(idx) => {
            let mut patch = parsed[patch_idx].clone();
            if let Some(seq) = patch["insert"].as_sequence_mut() {
                if idx < seq.len() {
                    seq[idx] = entry;
                }
            }
            replace_patch(text, parsed, Some(patch_idx), Some(patch))
        }
    }
}

fn remove_at(
    text: &str,
    parsed: &[Yaml],
    patch_idx: usize,
    insert_idx: Option<usize>,
) -> Result<String, AppError> {
    match insert_idx {
        None => replace_patch(text, parsed, Some(patch_idx), None),
        Some(idx) => {
            let mut patch = parsed[patch_idx].clone();
            let remaining = if let Some(seq) = patch["insert"].as_sequence_mut() {
                if idx < seq.len() {
                    seq.remove(idx);
                }
                seq.len()
            } else {
                0
            };
            if remaining == 0 {
                replace_patch(text, parsed, Some(patch_idx), None)
            } else {
                replace_patch(text, parsed, Some(patch_idx), Some(patch))
            }
        }
    }
}

const PLUGIN_MARKET_ENTRY_ID: &str = "plugin-market";

/// 持 DSH 原生 `package.json.lock` 文件锁并原子编辑指定 profile 的 `package.json`。
pub fn edit_profile_package_json(
    profile: &str,
    edit: impl FnOnce(&mut JsonValue) -> Result<bool, AppError>,
) -> Result<bool, AppError> {
    let pkg_path = profile_dir(profile).join("package.json");
    if !pkg_path.exists() {
        return Err(AppError::Config(format!(
            "DeepSeek Harness profile '{profile}' is not initialized ({})",
            pkg_path.display()
        )));
    }
    let mut changed = false;
    edit_files_and_commit(
        std::slice::from_ref(&pkg_path),
        |texts| {
            let current = &texts[0];
            if current.trim().is_empty() {
                return Err(AppError::Config(format!(
                    "DeepSeek Harness profile '{profile}' package.json is empty"
                )));
            }
            let mut value: JsonValue = serde_json::from_str(current).map_err(|err| {
                AppError::Config(format!(
                    "Invalid DeepSeek Harness profile '{profile}' package.json: {err}"
                ))
            })?;
            if edit(&mut value)? {
                changed = true;
                let mut serialized = serde_json::to_string_pretty(&value)
                    .map_err(|err| AppError::Config(err.to_string()))?;
                serialized.push('\n');
                Ok(vec![serialized])
            } else {
                Ok(vec![current.clone()])
            }
        },
        || Ok(()),
    )?;
    Ok(changed)
}

/// 从 `cordis.patch.yml` 文本提取 `id: plugin-market` 节点的 `config.indexes` 列表。
pub fn parse_market_indexes_from_yaml(text: &str) -> Result<Vec<String>, AppError> {
    let parsed = entries(text)?;
    let mut urls = Vec::new();
    for entry in &parsed {
        if entry["id"].as_str() != Some(PLUGIN_MARKET_ENTRY_ID) {
            continue;
        }
        let Some(seq) = entry["config"]["indexes"].as_sequence() else {
            continue;
        };
        for item in seq {
            if let Some(url) = item.as_str().map(str::trim).filter(|u| !u.is_empty()) {
                if !urls.iter().any(|existing: &String| existing == url) {
                    urls.push(url.to_string());
                }
            }
        }
    }
    Ok(urls)
}

/// 更新 `cordis.patch.yml` 文本中 `id: plugin-market` 节点的 `config.indexes`，保留其余节点与 `!!js` 标签。
pub fn edit_market_indexes_in_yaml(
    text: &str,
    indexes: &[String],
) -> Result<(String, bool), AppError> {
    let existing = parse_market_indexes_from_yaml(text)?;
    if existing == indexes {
        return Ok((text.to_owned(), false));
    }

    let parsed = entries(text)?;
    let current_entry = parsed
        .iter()
        .find(|entry| entry["id"].as_str() == Some(PLUGIN_MARKET_ENTRY_ID))
        .cloned();

    let next_entry = if indexes.is_empty() {
        match current_entry {
            None => None,
            Some(mut entry) => {
                if let Some(config) = entry
                    .as_mapping_mut()
                    .and_then(|map| map.get_mut(Yaml::from("config")))
                    .and_then(Yaml::as_mapping_mut)
                {
                    config.remove(Yaml::from("indexes"));
                    if config.is_empty() {
                        if let Some(map) = entry.as_mapping_mut() {
                            map.remove(Yaml::from("config"));
                        }
                    }
                }
                let only_id = entry
                    .as_mapping()
                    .is_some_and(|map| map.len() == 1 && map.contains_key(Yaml::from("id")));
                if only_id {
                    None
                } else {
                    Some(entry)
                }
            }
        }
    } else {
        let mut entry = current_entry.unwrap_or_else(|| {
            let mut map = Mapping::new();
            map.insert(Yaml::from("id"), Yaml::from(PLUGIN_MARKET_ENTRY_ID));
            Yaml::Mapping(map)
        });
        let map = entry.as_mapping_mut().ok_or_else(|| {
            AppError::Config("DeepSeek Harness plugin-market entry must be a mapping".into())
        })?;
        let config_key = Yaml::from("config");
        if !map.contains_key(&config_key) {
            map.insert(config_key.clone(), Yaml::Mapping(Mapping::new()));
        }
        let config = map
            .get_mut(&config_key)
            .and_then(Yaml::as_mapping_mut)
            .ok_or_else(|| {
                AppError::Config(
                    "DeepSeek Harness plugin-market config must be a YAML mapping".into(),
                )
            })?;
        let seq = indexes
            .iter()
            .map(|url| Yaml::from(url.as_str()))
            .collect::<Vec<_>>();
        config.insert(Yaml::from("indexes"), Yaml::Sequence(seq));
        Some(entry)
    };

    let updated = replace_entry(text, PLUGIN_MARKET_ENTRY_ID, next_entry)?;
    Ok((updated, true))
}

/// 读取指定 profile 的自定义插件市场索引 URL 列表（与 DSH 原生 `@deepseek-ai/dsh-plugin-market` 互通）。
pub fn read_profile_market_indexes(profile: &str) -> Result<Vec<String>, AppError> {
    let path = profile_path(profile);
    let text = read_text(&path)?;
    parse_market_indexes_from_yaml(&text)
}

/// 原子写入指定 profile 的自定义插件市场索引 URL 列表。
pub fn write_profile_market_indexes(profile: &str, indexes: &[String]) -> Result<bool, AppError> {
    let path = profile_path(profile);
    let mut changed = false;
    edit_files_and_commit(
        &[path],
        |texts| {
            let (next, did_change) = edit_market_indexes_in_yaml(&texts[0], indexes)?;
            changed = did_change;
            Ok(vec![next])
        },
        || Ok(()),
    )?;
    Ok(changed)
}
