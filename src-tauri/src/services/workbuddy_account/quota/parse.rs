//! Decode WorkBuddy resource summaries, enterprise limits and package expiries.

use serde_json::Value;

use super::{FetchError, WorkBuddyCreditExpiry, WorkBuddyQuotaSnapshot};

/// 「切片」资源（按天切的额度，见 WorkBuddy `isSliceCapacityResource`）：当天的切片今晚就到期，
/// 天天提醒没有意义，不进到期列表
const SLICE_CAPACITY_TYPE: i64 = 4;
/// 计费后端的日期时间串（`2026-11-30 23:59:59`）是北京时间
const BILLING_UTC_OFFSET_SECS: i32 = 8 * 3600;
/// 到期时间远于这么久（官方用 2035、2049 这类日期占位）当作不会过期
const NEVER_EXPIRES_AFTER_MS: i64 = 10 * 365 * 24 * 3600 * 1000;

/// 当天 0 点到 23:59:59（本地时间，同 WorkBuddy 的 `buildSlicePeriodRange`）。
pub(crate) fn slice_period(day: chrono::NaiveDate) -> (String, String) {
    (
        format!("{} 00:00:00", day.format("%Y-%m-%d")),
        format!("{} 23:59:59", day.format("%Y-%m-%d")),
    )
}

/// 积分数：字符串或数字，非有限 / 非正一律当 0（同 WorkBuddy 的 `toCount` + `sumSummaryCapacity`）。
fn count(value: Option<&Value>) -> f64 {
    let number = match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    number.filter(|n| n.is_finite() && *n > 0.0).unwrap_or(0.0)
}

pub(crate) fn parse_summary(
    body: &[u8],
    queried_at: i64,
) -> Result<WorkBuddyQuotaSnapshot, FetchError> {
    let doc: Value = serde_json::from_slice(body)
        .map_err(|_| FetchError::Failed("额度接口回了看不懂的数据".into()))?;
    let data = business_data(&doc)?;
    let (mut total, mut remaining, mut used) = (0.0, 0.0, 0.0);
    for package in data
        .get("Packages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        total += count(package.get("CycleTotalCapacity"));
        remaining += count(package.get("CycleRemainCapacity"));
        used += count(package.get("CycleUsedCapacity"));
    }
    Ok(WorkBuddyQuotaSnapshot {
        plan_name: data
            .get("SubscriptionPackageName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
        is_paid: data
            .get("IsPaidUser")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        total,
        remaining,
        used,
        unlimited: false,
        queried_at,
        expiries: None,
    })
}

/// 企业号本周期的限额（`limitNum`，-1 为不限）和已用（`credit`），同 WorkBuddy `getEnterpriseUsage`；
/// 它另一处读的是 `limit_num` / `used_num`，两种拼法都认。剩余的限额到本周期结束（`cycleEndTime`）作废，
/// 和按月发放的资源包一样记成一笔到期。
pub(crate) fn parse_enterprise_usage(
    body: &[u8],
    queried_at: i64,
) -> Result<WorkBuddyQuotaSnapshot, FetchError> {
    let doc: Value = serde_json::from_slice(body)
        .map_err(|_| FetchError::Failed("额度接口回了看不懂的数据".into()))?;
    let data = business_data(&doc)?;
    let field = |names: [&str; 2]| names.into_iter().find_map(|name| data.get(name));
    let limit = match field(["limitNum", "limit_num"]) {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|limit| limit.is_finite())
    .ok_or_else(|| FetchError::Failed("企业额度接口没给限额".into()))?;
    let used = count(field(["credit", "used_num"]));
    let unlimited = limit < 0.0;
    let (total, remaining) = if unlimited {
        (0.0, 0.0)
    } else {
        (limit, (limit - used).max(0.0))
    };
    let expiries = billing_time(field(["cycleEndTime", "cycle_end_time"]))
        .filter(|at| !unlimited && remaining > 0.0 && at - queried_at < NEVER_EXPIRES_AFTER_MS)
        .map(|expires_at| WorkBuddyCreditExpiry {
            credits: remaining,
            expires_at: Some(expires_at),
        });
    Ok(WorkBuddyQuotaSnapshot {
        plan_name: None,
        is_paid: true,
        total,
        remaining,
        used,
        unlimited,
        queried_at,
        expiries: Some(expiries.into_iter().collect()),
    })
}

/// 业务码为 0 时取 `data`，否则报错。
fn business_data(doc: &Value) -> Result<&Value, FetchError> {
    let code = doc.get("code").and_then(|code| match code {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    });
    match (code, doc.get("data").filter(|data| data.is_object())) {
        (Some(0), Some(data)) => Ok(data),
        _ => Err(FetchError::Failed(format!(
            "额度接口返回错误（code={}）",
            code.map_or_else(|| "?".to_string(), |code| code.to_string())
        ))),
    }
}

pub(super) fn summary_package_codes(body: &[u8]) -> Vec<String> {
    let Ok(doc) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    doc.pointer("/data/Packages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| package.get("PackageCode").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// 计费时间：毫秒数（数字或数字串），或北京时间的 `YYYY-MM-DD HH:MM:SS`；空串、0 和认不出的为 `None`。
fn billing_time(value: Option<&Value>) -> Option<i64> {
    let ms = match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => {
            let text = text.trim();
            if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
                text.parse().ok()
            } else {
                let beijing = chrono::FixedOffset::east_opt(BILLING_UTC_OFFSET_SECS)?;
                chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
                    .ok()?
                    .and_local_timezone(beijing)
                    .single()
                    .map(|time| time.timestamp_millis())
            }
        }
        _ => None,
    }?;
    (ms > 0).then_some(ms)
}

/// 套餐明细 → 各资源包的剩余和到期时间。
///
/// 剩余照 WorkBuddy `resolvePackageCapacity`：有总容量（`CapacitySizePrecise`，一次性额度）就用
/// `CapacityRemainPrecise`，否则用本周期的剩余。到期取「资源到期」（`DeductionEndTime`，没有时
/// `ExpiredTime`）和「本周期结束」（`CycleEndTime`）里早的那个：按月发放的套餐资源要到 2035 年才
/// 到期，但这个月没用完的积分月底就作废了。
pub(crate) fn parse_packages(
    bodies: &[Vec<u8>],
    now: i64,
) -> Result<Vec<WorkBuddyCreditExpiry>, FetchError> {
    let mut seen = std::collections::HashSet::new();
    let mut expiries = Vec::new();
    for body in bodies {
        let doc: Value = serde_json::from_slice(body)
            .map_err(|_| FetchError::Failed("套餐明细接口回了看不懂的数据".into()))?;
        let data = business_data(&doc)?;
        for package in data
            .get("Accounts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            // 两个接口可能都回同一个资源（同 WorkBuddy 按 ResourceId 去重）
            if let Some(id) = package.get("ResourceId").filter(|id| !id.is_null()) {
                if !seen.insert(id.to_string()) {
                    continue;
                }
            }
            let slice = package.get("CapacityType").and_then(Value::as_i64)
                == Some(SLICE_CAPACITY_TYPE)
                && package
                    .get("SlicePeriodUsageDetails")
                    .and_then(Value::as_array)
                    .is_some_and(|details| !details.is_empty());
            if slice {
                continue;
            }
            let credits = if count(package.get("CapacitySizePrecise")) > 0.0 {
                count(package.get("CapacityRemainPrecise"))
            } else {
                let precise = count(package.get("CycleCapacityRemainPrecise"));
                if precise > 0.0 {
                    precise
                } else {
                    count(package.get("CycleCapacityRemain"))
                }
            };
            if credits <= 0.0 {
                continue;
            }
            let resource_end = billing_time(package.get("DeductionEndTime"))
                .or_else(|| billing_time(package.get("ExpiredTime")));
            let cycle_end = billing_time(package.get("CycleEndTime"));
            let expires_at = [resource_end, cycle_end]
                .into_iter()
                .flatten()
                .min()
                .filter(|at| at - now < NEVER_EXPIRES_AFTER_MS);
            expiries.push(WorkBuddyCreditExpiry {
                credits,
                expires_at,
            });
        }
    }
    expiries.sort_by_key(|expiry| expiry.expires_at.unwrap_or(i64::MAX));
    Ok(expiries)
}
