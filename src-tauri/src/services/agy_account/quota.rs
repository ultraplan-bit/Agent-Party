//! 直接向 Google 查某个 Antigravity 账号的剩余额度（授权中心逐个账号显示）。
//!
//! 和 agy 的 `/usage` 是同一个接口、同一组额度桶，区别是用 Agent Party 存的那份令牌查，
//! 不用先把 agy 切到这个号。服务端按 User-Agent 决定回什么：不带 `antigravity` 一律
//! 403「没有有效许可」；带了但不是 `antigravity/cli/<版本>`（或版本低于 1.2.0）时只回
//! Claude 和 GPT 那组，Gemini 那组整个省掉。所以 UA 写成
//! `agent-party/<版本> (antigravity/cli/<本机 agy 版本>)`：照实报 Agent Party，括号里补上
//! 服务端要的客户端标识，版本取本机装的 agy，读不到时用 `FALLBACK_AGY_VERSION`。
//! 只查额度，不调模型、不做预热，也不据额度自动换号。
//!
//! 顺序和 agy 1.5.5 一致：先调一次 `loadCodeAssist` 拿套餐、`cloudaicompanionProject` 和使用资格，
//! 再把 `project` 带给 `retrieveUserQuotaSummary`（免费普通号的托管项目如 `aicode-consumers`
//! 不带时会被判成 403「没有有效许可」）。没有资格或锁区（如 `UNSUPPORTED_LOCATION`）的号在第一步
//! 就直接把 Google 给的原因原样显示，免得看着像 Agent Party 的问题，也不用再发第二次请求。
//!
//! 接口地址必须和 agy 用的一致：agy（1.5 起，见 `~/.gemini/antigravity-cli/log`）所有请求都发往
//! `daily-cloudcode-pa`，Gemini 那组的用量也记在那边；`cloudcode-pa` 回的 Gemini 桶是另一份
//! （重置时间、剩余比例都对不上，11-07 实测同一个号 0.94 对 1.0），Claude/GPT 那组两边相同。

use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::OnceCell;

use crate::services::subscription::QuotaTier;
use crate::services::subscription_agy::collect_tiers;

/// agy 自己用的地址（不是 Gemini CLI 用的 `cloudcode-pa`），额度才和 agy 的 `/usage` 一致
const API_BASE: &str = "https://daily-cloudcode-pa.googleapis.com/v1internal";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BODY: usize = 256 * 1024;
/// 本机读不到 agy 版本时写进 UA 的版本（实测过的发行版；服务端要 1.2.0 起才回 Gemini 那组）
const FALLBACK_AGY_VERSION: &str = "1.4.6";
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum QuotaError {
    /// 令牌被拒（401）：续期也救不回来时要重新登录
    #[error("Google rejected the sign-in (401)")]
    Unauthorized,
    /// 账号没有 Antigravity 使用资格，带 Google 给的原因
    #[error("{0}")]
    Ineligible(String),
    #[error("Google returned {status}: {message}")]
    Http { status: u16, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected quota response")]
    Parse,
}

impl From<reqwest::Error> for QuotaError {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.without_url().to_string())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryResponse {
    #[serde(default)]
    groups: Vec<SummaryGroup>,
}

#[derive(Deserialize)]
struct SummaryGroup {
    #[serde(default)]
    buckets: Vec<SummaryBucket>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryBucket {
    bucket_id: Option<String>,
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadCodeAssistResponse {
    cloudaicompanion_project: Option<Value>,
    current_tier: Option<Value>,
    /// 订阅（Google AI Pro / Ultra）在这里；有时 Pro 号也缺，缺了看 currentTier
    paid_tier: Option<Value>,
    #[serde(default)]
    allowed_tiers: Option<Vec<AllowedTier>>,
    #[serde(default)]
    ineligible_tiers: Option<Vec<IneligibleTier>>,
    gcp_managed: Option<bool>,
}

/// 一个账号的额度和套餐
pub struct AccountQuota {
    pub tiers: Vec<QuotaTier>,
    pub plan: Option<String>,
}

#[derive(Deserialize)]
struct AllowedTier {
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IneligibleTier {
    tier_id: Option<String>,
    reason_message: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: Option<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: Option<String>,
}

fn user_agent(agy_version: &str) -> String {
    format!(
        "agent-party/{} (antigravity/cli/{agy_version})",
        env!("CARGO_PKG_VERSION")
    )
}

/// 本机 agy 的版本，每个进程只探测一次（定位 agy 可能要问登录 shell）；读不到用固定值。
async fn agy_version() -> &'static str {
    static VERSION: OnceCell<String> = OnceCell::const_new();
    VERSION
        .get_or_init(|| async {
            probe_agy_version()
                .await
                .unwrap_or_else(|| FALLBACK_AGY_VERSION.to_string())
        })
        .await
}

async fn probe_agy_version() -> Option<String> {
    let bin = tokio::task::spawn_blocking(crate::agy_config::real_agy_bin)
        .await
        .ok()??;
    let mut command = crate::agy_config::background_command(&bin);
    command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_PROBE_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_version(&output.stdout))
        .flatten()
}

/// `agy --version` 的输出里第一个形如 `1.4.6` 的词（允许带 `v` 前缀）。
fn parse_version(stdout: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stdout)
        .split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| {
            word.contains('.')
                && word.starts_with(|c: char| c.is_ascii_digit())
                && word.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .map(str::to_string)
}

/// 先问 `loadCodeAssist` 拿套餐、`cloudaicompanionProject` 和使用资格，再带 `project` 查额度
/// （和 agy 1.5.5 一致）；`loadCodeAssist` 因非 401 失败时降级为不带项目直查额度（套餐问不到
/// 只是不显示，不影响额度）。
pub async fn fetch(access_token: &str) -> Result<AccountQuota, QuotaError> {
    fetch_with(|method, body| post(access_token, method, body)).await
}

async fn fetch_with<F, Fut>(mut send: F) -> Result<AccountQuota, QuotaError>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<(reqwest::StatusCode, bytes::Bytes), QuotaError>>,
{
    match load_code_assist(&mut send).await {
        Ok((reqwest::StatusCode::UNAUTHORIZED, _)) => Err(QuotaError::Unauthorized),
        Ok((status, body)) if status.is_success() => {
            if let Some(reason) = parse_ineligible_reason(&body) {
                return Err(QuotaError::Ineligible(reason));
            }
            let plan = code_assist_plan(&body);
            let project = parse_project(&body);
            let tiers = fetch_tiers(&mut send, project.as_deref()).await?;
            Ok(AccountQuota { tiers, plan })
        }
        Ok(_) | Err(_) => match fetch_tiers(&mut send, None).await {
            Ok(tiers) => Ok(AccountQuota { tiers, plan: None }),
            Err(QuotaError::Http {
                status: 403,
                message,
            }) => {
                if let Some(reason) = ineligible_reason(&mut send).await {
                    return Err(QuotaError::Ineligible(reason));
                }
                Err(QuotaError::Http {
                    status: 403,
                    message,
                })
            }
            Err(error) => Err(error),
        },
    }
}

async fn fetch_tiers<F, Fut>(
    send: &mut F,
    project: Option<&str>,
) -> Result<Vec<QuotaTier>, QuotaError>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<(reqwest::StatusCode, bytes::Bytes), QuotaError>>,
{
    let request = match project {
        Some(project) => json!({ "project": project }),
        None => json!({}),
    };
    let (status, body) = send("retrieveUserQuotaSummary", request).await?;
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(QuotaError::Unauthorized);
    }
    if !status.is_success() {
        return Err(QuotaError::Http {
            status: status.as_u16(),
            message: error_message(&body),
        });
    }
    parse(&body).ok_or(QuotaError::Parse)
}

async fn load_code_assist<F, Fut>(
    send: &mut F,
) -> Result<(reqwest::StatusCode, bytes::Bytes), QuotaError>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<(reqwest::StatusCode, bytes::Bytes), QuotaError>>,
{
    send(
        "loadCodeAssist",
        json!({"metadata": {"ideType": "ANTIGRAVITY"}}),
    )
    .await
}

/// 账号没有使用资格时返回 Google 给的原因；有资格或问不到时返回 `None`。
async fn ineligible_reason<F, Fut>(send: &mut F) -> Option<String>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<(reqwest::StatusCode, bytes::Bytes), QuotaError>>,
{
    let (status, body) = load_code_assist(send).await.ok()?;
    status
        .is_success()
        .then(|| parse_ineligible_reason(&body))
        .flatten()
}

async fn post(
    access_token: &str,
    method: &str,
    body: Value,
) -> Result<(reqwest::StatusCode, bytes::Bytes), QuotaError> {
    let response = crate::proxy::http_client::get()
        .post(format!("{API_BASE}:{method}"))
        .timeout(REQUEST_TIMEOUT)
        .bearer_auth(access_token)
        .header(reqwest::header::USER_AGENT, user_agent(agy_version().await))
        .json(&body)
        .send()
        .await?;
    let status = response.status();
    let body = response.bytes().await?;
    if body.len() > MAX_BODY {
        return Err(QuotaError::Parse);
    }
    Ok((status, body))
}

fn parse(body: &[u8]) -> Option<Vec<QuotaTier>> {
    let response: SummaryResponse = serde_json::from_slice(body).ok()?;
    collect_tiers(
        response
            .groups
            .into_iter()
            .flat_map(|group| group.buckets)
            .map(|bucket| {
                (
                    bucket.bucket_id,
                    bucket.remaining_fraction,
                    bucket.reset_time,
                )
            }),
    )
}

/// `loadCodeAssist` 响应里的套餐名：先看 `paidTier.name`（去掉前面多余的「Google 」，如
/// 「Google AI Pro」→「AI Pro」），没有时按 `currentTier.id` 写 Free / Paid（gemini-cli 和
/// CodexBar 都这样取）。Gemini CLI 的额度也用它
pub(crate) fn code_assist_plan(body: &[u8]) -> Option<String> {
    let response: LoadCodeAssistResponse = serde_json::from_slice(body).ok()?;
    fn tier_name(tier: &Option<Value>) -> Option<&str> {
        tier.as_ref()?
            .get("name")?
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }
    if let Some(name) = tier_name(&response.paid_tier) {
        let id = response
            .paid_tier
            .as_ref()
            .and_then(|tier| tier.get("id")?.as_str());
        return Some(format_plan_name(name, id));
    }
    let id = response.current_tier.as_ref()?.get("id")?.as_str()?;
    match id {
        "free-tier" => Some("Free".to_string()),
        "standard-tier" => Some("Paid".to_string()),
        _ => tier_name(&response.current_tier).map(|name| format_plan_name(name, Some(id))),
    }
}

/// 规整 `loadCodeAssist` 的套餐显示名：去掉 `Google AI <档位>` 前面多余的 `Google `，
/// 再补齐 Ultra 5x / 20x 档位。
fn format_plan_name(name: &str, tier_id: Option<&str>) -> String {
    let short = strip_google_ai_prefix(name);
    with_ultra_variant(short, tier_id)
}

/// 去掉 `Google AI <档位>` 前面多余的 `Google `：授权中心（Antigravity）和官方卡（Antigravity /
/// Gemini）本身已标明服务，留着「Google 」既不增加信息，又容易把第二行后面的添加日期截成省略号。
/// 仅当 `Google ` 后紧跟 `AI <非空内容>` 时裁剪，避免误伤 `"Google AI"` 本身或其它名称。
fn strip_google_ai_prefix(name: &str) -> &str {
    let Some(prefix) = name.get(..7) else {
        return name;
    };
    if !prefix.eq_ignore_ascii_case("google ") {
        return name;
    }
    let rest = name[7..].trim_start();
    match rest.get(..3) {
        Some(ai) if ai.eq_ignore_ascii_case("ai ") && !rest[3..].trim().is_empty() => rest,
        _ => name,
    }
}

/// Google AI Ultra 分 5x、20x 两档，`paidTier.name` 都只写「Google AI Ultra」，靠 id 区分
/// （11-07 实测）：`g1-ultra-lite-tier` 是 5x（升级提示写「可升级到更高的 Ultra 方案」），
/// `g1-ultra-tier` 是 20x（「已是最好的 Google AI 方案」）。名字里已带档位时不重复补。
fn with_ultra_variant(name: &str, tier_id: Option<&str>) -> String {
    let variant = match tier_id {
        Some("g1-ultra-lite-tier") => "5x",
        Some("g1-ultra-tier") => "20x",
        _ => return name.to_string(),
    };
    let lower = name.to_ascii_lowercase();
    if !lower.contains("ultra") || lower.contains("5x") || lower.contains("20x") {
        return name.to_string();
    }
    format!("{name} {variant}")
}

/// `loadCodeAssist` 返回的 `cloudaicompanionProject`（如免费普通号的 `"aicode-consumers"`），
/// 兼容字符串或 `{"id": ...}` / `{"projectId": ...}` 对象；去空白，不拼 `"projects/"` 前缀。
fn parse_project(body: &[u8]) -> Option<String> {
    let response: LoadCodeAssistResponse = serde_json::from_slice(body).ok()?;
    match response.cloudaicompanion_project.as_ref()? {
        Value::String(project) => non_empty(Some(project.as_str())),
        Value::Object(map) => non_empty(map.get("id").and_then(Value::as_str))
            .or_else(|| non_empty(map.get("projectId").and_then(Value::as_str))),
        _ => None,
    }
}

/// 账号没有 Antigravity 使用资格时提取 Google 给的原因：
/// - 非企业托管账号（`gcpManaged != true`）用 Antigravity 必须具备 `free-tier` 资格（和 agy /
///   桌面端 `ValidateAndOnboardAccount` 一致）；锁区（如 `UNSUPPORTED_LOCATION`）的订阅号虽带
///   `standard-tier` 或 `paidTier`，但 `free-tier` 落在 `ineligibleTiers` 里，照样用不了。
/// - 其余情况沿用原规则：没有 `currentTier` 时从 `ineligibleTiers` 取第一条非空 `reasonMessage`。
fn parse_ineligible_reason(body: &[u8]) -> Option<String> {
    let response: LoadCodeAssistResponse = serde_json::from_slice(body).ok()?;
    let allowed_tiers = response.allowed_tiers.as_deref().unwrap_or_default();
    let ineligible_tiers = response.ineligible_tiers.as_deref().unwrap_or_default();

    let current_id = response
        .current_tier
        .as_ref()
        .and_then(|tier| tier.get("id")?.as_str());
    let has_free_tier = current_id == Some("free-tier")
        || allowed_tiers
            .iter()
            .any(|tier| tier.id.as_deref() == Some("free-tier"));

    if response.gcp_managed != Some(true) && !has_free_tier {
        if let Some(reason) = ineligible_tiers
            .iter()
            .filter(|tier| tier.tier_id.as_deref() == Some("free-tier"))
            .find_map(|tier| non_empty(tier.reason_message.as_deref()))
        {
            return Some(reason);
        }
    }

    if response.current_tier.is_some() {
        return None;
    }
    ineligible_tiers
        .iter()
        .find_map(|tier| non_empty(tier.reason_message.as_deref()))
}

fn non_empty(text: Option<&str>) -> Option<String> {
    let trimmed = text?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Google 错误体里的 `error.message`，截短；拿不到时为空串。
fn error_message(body: &[u8]) -> String {
    serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .and_then(|body| body.error?.message)
        .map(|message| message.chars().take(200).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
