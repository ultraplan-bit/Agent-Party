//! 从深链接导入供应商。
//!
//! 入口 [`import_provider_from_deeplink`] 负责校验与落库；[ApiFormat] 声明链接的接口
//! 格式换算；[`check_link_values`] 拒绝会让客户端执行命令/读本机文件的值。具体
//! 配置构造与外部配置合并在 [`build`] 和 [`merge`]。

pub(super) mod build;
pub(super) mod merge;
mod meta;

pub use merge::parse_and_merge_config;
pub(crate) use meta::build_provider_meta;

pub(super) use build::{
    build_additive_app_settings, build_claude_settings, build_codex_settings,
    build_codebuddy_settings, build_copilot_settings, build_custom_provider_settings, build_gemini_settings,
    build_grokbuild_settings, build_hermes_settings, build_kimi_settings, build_omp_settings,
    build_opencode_settings, build_pi_settings, build_workbuddy_settings, fill_claude_desktop_card,
    namespace_kimi_models,
};

use super::utils::infer_homepage_from_endpoint;
use super::DeepLinkImportRequest;
use crate::error::AppError;
use crate::provider::{Provider, ProviderMeta};
use crate::services::ProviderService;
use crate::store::AppState;
use crate::AppType;
use serde_json::json;
use std::str::FromStr;

/// Import a provider from a deep link request
///
/// This function:
/// 1. Validates the request
/// 2. Merges config file if provided (v3.8+)
/// 3. Converts it to a Provider structure
/// 4. Delegates to ProviderService for actual import
/// 5. Optionally sets as current provider if enabled=true
pub fn import_provider_from_deeplink(
    state: &AppState,
    request: DeepLinkImportRequest,
) -> Result<String, AppError> {
    // Verify this is a provider request
    if request.resource != "provider" {
        return Err(AppError::InvalidInput(format!(
            "Expected provider resource, got '{}'",
            request.resource
        )));
    }

    // Step 1: Merge config file if provided (v3.8+)
    let mut merged_request = parse_and_merge_config(&request)?;

    // Extract required fields (now as Option)
    let app_str = merged_request
        .app
        .clone()
        .ok_or_else(|| AppError::InvalidInput("Missing 'app' field for provider".to_string()))?;

    // Copilot also accepts a native bearerToken, checked in build_copilot_settings.
    if app_str != "copilot" {
        let api_key = merged_request.api_key.as_ref().ok_or_else(|| {
            AppError::InvalidInput("API key is required (either in URL or config file)".to_string())
        })?;

        if api_key.is_empty() {
            return Err(AppError::InvalidInput(
                "API key cannot be empty".to_string(),
            ));
        }
    }

    // Get endpoint: supports comma-separated multiple URLs (first is primary)
    let endpoint_str = merged_request.endpoint.as_ref().ok_or_else(|| {
        AppError::InvalidInput("Endpoint is required (either in URL or config file)".to_string())
    })?;

    // Parse endpoints: split by comma, first is primary
    let all_endpoints: Vec<String> = endpoint_str
        .split(',')
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .collect();

    let primary_endpoint = all_endpoints
        .first()
        .ok_or_else(|| AppError::InvalidInput("Endpoint cannot be empty".to_string()))?;

    // Auto-infer homepage from endpoint if not provided
    if merged_request
        .homepage
        .as_ref()
        .is_none_or(|s| s.is_empty())
    {
        merged_request.homepage = infer_homepage_from_endpoint(primary_endpoint);
    }

    let homepage = merged_request.homepage.as_ref().ok_or_else(|| {
        AppError::InvalidInput("Homepage is required (either in URL or config file)".to_string())
    })?;

    if homepage.is_empty() {
        return Err(AppError::InvalidInput(
            "Homepage cannot be empty".to_string(),
        ));
    }

    let name = merged_request
        .name
        .clone()
        .ok_or_else(|| AppError::InvalidInput("Missing 'name' field for provider".to_string()))?;

    // Parse app type
    let app_type = AppType::from_str(&app_str)
        .map_err(|_| AppError::InvalidInput(format!("Invalid app type: {app_str}")))?;

    // Build provider configuration based on app type
    let mut provider = build_provider_from_request(&app_type, &merged_request)?;

    provider.id = if matches!(app_type, AppType::Copilot) {
        copilot_link_provider_id(state, &name)?
    } else if matches!(
        app_type,
        AppType::OpenCode | AppType::Mcode | AppType::Kimi | AppType::Dsh | AppType::Omp
    ) {
        // Display names may be Unicode, but these apps' native keys must pass their slug rules
        // (DeepSeek Harness only takes lowercase hyphenated ids, MCode ASCII letters and digits).
        let slug = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_ascii_lowercase();
        let slug = if slug.is_empty() { "provider" } else { &slug };
        format!("{slug}-{}", uuid::Uuid::new_v4().simple())
    } else {
        let timestamp = chrono::Utc::now().timestamp_millis();
        let sanitized_name = name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .collect::<String>()
            .to_lowercase();
        format!("{sanitized_name}-{timestamp}")
    };

    if matches!(app_type, AppType::Kimi) {
        namespace_kimi_models(&mut provider.settings_config, &provider.id);
    }

    let provider_id = provider.id.clone();

    // `enabled` 是确认框里「导入后立即切换 / 添加到应用」开关的值（链接里的 `enabled` 只是它的
    // 初始值）。累加式应用（OpenCode、OpenClaw、Hermes、Pi）没有「切换」：开关决定这家要不要
    // 写进应用的配置文件；旧链接没写时照旧写进去。切换式应用开关关闭时只存进列表：`add` 在
    // 还没有当前供应商时会让这家直接生效，所以走不写客户端配置的路径。
    let additive = app_type.spec().additive;
    let activate = if additive {
        merged_request.enabled.unwrap_or(true)
    } else {
        merged_request.enabled.unwrap_or(false)
    };

    if activate || additive {
        ProviderService::add(state, app_type.clone(), provider, activate)?;
    } else {
        ProviderService::add_without_switching(state, app_type.clone(), provider)?;
    }

    // Add extra endpoints as custom endpoints (skip first one as it's the primary)
    for ep in all_endpoints.iter().skip(1) {
        let normalized = ep.trim().trim_end_matches('/').to_string();
        if !normalized.is_empty() {
            if let Err(e) = ProviderService::add_custom_endpoint(
                state,
                app_type.clone(),
                &provider_id,
                normalized.clone(),
            ) {
                log::warn!(
                    "Failed to add custom endpoint '{}': {e}",
                    crate::url_for_log(&normalized)
                );
            }
        }
    }

    // If enabled=true, set as current provider. Antigravity 没有「启用」，只导入。
    if !additive && activate && !matches!(app_type, AppType::Agy) {
        ProviderService::switch(state, app_type.clone(), &provider_id)?;
        log::info!("Provider '{provider_id}' set as current for {app_type:?}");
    }

    Ok(provider_id)
}

/// Copilot CLI 的卡片 id 就是 `/model` 里 `<id>/<模型>` 的前缀，用户看得见：取名字的
/// ASCII slug（`deepseek`），和库里或 providers.json 里已有的撞了就加 `-2`、`-3`…
fn copilot_link_provider_id(state: &AppState, name: &str) -> Result<String, AppError> {
    let slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let mut slug = if slug.is_empty() {
        "provider".to_string()
    } else {
        slug
    };
    // 给 `-NN` 后缀留位置，整体不超过卡片 id 的 64 字符上限。
    slug.truncate(56);
    let slug = slug.trim_end_matches('-').to_string();
    let taken = |id: &str| -> Result<bool, AppError> {
        Ok(state.db.provider_exists(id, &AppType::Copilot)?
            || crate::copilot_config::provider_key_exists(id)?)
    };
    if !taken(&slug)? {
        return Ok(slug);
    }
    for n in 2..1000 {
        let id = format!("{slug}-{n}");
        if !taken(&id)? {
            return Ok(id);
        }
    }
    Ok(format!("{slug}-{}", uuid::Uuid::new_v4().simple()))
}

/// 链接声明的接口格式（`apiFormat`）。站长只学这一套词，各应用换算成自己的字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiFormat {
    Anthropic,
    OpenAiChat,
    OpenAiResponses,
    GeminiNative,
}

impl ApiFormat {
    const VALUES: &'static str = "anthropic, openai_chat, openai_responses, gemini_native";

    fn parse(value: &str) -> Result<Self, AppError> {
        match value.trim() {
            "anthropic" => Ok(Self::Anthropic),
            "openai_chat" => Ok(Self::OpenAiChat),
            "openai_responses" => Ok(Self::OpenAiResponses),
            "gemini_native" => Ok(Self::GeminiNative),
            other => Err(AppError::InvalidInput(format!(
                "Unsupported apiFormat '{other}'; use one of: {}",
                Self::VALUES
            ))),
        }
    }

    /// 这个格式在应用里对应的值；应用不支持这种接口时为 `None`。
    ///
    /// Claude Code、Codex、Grok Build 写进 `meta.apiFormat`（非原生格式由本地路由转换）；
    /// 其余应用写进各自配置里选择协议的字段：OpenCode 的 `npm`、OpenClaw / Pi 的 `api`、
    /// Hermes 的 `api_mode`。Gemini CLI 只有原生接口。WorkBuddy / CodeBuddy 的自定义模型只走
    /// Chat Completions，卡片不写协议字段，这里只用来放行这一种格式。
    fn native_value(self, app_type: &AppType) -> Option<&'static str> {
        use ApiFormat::*;
        match (app_type, self) {
            (AppType::Claude | AppType::ClaudeDesktop, Anthropic) => Some("anthropic"),
            (
                AppType::Claude | AppType::ClaudeDesktop | AppType::Codex | AppType::GrokBuild,
                OpenAiChat,
            ) => Some("openai_chat"),
            (
                AppType::Claude | AppType::ClaudeDesktop | AppType::Codex | AppType::GrokBuild,
                OpenAiResponses,
            ) => Some("openai_responses"),
            (AppType::Claude | AppType::ClaudeDesktop, GeminiNative) => Some("gemini_native"),
            (AppType::Codex | AppType::GrokBuild, Anthropic) => Some("anthropic"),
            (AppType::Gemini | AppType::Agy, GeminiNative) => Some("gemini_native"),
            (AppType::OpenCode, Anthropic) => Some("@ai-sdk/anthropic"),
            (AppType::OpenCode, OpenAiChat) => Some("@ai-sdk/openai-compatible"),
            (AppType::OpenCode, OpenAiResponses) => Some("@ai-sdk/openai"),
            (AppType::OpenCode, GeminiNative) => Some("@ai-sdk/google"),
            (
                AppType::OpenClaw | AppType::Pi | AppType::Omp | AppType::Mcode | AppType::Dsh,
                Anthropic,
            ) => Some("anthropic-messages"),
            (
                AppType::OpenClaw | AppType::Pi | AppType::Omp | AppType::Mcode | AppType::Dsh,
                OpenAiChat,
            ) => Some("openai-completions"),
            (
                AppType::OpenClaw | AppType::Pi | AppType::Omp | AppType::Mcode | AppType::Dsh,
                OpenAiResponses,
            ) => Some("openai-responses"),
            (AppType::OpenClaw | AppType::Pi | AppType::Omp, GeminiNative) => {
                Some("google-generative-ai")
            }
            (AppType::Kimi, Anthropic) => Some("anthropic"),
            (AppType::Kimi, OpenAiChat) => Some("openai"),
            (AppType::Kimi, OpenAiResponses) => Some("openai_responses"),
            (AppType::Kimi, GeminiNative) => Some("google-genai"),
            (AppType::Hermes, Anthropic) => Some("anthropic_messages"),
            (AppType::Hermes, OpenAiChat) => Some("chat_completions"),
            (AppType::Hermes, OpenAiResponses) => Some("codex_responses"),
            (AppType::Copilot, Anthropic) => Some("anthropic"),
            (AppType::Copilot, OpenAiChat) => Some("completions"),
            (AppType::Copilot, OpenAiResponses) => Some("responses"),
            (AppType::WorkBuddy | AppType::CodeBuddy, OpenAiChat) => Some("openai-completions"),
            _ => None,
        }
    }

    /// 链接没写 `apiFormat` 时各应用用的格式（保持旧链接的行为）。
    fn default_for(app_type: &AppType) -> Self {
        match app_type {
            AppType::Claude | AppType::ClaudeDesktop => Self::Anthropic,
            AppType::Codex | AppType::GrokBuild => Self::OpenAiResponses,
            AppType::Gemini | AppType::Agy => Self::GeminiNative,
            _ => Self::OpenAiChat,
        }
    }
}

/// 核对链接的 `apiFormat` 在这个应用上是否可用（解析和导入两处都调）。
pub(super) fn check_api_format(app: &str, value: &str) -> Result<(), AppError> {
    let app_type = AppType::from_str(app)
        .map_err(|_| AppError::InvalidInput(format!("Invalid app type: {app}")))?;
    let format = ApiFormat::parse(value)?;
    if format.native_value(&app_type).is_none() {
        return Err(AppError::InvalidInput(format!(
            "apiFormat '{}' is not supported for app '{app}'",
            value.trim()
        )));
    }
    Ok(())
}

/// 链接声明的格式，已核对过这个应用支持它；没写时为 `None`。
fn link_api_format(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Option<ApiFormat>, AppError> {
    let Some(value) = request.api_format.as_deref() else {
        return Ok(None);
    };
    check_api_format(app_type.as_str(), value)?;
    ApiFormat::parse(value).map(Some)
}

/// 应用配置里选择协议的字段值：链接写了就按链接，没写用应用默认。
pub(crate) fn native_protocol(app_type: &AppType, api_format: Option<ApiFormat>) -> &'static str {
    let format = api_format.unwrap_or_else(|| ApiFormat::default_for(app_type));
    format
        .native_value(app_type)
        .or_else(|| ApiFormat::default_for(app_type).native_value(app_type))
        .unwrap_or_default()
}

/// 累加式应用读配置时会解释的字符串写法，链接带了就拒绝导入。
///
/// - Pi：`apiKey` 以 `!` 开头会被当成 shell 命令执行；`$NAME`、`${NAME}` 会换成环境变量。
/// - OpenCode：`{env:NAME}` 读环境变量，`{file:path}` 读本机文件。
/// - OpenClaw、Hermes：`${NAME}` 读环境变量。
/// - Oh My Pi：`apiKey` 以 `!` 开头是 shell 命令；其余值先当环境变量名查（本机环境和 `.env`），
///   查不到才当字面量。没有 `$` 记号，所以按 omp 自己的解析规则判断。
///
/// 链接是不可信输入：这些写法会让客户端执行链接里的命令，或把本机的密钥、文件内容随请求
/// 发到链接给的地址。确认框把 Key 打码显示，用户也看不出来，所以在后端拒绝。
/// 名称、地址、Key、模型都会写进这些应用的配置，都要查。
pub(crate) fn check_link_values(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<(), AppError> {
    if !app_type.spec().additive {
        return Ok(());
    }
    let is_pi = matches!(app_type, AppType::Pi);
    let fields = [
        ("name", request.name.as_deref()),
        ("endpoint", request.endpoint.as_deref()),
        ("apiKey", request.api_key.as_deref()),
        ("model", request.model.as_deref()),
    ];
    for (field, value) in fields {
        let Some(value) = value else { continue };
        let command = is_pi && field == "apiKey" && value.trim_start().starts_with('!');
        let omp_reference =
            matches!(app_type, AppType::Omp) && field == "apiKey" && is_omp_key_reference(value);
        if command || omp_reference || has_dynamic_reference(value, is_pi) {
            return Err(AppError::InvalidInput(format!(
                "The link's '{field}' uses syntax that {} would expand into a command, an \
                 environment variable or a local file; it cannot be imported from a link. Add the \
                 provider manually instead.",
                app_type.as_str()
            )));
        }
    }
    Ok(())
}

/// omp 会把这个 `apiKey` 换成别的值：`!` 开头的命令、看起来是环境变量名的值，或本机此刻就能
/// 按环境变量 / `.env` 解析成别的东西的值（用 omp 自己的解析规则判断）。
///
/// 只靠最后一条不够：omp 常在终端里运行，环境和图形界面启动的 Agent Party 不同，`TOKEN` 这种
/// 名字导入时查不到、运行时却能查到。所以没有小写字母的标识符（`TOKEN`、`GITHUB_TOKEN`）一律
/// 当变量名拒绝；真实 Key 多带 `-`、`.` 或小写字母，全大写字母数字的 Key 要在编辑器里手动填。
fn is_omp_key_reference(value: &str) -> bool {
    let looks_like_env_name = value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && value
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    value.trim_start().starts_with('!')
        || looks_like_env_name
        || crate::omp_config::resolve_usage_api_key(value) != value
}

/// 值里有没有环境变量或文件引用。`${` 和 OpenCode 的 `{env:` / `{file:` 对所有累加式应用
/// 都拒绝；Pi 还会展开不带花括号的 `$NAME`。
pub(crate) fn has_dynamic_reference(value: &str, is_pi: bool) -> bool {
    if value.contains("${") || value.contains("{env:") || value.contains("{file:") {
        return true;
    }
    is_pi
        && value.char_indices().any(|(index, ch)| {
            ch == '$'
                && value[index + 1..]
                    .chars()
                    .next()
                    .is_some_and(|next| next == '_' || next.is_ascii_alphabetic())
        })
}

/// Build a Provider structure from a deep link request
pub(crate) fn build_provider_from_request(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Provider, AppError> {
    let api_format = link_api_format(app_type, request)?;
    check_link_values(app_type, request)?;
    let settings_config = match app_type {
        AppType::Claude | AppType::ClaudeDesktop => build_claude_settings(request),
        AppType::Codex => build_codex_settings(request)?,
        AppType::Gemini => build_gemini_settings(request),
        AppType::GrokBuild => build_grokbuild_settings(request)?,
        AppType::OpenCode => build_opencode_settings(request, api_format),
        AppType::OpenClaw => build_additive_app_settings(request, api_format),
        AppType::Hermes => build_hermes_settings(request, api_format),
        AppType::Pi => build_pi_settings(request, api_format)?,
        AppType::Mcode | AppType::Dsh => {
            build_custom_provider_settings(app_type, request, api_format)?
        }
        AppType::Kimi => build_kimi_settings(request, api_format)?,
        AppType::Copilot => build_copilot_settings(request, api_format)?,
        AppType::WorkBuddy => build_workbuddy_settings(request)?,
        AppType::CodeBuddy => build_codebuddy_settings(request)?,
        AppType::Agy => {
            let mut settings = build_gemini_settings(request);
            settings["env"]
                .as_object_mut()
                .unwrap()
                .remove("GEMINI_MODEL");
            if let Some(model) = &request.model {
                settings["config"] = json!({"model": {"name": model}});
            }
            settings
        }
        AppType::Omp => build_omp_settings(request, api_format)?,
    };

    // Build usage script configuration if provided
    let mut meta = build_provider_meta(app_type, request)?;
    if matches!(app_type, AppType::ClaudeDesktop) {
        fill_claude_desktop_card(
            meta.get_or_insert_with(ProviderMeta::default),
            request,
            api_format,
        )?;
    }
    // Claude Code、Codex、Grok Build 的格式记在 meta 上：非原生格式的卡片会带「需要路由」，
    // 切过去时由本地路由转换。链接没写时不加这个字段，和旧链接导入的行一致。
    if matches!(
        app_type,
        AppType::Claude | AppType::Codex | AppType::GrokBuild
    ) {
        if let Some(value) = api_format.and_then(|format| format.native_value(app_type)) {
            meta.get_or_insert_with(ProviderMeta::default).api_format = Some(value.to_string());
        }
    }

    let provider = Provider {
        id: String::new(), // Will be generated by caller
        name: request.name.clone().unwrap_or_default(),
        settings_config,
        website_url: request.homepage.clone(),
        category: None,
        created_at: None,
        sort_index: None,
        notes: request.notes.clone(),
        meta,
        icon: request.icon.clone(),
        icon_color: None,
        in_failover_queue: false,
    };

    Ok(provider)
}
