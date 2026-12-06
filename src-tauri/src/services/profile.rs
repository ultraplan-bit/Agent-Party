//! 项目 Profile 编排服务
//!
//! 配置方案按 Agent 保存连接引用、模型、行为和可选资源；项目目录单独登记。
//! 全局与项目方案独立保存；项目方案可部署到多个目录，各位置按 Agent 保存应用状态。
//! 只有显式创建或导入才保存方案，读取列表和创建连接不生成配置方案。
//! 应用（apply）时复用现有切换原语批量落地：
//! - 供应商：`ProviderService::switch_connection_only`（内建代理接管热切换与接管下禁切官方）
//! - MCP：`McpService::toggle_app`（改标志 + 单 server 物化）
//! - Skills：`SkillService::toggle_app`（改标志 + 单 skill 物化）
//! - Prompt：`PromptService::enable_prompt`（读取共享模板并显式应用到当前 Agent）
//!
//! apply 为 best-effort：单项失败收集为 warning 继续，不整体回滚。

use crate::app_config::AppType;
use crate::database::{Profile, ProfileTarget};
use crate::error::AppError;

mod apply;
mod apply_models;
mod configuration;
mod crud;
mod model_config;
pub(crate) mod native_config;
mod payload;
mod snapshot;

pub use crud::normalize_project_path;
pub(crate) use model_config::{
    is_codex_integer_model_setting, normalize_profile_model_catalog, profile_model_keys,
    provider_model_catalog, provider_model_settings, set_codex_model_setting,
    CLAUDE_PROFILE_MODEL_KEYS, CODEX_PROFILE_MODEL_KEYS,
};
pub(crate) use payload::resource_label;
pub use payload::{
    ClaudeProjectConnection, PerApp, ProfileConfig, ProfilePayload, ProfileProjectAliases,
    ProfileScope, ProfileSource, NO_ACTIVE_PROMPT,
};

/// Serializes Profile mutations and connection changes across commands, tray and services.
/// Callers acquire this before Agent switch locks; `apply` uses the connection-only
/// switch path under the same guard so it never recursively acquires this mutex.
pub(crate) static PROFILE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub struct ProfileService;

impl ProfileService {
    pub(crate) fn mark_current_stale(
        db: &crate::database::Database,
        app: &AppType,
    ) -> Result<(), AppError> {
        if let Some(scope) = ProfileScope::for_app(app) {
            if let Some(current) = db.get_current_profile_id(scope.as_str())? {
                db.mark_current_profile_stale(scope.as_str(), &current)?;
            }
        }
        Ok(())
    }

    fn validate_target_scope(target: ProfileTarget, scope: ProfileScope) -> Result<(), AppError> {
        if target == ProfileTarget::Project && scope == ProfileScope::ClaudeDesktop {
            return Err(AppError::InvalidInput(
                "Claude Desktop 仅支持全局配置方案".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn require_target(profile: &Profile, target: ProfileTarget) -> Result<(), AppError> {
        if profile.target != target {
            let message = match target {
                ProfileTarget::Global => "项目方案不能应用到全局；请先复制为全局方案",
                ProfileTarget::Project => "全局方案不能部署到项目；请先复制为项目方案",
            };
            return Err(AppError::InvalidInput(message.into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod tests;
