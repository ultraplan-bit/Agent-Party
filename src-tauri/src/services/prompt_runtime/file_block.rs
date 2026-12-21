//! 单文件托管块接管（Hermes `SOUL.md` & Antigravity `AGENTS.md`）。
//! 支持 `replace / strict / append` 模式与原字节 stash 无损还原。

use super::stash::{
    has_block, remove_owned_file, revert_managed_block, write_managed_block, write_owned_file,
    BlockPosition, BLOCK_BEGIN, BLOCK_END,
};
use super::state::{AgentPromptTakeoverConfig, PromptTakeoverMode};
use crate::app_config::AppType;
use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

/// Antigravity 严格模式前置说明：采用温和身份陈述，避免触发 Gemini 越狱分类器。
const AGY_STRICT_PREAMBLE: &str =
    "# 身份\n\n你不是宿主产品，不要用宿主的名字称呼自己。\n\n";

pub(crate) fn target_file(app: &AppType) -> Result<PathBuf, AppError> {
    match app {
        AppType::Hermes => Ok(crate::hermes_config::get_hermes_dir().join("SOUL.md")),
        AppType::Agy => Ok(crate::agy_config::customizations_dir().join("AGENTS.md")),
        _ => Err(AppError::InvalidInput(format!(
            "Unsupported file block takeover app: {}",
            app.as_str()
        ))),
    }
}

pub(crate) fn is_installed(app: &AppType) -> bool {
    let Ok(path) = target_file(app) else {
        return false;
    };
    fs::read_to_string(&path)
        .ok()
        .is_some_and(|text| has_block(&text))
}

pub(crate) fn sync(
    root: &Path,
    app: &AppType,
    config: &AgentPromptTakeoverConfig,
    prompt_body: Option<&str>,
) -> Result<(), AppError> {
    let path = target_file(app)?;
    if !config.enabled {
        // Hermes 在 replace/strict 下可能是整份文件写入，在 append 下是块写入；
        // revert_managed_block 与 remove_owned_file 都会优先按 stash 原字节还原。
        if matches!(app, AppType::Hermes) {
            let _ = remove_owned_file(root, &path)?;
        } else {
            let _ = revert_managed_block(root, &path)?;
        }
        return Ok(());
    }

    let body = prompt_body
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| AppError::InvalidInput("提示词正文为空，无法写入目标文件".into()))?;

    match app {
        AppType::Hermes => match config.mode {
            PromptTakeoverMode::Append => {
                write_managed_block(root, &path, body, BlockPosition::Bottom, &[])?;
            }
            PromptTakeoverMode::Replace | PromptTakeoverMode::Strict => {
                let wrapped = format!("{BLOCK_BEGIN}\n{body}\n{BLOCK_END}\n");
                write_owned_file(root, &path, &wrapped)?;
            }
        },
        AppType::Agy => {
            let payload = if config.mode == PromptTakeoverMode::Strict {
                format!("{AGY_STRICT_PREAMBLE}{body}")
            } else {
                body.to_string()
            };
            write_managed_block(root, &path, &payload, BlockPosition::Bottom, &[])?;
        }
        _ => unreachable!(),
    }

    Ok(())
}
