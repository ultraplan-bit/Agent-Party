//! 系统提示词运行时接管服务：
//! 统一编排 DSH / Pi / OMP / OpenCode / Codex / WorkBuddy / Claude / GrokBuild / Kimi /
//! Hermes / Antigravity 的系统级提示词接管、热切物化、原字节可逆还原与提示词库变更联动。

mod codex;
mod dsh;
mod file_block;
mod js_runtime;
mod opencode;
mod pi_omp;
pub(crate) mod shim;
pub(crate) mod stash;
pub(crate) mod state;
mod workbuddy;

#[cfg(test)]
mod tests;

pub use state::AgentPromptTakeoverConfig;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

static RUNTIME_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverKind {
    /// 独立的系统级通道（Cordis 插件 / 扩展 / 插件缓存 / config.toml / CLI 启动参数）
    System,
    /// 单文件托管块模式（Hermes SOUL.md / Agy AGENTS.md）
    FileBlock,
    /// 该应用不支持系统级接管
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeoverCapabilities {
    pub slash_command: bool,
    pub dsh_noise_filter: bool,
    pub dsh_auto_approve: bool,
    pub cli_shim: bool,
    pub hot_reload: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPromptTakeoverStatus {
    pub app: String,
    pub supported: bool,
    pub kind: TakeoverKind,
    pub config: AgentPromptTakeoverConfig,
    pub installed: bool,
    pub needs_reapply: bool,
    pub warning: Option<String>,
    pub capabilities: TakeoverCapabilities,
}

pub fn takeover_kind(app: &AppType) -> TakeoverKind {
    match app {
        AppType::Dsh
        | AppType::Pi
        | AppType::Omp
        | AppType::OpenCode
        | AppType::Codex
        | AppType::WorkBuddy
        | AppType::Claude
        | AppType::GrokBuild
        | AppType::Kimi => TakeoverKind::System,
        AppType::Hermes | AppType::Agy => TakeoverKind::FileBlock,
        _ => TakeoverKind::None,
    }
}

pub fn capabilities_for(app: &AppType) -> TakeoverCapabilities {
    TakeoverCapabilities {
        slash_command: matches!(app, AppType::Dsh | AppType::Pi | AppType::Omp),
        dsh_noise_filter: matches!(app, AppType::Dsh),
        dsh_auto_approve: matches!(app, AppType::Dsh),
        cli_shim: matches!(app, AppType::Claude | AppType::GrokBuild | AppType::Kimi),
        hot_reload: matches!(
            app,
            AppType::Dsh | AppType::Pi | AppType::Omp | AppType::OpenCode
        ),
    }
}

pub struct PromptRuntimeService;

impl PromptRuntimeService {
    /// 读取指定 Agent 的系统提示词接管配置与真实落盘探测状态。
    pub fn get_status(
        app_state: &AppState,
        app: AppType,
    ) -> Result<AgentPromptTakeoverStatus, AppError> {
        let _guard = crate::sync_utils::lock_file_operation(&RUNTIME_LOCK);
        let root = state::runtime_root();
        let runtime_state = state::read_state(&root)?;
        build_status(app_state, &root, &runtime_state, &app)
    }

    /// 更新指定 Agent 的系统提示词接管配置，并立即应用/卸载对应宿主通道。
    pub fn update_config(
        app_state: &AppState,
        app: AppType,
        mut config: AgentPromptTakeoverConfig,
    ) -> Result<AgentPromptTakeoverStatus, AppError> {
        let _guard = crate::sync_utils::lock_file_operation(&RUNTIME_LOCK);
        if takeover_kind(&app) == TakeoverKind::None {
            return Err(AppError::localized(
                "prompt_runtime.unsupported",
                "当前应用不支持系统提示词接管",
                "This app does not support system prompt takeover",
            ));
        }

        // UI 显式更新配置时，清除会话内 /purge 覆写，避免旧的会话暂停状态盖住用户的界面切换
        config.runtime_overrides.clear();

        let caps = capabilities_for(&app);
        if !caps.slash_command {
            config.slash_enabled = false;
        }
        if !caps.dsh_noise_filter {
            config.dsh_strip_noise = false;
        }
        if !caps.dsh_auto_approve {
            config.dsh_auto_approve = false;
        }
        if !caps.cli_shim {
            config.shim_enabled = false;
        }

        let root = state::runtime_root();
        let prompt_body = resolve_prompt_body(app_state, &root, &app, &config)?;
        apply_channel(&root, &app, &config, prompt_body.as_deref())?;

        let mut runtime_state = state::read_state(&root)?;
        runtime_state.epoch = runtime_state.epoch.saturating_add(1);
        runtime_state
            .agents
            .insert(app.as_str().to_string(), config);
        state::write_state(&root, &runtime_state)?;

        build_status(app_state, &root, &runtime_state, &app)
    }

    /// 重新应用当前已启用的通道（如 WorkBuddy 升级后刷新新版插件缓存）。
    pub fn reapply(
        app_state: &AppState,
        app: AppType,
    ) -> Result<AgentPromptTakeoverStatus, AppError> {
        let _guard = crate::sync_utils::lock_file_operation(&RUNTIME_LOCK);
        let root = state::runtime_root();
        let runtime_state = state::read_state(&root)?;
        let config = runtime_state
            .agents
            .get(app.as_str())
            .cloned()
            .unwrap_or_default();
        if config.enabled {
            let prompt_body = resolve_prompt_body(app_state, &root, &app, &config)?;
            apply_channel(&root, &app, &config, prompt_body.as_deref())?;
        }
        build_status(app_state, &root, &runtime_state, &app)
    }

    /// 当用户在提示词库中保存修改了某条提示词后，自动同步所有正在引用它的 Agent：
    /// - 重新物化 `active/<app>.md`（DSH / Pi / OMP / OpenCode 下一轮直接热更新）
    /// - 对静态落盘通道（Codex / WorkBuddy / Hermes / Agy / Kimi）自动写回最新内容
    pub fn sync_for_prompt_change(app_state: &AppState, prompt_id: &str) {
        let _guard = crate::sync_utils::lock_file_operation(&RUNTIME_LOCK);
        let root = state::runtime_root();
        let Ok(runtime_state) = state::read_state(&root) else {
            return;
        };
        let Ok(prompts) = app_state.db.get_prompts() else {
            return;
        };
        let Some(prompt) = prompts.get(prompt_id) else {
            return;
        };

        for (app_key, config) in &runtime_state.agents {
            if !config.enabled || config.prompt_id.as_deref() != Some(prompt_id) {
                continue;
            }
            let Ok(app) = app_key.parse::<AppType>() else {
                continue;
            };
            if let Err(err) = apply_channel(&root, &app, config, Some(&prompt.content)) {
                log::warn!(
                    "同步提示词变更到 {} 系统接管通道失败: {err}",
                    app.as_str()
                );
            }
        }
    }
}

fn resolve_prompt_body(
    app_state: &AppState,
    root: &Path,
    app: &AppType,
    config: &AgentPromptTakeoverConfig,
) -> Result<Option<String>, AppError> {
    if !config.enabled {
        return Ok(None);
    }
    let Some(prompt_id) = config
        .prompt_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    else {
        return Err(AppError::localized(
            "prompt_runtime.missing_prompt",
            "请先选择一条提示词文档",
            "Please select a prompt document first",
        ));
    };

    let prompts = app_state.db.get_prompts()?;
    if let Some(prompt) = prompts.get(prompt_id) {
        if prompt.content.trim().is_empty() {
            return Err(AppError::localized(
                "prompt_runtime.empty_prompt",
                "所选提示词正文为空，无法启用系统提示词接管",
                "The selected prompt is empty and cannot be applied",
            ));
        }
        return Ok(Some(prompt.content.clone()));
    }

    // 若库中提示词已被删除，但磁盘仍有物化副本，允许保留现状重新应用；否则要求重新选择
    if let Some(existing) = state::read_active_prompt(root, app) {
        return Ok(Some(existing));
    }

    Err(AppError::localized(
        "prompt_runtime.prompt_not_found",
        "所选提示词不存在，请重新选择一条提示词文档",
        "The selected prompt no longer exists. Please select another prompt.",
    ))
}

fn apply_channel(
    root: &Path,
    app: &AppType,
    config: &AgentPromptTakeoverConfig,
    prompt_body: Option<&str>,
) -> Result<(), AppError> {
    if config.enabled {
        let body = prompt_body.ok_or_else(|| {
            AppError::InvalidInput("启用系统提示词接管时必须提供提示词正文".into())
        })?;
        state::write_active_prompt(root, app, body)?;
    } else {
        state::remove_active_prompt(root, app)?;
    }

    match app {
        AppType::Dsh => dsh::sync(root, config),
        AppType::Pi | AppType::Omp => pi_omp::sync(root, app, config),
        AppType::OpenCode => opencode::sync(root, config),
        AppType::Codex => codex::sync(root, config, prompt_body),
        AppType::WorkBuddy => workbuddy::sync(root, config, prompt_body),
        AppType::Hermes | AppType::Agy => file_block::sync(root, app, config, prompt_body),
        AppType::Claude | AppType::GrokBuild | AppType::Kimi => {
            shim::sync(root, app, config, prompt_body)
        }
        _ => Ok(()),
    }
}

fn build_status(
    app_state: &AppState,
    root: &Path,
    runtime_state: &state::PromptRuntimeState,
    app: &AppType,
) -> Result<AgentPromptTakeoverStatus, AppError> {
    let kind = takeover_kind(app);
    let supported = kind != TakeoverKind::None;
    let capabilities = capabilities_for(app);
    let config = runtime_state
        .agents
        .get(app.as_str())
        .cloned()
        .unwrap_or_default();

    let (installed, needs_reapply, mut warning) = match app {
        AppType::Dsh => {
            let resident = dsh::is_resident_installed(root);
            let slash_ok = !config.slash_enabled || dsh::is_slash_installed(root);
            let warn = if config.enabled && !resident {
                dsh::live_profile_warning()
            } else {
                None
            };
            (resident && slash_ok, config.enabled && !(resident && slash_ok), warn)
        }
        AppType::Pi | AppType::Omp => {
            let inst = pi_omp::is_installed(app);
            (inst, config.enabled && !inst, None)
        }
        AppType::OpenCode => {
            let inst = opencode::is_installed();
            (inst, config.enabled && !inst, None)
        }
        AppType::Codex => {
            let inst = codex::is_installed();
            (inst, config.enabled && !inst, None)
        }
        AppType::WorkBuddy => {
            let probe = workbuddy::probe(&config);
            (probe.installed, probe.needs_reapply, probe.warning)
        }
        AppType::Hermes | AppType::Agy => {
            let inst = file_block::is_installed(app);
            (inst, config.enabled && !inst, None)
        }
        AppType::Claude | AppType::GrokBuild | AppType::Kimi => {
            let active_ok = if matches!(app, AppType::Kimi) {
                shim::kimi_agent_file(root).is_file()
            } else {
                state::active_prompt_path(root, app).is_file()
            };
            let shim_ok = !config.shim_enabled || shim::is_shim_installed(app);
            let inst = active_ok && shim_ok;
            (inst, config.enabled && !inst, None)
        }
        _ => (false, false, None),
    };

    if warning.is_none() && config.enabled {
        if let Some(pid) = config.prompt_id.as_deref() {
            if let Ok(prompts) = app_state.db.get_prompts() {
                if !prompts.contains_key(pid) {
                    warning = Some("原提示词已从提示词库移除，当前仍沿用上次物化的副本".into());
                }
            }
        }
    }

    Ok(AgentPromptTakeoverStatus {
        app: app.as_str().to_string(),
        supported,
        kind,
        config,
        installed,
        needs_reapply,
        warning,
        capabilities,
    })
}
