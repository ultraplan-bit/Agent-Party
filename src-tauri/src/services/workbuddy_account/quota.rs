//! WorkBuddy 账号的套餐与积分（只读）。
//!
//! WorkBuddy 主进程给本机脚本（它的内置 skill 等）开了一条本地 IPC 通道 WBIPC
//! （`main/server.js` 的 `createWbipcService`，客户端 SDK 是 app 里的 `workbuddy_ipc` Python 包）：
//! - 发现文件 `~/.workbuddy/wbipc/endpoint.json`（0600，明文 `{endpoint, ticket}`），每次启动重写；
//! - `endpoint` 是 unix socket（Windows 上是命名管道 `\\.\pipe\wbipc-<id>`），按行分隔的 JSON 帧；
//! - 握手是双向 HMAC-SHA256 证明、服务端先自证（`ticket` 本身从不上线，只发它的 sha256 前缀）；
//! - `wb.request` pipe 的 `http.fetch`：WorkBuddy 用它当前登录的身份代为访问自己的后端。
//!
//! 这里只发 WorkBuddy 自己刷新额度时就会发的只读查询：`POST /billing/meter/get-user-resource-summary`
//! （空 body，总量），再按汇总里有哪类套餐查 free / paid 两个套餐明细（各个资源包的到期时间，
//! 请求体照抄 WorkBuddy 的 `fetchUserResources`）。企业号（`.info` 带 `enterpriseId`）个人接口里
//! 什么都没有，改查 `POST /v2/billing/meter/get-enterprise-user-usage`（空 body，本周期限额与已用，
//! 同 WorkBuddy 的 `getEnterpriseUsage`；它要的 `X-Enterprise-Id` 头 WBIPC 不放行，后端按登录身份推得出）。规矩：
//! - 只在 WorkBuddy 正在运行、且要查的正是它当前登着的号时查；别的号只给上次缓存的结果；
//! - 不读 token、keyblob，不调用任何写操作 / 登出 / 续期接口；`ticket` 不进日志、不出这个模块；
//! - 结果（套餐名、积分数和到期时间，不敏感）缓存进 Agent Party 自己的账号表，WorkBuddy 没运行时显示上次结果。

mod ipc;
mod parse;

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::WorkBuddyAccountManager;
use crate::error::AppError;
use ipc::fetch_summary;

#[cfg(test)]
pub(super) use ipc::{proof_mac, ticket_id};
#[cfg(all(test, unix))]
pub(super) use ipc::{ENTERPRISE_USAGE_PATH, FREE_PACKAGES_PATH, FREE_PACKAGE_CODES, SUMMARY_PATH};
#[cfg(test)]
pub(super) use parse::{parse_enterprise_usage, parse_packages, parse_summary};

/// 当前账号查过之后这么久内直接用缓存（手动刷新除外）。
pub(super) const QUOTA_CACHE_TTL_MS: i64 = 5 * 60 * 1000;

/// 一次查询的结果（存进账号表，也原样给前端）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBuddyQuotaSnapshot {
    /// 套餐名（`SubscriptionPackageName`，后端给的中文名）；没有时为 `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_name: Option<String>,
    #[serde(default)]
    pub is_paid: bool,
    /// 本周期积分：总量 / 剩余 / 已用（各资源包相加，和 WorkBuddy 自己的算法一致）
    pub total: f64,
    pub remaining: f64,
    pub used: f64,
    /// 企业号的限额是「不限」（`limitNum = -1`）：这时 `total` / `remaining` 没有意义，只看 `used`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlimited: bool,
    /// 查询时刻（毫秒）
    pub queried_at: i64,
    /// 还有剩余的各个资源包各自什么时候到期，按到期先后排（不会过期的在最后）；
    /// `None` 表示套餐明细这次没查到（只有总量）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiries: Option<Vec<WorkBuddyCreditExpiry>>,
}

/// 一个资源包的剩余积分和到期时间。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBuddyCreditExpiry {
    pub credits: f64,
    /// 到期时刻（毫秒）；不会过期时为 `None`
    #[serde(default)]
    pub expires_at: Option<i64>,
}

/// 这次没能拿到新结果的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaUnavailable {
    /// WorkBuddy 没在运行（额度只能经它查）
    NotRunning,
    /// 不是 WorkBuddy 当前登着的号
    NotCurrent,
    /// WorkBuddy 在运行但没登录
    NotSignedIn,
    /// 其他失败（见 `error`）
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBuddyQuota {
    /// 最近一次成功的结果（可能是这次刚查的，也可能是上次缓存的）
    pub snapshot: Option<WorkBuddyQuotaSnapshot>,
    /// 是 WorkBuddy 当前登着的号
    pub current: bool,
    /// 这次没刷新成的原因；`None` 表示 `snapshot` 是新鲜的
    pub unavailable: Option<QuotaUnavailable>,
    pub error: Option<String>,
}

/// 查额度前在阻塞线程里收集的上下文。
pub(super) struct QuotaContext {
    pub cached: Option<WorkBuddyQuotaSnapshot>,
    pub current: bool,
    pub running: bool,
    /// 当前登录是企业号
    pub enterprise: bool,
    pub discovery: PathBuf,
}

#[derive(Debug, PartialEq)]
pub(super) enum FetchError {
    NotRunning,
    NotSignedIn,
    Failed(String),
}

/// 这个账号的套餐与积分。别的号直接给缓存；当前号在缓存过期（或 `force`）且 WorkBuddy 在运行时
/// 经 WBIPC 查一次并写回账号表。
pub async fn account_quota(
    manager: Arc<WorkBuddyAccountManager>,
    account_id: String,
    force: bool,
) -> Result<WorkBuddyQuota, AppError> {
    // 同一时间只开一条会话：几个界面同时要额度时，后来的直接吃前一个写好的缓存
    let _gate = manager.quota_gate.lock().await;
    let ctx = blocking(&manager, {
        let id = account_id.clone();
        move |manager| manager.quota_context(&id)
    })
    .await?;
    let reply = |snapshot, unavailable, error| WorkBuddyQuota {
        snapshot,
        current: ctx.current,
        unavailable,
        error,
    };
    if !ctx.current {
        return Ok(reply(
            ctx.cached.clone(),
            Some(QuotaUnavailable::NotCurrent),
            None,
        ));
    }
    let now = chrono::Utc::now().timestamp_millis();
    if !force {
        if let Some(cached) = &ctx.cached {
            if now - cached.queried_at < QUOTA_CACHE_TTL_MS {
                return Ok(reply(Some(cached.clone()), None, None));
            }
        }
    }
    if !ctx.running {
        return Ok(reply(
            ctx.cached.clone(),
            Some(QuotaUnavailable::NotRunning),
            None,
        ));
    }

    match fetch_summary(&ctx.discovery, ctx.enterprise).await {
        Ok(snapshot) => {
            let saved = blocking(&manager, {
                let id = account_id.clone();
                let snapshot = snapshot.clone();
                move |manager| manager.save_quota(&id, snapshot)
            })
            .await?;
            if saved {
                Ok(reply(Some(snapshot), None, None))
            } else {
                // 查询期间 WorkBuddy 换了号：这份结果不属于它，丢掉
                Ok(reply(
                    ctx.cached.clone(),
                    Some(QuotaUnavailable::NotCurrent),
                    None,
                ))
            }
        }
        Err(FetchError::NotRunning) => Ok(reply(
            ctx.cached.clone(),
            Some(QuotaUnavailable::NotRunning),
            None,
        )),
        Err(FetchError::NotSignedIn) => Ok(reply(
            ctx.cached.clone(),
            Some(QuotaUnavailable::NotSignedIn),
            None,
        )),
        Err(FetchError::Failed(message)) => {
            log::warn!("[WorkBuddyAccount] 经 WorkBuddy 查询额度失败: {message}");
            Ok(reply(
                ctx.cached.clone(),
                Some(QuotaUnavailable::Failed),
                Some(message),
            ))
        }
    }
}

async fn blocking<T: Send + 'static>(
    manager: &Arc<WorkBuddyAccountManager>,
    job: impl FnOnce(&WorkBuddyAccountManager) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let manager = Arc::clone(manager);
    tokio::task::spawn_blocking(move || job(&manager))
        .await
        .map_err(|error| AppError::Message(error.to_string()))?
}
