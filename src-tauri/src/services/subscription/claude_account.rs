use super::claude_credentials::{parse_claude_credentials_json, read_claude_credentials};
use super::claude_quota::{parse_claude_quota, query_claude_quota};
use super::{now_millis, CredentialStatus, SubscriptionQuota};
use serde::Serialize;

// ── 入口函数 ──────────────────────────────────────────────

/// 按读到的 Claude 凭据查额度：访问令牌过期也先试一次（可能实际上还有效）。
async fn claude_quota_from(
    (token, status, message): (Option<String>, CredentialStatus, Option<String>),
) -> Result<SubscriptionQuota, String> {
    match status {
        CredentialStatus::NotFound => Ok(SubscriptionQuota::not_found("claude")),
        CredentialStatus::ParseError => Ok(SubscriptionQuota::error(
            "claude",
            CredentialStatus::ParseError,
            message.unwrap_or_else(|| "Failed to parse credentials".to_string()),
        )),
        CredentialStatus::Expired | CredentialStatus::RefreshPending => {
            if let Some(token) = token {
                let result = query_claude_quota(&token).await?;
                if result.success {
                    return Ok(result);
                }
            }
            Ok(SubscriptionQuota::error(
                "claude",
                status,
                message.unwrap_or_else(|| "OAuth token has expired".to_string()),
            ))
        }
        CredentialStatus::Valid => {
            let token = token.expect("token must be Some when status is Valid");
            query_claude_quota(&token).await
        }
    }
}

/// 绑了账号的 Claude 官方卡：按那个账号自己的登录查额度（在用的号读默认槽位，没在用的读它
/// 的账号目录）。令牌有效就直接查；过期了（没在用的号放几个小时就会这样）在那个目录里跑一次
/// `claude -p /usage`，由 Claude Code 自己刷新并缓存额度，再读它的缓存。Agent Party 不刷新令牌。
pub async fn get_claude_account_quota(
    data_dir: std::path::PathBuf,
    account: String,
) -> Result<ClaudeAccountQuota, String> {
    use crate::services::claude_account::{note_plan, snapshot, usage};

    let data_dir_for_expiry = data_dir.clone();
    let found = {
        let account = account.clone();
        tokio::task::spawn_blocking(move || {
            let slot = snapshot::account_slot(&data_dir, &account)?;
            let secret = snapshot::store::platform_store().read(&slot);
            // 套餐顺手记进账号：授权中心和没开额度的卡片也能显示
            let plan = secret
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .map(snapshot::credential_plan);
            if let Some(plan) = &plan {
                note_plan(&data_dir, &account, plan);
            }
            Some((slot, secret, plan))
        })
        .await
        .map_err(|error| error.to_string())?
    };
    let Some((slot, secret, plan)) = found else {
        return Ok(ClaudeAccountQuota::without_plan(
            SubscriptionQuota::not_found("claude"),
        ));
    };
    let Some(secret) = secret.map_err(|error| error.to_string())? else {
        return Ok(ClaudeAccountQuota::without_plan(
            SubscriptionQuota::not_found("claude"),
        ));
    };
    let with_plan = |quota| ClaudeAccountQuota {
        quota,
        plan: plan.clone().filter(|plan| plan.subscription_type.is_some()),
    };
    let json = String::from_utf8_lossy(&secret.to_bytes()).into_owned();
    let direct = claude_quota_from(parse_claude_credentials_json(&json)).await?;
    if !needs_cli_usage(&direct) {
        return Ok(with_plan(direct));
    }

    let account_uuid = account_uuid_of(&account).to_string();
    let profile = slot.global_config();
    let config_dir = match &slot {
        snapshot::store::Slot::Default { .. } => None,
        snapshot::store::Slot::Account(dir) => Some(dir.clone()),
    };
    let cached = tokio::task::spawn_blocking(move || {
        let ran = usage::refresh_via_cli(&account, config_dir.as_deref());
        // Claude Code 刷新时会续上登录：记下新的过期时间，免得界面按旧的报「要重新登录」
        if let Some(dir) = config_dir.filter(|_| ran && !snapshot::is_live(&account)) {
            snapshot::note_login_expiry(&data_dir_for_expiry, &account, &dir);
        }
        usage::read_cached(&profile, &account_uuid)
    })
    .await
    .map_err(|error| error.to_string())?;
    Ok(with_plan(account_quota_with_cache(
        direct,
        cached,
        now_millis(),
    )))
}

/// 跟随本地登录的 Claude 官方卡：按 `~/.claude` 现在的登录查额度。令牌过期了（几个小时没用
/// Claude Code 就会这样）和绑号卡一样，在默认槽位里跑一次 `claude -p /usage`，读它缓存的额度。
pub(super) async fn get_local_claude_quota() -> Result<SubscriptionQuota, String> {
    use crate::services::claude_account::{snapshot, usage};

    let direct = claude_quota_from(read_claude_credentials()).await?;
    // 改了配置目录时登录不一定在 ~/.claude，在那里跑会拿到别的号的额度
    if !needs_cli_usage(&direct)
        || crate::settings::get_override_dir(&crate::app_config::AppType::Claude).is_some()
    {
        return Ok(direct);
    }
    let cached = tokio::task::spawn_blocking(|| {
        let slot = snapshot::store::Slot::default_slot();
        let account = snapshot::default_owner(&slot)?;
        usage::refresh_via_cli(&account, None);
        usage::read_cached(&slot.global_config(), account_uuid_of(&account))
    })
    .await
    .map_err(|error| error.to_string())?;
    Ok(account_quota_with_cache(direct, cached, now_millis()))
}

/// 账号 key（`<accountUuid>:<organizationUuid>`）里的 `accountUuid`。
pub(super) fn account_uuid_of(account: &str) -> &str {
    account.split_once(':').map_or(account, |(uuid, _)| uuid)
}

/// 绑号卡的额度，带上这个号的套餐（凭据里记的；读不到时缺省）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccountQuota {
    #[serde(flatten)]
    pub quota: SubscriptionQuota,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<crate::services::claude_account::AccountPlan>,
}

impl ClaudeAccountQuota {
    fn without_plan(quota: SubscriptionQuota) -> Self {
        Self { quota, plan: None }
    }
}

/// 直接查的结果是令牌过期：要在槽位里跑 `claude -p /usage`，让 Claude Code 自己刷新。
pub(super) fn needs_cli_usage(direct: &SubscriptionQuota) -> bool {
    !direct.success
        && matches!(
            direct.credential_status,
            CredentialStatus::Expired | CredentialStatus::RefreshPending
        )
}

/// 令牌过期时用 Claude Code 缓存的额度；缓存太旧（`/usage` 一直没跑成）就还是报过期。
pub(super) fn account_quota_with_cache(
    direct: SubscriptionQuota,
    cached: Option<crate::services::claude_account::usage::CachedUsage>,
    now_ms: i64,
) -> SubscriptionQuota {
    use crate::services::claude_account::usage::CACHE_MAX_AGE;

    match cached {
        Some(cached) if now_ms - cached.fetched_at_ms <= CACHE_MAX_AGE.as_millis() as i64 => {
            SubscriptionQuota {
                queried_at: Some(cached.fetched_at_ms),
                ..parse_claude_quota(&cached.utilization)
            }
        }
        _ => direct,
    }
}
