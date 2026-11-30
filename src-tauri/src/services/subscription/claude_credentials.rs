#[cfg(target_os = "macos")]
use super::codex_credentials::SECURITY_ITEM_NOT_FOUND;
use super::{config, CredentialStatus};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

// ── Claude 凭据读取 ──────────────────────────────────────

/// Claude OAuth 凭据文件中的嵌套结构
#[derive(Deserialize)]
struct ClaudeOAuthEntry {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(rename = "expiresAt")]
    expires_at: Option<serde_json::Value>,
    #[serde(rename = "refreshToken")]
    refresh_token: Option<String>,
    #[serde(rename = "refreshTokenExpiresAt")]
    refresh_token_expires_at: Option<serde_json::Value>,
}

/// 读取 Claude OAuth 凭据
///
/// 按优先级尝试以下来源：
/// 1. macOS Keychain（先匹配当前用户账户，再兼容只按 service 查询）
/// 2. 凭据文件 ~/.claude/.credentials.json
///
/// JSON 格式（两种 key 都兼容）：
/// {"claudeAiOauth": {"accessToken": "...", "expiresAt": ...}}
/// {"claude.ai_oauth": {"accessToken": "...", "expiresAt": ...}}
pub(super) fn read_claude_credentials() -> (Option<String>, CredentialStatus, Option<String>) {
    // 来源 1: macOS Keychain
    #[cfg(target_os = "macos")]
    {
        if let Some(result) = read_claude_credentials_from_keychain() {
            return result;
        }
    }

    // 来源 2: 凭据文件
    read_claude_credentials_from_file()
}

/// 从 macOS Keychain 读取 Claude 凭据
#[cfg(target_os = "macos")]
fn read_claude_credentials_from_keychain(
) -> Option<(Option<String>, CredentialStatus, Option<String>)> {
    let account = std::env::var("USER").ok().filter(|user| !user.is_empty());
    read_claude_credentials_from_keychain_with(account.as_deref(), |command| command.output())
}

#[cfg(target_os = "macos")]
pub(super) fn read_claude_credentials_from_keychain_with(
    account: Option<&str>,
    run: impl FnMut(&mut std::process::Command) -> std::io::Result<std::process::Output>,
) -> Option<(Option<String>, CredentialStatus, Option<String>)> {
    claude_keychain_json_with(account, run).map(|json| parse_claude_credentials_json(&json))
}

/// 钥匙串里带 Claude 登录的那条凭据（JSON）；读不了钥匙串或没有时为 `None`（交给文件）。
#[cfg(target_os = "macos")]
pub(super) fn claude_keychain_json_with(
    account: Option<&str>,
    mut run: impl FnMut(&mut std::process::Command) -> std::io::Result<std::process::Output>,
) -> Option<String> {
    for account in account.into_iter().map(Some).chain(std::iter::once(None)) {
        let mut command = std::process::Command::new("security");
        command.args(["find-generic-password", "-s", "Claude Code-credentials"]);
        if let Some(account) = account {
            command.args(["-a", account]);
        }
        command.arg("-w");

        let output = match run(&mut command) {
            Ok(output) if output.status.success() => output,
            Ok(output) if output.status.code() == Some(SECURITY_ITEM_NOT_FOUND) => continue,
            _ => return None,
        };
        let Ok(json_str) = String::from_utf8(output.stdout) else {
            continue;
        };
        let json = json_str.trim();
        // 同名条目可能只存了 mcpOAuth；没有 Claude token 时继续找，最后回退到文件。
        // 已过期的 Claude token 仍是该账户的凭据，保留其过期/待刷新状态。
        if parse_claude_credentials_json(json).0.is_some() {
            return Some(json.to_string());
        }
    }
    None
}

/// 默认登录的套餐：和默认登录的额度读同一份凭据（钥匙串优先，再是 Claude 配置目录里的文件）。
pub fn read_claude_default_plan() -> Option<crate::services::claude_account::AccountPlan> {
    #[cfg(target_os = "macos")]
    {
        let account = std::env::var("USER").ok().filter(|user| !user.is_empty());
        if let Some(json) =
            claude_keychain_json_with(account.as_deref(), |command| command.output())
        {
            return plan_from_credentials_json(&json);
        }
    }
    let json =
        std::fs::read_to_string(config::get_claude_config_dir().join(".credentials.json")).ok()?;
    plan_from_credentials_json(&json)
}

/// 凭据 JSON 里 Claude Code 记的套餐；没写套餐时为 `None`。
pub(super) fn plan_from_credentials_json(
    json: &str,
) -> Option<crate::services::claude_account::AccountPlan> {
    use crate::services::claude_account::snapshot;

    let serde_json::Value::Object(map) = serde_json::from_str(json).ok()? else {
        return None;
    };
    Some(snapshot::credential_plan(&snapshot::store::Secret(map)))
        .filter(|plan| plan.subscription_type.is_some())
}

/// 从文件读取 Claude 凭据
fn read_claude_credentials_from_file() -> (Option<String>, CredentialStatus, Option<String>) {
    let cred_path = config::get_claude_config_dir().join(".credentials.json");

    if !cred_path.exists() {
        return (None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&cred_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read credentials file: {e}")),
            );
        }
    };

    parse_claude_credentials_json(&content)
}

/// 解析 Claude 凭据 JSON（Keychain 和文件共用）
pub(super) fn parse_claude_credentials_json(
    content: &str,
) -> (Option<String>, CredentialStatus, Option<String>) {
    let parsed: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse credentials JSON: {e}")),
            );
        }
    };

    // 兼容两种 key 名
    let entry_value = parsed
        .get("claudeAiOauth")
        .or_else(|| parsed.get("claude.ai_oauth"));

    let entry_value = match entry_value {
        Some(v) => v,
        None => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("No OAuth entry found in credentials".to_string()),
            );
        }
    };

    let entry: ClaudeOAuthEntry = match serde_json::from_value(entry_value.clone()) {
        Ok(e) => e,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse OAuth entry: {e}")),
            );
        }
    };

    let access_token = match entry.access_token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("accessToken is empty or missing".to_string()),
            );
        }
    };

    // 检查 token 是否过期
    if let Some(expires_at) = entry.expires_at {
        if is_token_expired(&expires_at) {
            // 访问令牌几小时一换，Claude Code 下次运行时用刷新令牌换新的；
            // 刷新令牌还在就不算登录过期。
            let refreshable = entry.refresh_token.is_some_and(|t| !t.is_empty())
                && !entry
                    .refresh_token_expires_at
                    .as_ref()
                    .is_some_and(is_token_expired);
            return if refreshable {
                (
                    Some(access_token),
                    CredentialStatus::RefreshPending,
                    Some(
                        "Access token has expired; Claude Code refreshes it the next time it runs"
                            .to_string(),
                    ),
                )
            } else {
                (
                    Some(access_token),
                    CredentialStatus::Expired,
                    Some("OAuth token has expired".to_string()),
                )
            };
        }
    }

    (Some(access_token), CredentialStatus::Valid, None)
}

/// 判断 token 是否过期，兼容 Unix 时间戳（秒/毫秒）和 ISO 字符串
pub(super) fn is_token_expired(expires_at: &serde_json::Value) -> bool {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    match expires_at {
        serde_json::Value::Number(n) => {
            if let Some(ts) = n.as_u64() {
                // 区分秒和毫秒（毫秒级时间戳大于 1e12）
                let ts_secs = if ts > 1_000_000_000_000 {
                    ts / 1000
                } else {
                    ts
                };
                ts_secs < now_secs
            } else {
                false
            }
        }
        serde_json::Value::String(s) => {
            // 尝试解析 ISO 8601 格式
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                (dt.timestamp() as u64) < now_secs
            } else if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
            {
                (dt.and_utc().timestamp() as u64) < now_secs
            } else {
                false // 无法解析时不视为过期
            }
        }
        _ => false,
    }
}
