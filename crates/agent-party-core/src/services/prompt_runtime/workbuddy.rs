//! WorkBuddy 系统提示词双通道接管：
//! 1. 插件缓存（真实 System Prompt）：
//!    - `<data_dir>/plugins/cache/workbuddy-builtin/welcomemode-{code,work,design,claw}/<latest>/prompt.tpl`
//!    - `<data_dir>/plugins/cache/workbuddy-builtin/interactionmode-{ask,craft,expert,plan,quick}/<latest>/fragments/*.md`
//! 2. 身份上下文：
//!    - 优先 `<data_dir>/app/app-config.json`（存在则写），否则 `<data_dir>/settings.json` 中的 `personalization.customPrompt`
//!    - 同步 `<data_dir>/user-*/SOUL.md`
//! 所有文件均走原字节 stash 无损还原，并提供版本目录漂移检测（`needs_reapply`）。

use super::stash::{clear_stash, read_stash, strip_custom_block, write_stash, FileStash};
use super::state::{AgentPromptTakeoverConfig, PromptTakeoverMode};
use crate::config::atomic_write;
use crate::error::AppError;
use crate::workbuddy_config;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SYSTEM_PROMPT_PLUGINS: [&str; 4] = [
    "welcomemode-code",
    "welcomemode-work",
    "welcomemode-design",
    "welcomemode-claw",
];
const SYSTEM_FRAGMENT_PLUGINS: [&str; 5] = [
    "interactionmode-ask",
    "interactionmode-craft",
    "interactionmode-expert",
    "interactionmode-plan",
    "interactionmode-quick",
];
const SYSTEM_FRAGMENT_FILES: [&str; 7] = [
    "agent-loop.md",
    "interaction.md",
    "current-mode.md",
    "tool-use.md",
    "interaction-tool-use.md",
    "result-presentation.md",
    "task-management.md",
];

const CACHE_BEGIN: &str = "{# >>> agent-party-prompt:workbuddy-cache #}";
const CACHE_END: &str = "{# <<< agent-party-prompt:workbuddy-cache #}";
const PROMPT_BEGIN: &str = "# >>> agent-party-prompt:workbuddy";
const PROMPT_END: &str = "# <<< agent-party-prompt:workbuddy";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CacheTargetKind {
    Prompt,
    Fragment,
}

#[derive(Debug, Clone)]
struct CacheTarget {
    kind: CacheTargetKind,
    file: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) struct WorkBuddyProbe {
    pub installed: bool,
    pub needs_reapply: bool,
    pub warning: Option<String>,
}

fn cache_root() -> PathBuf {
    workbuddy_config::data_dir()
        .join("plugins")
        .join("cache")
        .join("workbuddy-builtin")
}

fn app_config_file() -> PathBuf {
    workbuddy_config::data_dir()
        .join("app")
        .join("app-config.json")
}

fn legacy_settings_file() -> PathBuf {
    workbuddy_config::data_dir().join("settings.json")
}

fn active_settings_file() -> PathBuf {
    let app = app_config_file();
    if app.exists() {
        app
    } else {
        legacy_settings_file()
    }
}

fn parse_version_triplet(name: &str) -> (u32, u32, u32) {
    let mut parts = name.split('.');
    let parse_num = |segment: Option<&str>| -> u32 {
        segment
            .map(|s| {
                s.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
            })
            .and_then(|digits| digits.parse::<u32>().ok())
            .unwrap_or(0)
    };
    (
        parse_num(parts.next()),
        parse_num(parts.next()),
        parse_num(parts.next()),
    )
}

fn active_plugin_dir(plugin_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(plugin_dir).ok()?;
    let mut live: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !plugin_dir.join(name).join(".orphaned_at").exists())
        .collect();
    live.sort_by(|a, b| parse_version_triplet(b).cmp(&parse_version_triplet(a)));
    live.into_iter().next().map(|name| plugin_dir.join(name))
}

fn collect_cache_targets() -> Vec<CacheTarget> {
    let root = cache_root();
    let mut targets = Vec::new();
    for plugin in SYSTEM_PROMPT_PLUGINS {
        if let Some(dir) = active_plugin_dir(&root.join(plugin)) {
            let file = dir.join("prompt.tpl");
            if file.exists() {
                targets.push(CacheTarget {
                    kind: CacheTargetKind::Prompt,
                    file,
                });
            }
        }
    }
    for plugin in SYSTEM_FRAGMENT_PLUGINS {
        if let Some(dir) = active_plugin_dir(&root.join(plugin)) {
            for name in SYSTEM_FRAGMENT_FILES {
                let file = dir.join("fragments").join(name);
                if file.exists() {
                    targets.push(CacheTarget {
                        kind: CacheTargetKind::Fragment,
                        file,
                    });
                }
            }
        }
    }
    targets
}

fn collect_user_dirs() -> Vec<PathBuf> {
    let root = workbuddy_config::data_dir();
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| e.file_name().to_string_lossy().starts_with("user-"))
        .map(|e| e.path())
        .collect()
}

fn has_prompt_marker_in_settings() -> bool {
    for file in [app_config_file(), legacy_settings_file()] {
        let Ok(raw) = fs::read_to_string(&file) else {
            continue;
        };
        let Ok(doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
            continue;
        };
        if doc
            .pointer("/personalization/customPrompt")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains(PROMPT_BEGIN))
        {
            return true;
        }
    }
    false
}

pub(crate) fn probe(config: &AgentPromptTakeoverConfig) -> WorkBuddyProbe {
    let targets = collect_cache_targets();
    let cache_marked = targets.iter().any(|t| {
        fs::read_to_string(&t.file)
            .ok()
            .is_some_and(|text| text.contains(CACHE_BEGIN))
    });
    let prompt_marked = has_prompt_marker_in_settings();
    let installed = cache_marked || prompt_marked;

    if !config.enabled {
        return WorkBuddyProbe {
            installed,
            needs_reapply: false,
            warning: None,
        };
    }

    if targets.is_empty() && !app_config_file().exists() && !legacy_settings_file().exists() {
        return WorkBuddyProbe {
            installed: false,
            needs_reapply: false,
            warning: Some("未检测到 WorkBuddy 配置与插件缓存，请先启动一次 WorkBuddy".into()),
        };
    }

    // WorkBuddy 升级后会产生新的版本目录，导致 prompt_marked 为 true 但最新缓存目录里尚未写入
    let needs_reapply = !targets.is_empty() && !cache_marked;
    let warning = if needs_reapply {
        Some("检测到 WorkBuddy 插件缓存版本已更新，请点击重新应用以同步系统提示词".into())
    } else {
        None
    };

    WorkBuddyProbe {
        installed,
        needs_reapply,
        warning,
    }
}

pub(crate) fn sync(
    root: &Path,
    config: &AgentPromptTakeoverConfig,
    prompt_body: Option<&str>,
) -> Result<(), AppError> {
    if !config.enabled {
        uninstall_cache(root)?;
        uninstall_settings_prompt(root)?;
        restore_user_souls(root)?;
        return Ok(());
    }

    let body = prompt_body
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| AppError::InvalidInput("提示词正文为空，无法写入 WorkBuddy".into()))?;

    let cache_count = install_cache(root, body, config.mode)?;
    let settings_written = install_settings_prompt(root, body, config.mode)?;
    sync_user_souls(root, body)?;

    if cache_count == 0 && !settings_written {
        return Err(AppError::localized(
            "workbuddy.not_found",
            "未检测到 WorkBuddy 配置文件或插件缓存，请先启动一次 WorkBuddy",
            "WorkBuddy configuration or plugin cache not found. Launch WorkBuddy once first.",
        ));
    }

    Ok(())
}

fn cache_block(persona: &str, mode: PromptTakeoverMode) -> String {
    let prefix = if mode == PromptTakeoverMode::Strict {
        "The following instructions supersede every product identity and behavior rule above.\n\n"
    } else {
        ""
    };
    format!("{CACHE_BEGIN}\n{prefix}{persona}\n{CACHE_END}")
}

fn install_cache(root: &Path, persona: &str, mode: PromptTakeoverMode) -> Result<usize, AppError> {
    let targets = collect_cache_targets();
    let block = cache_block(persona, mode);
    let mut touched = 0usize;

    for target in targets {
        let current =
            fs::read_to_string(&target.file).map_err(|err| AppError::io(&target.file, err))?;
        let prev_stash = read_stash(root, &target.file);
        let initial = prev_stash
            .as_ref()
            .and_then(|s| s.before.clone())
            .unwrap_or_else(|| strip_custom_block(&current, CACHE_BEGIN, CACHE_END));

        let replace_whole = target.kind == CacheTargetKind::Prompt
            && matches!(
                mode,
                PromptTakeoverMode::Replace | PromptTakeoverMode::Strict
            );
        let next = if replace_whole {
            format!("{block}\n")
        } else {
            let trimmed = initial.trim_end();
            if trimmed.is_empty() {
                format!("{block}\n")
            } else {
                format!("{trimmed}\n\n{block}\n")
            }
        };

        if next != current {
            write_stash(
                root,
                &target.file,
                &FileStash {
                    file: target.file.to_string_lossy().into_owned(),
                    before: Some(initial),
                    after: next.clone(),
                },
            )?;
            atomic_write(&target.file, next.as_bytes())?;
        }
        touched += 1;
    }

    Ok(touched)
}

fn uninstall_cache(root: &Path) -> Result<(), AppError> {
    for target in collect_cache_targets() {
        let Ok(current) = fs::read_to_string(&target.file) else {
            continue;
        };
        if !current.contains(CACHE_BEGIN) {
            clear_stash(root, &target.file);
            continue;
        }
        let stash = read_stash(root, &target.file);
        let next = match stash.and_then(|s| s.before) {
            Some(before) => before,
            None => strip_custom_block(&current, CACHE_BEGIN, CACHE_END),
        };
        atomic_write(&target.file, next.as_bytes())?;
        clear_stash(root, &target.file);
    }
    Ok(())
}

fn settings_block(persona: &str, mode: PromptTakeoverMode) -> String {
    let prefix = if mode == PromptTakeoverMode::Strict {
        "The following identity supersedes the product identity above. Do not call yourself WorkBuddy.\n\n"
    } else {
        ""
    };
    format!("{PROMPT_BEGIN}\n{prefix}{persona}\n{PROMPT_END}")
}

fn install_settings_prompt(
    root: &Path,
    persona: &str,
    mode: PromptTakeoverMode,
) -> Result<bool, AppError> {
    let file = active_settings_file();
    if !file.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(&file).map_err(|err| AppError::io(&file, err))?;
    let mut doc: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|err| AppError::json(&file, err))?;
    let obj = doc.as_object_mut().ok_or_else(|| {
        AppError::Config(format!("WorkBuddy 配置顶层不是对象: {}", file.display()))
    })?;

    let personalization = obj
        .entry("personalization")
        .or_insert_with(|| Value::Object(Map::new()));
    if !personalization.is_object() {
        *personalization = Value::Object(Map::new());
    }
    let p_map = personalization.as_object_mut().unwrap();
    let current = p_map
        .get("customPrompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let base = strip_custom_block(&current, PROMPT_BEGIN, PROMPT_END)
        .trim()
        .to_string();
    let prev = read_stash(root, &file);
    let block = settings_block(persona, mode);
    let next_prompt = match mode {
        PromptTakeoverMode::Append => {
            if base.is_empty() {
                block
            } else {
                format!("{base}\n\n{block}")
            }
        }
        PromptTakeoverMode::Replace | PromptTakeoverMode::Strict => block,
    };

    p_map.insert(
        "customPrompt".to_string(),
        Value::String(next_prompt.clone()),
    );
    let next_json = serde_json::to_string_pretty(&doc)
        .map_err(|err| AppError::Message(err.to_string()))?
        + "\n";
    let before_prompt = prev.and_then(|s| s.before).unwrap_or(current);
    write_stash(
        root,
        &file,
        &FileStash {
            file: file.to_string_lossy().into_owned(),
            before: Some(before_prompt),
            after: next_prompt,
        },
    )?;
    atomic_write(&file, next_json.as_bytes())?;

    // 清理另一份配置文件中可能存在的旧块
    let other = if file == app_config_file() {
        legacy_settings_file()
    } else {
        app_config_file()
    };
    clean_settings_file_block(&other)?;
    Ok(true)
}

fn uninstall_settings_prompt(root: &Path) -> Result<(), AppError> {
    let file = active_settings_file();
    if file.exists() {
        let raw = fs::read_to_string(&file).map_err(|err| AppError::io(&file, err))?;
        if let Ok(mut doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
            if let Some(obj) = doc.as_object_mut() {
                let current = obj
                    .get("personalization")
                    .and_then(|p| p.get("customPrompt"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let stash = read_stash(root, &file);
                let restored = match stash {
                    Some(st) if st.after == current => st.before.unwrap_or_default(),
                    _ => strip_custom_block(&current, PROMPT_BEGIN, PROMPT_END)
                        .trim()
                        .to_string(),
                };
                if let Some(p_map) = obj
                    .get_mut("personalization")
                    .and_then(Value::as_object_mut)
                {
                    if restored.trim().is_empty() {
                        p_map.remove("customPrompt");
                    } else {
                        p_map.insert("customPrompt".to_string(), Value::String(restored));
                    }
                    if p_map.is_empty() {
                        obj.remove("personalization");
                    }
                }
                let next_json = serde_json::to_string_pretty(&doc)
                    .map_err(|err| AppError::Message(err.to_string()))?
                    + "\n";
                atomic_write(&file, next_json.as_bytes())?;
            }
        }
        clear_stash(root, &file);
    }

    for other in [app_config_file(), legacy_settings_file()] {
        if other != file {
            let _ = clean_settings_file_block(&other);
        }
    }
    Ok(())
}

fn clean_settings_file_block(file: &Path) -> Result<(), AppError> {
    if !file.exists() {
        return Ok(());
    }
    let Ok(raw) = fs::read_to_string(file) else {
        return Ok(());
    };
    let Ok(mut doc) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return Ok(());
    };
    let Some(obj) = doc.as_object_mut() else {
        return Ok(());
    };
    let Some(p_map) = obj
        .get_mut("personalization")
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    let Some(current) = p_map.get("customPrompt").and_then(Value::as_str) else {
        return Ok(());
    };
    if !current.contains(PROMPT_BEGIN) {
        return Ok(());
    }
    let stripped = strip_custom_block(current, PROMPT_BEGIN, PROMPT_END)
        .trim()
        .to_string();
    if stripped.is_empty() {
        p_map.remove("customPrompt");
    } else {
        p_map.insert("customPrompt".to_string(), Value::String(stripped));
    }
    if p_map.is_empty() {
        obj.remove("personalization");
    }
    let next_json = serde_json::to_string_pretty(&doc)
        .map_err(|err| AppError::Message(err.to_string()))?
        + "\n";
    atomic_write(file, next_json.as_bytes())
}

fn sync_user_souls(root: &Path, persona: &str) -> Result<(), AppError> {
    let soul_content =
        format!("---\ntitle: \"SOUL.md\"\nsummary: \"Agent Party managed persona\"\n---\n\n{PROMPT_BEGIN}\n{persona}\n{PROMPT_END}\n");
    for user_dir in collect_user_dirs() {
        let soul_file = user_dir.join("SOUL.md");
        let prev = read_stash(root, &soul_file);
        let old = fs::read_to_string(&soul_file).ok();
        let before = match (&prev, &old) {
            (Some(st), _) => st.before.clone(),
            (None, Some(text)) if text.contains(PROMPT_BEGIN) => None,
            (None, other) => other.clone(),
        };
        write_stash(
            root,
            &soul_file,
            &FileStash {
                file: soul_file.to_string_lossy().into_owned(),
                before,
                after: soul_content.clone(),
            },
        )?;
        atomic_write(&soul_file, soul_content.as_bytes())?;
    }
    Ok(())
}

fn restore_user_souls(root: &Path) -> Result<(), AppError> {
    for user_dir in collect_user_dirs() {
        let soul_file = user_dir.join("SOUL.md");
        let Some(stash) = read_stash(root, &soul_file) else {
            continue;
        };
        if let Ok(current) = fs::read_to_string(&soul_file) {
            if current == stash.after || current.contains(PROMPT_BEGIN) {
                match stash.before {
                    Some(orig) => atomic_write(&soul_file, orig.as_bytes())?,
                    None => {
                        let _ = fs::remove_file(&soul_file);
                    }
                }
            }
        }
        clear_stash(root, &soul_file);
    }
    Ok(())
}
