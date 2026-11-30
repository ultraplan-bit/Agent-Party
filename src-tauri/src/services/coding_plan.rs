//! Token Plan / 编程套餐额度查询服务
//!
//! 支持 Kimi For Coding、智谱 GLM、MiniMax、ZenMux、火山方舟、OpenCode Go、Command Code、
//! Ollama Cloud、小米 MiMo Token Plan 的套餐额度查询。复用 subscription 模块的 SubscriptionQuota / QuotaTier 类型。

use super::subscription::{
    CredentialStatus, QuotaTier, SubscriptionQuota, TIER_CREDITS, TIER_FIVE_HOUR, TIER_MONTHLY,
    TIER_WEEKLY_LIMIT,
};
use super::usage_http::{parse_f64, send_for_json, JsonReply};
use crate::codex_config::codex_url_host_matches_any;
use std::time::{SystemTime, UNIX_EPOCH};

// ── 供应商检测 ──────────────────────────────────────────────

enum CodingPlanProvider {
    Kimi,
    ZhipuCn,
    ZhipuEn,
    MiniMaxCn,
    MiniMaxEn,
    ZenMux,
    /// 火山方舟 Agent Plan / Coding Plan（base_url 形如
    /// `https://ark.cn-beijing.volces.com/api/plan[/v3]`（Agent Plan）
    /// 或 `/api/coding[/v3]`（Coding Plan））。
    Volcengine,
    /// OpenCode Go（$10/月订阅，美元额度三时间窗口）。base_url 分两个入口：
    /// `https://opencode.ai/inference/go/anthropic`（Anthropic 端，现行文档地址）
    /// 与 `https://opencode.ai/zen/go`（旧入口），OpenAI Chat 端在各自后面加 `/v1`。
    OpencodeGo,
    /// Command Code（Claude 使用 `/provider`，Codex 使用 `/provider/v1`）。
    CommandCode,
    /// Ollama Cloud（Claude 端 `https://ollama.com`，OpenAI 端 `https://ollama.com/v1`）。
    /// 本地 Ollama（localhost:11434）没有额度，不命中。
    OllamaCloud,
    /// 小米 MiMo Token Plan（`https://token-plan-cn.xiaomimimo.com/anthropic`、`/v1`）。
    /// 按量付费的 `api.xiaomimimo.com` 是另一套 Key，走余额查询，不在此命中。
    MimoTokenPlan,
}

fn detect_provider(base_url: &str) -> Option<CodingPlanProvider> {
    let host_is = |hosts: &[&str]| codex_url_host_matches_any(base_url, hosts);
    let path = url_path(base_url);
    let path_starts = |prefixes: &[&str]| prefixes.iter().any(|p| path.starts_with(p));
    if host_is(&["api.kimi.com"]) && path_starts(&["/coding"]) {
        Some(CodingPlanProvider::Kimi)
    } else if host_is(&["bigmodel.cn"]) {
        Some(CodingPlanProvider::ZhipuCn)
    } else if host_is(&["api.z.ai"]) {
        Some(CodingPlanProvider::ZhipuEn)
    } else if host_is(&["api.minimaxi.com", "api.minimax.cn"]) {
        Some(CodingPlanProvider::MiniMaxCn)
    } else if host_is(&["api.minimax.io"]) {
        Some(CodingPlanProvider::MiniMaxEn)
    } else if host_is(&["zenmux.ai"]) {
        Some(CodingPlanProvider::ZenMux)
    } else if host_is(&["opencode.ai"]) && path_starts(&["/zen/go", "/inference/go"]) {
        // 覆盖 /zen/go、/zen/go/v1 与 /inference/go、/inference/go/v1、
        // /inference/go/anthropic；Zen 按量版（/zen/v1 或 /inference/v1）
        // 没有任何用量/余额 API（实测 404），刻意不命中。
        Some(CodingPlanProvider::OpencodeGo)
    } else if host_is(&["api.commandcode.ai"])
        && (path == "/provider" || path.starts_with("/provider/"))
    {
        // 只有 /provider（Claude）与 /provider/v1（Codex）两个入口，不认 /providers。
        Some(CodingPlanProvider::CommandCode)
    } else if host_is(&["volces.com"]) && path_starts(&["/api/plan", "/api/coding"]) {
        // 仅匹配 Agent Plan（/api/plan[/v3]）与 Coding Plan（/api/coding[/v3]）
        // 入口；DouBaoSeed 按量付费走 /api/v3 与 /api/compatible，没有套餐
        // 额度，不在此命中。用量探测本身是双 plan 自动探测（GetAFPUsage →
        // GetCodingPlanUsage），无需在此区分两种订阅。
        Some(CodingPlanProvider::Volcengine)
    } else if host_is(&["ollama.com"]) {
        Some(CodingPlanProvider::OllamaCloud)
    } else if host_is(&["token-plan-cn.xiaomimimo.com"]) {
        Some(CodingPlanProvider::MimoTokenPlan)
    } else {
        None
    }
}

/// `base_url` 的路径部分（小写，不含查询串和片段），没有 scheme 也能取。
fn url_path(base_url: &str) -> String {
    let url = base_url.trim().to_ascii_lowercase();
    let rest = crate::codex_config::url_after_scheme(&url);
    let path = rest.find(['/', '?', '#']).map_or("", |i| &rest[i..]);
    path.split(['?', '#']).next().unwrap_or("").to_string()
}

/// 按地址认出的套餐 id，取值与前端 `CodingPlanProviderEntry.id` 一致
/// （写进 `usage_script.coding_plan_provider`，用量弹窗下拉按它回显）。
/// 智谱团队版与个人版地址相同、无法自动区分，这里永远返回个人版。
pub(crate) fn detect_provider_id(base_url: &str) -> Option<&'static str> {
    Some(match detect_provider(base_url)? {
        CodingPlanProvider::Kimi => "kimi",
        CodingPlanProvider::ZhipuCn | CodingPlanProvider::ZhipuEn => "zhipu",
        CodingPlanProvider::MiniMaxCn | CodingPlanProvider::MiniMaxEn => "minimax",
        CodingPlanProvider::ZenMux => "zenmux",
        CodingPlanProvider::Volcengine => "volcengine",
        CodingPlanProvider::OpencodeGo => "opencode_go",
        CodingPlanProvider::CommandCode => "command_code",
        CodingPlanProvider::OllamaCloud => "ollama_cloud",
        CodingPlanProvider::MimoTokenPlan => "mimo",
    })
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn millis_to_iso8601(ms: i64) -> Option<String> {
    let secs = ms / 1000;
    let nsecs = ((ms % 1000) * 1_000_000) as u32;
    chrono::DateTime::from_timestamp(secs, nsecs).map(|dt| dt.to_rfc3339())
}

/// 从 JSON 值提取重置时间，兼容字符串和数字格式
/// - 字符串：直接返回（ISO 8601）
/// - 数字：自动判断秒/毫秒并转为 ISO 8601
fn extract_reset_time(value: &serde_json::Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    if let Some(n) = value.as_i64() {
        // 0/负时间戳（如火山 session 无活跃窗口回 -1）视为无重置时间
        if n <= 0 {
            return None;
        }
        // 区分秒和毫秒：秒级时间戳 < 1e12，毫秒 >= 1e12
        let ms = if n < 1_000_000_000_000 { n * 1000 } else { n };
        return millis_to_iso8601(ms);
    }
    None
}

fn make_error(msg: String) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: "coding_plan".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: false,
        tiers: vec![],
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: Some(msg),
        queried_at: Some(now_millis()),
    }
}

/// 凭据被拒（401/403）：标记为过期，错误文案带上状态码。
fn auth_error(status: reqwest::StatusCode) -> SubscriptionQuota {
    expired_key_error(format!("Authentication failed (HTTP {status})"))
}

fn expired_key_error(error: String) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: "coding_plan".to_string(),
        credential_status: CredentialStatus::Expired,
        credential_message: Some("Invalid API key".to_string()),
        success: false,
        tiers: vec![],
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: Some(error),
        queried_at: Some(now_millis()),
    }
}

/// 套餐查询的结果。智谱个人版账户没有 Coding Plan（按量付费）时单独返回
/// `ZhipuNoPlan`（内含原来的失败结果），用量查询入口据此改查账户余额
/// （`commands::provider` 的 token_plan 分支）；不回落的调用方用 [`Self::into_quota`]。
pub(crate) enum CodingPlanOutcome {
    Quota(SubscriptionQuota),
    ZhipuNoPlan(SubscriptionQuota),
}

impl CodingPlanOutcome {
    pub(crate) fn into_quota(self) -> SubscriptionQuota {
        match self {
            Self::Quota(quota) | Self::ZhipuNoPlan(quota) => quota,
        }
    }
}

mod kimi;
use kimi::query_kimi;
mod zhipu;
use zhipu::{query_zhipu, query_zhipu_team};
mod minimax;
use minimax::query_minimax;
mod zenmux;
use zenmux::query_zenmux;
mod opencode_go;
use opencode_go::query_opencode_go;
mod ollama_cloud;
use ollama_cloud::query_ollama_cloud;
mod mimo;
use mimo::query_mimo_token_plan;
mod command_code;
use command_code::query_command_code;
mod volcengine;
pub(crate) use kimi::query_kimi_at;
use volcengine::query_volcengine;

// ── 公开入口 ────────────────────────────────────────────────

/// 构造"凭据缺失 / 域名未命中"的失败结果（NotFound 状态 + 明确错误文案）。
fn coding_plan_not_found(error: &str) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: "coding_plan".to_string(),
        credential_status: CredentialStatus::NotFound,
        credential_message: None,
        success: false,
        tiers: vec![],
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: Some(error.to_string()),
        queried_at: None,
    }
}

/// 查询编程套餐额度。瞬时传输失败（网络/超时/读体中断）返回 `Err`（前端 reject →
/// retry + 保留上次成功值）；确定性失败（凭据缺失/未知域名/鉴权/非 2xx/业务错误）
/// 返回 `Ok(success:false)` 立即透出文案。判定按 reqwest 错误种类在折叠点完成。
///
/// `coding_plan_provider` 显式标识用于无法靠 base_url 区分的供应商（当前为智谱团队版
/// `zhipu_team`——其 base_url 与个人版智谱相同）；其余情况走 `detect_provider`。
pub async fn get_coding_plan_quota(
    base_url: &str,
    api_key: &str,
    access_key_id: Option<&str>,
    secret_access_key: Option<&str>,
    coding_plan_provider: Option<&str>,
    team_organization_id: Option<&str>,
    team_project_id: Option<&str>,
) -> Result<SubscriptionQuota, String> {
    query_coding_plan(
        base_url,
        api_key,
        access_key_id,
        secret_access_key,
        coding_plan_provider,
        team_organization_id,
        team_project_id,
    )
    .await
    .map(CodingPlanOutcome::into_quota)
}

/// 同 [`get_coding_plan_quota`]，但把「智谱账户没有 Coding Plan」单独返回，
/// 供用量查询入口改查余额。
pub(crate) async fn query_coding_plan(
    base_url: &str,
    api_key: &str,
    access_key_id: Option<&str>,
    secret_access_key: Option<&str>,
    coding_plan_provider: Option<&str>,
    team_organization_id: Option<&str>,
    team_project_id: Option<&str>,
) -> Result<CodingPlanOutcome, String> {
    use CodingPlanOutcome::Quota;

    // 智谱团队版：base_url 与个人版智谱（open.bigmodel.cn）相同，detect_provider 无法
    // 区分，必须靠显式 coding_plan_provider == "zhipu_team" 路由。需 api_key + 组织 ID
    // + 项目 ID 三者齐全，缺任一返回 NotFound 引导补全。
    if coding_plan_provider
        .map(|p| p.eq_ignore_ascii_case("zhipu_team"))
        .unwrap_or(false)
    {
        let organization_id = team_organization_id.unwrap_or("").trim();
        let project_id = team_project_id.unwrap_or("").trim();
        if api_key.trim().is_empty() || organization_id.is_empty() || project_id.is_empty() {
            return Ok(Quota(coding_plan_not_found(
                "Zhipu team plan needs the API key + organization ID + project ID",
            )));
        }
        return query_zhipu_team(api_key, organization_id, project_id)
            .await
            .map(Quota);
    }

    let provider = match detect_provider(base_url) {
        Some(p) => p,
        // 域名未命中已知套餐供应商（如第三方中转站）：给出明确错误而非静默失败
        None => return Ok(Quota(coding_plan_not_found("Unknown coding plan provider"))),
    };

    // 火山方舟走控制面 AK/SK 签名（区别于其他供应商的数据面 Bearer api_key），凭据
    // 校验与查询路径都不同，单独分支提前处理。
    if let CodingPlanProvider::Volcengine = provider {
        let ak = access_key_id.unwrap_or("").trim();
        let sk = secret_access_key.unwrap_or("").trim();
        if ak.is_empty() || sk.is_empty() {
            return Ok(Quota(coding_plan_not_found(
                "Volcengine usage query needs the account AccessKey ID + Secret (not the inference API key)",
            )));
        }
        return query_volcengine(base_url, ak, sk).await.map(Quota);
    }

    // 其余供应商：数据面 Bearer api_key。
    // 与 balance::get_balance 一致：给出明确错误，避免 footer 显示无信息的失败
    if api_key.trim().is_empty() {
        return Ok(Quota(coding_plan_not_found("API key is empty")));
    }

    let quota = match provider {
        CodingPlanProvider::ZhipuCn | CodingPlanProvider::ZhipuEn => {
            return query_zhipu(base_url, api_key).await
        }
        CodingPlanProvider::Kimi => query_kimi(api_key).await,
        CodingPlanProvider::MiniMaxCn => query_minimax(api_key, true).await,
        CodingPlanProvider::MiniMaxEn => query_minimax(api_key, false).await,
        CodingPlanProvider::ZenMux => query_zenmux(base_url, api_key).await,
        CodingPlanProvider::OpencodeGo => query_opencode_go(api_key).await,
        CodingPlanProvider::CommandCode => query_command_code(api_key).await,
        CodingPlanProvider::OllamaCloud => query_ollama_cloud(api_key).await,
        CodingPlanProvider::MimoTokenPlan => query_mimo_token_plan(api_key).await,
        // 火山已在上面的 AK/SK 分支提前返回，此处不可达。
        CodingPlanProvider::Volcengine => {
            unreachable!("volcengine handled via AK/SK branch above")
        }
    };
    quota.map(Quota)
}

#[cfg(test)]
mod tests;
