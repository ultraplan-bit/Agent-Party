use super::CredentialStatus;
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

// ── Codex 凭据读取 ──────────────────────────────────────

#[derive(Deserialize)]
struct CodexAuthJson {
    auth_mode: Option<String>,
    tokens: Option<CodexTokens>,
    last_refresh: Option<String>,
}

#[derive(Deserialize)]
struct CodexTokens {
    access_token: Option<String>,
    account_id: Option<String>,
}

/// (access_token, account_id, status, message)
pub(crate) type CodexCredentials = (
    Option<String>,
    Option<String>,
    CredentialStatus,
    Option<String>,
);

/// 读取 Codex OAuth 凭据
///
/// 按优先级尝试以下来源：
/// 1. macOS Keychain (service: "Codex Auth"，账户按 Codex 配置目录区分)
/// 2. 凭据文件 ~/.codex/auth.json
///
/// 仅 auth_mode == "chatgpt" (OAuth) 时有效，API key 模式不支持用量查询。
pub(super) fn read_codex_credentials() -> CodexCredentials {
    #[cfg(target_os = "macos")]
    {
        if let Some(result) = read_codex_credentials_from_keychain() {
            return result;
        }
    }

    read_codex_credentials_from_file()
}

/// 从 macOS Keychain 读取 Codex 凭据
#[cfg(target_os = "macos")]
fn read_codex_credentials_from_keychain() -> Option<CodexCredentials> {
    read_codex_keychain_secret()
        .ok()
        .flatten()
        .map(|json_str| parse_codex_credentials_json(&json_str))
}

/// Codex 在 Keychain 里存登录用的账户名：`cli|` 加规范化后的 Codex 配置目录路径的
/// SHA-256 十六进制前 16 位（codex-rs `login/src/auth/storage.rs` 的 `compute_store_key`）。
/// 规范化失败时用原路径，和上游一致。
#[cfg(target_os = "macos")]
pub(super) fn codex_keychain_account(codex_home: &std::path::Path) -> String {
    let canonical = codex_home
        .canonicalize()
        .unwrap_or_else(|_| codex_home.to_path_buf());
    let hex = crate::live::engine::sha256_hex(canonical.to_string_lossy().as_bytes());
    format!("cli|{}", &hex[..16])
}

/// `security` 找不到条目时的退出码（errSecItemNotFound）。
#[cfg(target_os = "macos")]
pub(super) const SECURITY_ITEM_NOT_FOUND: i32 = 44;

/// Keychain 里当前 Codex 配置目录的登录 JSON。服务名所有配置目录共用，必须带上账户名：
/// 只按服务名查，本机有别的配置目录的登录时 `security` 返回第一条匹配的。
///
/// `Ok(None)`：确定没有这一条。`Err`：读不出来（访问被拒、`security` 跑不起来），
/// 不知道里面有什么。
#[cfg(target_os = "macos")]
fn read_codex_keychain_secret() -> Result<Option<String>, String> {
    let account = codex_keychain_account(&crate::codex_config::get_codex_config_dir());
    let output = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Codex Auth",
            "-a",
            &account,
            "-w",
        ])
        .output()
        .map_err(|error| format!("运行 security 失败: {error}"))?;
    if output.status.code() == Some(SECURITY_ITEM_NOT_FOUND) {
        return Ok(None);
    }
    if !output.status.success() {
        return Err(format!(
            "security 退出码 {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let secret = String::from_utf8_lossy(&output.stdout);
    let secret = secret.trim();
    Ok((!secret.is_empty()).then(|| secret.to_string()))
}

/// 从文件读取 Codex 凭据
fn read_codex_credentials_from_file() -> CodexCredentials {
    let auth_path = crate::codex_config::get_codex_auth_path();

    if !auth_path.exists() {
        return (None, None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&auth_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read Codex auth file: {e}")),
            );
        }
    };

    parse_codex_credentials_json(&content)
}

/// 系统钥匙串里 Codex 的登录（`cli_auth_credentials_store` 为 keyring / auto 时 Codex 存在
/// 这里）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CodexKeychainLogin {
    // 只有 macOS 读得到钥匙串，其他平台的正式构建里只会出现 Unknown。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Found(serde_json::Value),
    /// 确定没有，或者内容不是 JSON（Codex 自己也读不了，auto 模式同样退回 `auth.json`）。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Missing,
    /// 读不出来：不是 macOS（Windows、Linux 的凭据库 Agent Party 读不了），或者 macOS 上
    /// 访问被拒。Codex 看到的可能是另一个登录，不能拿 `auth.json` 顶替。
    Unknown,
}

pub(crate) fn read_codex_keychain_login() -> CodexKeychainLogin {
    #[cfg(target_os = "macos")]
    {
        match read_codex_keychain_secret() {
            Ok(Some(secret)) => serde_json::from_str(&secret)
                .map_or(CodexKeychainLogin::Missing, CodexKeychainLogin::Found),
            Ok(None) => CodexKeychainLogin::Missing,
            Err(error) => {
                log::warn!("读取 Keychain 里的 Codex 登录失败: {error}");
                CodexKeychainLogin::Unknown
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        CodexKeychainLogin::Unknown
    }
}

/// 解析 Codex 凭据 JSON（Keychain 和文件共用）
pub(crate) fn parse_codex_credentials_json(content: &str) -> CodexCredentials {
    let auth: CodexAuthJson = match serde_json::from_str(content) {
        Ok(a) => a,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse Codex auth JSON: {e}")),
            );
        }
    };

    // 仅 OAuth 模式有用量数据
    if auth.auth_mode.as_deref() != Some("chatgpt") {
        return (
            None,
            None,
            CredentialStatus::NotFound,
            Some("Codex not using OAuth mode".to_string()),
        );
    }

    let tokens = match auth.tokens {
        Some(t) => t,
        None => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some("No tokens in Codex auth".to_string()),
            );
        }
    };

    let access_token = match tokens.access_token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some("access_token is empty or missing".to_string()),
            );
        }
    };

    // 检查 token 是否可能过期（距上次刷新 > 8 天）
    if let Some(ref last_refresh) = auth.last_refresh {
        if is_codex_token_stale(last_refresh) {
            return (
                Some(access_token),
                tokens.account_id,
                CredentialStatus::Expired,
                Some("Codex token may be stale (>8 days since last refresh)".to_string()),
            );
        }
    }

    (
        Some(access_token),
        tokens.account_id,
        CredentialStatus::Valid,
        None,
    )
}

/// 判断 Codex token 是否可能过期（Codex CLI 在 >8 天时自动刷新）
fn is_codex_token_stale(last_refresh: &str) -> bool {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(last_refresh) {
        let age_secs = now_secs.saturating_sub(dt.timestamp() as u64);
        age_secs > 8 * 24 * 3600
    } else {
        false
    }
}
