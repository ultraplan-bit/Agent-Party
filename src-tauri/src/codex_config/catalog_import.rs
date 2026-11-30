//! 受限读取托管目录，并反解当前表单模型配置。

use super::catalog_models::{codex_catalog_input_modalities, extract_codex_top_level_u64};
use super::official_models::{
    codex_official_mirror_baseline, codex_openai_official_models, find_codex_official_model,
    is_codex_official_mirror,
};
use super::{get_codex_config_dir, read_codex_config_text};
use crate::config::path_is_within;
use crate::error::AppError;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::DocumentMut;

pub const AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME: &str = "agent-party-model-catalog.json";

/// Reverse of `plan_codex_model_catalog`: read the
/// agent-party–maintained catalog file referenced by `~/.codex/config.toml` and
/// convert it back into the simplified shape the frontend table uses:
/// `{ "models": [{ "model", "displayName"?, "contextWindow"?, hidden overrides... }, ...] }`.
///
/// We only reverse-parse catalogs whose `model_catalog_json` path is the
/// agent-party–generated file (identified by filename
/// `agent-party-model-catalog.json`). A user-managed external catalog file is
/// left alone — surfacing its richer structure as the simplified table would
/// be a downgrade we can't safely round-trip.
///
/// `displayName`, `contextWindow`, and `inputModalities` are omitted from the
/// returned entry when the on-disk value matches the fallback that
/// `codex_model_catalog_from_settings` injects for unset inputs (slug for
/// display_name, `model_context_window` or 128_000 for context_window, and the
/// shared confirmed-text-only inference for input modalities). This preserves
/// the "user left it blank" intent across round-trip; an unavoidable edge case
/// is that a user-typed value that happens to equal the fallback also collapses
/// to blank, but the next save writes the same fallback so behavior is stable.
///
/// All failure modes (missing file, parse error, no `model_catalog_json`,
/// entries without `slug`) collapse to `Ok(None)` so callers can treat this
/// as best-effort enrichment without making `read_live_settings` brittle.
/// 模型目录文件读取上限（32 MiB）。目录 JSON 正常只有几百 KiB；超过则视为异常，
/// 避免指向外部大文件时耗尽内存。
pub(super) const MAX_CODEX_CATALOG_BYTES: u64 = 32 * 1024 * 1024;

pub fn read_codex_model_catalog_simplified_from_live() -> Result<Option<Value>, AppError> {
    let config_text = read_codex_config_text()?;
    let config_dir = get_codex_config_dir();
    let Some(catalog_path) = resolve_agent_party_catalog_path(&config_text, &config_dir) else {
        return Ok(None);
    };
    if !catalog_path.exists() {
        return Ok(None);
    }
    let catalog_text = match read_limited_string(&catalog_path, MAX_CODEX_CATALOG_BYTES) {
        Ok(text) => text,
        Err(error) => {
            log::warn!(
                "拒绝读取越界或过大的 Codex 模型目录 {}: {error}",
                catalog_path.display()
            );
            return Ok(None);
        }
    };
    Ok(build_simplified_catalog_from_texts(
        &config_text,
        &catalog_text,
    ))
}

/// 安全地读取文件为字符串，并在超过字节上限时返回错误。
pub(crate) fn read_limited_string(path: &Path, max_bytes: u64) -> Result<String, AppError> {
    let metadata = fs::metadata(path).map_err(|error| AppError::io(path, error))?;
    if metadata.len() > max_bytes {
        return Err(AppError::Config(format!(
            "文件 {} 超过大小上限 {} 字节",
            path.display(),
            max_bytes
        )));
    }
    fs::read_to_string(path).map_err(|error| AppError::io(path, error))
}

/// Read the agent-party Codex model catalog file with a size cap.
pub(crate) fn read_codex_model_catalog_text(path: &Path) -> Result<String, AppError> {
    read_limited_string(path, MAX_CODEX_CATALOG_BYTES)
}

/// Given `config.toml` text, resolve the on-disk path of the agent-party–owned
/// catalog file (returns `None` if `model_catalog_json` is absent or points at
/// a file we don't own). Relative paths are resolved under `base_dir`;
/// absolute paths must still be inside `base_dir`.
pub(crate) fn resolve_agent_party_catalog_path(
    config_text: &str,
    base_dir: &Path,
) -> Option<PathBuf> {
    if config_text.trim().is_empty() {
        return None;
    }
    let doc = config_text.parse::<DocumentMut>().ok()?;
    let catalog_path_str = doc
        .get("model_catalog_json")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;

    let referenced_path = Path::new(catalog_path_str);
    let is_agent_party_owned = referenced_path.file_name().and_then(|name| name.to_str())
        == Some(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME);
    if !is_agent_party_owned {
        return None;
    }

    // 注意（有意的行为变更）：Windows 上 `/…` 形式的旧 WSL 风格 Linux 路径也会
    // 被视为绝对路径，从而在下方的包含性校验中失败——此前这类路径会因无法匹配
    // 生成文件名而回退为按文件名解析、碰巧能工作。可接受：下一次切换供应商时
    // 写入侧会重写指针（原生目录写绝对路径、WSL 形态目录写裸文件名），配置自愈。
    let is_unix_absolute = catalog_path_str.starts_with('/');
    let resolved = if referenced_path.is_absolute() || is_unix_absolute {
        referenced_path.to_path_buf()
    } else {
        base_dir.join(referenced_path)
    };

    if !path_is_within(base_dir, &resolved) {
        log::warn!(
            "Codex model_catalog_json 指向配置目录外: {}（允许目录: {}）",
            resolved.display(),
            base_dir.display()
        );
        return None;
    }

    // 词法包含不等于运行时包含：配置目录内的符号链接（如 ~/.codex/link ->
    // /etc）能让 `link/agent-party-model-catalog.json` 通过上面的检查，读取却
    // 落到目录外。文件存在时把真实路径 canonicalize 出来再校验一次，并把
    // canonical 路径返回给调用方——后续读取不再经过 symlink 组件。
    if resolved.exists() {
        let canonical = match fs::canonicalize(&resolved) {
            Ok(path) => path,
            Err(error) => {
                log::warn!(
                    "Codex model_catalog_json canonicalize 失败: {}: {error}",
                    resolved.display()
                );
                return None;
            }
        };
        // base 同样 canonicalize，保证两侧前缀一致（Windows \\?\、
        // macOS /tmp -> /private/tmp）；base 失败时退回词法 base——
        // 词法 base 与 canonical 路径比较只会误拒（退化为不读），不会误放。
        let canonical_base = fs::canonicalize(base_dir).unwrap_or_else(|_| base_dir.to_path_buf());
        if !path_is_within(&canonical_base, &canonical) {
            log::warn!(
                "Codex model_catalog_json 经符号链接解析到配置目录外: {} -> {}（允许目录: {}）",
                resolved.display(),
                canonical.display(),
                canonical_base.display()
            );
            return None;
        }
        return Some(canonical);
    }

    Some(resolved)
}

/// Pure reverse-parsing core: convert Codex catalog JSON text back into the
/// frontend's simplified model-mapping shape. Returns `None` when the catalog
/// is unparseable, has no `models` array, or yields zero valid entries.
pub(crate) fn build_simplified_catalog_from_texts(
    config_text: &str,
    catalog_text: &str,
) -> Option<Value> {
    let catalog: Value = serde_json::from_str(catalog_text).ok()?;
    let models = catalog.get("models").and_then(|m| m.as_array())?;

    let default_context_window =
        extract_codex_top_level_u64(config_text, "model_context_window").unwrap_or(128_000);

    let mut official: Option<Vec<Value>> = None;
    // 镜像行默认清空速度档，带着就是卡上开了「保留官方 Fast 档」。
    let mut official_speed_tiers = false;
    let mut entries = Vec::with_capacity(models.len());
    for entry in models {
        let Some(model) = entry
            .get("slug")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        // Stack 模型的行（保留前缀）不属于路由那家，不能进它的编辑表单、再被保存回库里。
        if !matches!(
            crate::mode::stack::decode(&crate::app_config::AppType::Codex, model),
            crate::mode::stack::Decoded::Plain
        ) {
            continue;
        }
        // 官方镜像只还原模型名及窗口、档位的显式差异，不能把官方能力当成用户填的存回库里。
        // 新旧指令字段都可用于识别；通用模板和旧版 Chat 克隆仍需经过下面的镜像比对。
        if entry
            .get("model_messages")
            .and_then(|messages| messages.get("instructions_template"))
            .is_some()
            || entry.get("base_instructions").is_some_and(Value::is_string)
        {
            let official = official.get_or_insert_with(codex_openai_official_models);
            if let Some(found) = find_codex_official_model(model, official)
                .filter(|found| is_codex_official_mirror(entry, model, found))
            {
                let mut restored = json!({ "model": model });
                let fallback_window =
                    extract_codex_top_level_u64(config_text, "model_context_window")
                        .or_else(|| found.get("context_window").and_then(Value::as_u64));
                if let Some(window) = entry
                    .get("context_window")
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0 && Some(*window) != fallback_window)
                {
                    restored["contextWindow"] = json!(window);
                }
                let mirrored_name = codex_official_mirror_baseline(found, model);
                if let Some(name) = entry
                    .get("display_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| {
                        !name.is_empty()
                            && *name != model
                            && mirrored_name.get("display_name").and_then(Value::as_str)
                                != Some(*name)
                    })
                {
                    restored["displayName"] = json!(name);
                }
                official_speed_tiers |= entry
                    .get("additional_speed_tiers")
                    .and_then(Value::as_array)
                    .is_some_and(|tiers| !tiers.is_empty());
                // Compare effort IDs, not descriptions: wording changes in the official
                // catalog must not become sticky user overrides on recovery.
                let efforts = |row: &Value| {
                    row.get("supported_reasoning_levels")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|level| level.get("effort").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                };
                let levels = efforts(entry);
                if !levels.is_empty()
                    && (levels != efforts(found)
                        || entry.get("default_reasoning_level")
                            != found.get("default_reasoning_level"))
                {
                    restored["reasoningLevels"] = json!(levels);
                    if let Some(default) =
                        entry.get("default_reasoning_level").and_then(Value::as_str)
                    {
                        restored["defaultReasoningLevel"] = json!(default);
                    }
                }
                entries.push(restored);
                continue;
            }
        }

        let mut obj = serde_json::Map::new();
        obj.insert("model".to_string(), json!(model));

        if let Some(display_name) = entry
            .get("display_name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != model)
        {
            obj.insert("displayName".to_string(), json!(display_name));
        }

        if let Some(context_window) = entry
            .get("context_window")
            .and_then(|v| v.as_u64())
            .filter(|v| *v > 0 && *v != default_context_window)
        {
            obj.insert("contextWindow".to_string(), json!(context_window));
        }

        // Preserve native-profile per-row overrides so a DB-SSOT-missing
        // fallback round-trip doesn't silently drop them.
        if let Some(parallel) = entry
            .get("supports_parallel_tool_calls")
            .and_then(|v| v.as_bool())
        {
            obj.insert("supportsParallelToolCalls".to_string(), json!(parallel));
        }
        if let Some(modalities) = entry.get("input_modalities").and_then(|v| v.as_array()) {
            let mods: Vec<String> = modalities
                .iter()
                .filter_map(|m| m.as_str())
                .map(str::to_string)
                .collect();
            let inferred = codex_catalog_input_modalities(model, None);
            if !mods.is_empty() && mods != inferred {
                obj.insert("inputModalities".to_string(), json!(mods));
            }
        }

        entries.push(Value::Object(obj));
    }

    if entries.is_empty() {
        return None;
    }

    // 卡上选的自动审批模型写在每一行上（见 `apply_codex_auto_review_model`）：这张卡的行都写着
    // 同一个、而且是这张卡自己的模型时才还原。聚合设置写的 `ccs-*` 不属于这张卡。
    let mut overrides = models.iter().filter_map(|entry| {
        let slug = entry.get("slug").and_then(Value::as_str)?.trim();
        matches!(
            crate::mode::stack::decode(&crate::app_config::AppType::Codex, slug),
            crate::mode::stack::Decoded::Plain
        )
        .then(|| {
            entry
                .get("auto_review_model_override")
                .and_then(Value::as_str)
        })
    });
    let auto_review = overrides.next().flatten().filter(|model| {
        overrides.all(|other| other == Some(*model))
            && entries
                .iter()
                .any(|entry| entry.get("model").and_then(Value::as_str) == Some(*model))
    });

    let mut simplified = json!({ "models": entries });
    if let Some(model) = auto_review {
        simplified["autoReviewModel"] = json!(model);
    }
    if official_speed_tiers {
        simplified["officialSpeedTiers"] = json!(true);
    }
    Some(simplified)
}
