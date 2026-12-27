//! CodeBuddy（腾讯）的自定义模型配置：`~/.codebuddy/models.json`。
//!
//! CodeBuddy CLI 的用户级配置目录默认是 `~/.codebuddy`，可用
//! `CODEBUDDY_CONFIG_DIR` 覆盖。它和 WorkBuddy 桌面端的配置目录彼此独立。文件格式：
//!
//! ```json
//! { "models": [{ "id": "...", "name": "...", "vendor": "...", "url": "...", "apiKey": "..." }],
//!   "availableModels": ["..."] }
//! ```
//!
//! 每个模型条目自带 `url` / `apiKey`，没有「供应商」这一层。Agent Party 的一个供应商展开成
//! 多条模型，条目上打 [`OWNER_FIELD`] 标记归属；没有标记的条目属于用户或 CLI 自己管理，
//! Agent Party 只读不改。
//!
//! 模型 `id` 在 CodeBuddy 里身兼三职：查找条目的唯一键（取第一条匹配的）、发给上游的
//! 模型名（去掉 `custom-local:` 前缀后原样发），以及模型菜单标签的后半段（自定义模型显示成
//! `name:id`，`name` 为空或与 id 相同时只显示 id）。所以同一个 id 只能属于一张卡，也没法
//! 改个 id 让两家共存；菜单上要分清是哪家，靠 `name` 写供应商名。
use crate::config::{atomic_write_private, get_home_dir};
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// 条目归属标记：值是 Agent Party 的供应商 id。CodeBuddy 不校验未知字段，会原样保留。
pub const OWNER_FIELD: &str = "agentPartyProviderId";

/// 供应商层面的字段，写入时复制到每个模型条目（条目自己的同名字段优先）。
const SHARED_FIELDS: [&str; 4] = ["vendor", "url", "apiKey", "api"];
// `api` is a native per-model CodeBuddy field. A legacy card-level api is still
// expanded to each owned model on write, then exposed on the model rows on read.
const READ_SHARED_FIELDS: [&str; 3] = ["vendor", "url", "apiKey"];
const RELATED_MODEL_KEYS: &[&str] = &["lite", "reasoning", "vision", "longContext", "subagent"];

pub fn data_dir() -> PathBuf {
    explicit_data_dir(std::env::var("CODEBUDDY_CONFIG_DIR").ok().as_deref())
        .unwrap_or_else(|| get_home_dir().join(".codebuddy"))
}

fn explicit_data_dir(value: Option<&str>) -> Option<PathBuf> {
    value
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

pub fn config_path() -> PathBuf {
    data_dir().join("models.json")
}

/// 读出整个文件。文件不存在或为空时视为尚未配置，非空内容必须是标准 JSON 对象。
fn read(path: &Path) -> Result<Map<String, Value>, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(AppError::io(path, e)),
    };
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text).map_err(|e| AppError::json(path, e))? {
        Value::Object(map) => Ok(map),
        _ => Err(AppError::Config(
            "CodeBuddy models.json must be a JSON object".into(),
        )),
    }
}

fn models_of(document: &Map<String, Value>) -> Result<&[Value], AppError> {
    match document.get("models") {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(models)) => Ok(models),
        Some(_) => Err(AppError::Config(
            "CodeBuddy models.json \"models\" must be an array".into(),
        )),
    }
}

fn owner_of(model: &Value) -> Option<&str> {
    model.get(OWNER_FIELD).and_then(Value::as_str)
}

fn model_id(model: &Value) -> Option<&str> {
    model
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// 按归属标记把条目还原成 Agent Party 的供应商配置：共享字段取第一条的值，
/// 每条模型只留自己的字段。
pub fn get_providers() -> Result<IndexMap<String, Value>, AppError> {
    providers_at(&config_path())
}

fn providers_at(path: &Path) -> Result<IndexMap<String, Value>, AppError> {
    let document = read(path)?;
    let mut grouped: IndexMap<String, Vec<Map<String, Value>>> = IndexMap::new();
    for model in models_of(&document)? {
        let (Some(owner), Some(object)) = (owner_of(model), model.as_object()) else {
            continue;
        };
        grouped
            .entry(owner.to_string())
            .or_default()
            .push(object.clone());
    }
    Ok(grouped
        .into_iter()
        .map(|(id, entries)| {
            let mut config = Map::new();
            for field in READ_SHARED_FIELDS {
                if let Some(value) = entries.iter().find_map(|entry| entry.get(field)) {
                    config.insert(field.into(), value.clone());
                }
            }
            let models = entries
                .into_iter()
                .map(|mut entry| {
                    entry.remove(OWNER_FIELD);
                    // 写入时补的名字（= 厂商标签）不读回，改厂商标签后跟着变。
                    if entry.contains_key("name") && entry.get("name") == entry.get("vendor") {
                        entry.remove("name");
                    }
                    for field in READ_SHARED_FIELDS {
                        if entry.get(field) == config.get(field) {
                            entry.remove(field);
                        }
                    }
                    Value::Object(entry)
                })
                .collect();
            config.insert("models".into(), Value::Array(models));
            (id, Value::Object(config))
        })
        .collect())
}

pub fn validate_provider(config: &Value) -> Result<(), AppError> {
    let Some(models) = config.get("models").and_then(Value::as_array) else {
        return Err(AppError::InvalidInput(
            "Add at least one CodeBuddy model".into(),
        ));
    };
    if models.is_empty() {
        return Err(AppError::InvalidInput(
            "Add at least one CodeBuddy model".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for model in models {
        let Some(id) = model_id(model) else {
            return Err(AppError::InvalidInput(
                "Every CodeBuddy model needs a model ID".into(),
            ));
        };
        if !seen.insert(id) {
            return Err(AppError::InvalidInput(format!(
                "Duplicate CodeBuddy model ID '{id}'"
            )));
        }
        let url = model
            .get("url")
            .or_else(|| config.get("url"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        // `${VAR}` 形式由 CodeBuddy 启动时展开，这里放行。
        if !url.contains("${")
            && !url::Url::parse(url).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
            })
        {
            return Err(AppError::InvalidInput(
                "Enter a valid CodeBuddy endpoint URL".into(),
            ));
        }
        if model.get("temperature").is_some_and(|temperature| {
            temperature.as_f64().is_none_or(|temperature| {
                !temperature.is_finite() || !(0.0..=2.0).contains(&temperature)
            })
        }) {
            return Err(AppError::InvalidInput(
                "CodeBuddy model temperature must be between 0 and 2".into(),
            ));
        }
        if let Some(related_models) = model.get("relatedModels") {
            let Some(related_models) = related_models.as_object() else {
                return Err(AppError::InvalidInput(
                    "CodeBuddy relatedModels must be an object".into(),
                ));
            };
            if related_models.iter().any(|(key, value)| {
                RELATED_MODEL_KEYS.contains(&key.as_str())
                    && !value
                        .as_str()
                        .is_some_and(|model_id| !model_id.trim().is_empty())
            }) {
                return Err(AppError::InvalidInput(
                    "CodeBuddy related model IDs must be non-empty strings".into(),
                ));
            }
        }
    }
    Ok(())
}

/// 供应商配置展开成写进 models.json 的条目。
fn expand_entries(id: &str, config: &Value) -> Vec<Value> {
    let models = config
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    models
        .into_iter()
        .filter_map(|model| {
            let Value::Object(model) = model else {
                return None;
            };
            let mut entry = Map::new();
            // id 放最前面，方便用户手看文件。
            if let Some(model_id) = model.get("id") {
                entry.insert("id".into(), model_id.clone());
            }
            for (key, value) in &model {
                if key != "id" && key != OWNER_FIELD {
                    entry.insert(key.clone(), value.clone());
                }
            }
            for field in SHARED_FIELDS {
                if entry.contains_key(field) {
                    continue;
                }
                if let Some(value) = config.get(field).filter(|value| !is_blank(value)) {
                    entry.insert(field.into(), value.clone());
                }
            }
            // 没起名字的模型用厂商标签当名字，CodeBuddy 菜单显示成「厂商:模型 ID」，
            // 不再是「模型名:模型 ID」两遍同一个模型。
            if entry.get("name").is_none_or(is_blank) {
                match entry
                    .get("vendor")
                    .filter(|value| !is_blank(value))
                    .cloned()
                {
                    Some(vendor) => {
                        entry.insert("name".into(), vendor);
                    }
                    None => {
                        entry.remove("name");
                    }
                }
            }
            entry.insert(OWNER_FIELD.into(), Value::String(id.to_string()));
            Some(Value::Object(entry))
        })
        .collect()
}

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        _ => false,
    }
}

/// 替换（`Some`）或移除（`None`）一个供应商的全部条目，其余条目和顶层字段原样保留。
fn update(path: &Path, id: &str, config: Option<&Value>) -> Result<(), AppError> {
    let mut document = read(path)?;
    let existing = models_of(&document)?.to_vec();
    let removed_ids: Vec<String> = existing
        .iter()
        .filter(|model| owner_of(model) == Some(id))
        .filter_map(|model| model_id(model).map(str::to_string))
        .collect();
    let mut kept: Vec<Value> = existing
        .into_iter()
        .filter(|model| owner_of(model) != Some(id))
        .collect();

    let new_entries = config.map(|config| expand_entries(id, config));
    let new_ids: Vec<String> = new_entries
        .iter()
        .flatten()
        .filter_map(|model| model_id(model).map(str::to_string))
        .collect();

    if config.is_none() && removed_ids.is_empty() {
        return Ok(());
    }

    // 同一个模型 id 在 CodeBuddy 里只能有一条；别人的条目（用户自己的或别的供应商的）不覆盖。
    if let Some(conflict) = kept
        .iter()
        .filter_map(model_id)
        .find(|existing| new_ids.iter().any(|id| id == existing))
    {
        return Err(AppError::localized(
            "codebuddy.model.duplicate",
            format!("CodeBuddy 暂时不支持同一个模型添加多次，模型「{conflict}」已在别的卡里"),
            format!(
                "CodeBuddy doesn't support adding the same model more than once yet; \
                 model '{conflict}' is already in another card"
            ),
        ));
    }

    if let Some(entries) = new_entries {
        kept.extend(entries);
    }
    document.insert("models".into(), Value::Array(kept));

    // availableModels 为空或不存在时 CodeBuddy 显示全部模型，不创建白名单。已有白名单时
    // 移除本供应商撤下的 id 并追加新 id，不改默认模型或其他来源的可用模型项。
    if let Some(Value::Array(available)) = document.get_mut("availableModels") {
        if !available.is_empty() {
            available.retain(|value| {
                value.as_str().is_none_or(|model| {
                    !removed_ids.iter().any(|id| id == model)
                        || new_ids.iter().any(|id| id == model)
                })
            });
            for model in &new_ids {
                if !available.iter().any(|value| value.as_str() == Some(model)) {
                    available.push(Value::String(model.clone()));
                }
            }
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json = serde_json::to_string_pretty(&Value::Object(document))
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write_private(path, format!("{json}\n").as_bytes())
}

/// models.json 里的一个模型 id 和它的归属（Agent Party 供应商 id；`None` 是用户自己加的）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CodeBuddyModelOwner {
    pub id: String,
    pub owner: Option<String>,
}

/// 列出 models.json 里已有的模型 id 及归属，添加 / 编辑表单据此避开被占用的 id。
pub fn model_owners() -> Result<Vec<CodeBuddyModelOwner>, AppError> {
    model_owners_at(&config_path())
}

fn model_owners_at(path: &Path) -> Result<Vec<CodeBuddyModelOwner>, AppError> {
    let document = read(path)?;
    Ok(models_of(&document)?
        .iter()
        .filter_map(|model| {
            Some(CodeBuddyModelOwner {
                id: model_id(model)?.to_string(),
                owner: owner_of(model).map(str::to_string),
            })
        })
        .collect())
}

pub fn set_provider(id: &str, config: &Value) -> Result<(), AppError> {
    validate_provider(config)?;
    update(&config_path(), id, Some(config))
}

pub fn remove_provider(id: &str) -> Result<(), AppError> {
    let path = config_path();
    if !path.exists() {
        return Ok(());
    }
    update(&path, id, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider() -> Value {
        json!({
            "vendor": "DeepSeek",
            "url": "https://api.deepseek.com/v1/chat/completions",
            "apiKey": "sk-test",
            "models": [
                { "id": "deepseek-chat", "name": "DeepSeek Chat", "supportsToolCall": true },
                { "id": "deepseek-reasoner", "supportsReasoning": true }
            ]
        })
    }

    #[test]
    fn data_dir_override_ignores_blank_values() {
        assert_eq!(explicit_data_dir(Some(" /wb ")), Some("/wb".into()));
        assert_eq!(explicit_data_dir(Some(" \t")), None);
        assert_eq!(explicit_data_dir(None), None);
    }

    #[test]
    #[serial_test::serial]
    fn codebuddy_data_dir_uses_override_and_default_home() {
        let home = tempfile::tempdir().unwrap();
        let _env = crate::test_support::EnvVars::new()
            .set("AGENT_PARTY_TEST_HOME", home.path())
            .set("CODEBUDDY_CONFIG_DIR", home.path().join("custom"));
        assert_eq!(data_dir(), home.path().join("custom"));
        std::env::remove_var("CODEBUDDY_CONFIG_DIR");
        assert_eq!(data_dir(), home.path().join(".codebuddy"));
    }

    #[test]
    fn writes_entries_and_preserves_user_models() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(
            &path,
            r#"{"models":[{"id":"mine","url":"https://x.test/v1/chat/completions"}],"extra":1}"#,
        )
        .unwrap();

        update(&path, "ds", Some(&provider())).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let models = doc["models"].as_array().unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(models[0]["id"], "mine");
        assert_eq!(models[1]["id"], "deepseek-chat");
        assert_eq!(models[1]["apiKey"], "sk-test");
        assert_eq!(models[1]["vendor"], "DeepSeek");
        assert_eq!(models[1][OWNER_FIELD], "ds");
        assert_eq!(models[2]["supportsReasoning"], true);
        // 起了名字的保留，没起的用厂商标签
        assert_eq!(models[1]["name"], "DeepSeek Chat");
        assert_eq!(models[2]["name"], "DeepSeek");
        assert_eq!(doc["extra"], 1);
        // 没有白名单时不创建白名单
        assert!(doc.get("availableModels").is_none());

        update(&path, "ds", None).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            doc["models"],
            json!([{"id":"mine","url":"https://x.test/v1/chat/completions"}])
        );
    }

    #[test]
    fn existing_allow_list_tracks_owned_ids_and_keeps_default_model() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(
            &path,
            r#"{"models":[],"defaultModel":"default-model","availableModels":["default-model"]}"#,
        )
        .unwrap();

        update(&path, "ds", Some(&provider())).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            doc["availableModels"],
            json!(["default-model", "deepseek-chat", "deepseek-reasoner"])
        );

        let mut edited = provider();
        edited["models"] = json!([{ "id": "deepseek-chat" }]);
        update(&path, "ds", Some(&edited)).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            doc["availableModels"],
            json!(["default-model", "deepseek-chat"])
        );
        assert_eq!(doc["defaultModel"], "default-model");
    }

    #[test]
    fn refuses_to_overwrite_models_it_does_not_own() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(&path, r#"{"models":[{"id":"deepseek-chat"}]}"#).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        assert!(update(&path, "ds", Some(&provider())).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn empty_or_missing_file_is_treated_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(&path, "").unwrap();
        update(&path, "ds", Some(&provider())).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["models"].as_array().unwrap().len(), 2);

        let missing = dir.path().join("nested").join("models.json");
        update(&missing, "ds", Some(&provider())).unwrap();
        assert!(missing.exists());
    }

    #[test]
    fn strict_json_rejects_jsonc_and_legacy_top_level_arrays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(&path, "{\n\"models\": [], // comment\n}\n").unwrap();
        assert!(read(&path).is_err());
        fs::write(&path, "[]").unwrap();
        assert!(read(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn writes_private_config_file() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        update(&path, "ds", Some(&provider())).unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn validation_requires_models_and_endpoint() {
        assert!(validate_provider(&provider()).is_ok());
        assert!(validate_provider(&json!({ "url": "https://a.test", "models": [] })).is_err());
        assert!(validate_provider(&json!({ "models": [{ "id": "m" }] })).is_err());
        assert!(validate_provider(&json!({
            "url": "https://a.test/v1/chat/completions",
            "models": [{ "id": "m" }, { "id": "m" }]
        }))
        .is_err());
        assert!(validate_provider(&json!({
            "url": "${WB_URL}",
            "models": [{ "id": "m" }]
        }))
        .is_ok());
    }

    #[test]
    fn model_request_fields_round_trip_without_becoming_provider_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let config = json!({
            "vendor": "Custom",
            "url": "https://api.example.test/v1",
            "apiKey": "test-key",
            "models": [
                {
                    "id": "responses-model",
                    "api": "openai-responses",
                    "temperature": 0.7,
                    "relatedModels": {
                        "lite": "small-model",
                        "reasoning": "reasoning-model",
                        "futureScenario": { "keep": true }
                    }
                },
                { "id": "chat-model", "api": "openai-completions" }
            ]
        });
        validate_provider(&config).unwrap();
        update(&path, "custom", Some(&config)).unwrap();

        let native: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(native["models"][0]["api"], "openai-responses");
        assert_eq!(native["models"][0]["temperature"], 0.7);
        assert_eq!(native["models"][0]["relatedModels"]["lite"], "small-model");
        assert_eq!(
            native["models"][0]["relatedModels"]["futureScenario"]["keep"],
            true
        );

        let loaded = providers_at(&path).unwrap();
        let models = loaded["custom"]["models"].as_array().unwrap();
        assert_eq!(models[0]["api"], "openai-responses");
        assert_eq!(models[0]["temperature"], 0.7);
        assert_eq!(models[1]["api"], "openai-completions");
        assert!(loaded["custom"].get("api").is_none());
    }

    #[test]
    fn validates_codebuddy_model_temperature_and_related_model_shapes() {
        for temperature in [json!(-0.1), json!(2.1), json!("0.5")] {
            let mut invalid_temperature = provider();
            invalid_temperature["models"][0]["temperature"] = temperature;
            assert!(validate_provider(&invalid_temperature).is_err());
        }

        let mut invalid_related_models = provider();
        invalid_related_models["models"][0]["relatedModels"] = json!(["model"]);
        assert!(validate_provider(&invalid_related_models).is_err());

        let mut blank_related_model = provider();
        blank_related_model["models"][0]["relatedModels"] = json!({"reasoning":"  "});
        assert!(validate_provider(&blank_related_model).is_err());
    }

    #[test]
    fn blank_names_fall_back_to_vendor_only_when_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let config = json!({
            "url": "https://a.test/v1/chat/completions",
            "models": [
                { "id": "a", "name": "  " },
                { "id": "b", "vendor": "Own" }
            ]
        });
        update(&path, "p", Some(&config)).unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        // 没有厂商标签：不留空名字，CodeBuddy 只显示模型 id
        assert!(doc["models"][0].get("name").is_none());
        assert_eq!(doc["models"][1]["name"], "Own");
        // 读回时补上的名字去掉
        assert!(providers_at(&path).unwrap()["p"]["models"][1]
            .get("name")
            .is_none());
    }

    #[test]
    fn lists_model_owners() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        assert!(model_owners_at(&path).unwrap().is_empty());
        fs::write(
            &path,
            r#"{"models":[{"id":"mine","url":"https://x.test"},{"id":" "}]}"#,
        )
        .unwrap();
        update(&path, "ds", Some(&provider())).unwrap();
        assert_eq!(
            model_owners_at(&path).unwrap(),
            vec![
                CodeBuddyModelOwner {
                    id: "mine".into(),
                    owner: None
                },
                CodeBuddyModelOwner {
                    id: "deepseek-chat".into(),
                    owner: Some("ds".into())
                },
                CodeBuddyModelOwner {
                    id: "deepseek-reasoner".into(),
                    owner: Some("ds".into())
                },
            ]
        );
    }

    #[test]
    fn read_back_groups_by_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        fs::write(
            &path,
            r#"{"models":[{"id":"mine","url":"https://x.test"}]}"#,
        )
        .unwrap();
        update(&path, "ds", Some(&provider())).unwrap();
        let providers = providers_at(&path).unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers["ds"], provider());
    }
}
