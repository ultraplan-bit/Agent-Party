//! Claude Code 的直连投影：供应商行 → `settings.json` 的关键字段和独有字段。
//!
//! 行里其余的键（导入的插件、hooks、超时设置等）不投影：它们归用户和客户端。

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::live::floor;
use crate::live::patch::json::{ClearScope, JsonPatch};
use crate::live::patch::{KeyPath, LiveWriteError};

/// 一个供应商在 `settings.json` 里拥有的键。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClaudeProjection {
    /// 顶层的关键字段（`model`、`apiKeyHelper` 等）。
    pub top: Map<String, Value>,
    /// Behavior settings that belong to a provider when explicitly stored on its row.
    pub exclusive_top: Map<String, Value>,
    /// `env` 里的关键字段（地址、凭据、模型名、协议选择器）。
    pub env: Map<String, Value>,
    /// `env` 里的供应商独有字段（兼容开关、窗口值）。
    pub exclusive: Map<String, Value>,
}

impl ClaudeProjection {
    /// Snapshot the existing live user configuration before provider overrides are
    /// first used, so switching away from an override restores the user's defaults.
    pub fn import_global_preferences(live: &Value) -> Value {
        let Some(live) = live.as_object() else {
            return Value::Object(Map::new());
        };
        let mut preferences = live.clone();
        for key in floor::CLAUDE_FLOOR_TOP {
            preferences.remove(*key);
        }
        let mut remove_env = false;
        if let Some(env) = preferences.get_mut("env").and_then(Value::as_object_mut) {
            for key in env.keys().cloned().collect::<Vec<_>>() {
                if floor::claude_floor_env(&key)
                    || (floor::claude_exclusive_env(&key)
                        && !floor::CLAUDE_PROVIDER_PREFERENCE_ENV.contains(&key.as_str()))
                {
                    env.remove(&key);
                }
            }
            remove_env = env.is_empty();
        }
        if remove_env {
            preferences.remove("env");
        }
        Value::Object(preferences)
    }

    /// Read or initialize Agent Party's independent user-level defaults.
    pub fn global_preferences() -> Result<Value, crate::error::AppError> {
        if let Some(preferences) = crate::settings::get_settings().claude_global_preferences {
            return Ok(preferences);
        }
        let path = crate::config::get_claude_settings_path();
        let live = if path.exists() {
            crate::config::read_json_file::<Value>(&path)?
        } else {
            Value::Object(Map::new())
        };
        let preferences = Self::import_global_preferences(&live);
        crate::settings::mutate_settings(|settings| {
            settings.claude_global_preferences = Some(preferences.clone());
        })?;
        Ok(preferences)
    }

    /// Build the effective native settings for a provider by layering its explicit
    /// preference values over the device-level defaults. A stored `null` means that
    /// the provider explicitly returns a setting to Claude Code's built-in default.
    pub fn provider_settings(settings: &Value, global: &Value) -> Value {
        let mut effective = settings.clone();
        let Some(root) = effective.as_object_mut() else {
            return effective;
        };
        if let Some(global_root) = global.as_object() {
            for key in floor::CLAUDE_PROVIDER_PREFERENCE_TOP {
                if root.contains_key(*key) {
                    if root.get(*key).is_some_and(Value::is_null) {
                        root.remove(*key);
                    }
                } else if let Some(value) = global_root.get(*key) {
                    root.insert((*key).to_string(), value.clone());
                }
            }
            for key in floor::CLAUDE_PROVIDER_PREFERENCE_ENV {
                let global_value = global_root.get("env").and_then(|env| env.get(*key));
                if global_value.is_none() {
                    continue;
                }
                let env = root
                    .entry("env".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(env) = env.as_object_mut() {
                    if env.get(*key).is_some_and(Value::is_null) {
                        env.remove(*key);
                    } else if !env.contains_key(*key) {
                        if let Some(value) = global_value {
                            env.insert((*key).to_string(), value.clone());
                        }
                    }
                    if env.is_empty() {
                        root.remove("env");
                    }
                }
            }
        }
        effective
    }

    /// Project a provider row together with the persisted user-level defaults.
    pub fn for_provider(settings: &Value) -> Self {
        let global = Self::global_preferences().unwrap_or_else(|error| {
            log::warn!("读取 Claude Code 全局默认失败: {error}");
            Value::Object(Map::new())
        });
        Self::of(&Self::provider_settings(settings, &global))
    }

    /// 从供应商行（或编辑器里的完整配置）取出关键字段和独有字段。
    pub fn of(settings: &Value) -> Self {
        let mut projection = Self::default();
        if let Some(root) = settings.as_object() {
            for (key, value) in root {
                if floor::claude_floor_top(key) {
                    projection.top.insert(key.clone(), value.clone());
                } else if floor::CLAUDE_PROVIDER_PREFERENCE_TOP.contains(&key.as_str()) {
                    projection.exclusive_top.insert(key.clone(), value.clone());
                }
            }
        }
        if let Some(env) = settings.get("env").and_then(Value::as_object) {
            for (key, value) in env {
                if floor::claude_floor_env(key) {
                    projection.env.insert(key.clone(), value.clone());
                } else if floor::claude_exclusive_env(key)
                    || floor::CLAUDE_PROVIDER_PREFERENCE_ENV.contains(&key.as_str())
                {
                    projection.exclusive.insert(key.clone(), value.clone());
                }
            }
        }

        projection
    }

    fn set_entries(&self) -> Vec<(KeyPath, Value)> {
        let env = KeyPath::new(&["env"]);
        self.top
            .iter()
            .map(|(key, value)| (KeyPath::root().child(key), value.clone()))
            .chain(
                self.exclusive_top
                    .iter()
                    .map(|(key, value)| (KeyPath::root().child(key), value.clone())),
            )
            .chain(
                self.env
                    .iter()
                    .chain(&self.exclusive)
                    .map(|(key, value)| (env.child(key), value.clone())),
            )
            .collect()
    }
}

/// 以 live 为底切到 `target`：
/// - 关键字段：一律清空，再写 `target` 的；
/// - 独有字段：先删 `prev` 带进来、而且值没被改过的，再写 `target` 的；
///
/// `prev` 是 live 当前对应的供应商（直连指针指向的那家）；没有就保留非关键字段。
pub fn direct_patch(prev: Option<&ClaudeProjection>, target: &ClaudeProjection) -> JsonPatch {
    let env = KeyPath::new(&["env"]);
    let outgoing_env = prev
        .into_iter()
        .flat_map(|prev| &prev.exclusive)
        .map(|(key, value)| (env.child(key), vec![value.clone()]));
    let outgoing_top = prev
        .into_iter()
        .flat_map(|prev| &prev.exclusive_top)
        .map(|(key, value)| (KeyPath::root().child(key), vec![value.clone()]));

    JsonPatch {
        clear: vec![
            ClearScope {
                parent: KeyPath::root(),
                is_floor: floor::claude_floor_top,
            },
            ClearScope {
                parent: env.clone(),
                is_floor: floor::claude_floor_env,
            },
        ],
        set: target.set_entries(),
        remove_if: outgoing_top.chain(outgoing_env).collect(),
        ..JsonPatch::default()
    }
}

/// 正在运行的 Claude Code 只会把 `settings.json` 的 `env` 增量合并进进程
/// （`Object.assign(process.env, env)`，Claude Code 2.1.318 核实）：新增、改值的键下一条请求
/// 就生效，从文件里删掉的键却留在进程里。从第三方切回官方时删掉 `ANTHROPIC_BASE_URL`、
/// 凭据，开着的会话就会一直走上一家（#7808，#3057 的真正原因）。
///
/// 这里列的键 Claude Code 读的时候空串等于没设（按真值判断，或先 trim）。切换时 live 里有、
/// 目标没有的，先写成 `""` 让开着的会话立刻丢掉旧值，过几秒再删掉（见
/// `claude_direct`），文件最终和直接删掉一样：空串不能长期留着，Claude Code 会把 settings
/// 的 `env` 传给它启动的子进程，有的 SDK 把空的 `ANTHROPIC_BASE_URL` 当成真地址；
/// 空串还会盖掉用户在 shell 里设的同名变量。
///
/// 只列核实过的：`AWS_*` 这类会原样传给子进程里的其他工具，空串的含义各家不同，照旧删。
pub const CLAUDE_HOT_UNSET_ENV: &[&str] = &[
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_CUSTOM_HEADERS",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_DESCRIPTION",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_DESCRIPTION",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_DESCRIPTION",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_DESCRIPTION",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

/// 供应商独有字段里同样能用空串撤掉的键（见 [`CLAUDE_HOT_UNSET_ENV`]）。切走时只有
/// 「上一家带进来、值没被改过」的才会删（`remove_if`），墓碑也只落在这些键上；用户自己设成
/// 全局的照旧不动。
///
/// 每个键都在运行中的 Claude Code 2.1.318 上实测过：带着这个键启动，再把它写成 `""`，之后
/// 的请求（beta 头、请求体、`max_tokens`、thinking、工具表）和它认定的窗口、输出上限，都和
/// 没设过这个键的新会话一样；带着 `""` 新启动的会话也一样。
/// - 实测能撤掉旧值：思考开关、`EXTRA_BODY`、输出上限、上下文窗口；
/// - `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS` 只撤掉一部分：按请求决定的 beta（思考显示、
///   思考计数）恢复，工具搜索、上下文管理是启动时定的，要重启会话；
/// - 其余几个在单条请求里看不出效果（自动压缩时机、auto mode 分类器等），实测空串无害。
///
/// 不在这里的独有字段照旧直接删：`ENABLE_TOOL_SEARCH`、`DISABLE_INTERLEAVED_THINKING`、
/// `CLAUDE_CODE_DISABLE_1M_CONTEXT` 在启动时就定下来了，开着的会话写空串、删键都改不了，
/// 只能重启。
pub const CLAUDE_HOT_UNSET_EXCLUSIVE_ENV: &[&str] = &[
    "CLAUDE_CODE_DISABLE_THINKING",
    "CLAUDE_CODE_EXTRA_BODY",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
    "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
    "CLAUDE_CODE_ALWAYS_ENABLE_EFFORT",
    "CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING",
    "CLAUDE_CODE_DISABLE_ARTIFACT",
    "CLAUDE_CODE_AUTO_MODE_SERVER",
    "CLAUDE_CODE_DISABLE_UNKNOWN_MODEL_WINDOW_ENFORCEMENT",
    "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY",
];

/// 关键字段里能用空串撤掉的键（`clear` 会删掉所有目标不写的关键字段）。
fn claude_hot_unset_floor(key: &str) -> bool {
    CLAUDE_HOT_UNSET_ENV.contains(&key) || floor::CLAUDE_PROTOCOL_SELECTORS.contains(&key)
}

fn claude_hot_unset_env(key: &str) -> bool {
    claude_hot_unset_floor(key) || CLAUDE_HOT_UNSET_EXCLUSIVE_ENV.contains(&key)
}

/// 给写进 live 的切换补丁加上墓碑：`clear`、`remove_if` 要删的上面那些键改写成 `""`。
/// 只加在真正写盘的补丁上；编辑器显示、打开终端算的是切换后的样子，不带墓碑。
pub fn with_tombstones(mut patch: JsonPatch) -> JsonPatch {
    patch.tombstone.push(ClearScope {
        parent: KeyPath::new(&["env"]),
        is_floor: claude_hot_unset_env,
    });
    patch
}

/// 带墓碑的 `patch` 打在 `live` 上，真会写成 `""` 的 `env` 键：写前有值、写后是 `""`。
/// `patch` 自己写的键（目标卡把它们设成了 `""`）不算。没有墓碑、或 `patch` 打不上（写入
/// 本身也会失败）时为空。
///
/// 只记真写了的：记下的键要排一次删除，退出时还要等开着的会话读到，没写墓碑就不该等。
pub fn tombstone_keys(patch: &JsonPatch, live: &Value) -> Vec<String> {
    if patch.tombstone.is_empty() {
        return Vec::new();
    }
    let mut after = live.clone();
    if patch
        .apply_to(Path::new("settings.json"), &mut after)
        .is_err()
    {
        return Vec::new();
    }
    let (Some(before), Some(after)) = (
        live.get("env").and_then(Value::as_object),
        after.get("env").and_then(Value::as_object),
    ) else {
        return Vec::new();
    };
    let env = KeyPath::new(&["env"]);
    let set: std::collections::HashSet<&KeyPath> = patch.set.iter().map(|(path, _)| path).collect();
    before
        .iter()
        .filter(|(key, value)| {
            value
                .as_str()
                .map_or(!value.is_null(), |text| !text.trim().is_empty())
                && after.get(key.as_str()) == Some(&Value::String(String::new()))
                && !set.contains(&env.child(key))
        })
        .map(|(key, _)| key.clone())
        .collect()
}

/// 删掉墓碑的补丁：`keys` 里值还是 `""` 的删掉，其余的（之后又写回了真值）不动。
pub fn tombstone_sweep(keys: &[String]) -> JsonPatch {
    let env = KeyPath::new(&["env"]);
    JsonPatch {
        remove_if: keys
            .iter()
            .map(|key| (env.child(key), vec![Value::String(String::new())]))
            .collect(),
        ..JsonPatch::default()
    }
}

/// 在内存里算出「切到 `target` 之后 `settings.json` 会是什么样」，不写盘。
/// 编辑器显示和切换用的是同一个补丁。
pub fn project_onto(
    path: &Path,
    live: &Value,
    prev: Option<&ClaudeProjection>,
    target: &ClaudeProjection,
) -> Result<Value, LiveWriteError> {
    let mut doc = live.clone();
    direct_patch(prev, target).apply_to(path, &mut doc)?;
    Ok(doc)
}

/// 把关键字段和独有字段存回供应商行，保留不属于连接的其他配置。
pub fn store_into_row(row: &Value, projection: &ClaudeProjection) -> Value {
    let mut row = if row.is_object() {
        row.clone()
    } else {
        Value::Object(Map::new())
    };
    let env = KeyPath::new(&["env"]);
    let patch = JsonPatch {
        clear: vec![
            ClearScope {
                parent: KeyPath::root(),
                is_floor: floor::claude_floor_top,
            },
            ClearScope {
                parent: env.clone(),
                is_floor: floor::claude_floor_env,
            },
            ClearScope {
                parent: env,
                is_floor: floor::claude_exclusive_env,
            },
            ClearScope {
                parent: KeyPath::root(),
                is_floor: |key| floor::CLAUDE_PROVIDER_PREFERENCE_TOP.contains(&key),
            },
        ],
        set: projection.set_entries(),
        ..JsonPatch::default()
    };
    if patch
        .apply_to(Path::new("provider settings"), &mut row)
        .is_err()
    {
        // 行里的 `env` 不是对象：整个换成投影出来的 env。
        if let Some(root) = row.as_object_mut() {
            root.insert("env".to_string(), Value::Object(Map::new()));
        }
        patch
            .apply_to(Path::new("provider settings"), &mut row)
            .expect("env is an object now");
    }
    row
}

/// 代理模式下写进客户端的凭据占位符。
pub const PROXY_TOKEN_PLACEHOLDER: &str = "PROXY_MANAGED";

/// 代理契约里的稳定模型别名：客户端只看到这几个名字，真实模型由代理映射。
///
/// Claude Code 按别名查自己的模型表决定思考参数：`claude-haiku-4-5` 被当成可关思考的旧
/// 模型，haiku 档会发 `thinking: disabled`，强制思考的上游直接拒（#8118）。别名要跟上
/// 当代模型。
const PROXY_HAIKU_ALIAS: &str = "claude-haiku-5-5";
const PROXY_SONNET_ALIAS: &str = "claude-sonnet-5";
const PROXY_OPUS_ALIAS: &str = "claude-opus-5";
const PROXY_FABLE_ALIAS: &str = "claude-fable-5";
// 写给 Claude Code 时用官方文档的小写形式（`opus[1m]`）；读取侧照旧大小写不敏感，旧配置里的
// `[1M]` 仍然认（#9757）。
pub const ONE_M_MARKER_FOR_CLIENT: &str = "[1m]";

/// 代理契约里怎么写凭据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyAuth {
    /// 非托管路由：本地跳（客户端 → 本地代理）只写 `ANTHROPIC_AUTH_TOKEN` 占位符。
    /// 行里即便配的是 `ANTHROPIC_API_KEY`（如 OpenCode Go 预设，供上游跳用 x-api-key），
    /// 本地配置也不能带这个键——Claude Code 会把它当成用户自定义 API key 弹确认框，
    /// 默认拒绝后就是未登录会话；两个键都写还会触发「Both ... set」警告（#4919）。
    /// 上游跳用哪种头由路由按行内凭据注入（proxy/providers/claude.rs），与占位符键名无关。
    AuthToken,
    /// 托管账号（Copilot、Codex、xAI）：只写一个键，两个都在会触发 Claude Code 的
    /// 「Both ANTHROPIC_AUTH_TOKEN and ANTHROPIC_API_KEY set」警告（#4919）。
    /// - Codex 系要 `ANTHROPIC_AUTH_TOKEN`，缺了会弹登录提示（#3784）；
    /// - Copilot 默认也用 `ANTHROPIC_AUTH_TOKEN`：`ANTHROPIC_API_KEY` 占位会触发自定义 key
    ///   确认框，默认选项是拒绝，之后就是未登录；只有表单显式选了 `ANTHROPIC_API_KEY`
    ///   才用它，避开和 /login 的 key 冲突（#1049）。
    Managed { auth_token: bool },
}

/// 格式化 `/model` 描述：`<供应商名> · <模型名>[ · <窗口>]`。
pub fn provider_model_description(provider_name: &str, upstream: &str, window: u64) -> String {
    let mut parts = Vec::new();
    let provider = provider_name.trim();
    if !provider.is_empty() {
        parts.push(provider.to_string());
    }
    let model = upstream.trim();
    if !model.is_empty() {
        parts.push(model.to_string());
    }
    if window >= 1_000_000 {
        let m = window as f64 / 1_000_000.0;
        if (m - m.round()).abs() < 0.01 {
            parts.push(format!("{}M", m.round() as u64));
        } else {
            parts.push(format!("{m:.1}M"));
        }
    } else if window >= 1_000 {
        parts.push(format!("{}K", window / 1_000));
    }
    parts.join(" · ")
}

/// CPA 路由契约：CPA 模式下 `settings.json` 的关键字段和独有字段。
///
/// - 关键字段：常驻 CPA 地址（如 `http://127.0.0.1:8317`）、专属客户端访问 Key（`sk-ap-claude-...`）、
///   路由模型的档位配置；其余关键字段（协议选择器、云凭据、`/model` 选择等）一律清空，防止绕过 CPA。
/// - 独有字段：路由供应商的兼容开关。
pub fn proxy_projection(
    route: &ClaudeProjection,
    route_name: &str,
    proxy_url: &str,
    auth: ProxyAuth,
    api_key: &str,
) -> ClaudeProjection {
    let mut env = Map::new();
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        Value::String(proxy_url.to_string()),
    );
    for (key, value) in proxy_model_fields(&route.env, route_name) {
        env.insert(key.to_string(), Value::String(value));
    }
    let credential = Value::String(api_key.to_string());
    match auth {
        ProxyAuth::AuthToken => {
            env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), credential);
        }
        ProxyAuth::Managed { auth_token } => {
            let key = if auth_token {
                "ANTHROPIC_AUTH_TOKEN"
            } else {
                "ANTHROPIC_API_KEY"
            };
            env.insert(key.to_string(), credential);
        }
    }
    ClaudeProjection {
        top: Map::new(),
        exclusive_top: route.exclusive_top.clone(),
        env,
        exclusive: route.exclusive.clone(),
    }
}

/// Claude Code 的四个档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Opus,
    Fable,
    Sonnet,
    Haiku,
}

impl Tier {
    /// 菜单里的顺序，和 Claude Code 内置菜单一致。
    const MENU_ORDER: [Tier; 4] = [Tier::Opus, Tier::Fable, Tier::Sonnet, Tier::Haiku];
    /// env 的写入顺序（`serde_json` 保序，改了会让 `settings.json` 里的键挪位置）。
    const ENV_ORDER: [Tier; 4] = [Tier::Haiku, Tier::Sonnet, Tier::Opus, Tier::Fable];

    /// 档位别名：`--model` 和 `modelPicker` 都认，按 `ANTHROPIC_DEFAULT_*_MODEL` 解析。
    fn alias(self) -> &'static str {
        match self {
            Tier::Opus => "opus",
            Tier::Fable => "fable",
            Tier::Sonnet => "sonnet",
            Tier::Haiku => "haiku",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tier::Opus => "Opus",
            Tier::Fable => "Fable",
            Tier::Sonnet => "Sonnet",
            Tier::Haiku => "Haiku",
        }
    }

    fn model_key(self) -> &'static str {
        match self {
            Tier::Opus => "ANTHROPIC_DEFAULT_OPUS_MODEL",
            Tier::Fable => "ANTHROPIC_DEFAULT_FABLE_MODEL",
            Tier::Sonnet => "ANTHROPIC_DEFAULT_SONNET_MODEL",
            Tier::Haiku => "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        }
    }

    fn name_key(self) -> &'static str {
        match self {
            Tier::Opus => "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
            Tier::Fable => "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
            Tier::Sonnet => "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
            Tier::Haiku => "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
        }
    }

    fn description_key(self) -> &'static str {
        match self {
            Tier::Opus => "ANTHROPIC_DEFAULT_OPUS_MODEL_DESCRIPTION",
            Tier::Fable => "ANTHROPIC_DEFAULT_FABLE_MODEL_DESCRIPTION",
            Tier::Sonnet => "ANTHROPIC_DEFAULT_SONNET_MODEL_DESCRIPTION",
            Tier::Haiku => "ANTHROPIC_DEFAULT_HAIKU_MODEL_DESCRIPTION",
        }
    }

    fn proxy_alias(self) -> &'static str {
        match self {
            Tier::Opus => PROXY_OPUS_ALIAS,
            Tier::Fable => PROXY_FABLE_ALIAS,
            Tier::Sonnet => PROXY_SONNET_ALIAS,
            Tier::Haiku => PROXY_HAIKU_ALIAS,
        }
    }

    /// haiku 别名不带 1M 标记（`claude-haiku-5-5` 本身就按 1M 算）。
    fn supports_one_m(self) -> bool {
        self != Tier::Haiku
    }
}

/// 一个档位实际用的上游模型和显示名。
struct TierModel<'a> {
    tier: Tier,
    upstream: &'a str,
    display_name: String,
}

impl TierModel<'_> {
    /// `/model` 里的说明：`<供应商名> · <上游模型名> · <窗口>`，窗口只在上游标了 1M 时写；
    /// 行里自己写了说明就用它的。
    fn description(&self, env: &Map<String, Value>, provider_name: &str) -> String {
        env_string(env, self.tier.description_key())
            .map(str::to_string)
            .unwrap_or_else(|| {
                let model =
                    crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(self.upstream);
                let window = if has_one_m_marker(self.upstream) {
                    1_000_000
                } else {
                    0
                };
                provider_model_description(provider_name, model.trim(), window)
            })
    }

    /// 菜单的一行：`model` 写档位别名，选中后存回的仍是 `"sonnet"` 这类别名，和内置菜单
    /// 一样；标题 `<档位> · <显示名>`（几档回落到同一个模型时也分得清）。
    fn picker_row(&self, env: &Map<String, Value>, provider_name: &str) -> Value {
        let description = self.description(env, provider_name);
        let name = if self.display_name.is_empty() {
            self.upstream
        } else {
            &self.display_name
        };
        json!({
            "model": self.tier.alias(),
            "label": format!("{} · {name}", self.tier.label()),
            "description": description,
        })
    }
}

/// 档位显示名：行里写了 `_MODEL_NAME` 用它的，否则是去掉 1M 标记的上游模型名。
fn tier_model<'a>(env: &Map<String, Value>, tier: Tier, upstream: &'a str) -> TierModel<'a> {
    let display_name = env_string(env, tier.name_key())
        .map(str::to_string)
        .unwrap_or_else(|| {
            crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(upstream)
                .trim()
                .to_string()
        });
    TierModel {
        tier,
        upstream,
        display_name,
    }
}

/// 路由模式下各档位的上游模型，回落顺序见 [`proxy_model_fields`]。
fn route_roles(env: &Map<String, Value>) -> Vec<TierModel<'_>> {
    let default_model = env_string(env, "ANTHROPIC_MODEL");
    let small_fast_model = env_string(env, "ANTHROPIC_SMALL_FAST_MODEL");
    Tier::ENV_ORDER
        .into_iter()
        .filter_map(|tier| {
            let own = env_string(env, tier.model_key());
            let upstream = match tier {
                Tier::Haiku => own.or(small_fast_model).or(default_model),
                Tier::Sonnet | Tier::Opus => own.or(default_model).or(small_fast_model),
                Tier::Fable => own,
            }?;
            Some(tier_model(env, tier, upstream))
        })
        .collect()
}

/// 「打开终端」临时 `--settings` 文件里的菜单。`modelPicker` 按层级整个胜出、不合并：这里
/// 不写的话，用户级 `settings.json` 里路由 / 聚合模式的菜单会漏进这个只连一家的终端。
/// 只列这张卡显式配了的档位（直连时 Claude Code 不会把别名回落到 `ANTHROPIC_MODEL`）；
/// 一个都没配时写一个空菜单，显示内置菜单。
pub fn terminal_model_picker(env: &Map<String, Value>, provider_name: &str) -> Value {
    let rows: Vec<Value> = Tier::MENU_ORDER
        .into_iter()
        .filter_map(|tier| env_string(env, tier.model_key()).map(|up| tier_model(env, tier, up)))
        .map(|role| role.picker_row(env, provider_name))
        .collect();
    // 有行时只显示 Default 行和这些行。
    json!({ "replaceBuiltInOptions": !rows.is_empty(), "options": rows })
}

/// 按角色写的模型别名和显示名。
///
/// 回落顺序：haiku 用自己的、再用 `ANTHROPIC_SMALL_FAST_MODEL`、再用 `ANTHROPIC_MODEL`；
/// sonnet、opus 用自己的、再用 `ANTHROPIC_MODEL`、再用 `ANTHROPIC_SMALL_FAST_MODEL`；
/// fable 没配就不写（映射侧会 fable→opus 降级，和官方一致）。上游模型带 1M 标记时，
/// 别名也带上，Claude Code 才按 1M 计算窗口。
///
/// 说明（`_MODEL_DESCRIPTION`）写 `<供应商名> · <上游模型名> · <窗口>`：不写的话 `/model`
/// 只显示「Custom Sonnet model」，看不出是哪家的哪个模型。Claude Desktop 内嵌的 Claude Code
/// 在进程环境里把地址设成官方，会忽略这些变量，菜单照旧是 Anthropic 的，和实际一致。
fn proxy_model_fields(env: &Map<String, Value>, route_name: &str) -> Vec<(&'static str, String)> {
    let mut fields = Vec::with_capacity(13);
    for role in route_roles(env) {
        let alias = client_alias_for_upstream(role.tier.proxy_alias(), role.upstream);
        let mut client_model = alias.to_string();
        if role.tier.supports_one_m() && has_one_m_marker(role.upstream) {
            client_model.push_str(ONE_M_MARKER_FOR_CLIENT);
        }
        fields.push((role.tier.model_key(), client_model));
        let description = role.description(env, route_name);
        if !role.display_name.is_empty() {
            fields.push((role.tier.name_key(), role.display_name));
        }
        fields.push((role.tier.description_key(), description));
    }
    if let Some(subagent) = env_string(env, "CLAUDE_CODE_SUBAGENT_MODEL") {
        fields.push((
            "CLAUDE_CODE_SUBAGENT_MODEL",
            client_model_for_subagent(subagent),
        ));
    }
    fields
}

/// 路由模式下各档位对应的 `(上游模型, 客户端请求别名)` 列表（均已剥离 `[1m]` 标记）。
/// 供 CPA 同步层为常驻 CPA 写入等价的模型别名映射，避免 `proxy_model_fields`
/// 写出的档位别名（如 `claude-sonnet-5`）与上游自定义模型（如 `deepseek-v4-pro`）脱节。
pub fn proxy_tier_mappings(env: &Map<String, Value>) -> Vec<(String, String)> {
    let mut mappings = Vec::new();
    for role in route_roles(env) {
        let upstream = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(role.upstream)
            .trim()
            .to_string();
        if upstream.is_empty() {
            continue;
        }
        let alias = client_alias_for_upstream(role.tier.proxy_alias(), role.upstream)
            .trim()
            .to_string();
        if !alias.is_empty() {
            mappings.push((upstream, alias));
        }
    }
    if let Some(subagent) = env_string(env, "CLAUDE_CODE_SUBAGENT_MODEL") {
        let upstream = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(subagent)
            .trim()
            .to_string();
        let client_model = client_model_for_subagent(subagent);
        let alias = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(&client_model)
            .trim()
            .to_string();
        if !upstream.is_empty() && !alias.is_empty() {
            mappings.push((upstream, alias));
        }
    }
    mappings
}

/// 上游是比代际别名更新的小版本（Opus / Sonnet 5.5、Fable 5.1 / 5.2）时，Claude Code
/// 目录里对应的客户端 id。
///
/// Claude Code 按客户端 id 查自己的模型表决定显示名和输出上限：`claude-opus-5` 是
/// 「Opus 5」、64K 输出，`claude-opus-5-5` 才是「Opus 5.5」、128K；`claude-fable-5` 同样
/// 只是「Fable 5」（#9608）。上游配的是小版本却写代际别名，菜单显示错、长输出被截断。
/// 上游 id 的分隔符各家不同（`claude-opus-5.5`、`claude-opus-5-5`、`anthropic/claude-opus-5.5`、
/// 带日期的），按版本号匹配。每项是（代际别名, 家族前缀, 小版本号, 目录 id）。
///
/// 这张表也供反向映射用：接管写出的目录 id 要能被 [`ModelMapping::map_model`] 认成
/// 同一个子代理模型。
const POINT_RELEASE_CLIENT_IDS: &[(&str, &str, &str, &str)] = &[
    (PROXY_OPUS_ALIAS, "opus-5", "5", "claude-opus-5-5"),
    (PROXY_SONNET_ALIAS, "sonnet-5", "5", "claude-sonnet-5-5"),
    (PROXY_FABLE_ALIAS, "fable-5", "2", "claude-fable-5-2"),
    (PROXY_FABLE_ALIAS, "fable-5", "1", "claude-fable-5-1"),
];

pub fn point_release_client_id(family_alias: &str, upstream: &str) -> Option<&'static str> {
    let id = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(upstream)
        .trim()
        .to_ascii_lowercase();
    POINT_RELEASE_CLIENT_IDS
        .iter()
        .filter(|(alias, _, _, _)| *alias == family_alias)
        .find(|(_, stem, minor, _)| {
            ['.', '-'].iter().any(|sep| {
                let needle = format!("{stem}{sep}{minor}");
                id.find(&needle).is_some_and(|at| {
                    let rest = &id[at + needle.len()..];
                    !rest.starts_with(|c: char| c.is_ascii_digit() || c == '.')
                })
            })
        })
        .map(|(_, _, _, client)| *client)
}

fn client_alias_for_upstream<'a>(default_alias: &'a str, upstream: &str) -> &'a str {
    point_release_client_id(default_alias, upstream).unwrap_or(default_alias)
}

/// 子代理模型原样写给客户端；上游是小版本时同样换成目录 id，否则 Claude Code 不认识它。
pub fn client_model_for_subagent(upstream: &str) -> String {
    let Some(alias) = [PROXY_OPUS_ALIAS, PROXY_SONNET_ALIAS, PROXY_FABLE_ALIAS]
        .into_iter()
        .find_map(|family| point_release_client_id(family, upstream))
    else {
        return upstream.to_string();
    };
    let mut client_model = alias.to_string();
    if has_one_m_marker(upstream) {
        client_model.push_str(ONE_M_MARKER_FOR_CLIENT);
    }
    client_model
}

pub fn env_string<'a>(env: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    env.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn has_one_m_marker(model: &str) -> bool {
    model
        .trim_end()
        .to_ascii_lowercase()
        .ends_with(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
}

#[cfg(test)]
mod tests;
