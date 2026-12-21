//! Codex 系统提示词接管：`~/.codex/config.toml` 顶层托管块。
//! - `replace` / `strict`：`model_instructions_file = "<active/codex.md>"`（直接替换模型指令文件）
//! - `append`：`developer_instructions = "..."`（在原系统指令基础上追加）
//! 写入前验证 TOML 合法性，并保留原字节 stash 供无损还原。

use super::stash::{
    has_block, revert_managed_block, write_managed_block, BlockPosition,
};
use super::state::{
    active_prompt_path, slash_path, AgentPromptTakeoverConfig, PromptTakeoverMode,
};
use crate::app_config::AppType;
use crate::codex_config::{get_codex_config_path, validate_config_toml};
use crate::error::AppError;
use std::fs;
use std::path::Path;

const MANAGED_KEYS: [&str; 2] = ["model_instructions_file", "developer_instructions"];

pub(crate) fn is_installed() -> bool {
    let path = get_codex_config_path();
    fs::read_to_string(&path)
        .ok()
        .is_some_and(|text| has_block(&text))
}

pub(crate) fn sync(
    root: &Path,
    config: &AgentPromptTakeoverConfig,
    prompt_body: Option<&str>,
) -> Result<(), AppError> {
    let path = get_codex_config_path();
    if !config.enabled {
        let _ = revert_managed_block(root, &path)?;
        return Ok(());
    }

    let body = prompt_body
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| AppError::InvalidInput("提示词正文为空，无法写入 Codex 配置".into()))?;

    let active_file = active_prompt_path(root, &AppType::Codex);
    let toml_line = match config.mode {
        PromptTakeoverMode::Replace | PromptTakeoverMode::Strict => {
            let escaped = serde_json::to_string(&slash_path(&active_file))
                .map_err(|err| AppError::Message(err.to_string()))?;
            format!("model_instructions_file = {escaped}")
        }
        PromptTakeoverMode::Append => {
            let escaped = serde_json::to_string(body)
                .map_err(|err| AppError::Message(err.to_string()))?;
            format!("developer_instructions = {escaped}")
        }
    };

    write_managed_block(root, &path, &toml_line, BlockPosition::Top, &MANAGED_KEYS)?;

    // 校验写完后的 config.toml 仍为合法 TOML，不合法则立即回滚
    let written = fs::read_to_string(&path).map_err(|err| AppError::io(&path, err))?;
    if let Err(err) = validate_config_toml(&written) {
        let _ = revert_managed_block(root, &path);
        return Err(err);
    }

    Ok(())
}
