//! Structured management of CLIProxyAPI v8 `api-keys` provider groups.
//!
//! Reads the live `api-keys` section from either the local resident CPA daemon or
//! a configured remote CPA v8 instance, distinguishes Agent Party one-way synced
//! `"ap:*"` groups (read-only here) from CPA-native/user-managed groups, and
//! performs atomic `ETag`-protected read-modify-write updates serialized with
//! [`super::sync::CPA_PROVIDER_SYNC_LOCK`].

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::resident::ResidentCpaManager;
use super::sync::{AP_GROUP_NAME_PREFIX, CPA_PROVIDER_SYNC_LOCK};

/// Wildcard rule written into CPA v8 native `api-keys.<bucket>[].excluded-models`
/// to disable a channel (matching `cpamp` / CLIProxyAPI v8 semantics).
pub const DISABLE_ALL_MODELS_RULE: &str = "*";

/// Canonical CPA v8 `api-keys` protocol buckets editable in Agent Party.
pub const CPA_API_KEY_BUCKETS: &[&str] = &[
    "claude",
    "codex",
    "openai-compatibility",
    "gemini",
    "vertex",
    "xai",
    "interactions",
    "meta",
];

fn is_valid_bucket(bucket: &str) -> bool {
    CPA_API_KEY_BUCKETS.contains(&bucket)
}

fn is_openai_compat_bucket(bucket: &str) -> bool {
    bucket == "openai-compatibility"
}

fn is_ap_managed_name(name: &str) -> bool {
    name.trim()
        .to_ascii_lowercase()
        .starts_with(AP_GROUP_NAME_PREFIX)
}

fn extract_ap_provider_id(name: Option<&str>) -> Option<String> {
    let raw = name?.trim();
    let suffix = raw
        .strip_prefix(AP_GROUP_NAME_PREFIX)
        .or_else(|| {
            if raw.len() >= AP_GROUP_NAME_PREFIX.len()
                && raw[..AP_GROUP_NAME_PREFIX.len()].eq_ignore_ascii_case(AP_GROUP_NAME_PREFIX)
            {
                Some(&raw[AP_GROUP_NAME_PREFIX.len()..])
            } else {
                None
            }
        })?
        .trim();
    if suffix.is_empty() {
        None
    } else {
        Some(suffix.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeyEntry {
    pub api_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeyModel {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_mapping: Option<bool>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeyGroup {
    pub bucket: String,
    pub index: usize,
    pub managed_by_ap: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ap_provider_id: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_retry: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_cooling: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub models: Vec<CpaApiKeyModel>,
    #[serde(default)]
    pub excluded_models: Vec<String>,
    #[serde(default)]
    pub keys: Vec<CpaApiKeyEntry>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeysSnapshot {
    pub groups: Vec<CpaApiKeyGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeyGroupTarget {
    pub bucket: String,
    pub index: usize,
    #[serde(default)]
    pub original_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaApiKeyGroupInput {
    pub bucket: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub priority: Option<i32>,
    #[serde(default)]
    pub request_retry: Option<u32>,
    #[serde(default)]
    pub disable_cooling: Option<bool>,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub models: Vec<CpaApiKeyModel>,
    #[serde(default)]
    pub excluded_models: Vec<String>,
    #[serde(default)]
    pub keys: Vec<CpaApiKeyEntry>,
    #[serde(default)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCpaApiKeyGroupInput {
    #[serde(default)]
    pub target: Option<CpaApiKeyGroupTarget>,
    pub group: CpaApiKeyGroupInput,
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn validate_http_url(raw: &str, field_name: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let parsed =
        url::Url::parse(trimmed).map_err(|_| format!("{field_name} 必须是有效的 HTTP(S) URL"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(format!(
            "{field_name} 必须是 HTTP(S) URL，且不能包含内嵌凭据、查询参数或锚点"
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn parse_key_entry(value: &Value) -> Option<CpaApiKeyEntry> {
    let obj = value.as_object()?;
    let api_key = obj
        .get("api-key")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let weight = obj
        .get("weight")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let proxy_url = non_empty_trimmed(obj.get("proxy-url").and_then(Value::as_str));
    let mut extra = Map::new();
    for (k, v) in obj {
        if !matches!(k.as_str(), "api-key" | "weight" | "proxy-url") {
            extra.insert(k.clone(), v.clone());
        }
    }
    Some(CpaApiKeyEntry {
        api_key,
        weight,
        proxy_url,
        extra,
    })
}

fn parse_model_entry(value: &Value) -> Option<CpaApiKeyModel> {
    match value {
        Value::String(s) => {
            let name = s.trim();
            if name.is_empty() {
                None
            } else {
                Some(CpaApiKeyModel {
                    name: name.to_string(),
                    alias: None,
                    force_mapping: None,
                    extra: Map::new(),
                })
            }
        }
        Value::Object(obj) => {
            let name = non_empty_trimmed(obj.get("name").and_then(Value::as_str))?;
            let alias = non_empty_trimmed(obj.get("alias").and_then(Value::as_str));
            let force_mapping = obj.get("force-mapping").and_then(Value::as_bool);
            let mut extra = Map::new();
            for (k, v) in obj {
                if !matches!(k.as_str(), "name" | "alias" | "force-mapping") {
                    extra.insert(k.clone(), v.clone());
                }
            }
            Some(CpaApiKeyModel {
                name,
                alias,
                force_mapping,
                extra,
            })
        }
        _ => None,
    }
}

fn parse_group_object(bucket: &str, index: usize, value: &Value) -> Option<CpaApiKeyGroup> {
    let obj = value.as_object()?;
    let name = non_empty_trimmed(obj.get("name").and_then(Value::as_str));
    let managed_by_ap = name.as_deref().is_some_and(is_ap_managed_name);
    let ap_provider_id = if managed_by_ap {
        extract_ap_provider_id(name.as_deref())
    } else {
        None
    };
    let base_url = non_empty_trimmed(obj.get("base-url").and_then(Value::as_str));
    let prefix = non_empty_trimmed(obj.get("prefix").and_then(Value::as_str));
    let priority = obj
        .get("priority")
        .and_then(Value::as_i64)
        .and_then(|v| i32::try_from(v).ok());
    let request_retry = obj
        .get("request-retry")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let disable_cooling = obj.get("disable-cooling").and_then(Value::as_bool);
    let proxy_url = non_empty_trimmed(obj.get("proxy-url").and_then(Value::as_str));

    let mut headers = BTreeMap::new();
    if let Some(hdr_map) = obj.get("headers").and_then(Value::as_object) {
        for (k, v) in hdr_map {
            if let Some(val) = v.as_str() {
                headers.insert(k.clone(), val.to_string());
            }
        }
    }

    let models = obj
        .get("models")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_model_entry).collect())
        .unwrap_or_default();

    let raw_excluded_models: Vec<String> = obj
        .get("excluded-models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| non_empty_trimmed(v.as_str()))
                .collect()
        })
        .unwrap_or_default();

    let explicit_disabled = obj
        .get("disabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let has_disable_all_rule = raw_excluded_models
        .iter()
        .any(|m| m == DISABLE_ALL_MODELS_RULE);
    let disabled = if is_openai_compat_bucket(bucket) {
        explicit_disabled
    } else {
        has_disable_all_rule || explicit_disabled
    };
    let excluded_models: Vec<String> = raw_excluded_models
        .into_iter()
        .filter(|m| m != DISABLE_ALL_MODELS_RULE)
        .collect();

    let keys = obj
        .get("keys")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_key_entry).collect())
        .unwrap_or_default();

    let mut extra = Map::new();
    for (k, v) in obj {
        if !matches!(
            k.as_str(),
            "name"
                | "disabled"
                | "base-url"
                | "prefix"
                | "priority"
                | "request-retry"
                | "disable-cooling"
                | "proxy-url"
                | "headers"
                | "models"
                | "excluded-models"
                | "keys"
        ) {
            extra.insert(k.clone(), v.clone());
        }
    }

    Some(CpaApiKeyGroup {
        bucket: bucket.to_string(),
        index,
        managed_by_ap,
        ap_provider_id,
        disabled,
        name,
        base_url,
        prefix,
        priority,
        request_retry,
        disable_cooling,
        proxy_url,
        headers,
        models,
        excluded_models,
        keys,
        extra,
    })
}

/// Parse CPA `/v8/management/config` `api-keys` object into structured groups.
/// Canonical buckets are emitted first in standard order, followed by any unknown
/// custom buckets present on the CPA instance.
pub fn parse_api_keys_groups(api_keys: Option<&Value>) -> Vec<CpaApiKeyGroup> {
    let Some(map) = api_keys.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    let mut visited = HashSet::new();

    for bucket in CPA_API_KEY_BUCKETS {
        visited.insert(*bucket);
        if let Some(entries) = map.get(*bucket).and_then(Value::as_array) {
            for (index, entry) in entries.iter().enumerate() {
                if let Some(group) = parse_group_object(bucket, index, entry) {
                    groups.push(group);
                }
            }
        }
    }

    let mut extra_buckets: Vec<&String> = map
        .keys()
        .filter(|k| !visited.contains(k.as_str()))
        .collect();
    extra_buckets.sort();
    for bucket in extra_buckets {
        if let Some(entries) = map.get(bucket).and_then(Value::as_array) {
            for (index, entry) in entries.iter().enumerate() {
                if let Some(group) = parse_group_object(bucket, index, entry) {
                    groups.push(group);
                }
            }
        }
    }

    groups
}

fn compile_group_input(input: &CpaApiKeyGroupInput) -> Result<(String, Value), String> {
    let bucket = input.bucket.trim();
    if !is_valid_bucket(bucket) {
        return Err(format!("不支持的 CPA 协议桶: {bucket}"));
    }

    let name = non_empty_trimmed(input.name.as_deref());
    if let Some(ref n) = name {
        if is_ap_managed_name(n) {
            return Err(format!(
                "分组名称不能以 \"{AP_GROUP_NAME_PREFIX}\" 开头，该前缀保留给 Agent Party 单向同步使用"
            ));
        }
    }

    let base_url = match non_empty_trimmed(input.base_url.as_deref()) {
        Some(raw) => Some(validate_http_url(&raw, "Base URL")?),
        None => {
            if matches!(bucket, "codex" | "openai-compatibility") {
                return Err(format!("{bucket} 协议桶必须填写 Base URL"));
            }
            None
        }
    };

    let mut compiled_keys = Vec::new();
    for key_entry in &input.keys {
        let secret = key_entry.api_key.trim();
        if secret.is_empty() && !is_openai_compat_bucket(bucket) {
            continue;
        }
        if secret.is_empty()
            && key_entry.weight.is_none()
            && non_empty_trimmed(key_entry.proxy_url.as_deref()).is_none()
            && key_entry.extra.is_empty()
        {
            continue;
        }
        let mut obj = key_entry.extra.clone();
        obj.remove("api-key");
        obj.remove("weight");
        obj.remove("proxy-url");
        obj.insert("api-key".into(), Value::String(secret.to_string()));
        if let Some(weight) = key_entry.weight.filter(|&w| w > 0) {
            obj.insert("weight".into(), json!(weight.min(1_000_000)));
        }
        if is_openai_compat_bucket(bucket) {
            if let Some(proxy) = non_empty_trimmed(key_entry.proxy_url.as_deref()) {
                obj.insert("proxy-url".into(), Value::String(proxy));
            }
        }
        compiled_keys.push(Value::Object(obj));
    }
    if compiled_keys.is_empty() && !is_openai_compat_bucket(bucket) {
        return Err("至少需要填写一条有效的 API Key".into());
    }

    let mut obj = input.extra.clone();
    for known in [
        "name",
        "disabled",
        "base-url",
        "prefix",
        "priority",
        "request-retry",
        "disable-cooling",
        "proxy-url",
        "headers",
        "models",
        "excluded-models",
        "keys",
    ] {
        obj.remove(known);
    }

    if is_openai_compat_bucket(bucket) && input.disabled {
        obj.insert("disabled".into(), Value::Bool(true));
    }

    if let Some(n) = name {
        obj.insert("name".into(), Value::String(n));
    }
    if let Some(url) = base_url {
        obj.insert("base-url".into(), Value::String(url));
    }
    if let Some(prefix) = non_empty_trimmed(input.prefix.as_deref()) {
        obj.insert("prefix".into(), Value::String(prefix));
    }
    if let Some(priority) = input.priority {
        obj.insert("priority".into(), json!(priority));
    }
    if let Some(request_retry) = input.request_retry {
        obj.insert("request-retry".into(), json!(request_retry));
    }
    if let Some(disable_cooling) = input.disable_cooling {
        obj.insert("disable-cooling".into(), json!(disable_cooling));
    }
    if bucket != "openai-compatibility" {
        if let Some(proxy) = non_empty_trimmed(input.proxy_url.as_deref()) {
            obj.insert("proxy-url".into(), Value::String(proxy));
        }
    }

    let mut headers = Map::new();
    for (k, v) in &input.headers {
        let key = k.trim();
        let val = v.trim();
        if !key.is_empty() && !val.is_empty() {
            headers.insert(key.to_string(), Value::String(val.to_string()));
        }
    }
    if !headers.is_empty() {
        obj.insert("headers".into(), Value::Object(headers));
    }

    let mut models = Vec::new();
    let mut seen_clients = HashSet::new();
    for model in &input.models {
        let model_name = model.name.trim();
        if model_name.is_empty() {
            continue;
        }
        let alias = non_empty_trimmed(model.alias.as_deref());
        let effective = alias.as_deref().unwrap_or(model_name);
        if !seen_clients.insert(effective.to_string()) {
            continue;
        }
        let mut m = model.extra.clone();
        m.remove("name");
        m.remove("alias");
        m.remove("force-mapping");
        m.insert("name".into(), Value::String(model_name.to_string()));
        if let Some(ref a) = alias {
            m.insert("alias".into(), Value::String(a.clone()));
        } else if bucket == "openai-compatibility" {
            m.insert("alias".into(), Value::String(model_name.to_string()));
        }
        if model.force_mapping == Some(true)
            && bucket != "openai-compatibility"
            && alias.as_deref().is_some_and(|a| a != model_name)
        {
            m.insert("force-mapping".into(), json!(true));
        }
        models.push(Value::Object(m));
    }
    if !models.is_empty() {
        obj.insert("models".into(), Value::Array(models));
    }

    let mut excluded_seen = HashSet::new();
    let mut excluded: Vec<Value> = input
        .excluded_models
        .iter()
        .filter_map(|s| non_empty_trimmed(Some(s.as_str())))
        .filter(|s| s != DISABLE_ALL_MODELS_RULE)
        .filter(|s| excluded_seen.insert(s.clone()))
        .map(Value::String)
        .collect();
    if !is_openai_compat_bucket(bucket) && input.disabled {
        excluded.push(Value::String(DISABLE_ALL_MODELS_RULE.to_string()));
    }
    if !excluded.is_empty() {
        obj.insert("excluded-models".into(), Value::Array(excluded));
    }

    obj.insert("keys".into(), Value::Array(compiled_keys));

    Ok((bucket.to_string(), Value::Object(obj)))
}

fn entry_name(value: &Value) -> Option<String> {
    non_empty_trimmed(value.get("name").and_then(Value::as_str))
}

fn locate_target_index(
    entries: &[Value],
    target: &CpaApiKeyGroupTarget,
) -> Result<usize, String> {
    let expected_name = non_empty_trimmed(target.original_name.as_deref());

    if let Some(entry) = entries.get(target.index) {
        let actual_name = entry_name(entry);
        if expected_name.is_none() || actual_name == expected_name {
            return Ok(target.index);
        }
    }

    if let Some(ref expected) = expected_name {
        let matches: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| (entry_name(entry).as_deref() == Some(expected.as_str())).then_some(idx))
            .collect();
        if matches.len() == 1 {
            return Ok(matches[0]);
        }
    }

    Err(format!(
        "在 CPA 协议桶 {} 中找不到目标分组（可能已被外部修改，请刷新后重试）",
        target.bucket
    ))
}

fn ensure_not_ap_managed_entry(entry: &Value) -> Result<(), String> {
    if let Some(name) = entry_name(entry) {
        if is_ap_managed_name(&name) {
            return Err(format!(
                "分组 \"{name}\" 由 Agent Party 统一供应商库托管，请在本地供应商库中修改或取消同步"
            ));
        }
    }
    Ok(())
}

/// Pure transformation for saving (creating or updating) a user-managed CPA `api-keys` group.
pub fn apply_save_api_key_group(
    existing_api_keys: Option<&Value>,
    input: &SaveCpaApiKeyGroupInput,
) -> Result<Value, String> {
    let (target_bucket, compiled_entry) = compile_group_input(&input.group)?;
    let new_name = entry_name(&compiled_entry);

    let mut api_keys_map = existing_api_keys
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let mut same_bucket_replace_index: Option<usize> = None;

    if let Some(ref target) = input.target {
        let src_bucket = target.bucket.trim();
        let src_entries = api_keys_map
            .get_mut(src_bucket)
            .and_then(Value::as_array_mut)
            .ok_or_else(|| format!("CPA 配置中不存在协议桶: {src_bucket}"))?;
        let located = locate_target_index(src_entries, target)?;
        ensure_not_ap_managed_entry(&src_entries[located])?;

        if src_bucket == target_bucket {
            same_bucket_replace_index = Some(located);
        } else {
            src_entries.remove(located);
            if src_entries.is_empty() {
                api_keys_map.remove(src_bucket);
            }
        }
    }

    let dest_entries = api_keys_map
        .entry(target_bucket.clone())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !dest_entries.is_array() {
        *dest_entries = Value::Array(Vec::new());
    }
    let arr = dest_entries
        .as_array_mut()
        .ok_or_else(|| "CPA api-keys 协议桶格式异常".to_string())?;

    if let Some(ref candidate_name) = new_name {
        let duplicate = arr.iter().enumerate().any(|(idx, existing)| {
            same_bucket_replace_index != Some(idx)
                && entry_name(existing).as_deref() == Some(candidate_name.as_str())
        });
        if duplicate {
            return Err(format!(
                "协议桶 {target_bucket} 中已存在名为 \"{candidate_name}\" 的分组"
            ));
        }
    }

    if let Some(idx) = same_bucket_replace_index {
        arr[idx] = compiled_entry;
    } else {
        arr.push(compiled_entry);
    }

    Ok(Value::Object(api_keys_map))
}

/// Pure transformation for deleting a user-managed CPA `api-keys` group.
pub fn apply_delete_api_key_group(
    existing_api_keys: Option<&Value>,
    target: &CpaApiKeyGroupTarget,
) -> Result<Value, String> {
    let bucket = target.bucket.trim();
    let mut api_keys_map = existing_api_keys
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let entries = api_keys_map
        .get_mut(bucket)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("CPA 配置中不存在协议桶: {bucket}"))?;

    let located = locate_target_index(entries, target)?;
    ensure_not_ap_managed_entry(&entries[located])?;
    entries.remove(located);
    if entries.is_empty() {
        api_keys_map.remove(bucket);
    }

    Ok(Value::Object(api_keys_map))
}

/// Pure transformation for enabling or disabling a CPA `api-keys` group in place.
///
/// - For `openai-compatibility`: sets `"disabled": true` when disabled, removes `"disabled"` when enabled.
/// - For native buckets (`claude`, `codex`, `gemini`, `vertex`, `xai`, `interactions`, `meta`, ...):
///   appends `"*"` to `"excluded-models"` when disabled, removes `"*"` when enabled while preserving
///   all other excluded models and unknown fields (matching `cpamp` / CLIProxyAPI v8 semantics).
pub fn apply_toggle_api_key_group(
    existing_api_keys: Option<&Value>,
    target: &CpaApiKeyGroupTarget,
    disabled: bool,
) -> Result<Value, String> {
    let bucket = target.bucket.trim();
    let mut api_keys_map = existing_api_keys
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let entries = api_keys_map
        .get_mut(bucket)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("CPA 配置中不存在协议桶: {bucket}"))?;

    let located = locate_target_index(entries, target)?;
    ensure_not_ap_managed_entry(&entries[located])?;
    let entry_obj = entries[located]
        .as_object_mut()
        .ok_or_else(|| "CPA 分组配置格式异常".to_string())?;

    if is_openai_compat_bucket(bucket) {
        if disabled {
            entry_obj.insert("disabled".into(), Value::Bool(true));
        } else {
            entry_obj.remove("disabled");
        }
    } else {
        entry_obj.remove("disabled");
        let mut next_excluded: Vec<Value> = entry_obj
            .get("excluded-models")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| non_empty_trimmed(v.as_str()))
                    .filter(|s| s != DISABLE_ALL_MODELS_RULE)
                    .map(Value::String)
                    .collect()
            })
            .unwrap_or_default();
        if disabled {
            next_excluded.push(Value::String(DISABLE_ALL_MODELS_RULE.to_string()));
        }
        if next_excluded.is_empty() {
            entry_obj.remove("excluded-models");
        } else {
            entry_obj.insert("excluded-models".into(), Value::Array(next_excluded));
        }
    }

    Ok(Value::Object(api_keys_map))
}

/// Read all `api-keys` provider groups from the active local/remote CPA instance.
pub async fn list_cpa_api_key_groups(
    resident: &ResidentCpaManager,
) -> Result<CpaApiKeysSnapshot, String> {
    let management = resident.management_client().await?;
    let (config, etag) = management.get_config().await?;
    let groups = parse_api_keys_groups(config.get("api-keys"));
    Ok(CpaApiKeysSnapshot { groups, etag })
}

/// Create or update a CPA-native (non-`ap:`) `api-keys` group atomically with ETag protection
/// and serialized with Agent Party's provider pool sync lock.
pub async fn save_cpa_api_key_group(
    resident: &ResidentCpaManager,
    input: SaveCpaApiKeyGroupInput,
) -> Result<CpaApiKeysSnapshot, String> {
    let _sync_guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
    let management = resident.management_client().await?;

    let updated_groups = std::sync::Mutex::new(Vec::new());
    management
        .update_config_with_etag(|config| {
            let root = config
                .as_object_mut()
                .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
            let next_api_keys = apply_save_api_key_group(root.get("api-keys"), &input)?;
            let parsed = parse_api_keys_groups(Some(&next_api_keys));
            if let Ok(mut guard) = updated_groups.lock() {
                *guard = parsed;
            }
            root.insert("api-keys".into(), next_api_keys);
            Ok(())
        })
        .await?;

    let groups = updated_groups
        .into_inner()
        .unwrap_or_else(|e| e.into_inner());
    Ok(CpaApiKeysSnapshot { groups, etag: None })
}

/// Delete a CPA-native (non-`ap:`) `api-keys` group atomically with ETag protection
/// and serialized with Agent Party's provider pool sync lock.
pub async fn delete_cpa_api_key_group(
    resident: &ResidentCpaManager,
    target: CpaApiKeyGroupTarget,
) -> Result<CpaApiKeysSnapshot, String> {
    let _sync_guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
    let management = resident.management_client().await?;

    let updated_groups = std::sync::Mutex::new(Vec::new());
    management
        .update_config_with_etag(|config| {
            let root = config
                .as_object_mut()
                .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
            let next_api_keys = apply_delete_api_key_group(root.get("api-keys"), &target)?;
            let parsed = parse_api_keys_groups(Some(&next_api_keys));
            if let Ok(mut guard) = updated_groups.lock() {
                *guard = parsed;
            }
            if next_api_keys
                .as_object()
                .is_some_and(|map| map.is_empty())
            {
                root.remove("api-keys");
            } else {
                root.insert("api-keys".into(), next_api_keys);
            }
            Ok(())
        })
        .await?;

    let groups = updated_groups
        .into_inner()
        .unwrap_or_else(|e| e.into_inner());
    Ok(CpaApiKeysSnapshot { groups, etag: None })
}

/// Enable or disable a CPA-native (non-`ap:`) `api-keys` group atomically with ETag protection
/// and serialized with Agent Party's provider pool sync lock.
pub async fn toggle_cpa_api_key_group(
    resident: &ResidentCpaManager,
    target: CpaApiKeyGroupTarget,
    disabled: bool,
) -> Result<CpaApiKeysSnapshot, String> {
    let _sync_guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
    let management = resident.management_client().await?;

    let updated_groups = std::sync::Mutex::new(Vec::new());
    management
        .update_config_with_etag(|config| {
            let root = config
                .as_object_mut()
                .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
            let next_api_keys =
                apply_toggle_api_key_group(root.get("api-keys"), &target, disabled)?;
            let parsed = parse_api_keys_groups(Some(&next_api_keys));
            if let Ok(mut guard) = updated_groups.lock() {
                *guard = parsed;
            }
            root.insert("api-keys".into(), next_api_keys);
            Ok(())
        })
        .await?;

    let groups = updated_groups
        .into_inner()
        .unwrap_or_else(|e| e.into_inner());
    Ok(CpaApiKeysSnapshot { groups, etag: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input(bucket: &str, name: Option<&str>) -> CpaApiKeyGroupInput {
        CpaApiKeyGroupInput {
            bucket: bucket.into(),
            disabled: false,
            name: name.map(str::to_string),
            base_url: Some("https://relay.example.com/v1".into()),
            prefix: Some("team".into()),
            priority: Some(10),
            request_retry: Some(2),
            disable_cooling: Some(false),
            proxy_url: Some("socks5://127.0.0.1:1080".into()),
            headers: BTreeMap::from([("X-Org".into(), "acme".into())]),
            models: vec![CpaApiKeyModel {
                name: "claude-sonnet-4-6".into(),
                alias: Some("sonnet".into()),
                force_mapping: Some(true),
                extra: Map::new(),
            }],
            excluded_models: vec!["claude-opus-4-6".into()],
            keys: vec![
                CpaApiKeyEntry {
                    api_key: "sk-key-1".into(),
                    weight: Some(2),
                    proxy_url: Some("http://127.0.0.1:7890".into()),
                    extra: Map::new(),
                },
                CpaApiKeyEntry {
                    api_key: "sk-key-2".into(),
                    weight: Some(1),
                    proxy_url: None,
                    extra: Map::new(),
                },
            ],
            extra: Map::new(),
        }
    }

    #[test]
    fn parses_ap_managed_and_user_groups_while_preserving_extra_fields() {
        let raw = json!({
            "claude": [
                {
                    "name": "ap:p-1",
                    "base-url": "https://ap.example.com",
                    "keys": [{ "api-key": "sk-ap-managed" }]
                },
                {
                    "name": "remote-relay",
                    "base-url": "https://remote.example.com",
                    "custom-flag": true,
                    "keys": [
                        { "api-key": "sk-1", "weight": 3, "note": "primary" },
                        { "api-key": "sk-2" }
                    ],
                    "models": [
                        { "name": "claude-sonnet-4-6", "alias": "sonnet", "force-mapping": true, "fork": true }
                    ]
                }
            ],
            "openai-compatibility": [
                {
                    "name": "deepseek",
                    "base-url": "https://api.deepseek.com/v1",
                    "keys": [
                        { "api-key": "sk-ds", "proxy-url": "http://127.0.0.1:7890" }
                    ]
                }
            ]
        });

        let groups = parse_api_keys_groups(Some(&raw));
        assert_eq!(groups.len(), 3);

        assert!(groups[0].managed_by_ap);
        assert_eq!(groups[0].ap_provider_id.as_deref(), Some("p-1"));

        assert!(!groups[1].managed_by_ap);
        assert_eq!(groups[1].ap_provider_id, None);
        assert_eq!(groups[1].keys.len(), 2);
        assert_eq!(groups[1].keys[0].weight, Some(3));
        assert_eq!(groups[1].keys[0].extra.get("note"), Some(&json!("primary")));
        assert_eq!(groups[1].extra.get("custom-flag"), Some(&json!(true)));
        assert_eq!(groups[1].models[0].extra.get("fork"), Some(&json!(true)));

        assert_eq!(groups[2].bucket, "openai-compatibility");
        assert_eq!(
            groups[2].keys[0].proxy_url.as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }

    #[test]
    fn rejects_ap_prefix_on_create_and_protects_ap_groups_on_edit_or_delete() {
        let existing = json!({
            "claude": [
                {
                    "name": "ap:local-1",
                    "base-url": "https://ap.example.com",
                    "keys": [{ "api-key": "sk-1" }]
                }
            ]
        });

        // Cannot create with ap: prefix (case-insensitive)
        let err = apply_save_api_key_group(
            Some(&existing),
            &SaveCpaApiKeyGroupInput {
                target: None,
                group: sample_input("claude", Some("AP:hijack")),
            },
        )
        .unwrap_err();
        assert!(err.contains("ap:"));

        // Cannot edit ap: group
        let err = apply_save_api_key_group(
            Some(&existing),
            &SaveCpaApiKeyGroupInput {
                target: Some(CpaApiKeyGroupTarget {
                    bucket: "claude".into(),
                    index: 0,
                    original_name: Some("ap:local-1".into()),
                }),
                group: sample_input("claude", Some("renamed")),
            },
        )
        .unwrap_err();
        assert!(err.contains("ap:local-1"));

        // Cannot delete ap: group
        let err = apply_delete_api_key_group(
            Some(&existing),
            &CpaApiKeyGroupTarget {
                bucket: "claude".into(),
                index: 0,
                original_name: Some("ap:local-1".into()),
            },
        )
        .unwrap_err();
        assert!(err.contains("ap:local-1"));
    }

    #[test]
    fn save_preserves_ap_groups_extra_fields_and_supports_cross_bucket_move() {
        let existing = json!({
            "claude": [
                {
                    "name": "ap:keep-me",
                    "base-url": "https://ap.example.com",
                    "keys": [{ "api-key": "sk-ap" }]
                },
                {
                    "name": "custom-1",
                    "base-url": "https://old.example.com",
                    "keys": [{ "api-key": "sk-old" }]
                }
            ]
        });

        let mut updated = sample_input("openai-compatibility", Some("custom-1"));
        updated
            .extra
            .insert("compat-mode".into(), Value::String("strict".into()));

        let next = apply_save_api_key_group(
            Some(&existing),
            &SaveCpaApiKeyGroupInput {
                target: Some(CpaApiKeyGroupTarget {
                    bucket: "claude".into(),
                    index: 1,
                    original_name: Some("custom-1".into()),
                }),
                group: updated,
            },
        )
        .expect("cross-bucket update should succeed");

        // AP group in claude bucket untouched
        assert_eq!(next["claude"].as_array().unwrap().len(), 1);
        assert_eq!(next["claude"][0]["name"], json!("ap:keep-me"));

        // Moved to openai-compatibility with per-key proxy-url and preserved extra field
        let moved = &next["openai-compatibility"][0];
        assert_eq!(moved["name"], json!("custom-1"));
        assert_eq!(moved["compat-mode"], json!("strict"));
        assert!(moved.get("proxy-url").is_none());
        assert_eq!(
            moved["keys"][0]["proxy-url"],
            json!("http://127.0.0.1:7890")
        );
        assert_eq!(moved["models"][0]["alias"], json!("sonnet"));
        assert!(moved["models"][0].get("force-mapping").is_none());
    }

    #[test]
    fn rejects_duplicate_names_and_cleans_empty_bucket_on_delete() {
        let existing = json!({
            "codex": [
                {
                    "name": "corp-codex",
                    "base-url": "https://codex.example.com/v1",
                    "keys": [{ "api-key": "sk-1" }]
                }
            ]
        });

        let dup_err = apply_save_api_key_group(
            Some(&existing),
            &SaveCpaApiKeyGroupInput {
                target: None,
                group: sample_input("codex", Some("corp-codex")),
            },
        )
        .unwrap_err();
        assert!(dup_err.contains("corp-codex"));

        let after_delete = apply_delete_api_key_group(
            Some(&existing),
            &CpaApiKeyGroupTarget {
                bucket: "codex".into(),
                index: 0,
                original_name: Some("corp-codex".into()),
            },
        )
        .expect("delete should succeed");
        assert!(after_delete.get("codex").is_none());
    }

    #[test]
    fn parses_and_toggles_disabled_state_for_openai_compat_and_native_buckets() {
        let existing = json!({
            "claude": [
                {
                    "name": "relay-claude",
                    "base-url": "https://claude.example.com",
                    "excluded-models": ["claude-opus-4-6", "*"],
                    "custom-keep": 42,
                    "keys": [{ "api-key": "sk-claude" }]
                }
            ],
            "openai-compatibility": [
                {
                    "name": "local-ollama",
                    "base-url": "http://127.0.0.1:11434/v1",
                    "disabled": true,
                    "keys": []
                }
            ]
        });

        let parsed = parse_api_keys_groups(Some(&existing));
        assert_eq!(parsed.len(), 2);

        // Native claude bucket: `*` stripped from excluded_models and reflected as disabled = true
        assert_eq!(parsed[0].bucket, "claude");
        assert!(parsed[0].disabled);
        assert_eq!(parsed[0].excluded_models, vec!["claude-opus-4-6"]);
        assert!(!parsed[0].extra.contains_key("disabled"));

        // openai-compatibility: disabled field parsed, keyless preserved
        assert_eq!(parsed[1].bucket, "openai-compatibility");
        assert!(parsed[1].disabled);
        assert!(parsed[1].keys.is_empty());
        assert!(!parsed[1].extra.contains_key("disabled"));

        // Re-enable native claude bucket: removes `*`, keeps `claude-opus-4-6` and `custom-keep`
        let claude_enabled = apply_toggle_api_key_group(
            Some(&existing),
            &CpaApiKeyGroupTarget {
                bucket: "claude".into(),
                index: 0,
                original_name: Some("relay-claude".into()),
            },
            false,
        )
        .expect("re-enable claude group");
        assert_eq!(
            claude_enabled["claude"][0]["excluded-models"],
            json!(["claude-opus-4-6"])
        );
        assert_eq!(claude_enabled["claude"][0]["custom-keep"], json!(42));
        assert!(claude_enabled["claude"][0].get("disabled").is_none());

        // Disable native claude bucket again: appends `*` back
        let claude_disabled_again = apply_toggle_api_key_group(
            Some(&claude_enabled),
            &CpaApiKeyGroupTarget {
                bucket: "claude".into(),
                index: 0,
                original_name: Some("relay-claude".into()),
            },
            true,
        )
        .expect("disable claude group");
        assert_eq!(
            claude_disabled_again["claude"][0]["excluded-models"],
            json!(["claude-opus-4-6", "*"])
        );

        // Re-enable openai-compatibility bucket: removes `disabled` key
        let openai_enabled = apply_toggle_api_key_group(
            Some(&existing),
            &CpaApiKeyGroupTarget {
                bucket: "openai-compatibility".into(),
                index: 0,
                original_name: Some("local-ollama".into()),
            },
            false,
        )
        .expect("re-enable openai group");
        assert!(openai_enabled["openai-compatibility"][0]
            .get("disabled")
            .is_none());

        // Disable openai-compatibility bucket again: sets `disabled: true`
        let openai_disabled_again = apply_toggle_api_key_group(
            Some(&openai_enabled),
            &CpaApiKeyGroupTarget {
                bucket: "openai-compatibility".into(),
                index: 0,
                original_name: Some("local-ollama".into()),
            },
            true,
        )
        .expect("disable openai group");
        assert_eq!(
            openai_disabled_again["openai-compatibility"][0]["disabled"],
            json!(true)
        );
    }
}
