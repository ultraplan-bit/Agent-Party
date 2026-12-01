//! Codex 托管登录（managed OAuth）写入 live `auth.json` 的构造。
//!
//! 与原生浏览器登录形状对齐；切换前先读回 CLI 可能已轮换的 refresh_token，避免用
//! 陈旧值覆盖有效登录。

use std::sync::Arc;

use serde_json::Value;

use crate::error::AppError;
use crate::proxy::providers::codex_oauth_auth::{CodexLiveAuthSwitchGuard, CodexOAuthManager};

/// 构建写入托管 Codex `auth.json` 的完整可刷新 auth（含 refresh_token + last_refresh）。
///
/// 步骤：
/// 1. **读回**：若 Codex CLI 已自行刷新并轮换 refresh_token，先采纳盘上最新值，避免
///    用陈腐 refresh_token 覆盖 CLI 的有效登录（反复切换场景）。
/// 2. 取有效 token 束（必要时刷新 access_token）。
/// 3. 按原生浏览器登录形状生成完整 auth。
///
/// 不再持有外层锁：manager 内部按账号加锁刷新，网络阻塞不会波及其他账号操作或
/// token 读取。
pub(crate) fn get_codex_managed_oauth_live_auth_value(
    manager: Arc<CodexOAuthManager>,
    account_id: String,
) -> Result<Value, AppError> {
    std::thread::spawn(move || {
        tauri::async_runtime::block_on(async move {
            manager
                .ensure_account_exists(&account_id)
                .await
                .map_err(|error| error.to_string())?;
            let bundle = manager
                .get_valid_token_bundle_for_account(&account_id)
                .await
                .map_err(|err| {
                    format!(
                        "Codex OAuth 账号 {account_id} 认证失败，请重新登录 ChatGPT 账号: {err}"
                    )
                })?;
            let id_token = bundle
                .id_token
                .as_deref()
                .filter(|token| !token.trim().is_empty())
                .ok_or_else(|| {
                    format!(
                        "Codex OAuth 账号 {account_id} 缺少 id_token，请在认证中心重新登录后再保存"
                    )
                })?;

            Ok::<Value, String>(codex_managed_oauth_live_auth(
                &bundle.chatgpt_account_id,
                &bundle.access_token,
                Some(id_token),
                &bundle.refresh_token,
                &bundle.last_refresh,
            ))
        })
    })
    .join()
    .map_err(|_| AppError::Message("Codex OAuth token 获取线程异常退出".to_string()))?
    .map_err(AppError::Message)
}

/// Before replacing an outgoing managed account's live auth, adopt any Codex
/// CLI-rotated refresh generation and return the exact disk refresh token for
/// a compare-before-write check.
pub(crate) fn prepare_codex_managed_oauth_live_auth_switch_away(
    manager: Arc<CodexOAuthManager>,
    account_id: String,
) -> Result<CodexLiveAuthSwitchGuard, AppError> {
    std::thread::spawn(move || {
        tauri::async_runtime::block_on(async move {
            manager
                .prepare_live_auth_for_account_switch_away(&account_id)
                .await
                .map_err(|error| error.to_string())
        })
    })
    .join()
    .map_err(|_| AppError::Message("Codex OAuth live 凭据采纳线程异常退出".to_string()))?
    .map_err(AppError::Message)
}

pub(crate) fn codex_managed_oauth_live_auth(
    chatgpt_account_id: &str,
    access_token: &str,
    id_token: Option<&str>,
    refresh_token: &str,
    last_refresh: &str,
) -> Value {
    // 与原生 Codex 浏览器登录的形状对齐：tokens 字段顺序 id_token、access_token、
    // refresh_token、account_id，并带顶层 last_refresh。**必须**包含 refresh_token，
    // 否则 Codex CLI 在 access_token 过期后无法自刷新（“裸跑 codex” 会静默失效）。
    crate::codex_config::codex_managed_oauth_auth_value(
        chatgpt_account_id,
        access_token,
        id_token,
        refresh_token,
        last_refresh,
    )
}
