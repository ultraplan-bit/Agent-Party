//! Live 配置的读取、首次导入和按模式分发的写入。
//!
//! 切换式应用（Claude Code、Codex、Gemini CLI、Grok Build）的客户端文件只经写入引擎写
//! （`*_direct.rs`），这里只负责分发；Claude Desktop 和累加式应用仍在这里写。

use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file};
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::mcp::McpService;
use crate::store::AppState;

use super::normalize_claude_models_in_value;

mod additive;
mod codex_auth;
pub(crate) mod imports;

pub use additive::{
    import_hermes_providers_from_live, import_openclaw_providers_from_live,
    import_opencode_providers_from_live,
};
use additive::{
    remove_hermes_provider_from_live, remove_openclaw_provider_from_live,
    remove_opencode_provider_from_live,
};
#[cfg(test)]
use codex_auth::codex_managed_oauth_live_auth;
pub(crate) use codex_auth::{
    get_codex_managed_oauth_live_auth_value, prepare_codex_managed_oauth_live_auth_switch_away,
};
pub(crate) use imports::imports_default_config;
pub use imports::{import_default_config, should_import_default_config_on_startup};

pub(crate) fn provider_exists_in_live_config(
    app_type: &AppType,
    provider_id: &str,
) -> Result<bool, AppError> {
    match app_type {
        AppType::OpenCode => crate::opencode_config::get_providers()
            .map(|providers| providers.contains_key(provider_id)),
        AppType::OpenClaw => crate::openclaw_config::get_providers()
            .map(|providers| providers.contains_key(provider_id)),
        AppType::Hermes => crate::hermes_config::get_providers()
            .map(|providers| providers.contains_key(provider_id)),
        AppType::Pi => crate::pi_config::pi_provider_exists(provider_id),
        AppType::Dsh => {
            crate::dsh_config::get_providers().map(|providers| providers.contains_key(provider_id))
        }
        AppType::Kimi => {
            crate::kimi_config::get_providers().map(|providers| providers.contains_key(provider_id))
        }
        AppType::Mcode => crate::mcode_config::get_providers()
            .map(|providers| providers.contains_key(provider_id)),
        AppType::Omp => Ok(crate::omp_config::get_providers()?.contains_key(provider_id)),
        AppType::Copilot => crate::copilot_config::provider_key_exists(provider_id),
        AppType::WorkBuddy => crate::workbuddy_config::get_providers()
            .map(|providers| providers.contains_key(provider_id)),
        // 切换式应用的 live 只有当前那一家，没有按标识存的条目。
        AppType::Claude
        | AppType::ClaudeDesktop
        | AppType::Codex
        | AppType::Gemini
        | AppType::GrokBuild
        | AppType::Agy => Ok(false),
    }
}

/// 只从累加式应用的 live 配置里删掉这家供应商的条目，不动 DB。
///
/// Pi、Omp、Kimi、DSH、Copilot 的条目和 DB 由各自的服务在同一个操作里提交，调用方在走到
/// 这里之前就分流了；切换式应用没有按标识存的条目。这些应用都报错，不静默跳过。
pub(crate) fn remove_provider_from_live(
    app_type: &AppType,
    provider_id: &str,
) -> Result<(), AppError> {
    match app_type {
        AppType::OpenCode => remove_opencode_provider_from_live(provider_id),
        AppType::OpenClaw => remove_openclaw_provider_from_live(provider_id),
        AppType::Hermes => remove_hermes_provider_from_live(provider_id),
        AppType::Mcode => crate::mcode_config::remove_provider(provider_id),
        AppType::WorkBuddy => crate::workbuddy_config::remove_provider(provider_id),
        AppType::Claude
        | AppType::ClaudeDesktop
        | AppType::Codex
        | AppType::Gemini
        | AppType::GrokBuild
        | AppType::Pi
        | AppType::Kimi
        | AppType::Dsh
        | AppType::Agy
        | AppType::Omp
        | AppType::Copilot => Err(AppError::Message(format!(
            "App {} does not support remove from live config",
            app_type.as_str()
        ))),
    }
}

/// 只替换供应商拥有的关键字段，保留当前全局配置。
pub(crate) fn write_live_for_state(
    state: &AppState,
    app_type: &AppType,
    provider: &Provider,
) -> Result<(), AppError> {
    let db = state.db.as_ref();
    if matches!(app_type, AppType::Claude) {
        // Claude 不再整份写，也不合并片段：只替换关键字段和独有字段。live 当前对应的
        // 就是这个供应商（同步、退出代理写回），它带进来的独有字段按同一行比对。
        super::claude_direct::reapply(db, Some(provider), provider)?;
        return Ok(());
    }
    if matches!(app_type, AppType::Codex) {
        // Codex 同理：只替换关键字段和独有字段，不合并片段、不补回 MCP。
        super::codex_direct::write_direct(
            db,
            &state.codex_oauth_manager,
            crate::mode::state::op::APPLY,
            super::codex_direct::Owner::Provider(provider),
            Some(provider),
            crate::mode::state::PendingTarget::default(),
        )?;
        return Ok(());
    }
    if matches!(app_type, AppType::Gemini) {
        // Gemini、Grok Build 同理：只替换关键字段，不合并片段、不补回 MCP。
        super::gemini_direct::reapply(db, provider)?;
        return Ok(());
    }
    if matches!(app_type, AppType::GrokBuild) {
        super::grok_direct::reapply(db, Some(provider), provider)?;
        return Ok(());
    }
    if matches!(app_type, AppType::Agy | AppType::Copilot) {
        // Antigravity 的卡只作用于它打开的终端，全量同步不写真实 settings.json。Copilot 自带
        // 模型卡只经「添加 / 编辑」写进 providers.json（文件里的条目归 Copilot，列表从文件读回），
        // 全量同步不重写它；官方卡从不写文件。
        return Ok(());
    }

    if matches!(app_type, AppType::OpenCode)
        && matches!(provider.category.as_deref(), Some("omo") | Some("omo-slim"))
    {
        // OMO / OMO Slim 预设不是 opencode.json 里的供应商：OmoService 把正在用的那份写进
        // 它自己的文件（切换、编辑各自处理），全量同步这里没有要写的。
        return Ok(());
    }

    if matches!(app_type, AppType::ClaudeDesktop) {
        crate::claude_desktop_config::apply_provider(db, provider)?;
        log::info!(
            "Claude Desktop 3P profile '{}' written for provider '{}'",
            crate::claude_desktop_config::PROFILE_ID,
            provider.id
        );
        return Ok(());
    }

    write_live_snapshot(app_type, provider)
}

/// Write live configuration snapshot for a provider
pub(crate) fn write_live_snapshot(app_type: &AppType, provider: &Provider) -> Result<(), AppError> {
    match app_type {
        AppType::Claude => {
            return Err(AppError::localized(
                "claude.live.requires_engine",
                "Claude Code 配置只能经关键字段写入流程写入",
                "Claude Code configuration must be written through the key-field write flow",
            ));
        }
        AppType::ClaudeDesktop => {
            return Err(AppError::localized(
                "claude_desktop.live.requires_db_context",
                "Claude Desktop 配置写入需要通过供应商切换流程执行",
                "Claude Desktop configuration must be written through the provider switch flow",
            ));
        }
        AppType::Codex => {
            return Err(AppError::localized(
                "codex.live.requires_engine",
                "Codex 配置只能经关键字段写入流程写入",
                "Codex configuration must be written through the key-field write flow",
            ));
        }
        AppType::Gemini => {
            return Err(AppError::localized(
                "gemini.live.requires_engine",
                "Gemini CLI 配置只能经关键字段写入流程写入",
                "Gemini CLI configuration must be written through the key-field write flow",
            ));
        }
        AppType::GrokBuild => {
            return Err(AppError::localized(
                "grokbuild.live.requires_engine",
                "Grok Build 配置只能经关键字段写入流程写入",
                "Grok Build configuration must be written through the key-field write flow",
            ));
        }
        AppType::OpenCode => {
            // OpenCode uses additive mode - write provider to config
            use crate::opencode_config;
            use crate::provider::{OpenCodeConfigFormat, OpenCodeProviderConfig};
            use serde::Deserialize;

            // Native declarations may rely on a built-in definition without a package:
            // a stored override must stay re-addable after removal from live. The UI
            // still requires a definition for a new or renamed ID, as it does for V1.
            let (config_to_write, format) = opencode_config::provider_fragment(
                &provider.id,
                &provider.settings_config,
                provider.opencode_config_format(),
            )?;
            if format == OpenCodeConfigFormat::V2 {
                return opencode_config::set_provider_with_format(
                    &provider.id,
                    config_to_write.clone(),
                    format,
                );
            }

            // A new ID cannot inherit an existing provider's built-in definition.
            // Check at the write boundary as well as in the UI, including old copies.
            let has_npm = config_to_write
                .get("npm")
                .and_then(Value::as_str)
                .is_some_and(|npm| !npm.trim().is_empty());
            let has_models = config_to_write
                .get("models")
                .and_then(Value::as_object)
                .is_some_and(|models| !models.is_empty());
            if (!has_npm || !has_models)
                && !opencode_config::get_providers()?.contains_key(&provider.id)
            {
                return Err(AppError::localized(
                    "provider.opencode.custom_definition_required",
                    "新的 OpenCode 供应商标识需要填写 npm 包和至少一个模型；只有配置中已有的同名供应商可以沿用默认定义",
                    "A new OpenCode provider ID requires an npm package and at least one model; only an existing ID in the live config may inherit defaults",
                ));
            }

            // Validate with the existing type, but persist the original fragment:
            // the type does not describe every OpenCode provider/model field.
            let opencode_config_result = OpenCodeProviderConfig::deserialize(config_to_write);

            match opencode_config_result {
                Ok(_) => {
                    opencode_config::set_provider_with_format(
                        &provider.id,
                        config_to_write.clone(),
                        format,
                    )?;
                    log::info!("OpenCode provider '{}' written to live config", provider.id);
                }
                Err(e) => {
                    log::warn!(
                        "Failed to parse OpenCode provider config for '{}': {}",
                        provider.id,
                        e
                    );
                    // Only write if config looks like a valid provider fragment
                    if config_to_write.get("npm").is_some()
                        || config_to_write.get("options").is_some()
                    {
                        opencode_config::set_provider_with_format(
                            &provider.id,
                            config_to_write.clone(),
                            format,
                        )?;
                        log::info!(
                            "OpenCode provider '{}' written as raw JSON to live config",
                            provider.id
                        );
                    } else {
                        return Err(AppError::Message(format!(
                            "OpenCode provider '{}' has invalid config structure for live config (must contain 'npm' or 'options')",
                            provider.id
                        )));
                    }
                }
            }
        }
        AppType::OpenClaw => {
            // OpenClaw uses additive mode - write provider to config
            use crate::openclaw_config;
            use crate::openclaw_config::OpenClawProviderConfig;

            // Convert settings_config to OpenClawProviderConfig
            let openclaw_config_result =
                serde_json::from_value::<OpenClawProviderConfig>(provider.settings_config.clone());

            match openclaw_config_result {
                Ok(config) => {
                    openclaw_config::set_typed_provider(&provider.id, &config)?;
                    log::info!("OpenClaw provider '{}' written to live config", provider.id);
                }
                Err(e) => {
                    log::warn!(
                        "Failed to parse OpenClaw provider config for '{}': {}",
                        provider.id,
                        e
                    );
                    // Try to write as raw JSON if it looks valid
                    if provider.settings_config.get("baseUrl").is_some()
                        || provider.settings_config.get("api").is_some()
                        || provider.settings_config.get("models").is_some()
                    {
                        openclaw_config::set_provider(
                            &provider.id,
                            provider.settings_config.clone(),
                        )?;
                        log::info!(
                            "OpenClaw provider '{}' written as raw JSON to live config",
                            provider.id
                        );
                    } else {
                        return Err(AppError::Message(format!(
                            "OpenClaw provider '{}' has invalid config structure for live config (must contain 'baseUrl', 'api', or 'models')",
                            provider.id
                        )));
                    }
                }
            }
        }
        AppType::Hermes => {
            crate::hermes_config::set_provider(&provider.id, provider.settings_config.clone())?;
            log::debug!("Hermes provider '{}' written to live config", provider.id);
        }
        AppType::Dsh => {
            crate::dsh_config::set_provider(&provider.id, provider.settings_config.clone())?
        }
        AppType::Kimi => {
            crate::kimi_config::set_provider(&provider.id, provider.settings_config.clone())?
        }
        AppType::Mcode => {
            crate::mcode_config::set_provider(&provider.id, provider.settings_config.clone())?
        }
        AppType::WorkBuddy => {
            // 官方登录卡只绑定账号，没有模型条目：任何写 live 的路径（全量同步等）都跳过它
            if crate::workbuddy_config::is_official_provider(provider) {
                return Ok(());
            }
            crate::workbuddy_config::set_provider(&provider.id, &provider.settings_config)?
        }
        AppType::Pi => {
            return Err(AppError::InvalidInput(
                "Pi providers use the Pi provider service".to_string(),
            ));
        }
        AppType::Agy => {
            return Err(AppError::Config(
                "Antigravity configuration requires the provider switch flow".into(),
            ));
        }
        AppType::Omp => {
            return Err(AppError::InvalidInput(
                "Oh My Pi providers use the Oh My Pi provider service".to_string(),
            ));
        }
        AppType::Copilot => {
            return Err(AppError::Config(
                "GitHub Copilot CLI providers are written through the Copilot provider service"
                    .into(),
            ));
        }
    }
    Ok(())
}

/// Sync all providers to live configuration (for additive mode apps)
///
/// Writes all providers from the database to the live configuration file.
/// Used for OpenCode and other additive mode applications.
fn sync_all_providers_to_live(state: &AppState, app_type: &AppType) -> Result<(), AppError> {
    let providers = state.db.get_all_providers(app_type)?;
    let mut synced_count = 0usize;
    // 一家写失败不拦其余各家（逐家写入是幂等的），但失败要报给调用方，不能当成功。
    let mut failures = Vec::new();

    for provider in providers.values() {
        if provider
            .meta
            .as_ref()
            .and_then(|meta| meta.live_config_managed)
            == Some(false)
        {
            continue;
        }

        if let Err(e) = write_live_for_state(state, app_type, provider) {
            log::warn!(
                "Failed to sync {:?} provider '{}' to live: {e}",
                app_type,
                provider.id
            );
            failures.push(format!("{}: {e}", provider.id));
            continue;
        }
        synced_count += 1;
    }

    log::info!("Synced {synced_count} {app_type:?} providers to live config");
    if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::Message(failures.join("; ")))
    }
}

/// 把累加式应用的全部供应商同步到 live，再重投影它的 MCP。
pub(crate) fn sync_additive_app_to_live(
    state: &AppState,
    app_type: &AppType,
) -> Result<(), AppError> {
    let providers = sync_all_providers_to_live(state, app_type);

    // 本函数语义是"把这个应用同步到 live"，MCP 重投影也只针对该应用；
    // 全量 sync_all_enabled 会把无关应用的 live 损坏牵连进来。投影失败
    // 上抛（不降级）：这里没有已变更的 DB 状态需要保护，调用方重试即可。
    // 某家供应商写失败也照常重投影 MCP，两边的失败一起上抛。
    let mcp = McpService::sync_enabled_for_app(state, app_type);

    match (providers, mcp) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(providers), Err(mcp)) => Err(AppError::Message(format!("{providers}; mcp: {mcp}"))),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LiveSyncOutcome {
    /// 按直连投影写了 live。
    WroteLive,
    /// 应用在代理模式：live 是代理契约，没有按直连写。
    ProxyMode,
}

/// 把 `provider` 同步到 live，按应用的模式处理：
/// - 直连模式：按直连投影写 live；
/// - 代理模式：live 是代理契约。`provider` 是代理路由的那家、或在 Stack 名单里时按新契约
///   重写（契约没变就不动）；其余供应商（包括直连指针那家）只在退出代理时写回，这里不碰
///   live。
///
/// `prev` 是 live 现在对应的那一版供应商行（编辑前的行），Claude 按它删上一版带进来的
/// 独有字段；`None` 表示 live 对应的就是 `provider` 自己。调用方持有这个应用的代理切换锁
/// （`controller::lock_settled_blocking`），并且在拿锁之后才读谁是当前供应商：不拿锁的
/// 话，读完模式到写完 live 之间进入代理，直连的关键字段会盖掉刚写的代理契约。
pub(crate) fn sync_live_for_provider_respecting_mode(
    state: &AppState,
    app_type: &AppType,
    provider: &Provider,
    prev: Option<&Provider>,
) -> Result<LiveSyncOutcome, AppError> {
    if crate::mode::current::is_proxy(app_type) {
        futures::executor::block_on(crate::mode::controller::resync_saved_row_locked(
            state, app_type, provider,
        ))
        .map_err(AppError::Message)?;
        return Ok(LiveSyncOutcome::ProxyMode);
    }
    if matches!(app_type, AppType::Claude) {
        super::claude_direct::reapply(state.db.as_ref(), prev.or(Some(provider)), provider)?;
    } else if matches!(app_type, AppType::GrokBuild) {
        super::grok_direct::reapply(state.db.as_ref(), prev.or(Some(provider)), provider)?;
    } else {
        write_live_for_state(state, app_type, provider)?;
    }
    Ok(LiveSyncOutcome::WroteLive)
}

/// 把正在用的那家（代理模式下是代理路由）同步到 live；没有正在用的那家时返回 `None`。
/// 返回时已经放开切换锁。
pub(crate) fn sync_current_provider_for_app_respecting_mode(
    state: &AppState,
    app_type: &AppType,
) -> Result<Option<LiveSyncOutcome>, AppError> {
    let _switch_guard = crate::mode::controller::lock_settled_blocking(state, app_type)?;
    let current_id = match crate::mode::current::provider_for(
        &state.db,
        app_type,
        crate::mode::current::Purpose::InUse,
    )? {
        Some(id) => id,
        None => return Ok(None),
    };

    let providers = state.db.get_provider_rows(app_type)?;
    let Some(provider) = providers.get(&current_id)? else {
        return Ok(None);
    };

    sync_live_for_provider_respecting_mode(state, app_type, provider, None).map(Some)
}

/// Populate newly encountered DSH profiles with managed providers and enabled MCP servers.
/// The native writer records completion locally so later native deletions remain intentional.
///
/// An unreadable MCP row of another application is ignored. An unreadable DSH provider, or an
/// unreadable MCP row enabled for DSH, defers seeding without writing the receipt: seeding is
/// one-time, so skipping the row would leave it out of the new profile for good, and dropping its
/// id would hide a managed node the profile may already carry. It only fails while some profile
/// is actually waiting, so it can't break every later sync.
pub(crate) fn initialize_dsh_profiles(state: &AppState) -> Result<(), AppError> {
    let provider_rows = state.db.get_provider_rows(&AppType::Dsh)?;
    let server_rows = state.db.get_mcp_server_rows()?;
    let dsh_server_ids = state.db.mcp_server_ids_enabled_for(&AppType::Dsh)?;
    let blocking = provider_rows.unreadable.iter().chain(
        server_rows
            .unreadable
            .iter()
            .filter(|entry| dsh_server_ids.contains(&entry.id)),
    );
    if let Some(entry) = blocking.into_iter().next() {
        if crate::dsh_config::has_uninitialized_profiles()? {
            return Err(AppError::Database(entry.error.clone()));
        }
        return Ok(());
    }

    let providers = provider_rows
        .readable
        .into_iter()
        .filter(|(_, provider)| {
            provider
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed)
                == Some(true)
        })
        .map(|(id, provider)| (id, provider.settings_config))
        .collect();
    let servers = server_rows
        .readable
        .into_iter()
        .filter(|(_, server)| server.apps.dsh)
        .map(|(id, server)| (id, server.server))
        .collect();
    crate::dsh_config::initialize_profiles(&providers, &servers)
}

/// Sync current provider to live configuration
///
/// 使用有效的当前供应商 ID（验证过存在性）。
/// 优先从本地 settings 读取，验证后 fallback 到数据库的 is_current 字段。
/// 这确保了配置导入后无效 ID 会自动 fallback 到数据库。
///
/// For additive mode apps (OpenCode), all providers are synced instead of just the current one.
pub fn sync_current_to_live(state: &AppState) -> Result<(), AppError> {
    let mut failures = Vec::new();
    if let Err(error) = initialize_dsh_profiles(state) {
        failures.push(format!("provider/dsh: {error}"));
    }

    // Sync providers based on mode
    for app_type in AppType::all() {
        if matches!(
            app_type,
            AppType::Pi
                | AppType::Mcode
                | AppType::Kimi
                | AppType::Dsh
                | AppType::Omp
                | AppType::Copilot
        ) {
            continue;
        }
        let result = if app_type.spec().additive {
            // Additive mode: sync ALL providers
            sync_all_providers_to_live(state, &app_type)
        } else {
            // Switch mode: sync only current provider. During proxy takeover,
            // update the restore backup instead of rewriting the taken-over
            // live file.
            sync_current_provider_for_app_respecting_mode(state, &app_type).map(|_| ())
        };

        if let Err(error) = result {
            log::warn!("同步 Provider 到 {app_type:?} 失败: {error}");
            failures.push(format!("provider/{}: {error}", app_type.as_str()));
        }
    }

    // MCP sync is already best-effort per application. Preserve its aggregate
    // error while continuing with Skills.
    if let Err(error) = McpService::sync_all_enabled(state) {
        failures.push(format!("mcp: {error}"));
    }

    // Skill sync
    for app_type in AppType::all() {
        if let Err(e) = crate::services::skill::SkillService::sync_to_app(&state.db, &app_type) {
            log::warn!("同步 Skill 到 {app_type:?} 失败: {e}");
            failures.push(format!("skill/{}: {e}", app_type.as_str()));
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::Message(format!(
            "部分 live 配置同步失败: {}",
            failures.join("; ")
        )))
    }
}

/// Read current live settings for an app type
pub fn read_live_settings(app_type: AppType) -> Result<Value, AppError> {
    match app_type {
        AppType::Codex => {
            let mut result = crate::codex_config::read_codex_live_settings()?;
            // `modelCatalog` is a agent-party private field that lives only in
            // the DB SSOT plus the `agent-party-model-catalog.json` projection
            // file — it is never inlined into `auth.json` or `config.toml`.
            // Reverse-parse the projection so the edit form for the active
            // Codex provider doesn't see an empty mapping table.
            if let Ok(Some(model_catalog)) =
                crate::codex_config::read_codex_model_catalog_simplified_from_live()
            {
                if let Some(obj) = result.as_object_mut() {
                    obj.insert("modelCatalog".to_string(), model_catalog);
                }
            }
            Ok(result)
        }
        AppType::Claude => {
            let path = get_claude_settings_path();
            if !path.exists() {
                return Err(AppError::localized(
                    "claude.live.missing",
                    "Claude Code 配置文件不存在",
                    "Claude settings file is missing",
                ));
            }
            read_json_file(&path)
        }
        AppType::ClaudeDesktop => Err(AppError::localized(
            "claude_desktop.live.read_unsupported",
            "Claude Desktop 3P 配置不支持作为通用 live 配置导入，请使用“从 Claude 导入兼容供应商”。",
            "Claude Desktop 3P configuration cannot be imported as a generic live config. Use 'Import compatible providers from Claude' instead.",
        )),
        AppType::Gemini => {
            use crate::gemini_config::{
                env_to_json, get_gemini_env_path, get_gemini_settings_path, read_gemini_env,
            };

            // Read .env file (environment variables)
            let env_path = get_gemini_env_path();
            if !env_path.exists() {
                return Err(AppError::localized(
                    "gemini.env.missing",
                    "Gemini .env 文件不存在",
                    "Gemini .env file not found",
                ));
            }

            let env_map = read_gemini_env()?;
            let env_json = env_to_json(&env_map);
            let env_obj = env_json.get("env").cloned().unwrap_or_else(|| json!({}));

            // Read settings.json file (MCP config etc.)
            let settings_path = get_gemini_settings_path();
            let config_obj = if settings_path.exists() {
                read_json_file(&settings_path)?
            } else {
                json!({})
            };

            // Return complete structure: { "env": {...}, "config": {...} }
            Ok(json!({
                "env": env_obj,
                "config": config_obj
            }))
        }
        AppType::OpenCode => {
            use crate::opencode_config::{get_opencode_config_path, read_opencode_config_from_path};

            let config_path = get_opencode_config_path()?;
            if !config_path.try_exists().map_err(|e| AppError::io(&config_path, e))? {
                return Err(AppError::localized(
                    "opencode.config.missing",
                    "OpenCode 配置文件不存在",
                    "OpenCode configuration file not found",
                ));
            }

            let config = read_opencode_config_from_path(&config_path)?;
            Ok(config)
        }
        AppType::GrokBuild => crate::grok_config::read_grok_live_settings(),
        AppType::OpenClaw => {
            use crate::openclaw_config::{get_openclaw_config_path, read_openclaw_config};

            let config_path = get_openclaw_config_path();
            if !config_path.exists() {
                return Err(AppError::localized(
                    "openclaw.config.missing",
                    "OpenClaw 配置文件不存在",
                    "OpenClaw configuration file not found",
                ));
            }

            let config = read_openclaw_config()?;
            Ok(config)
        }
        AppType::Hermes => {
            let config_path = crate::hermes_config::get_hermes_config_path();
            if !config_path.exists() {
                return Err(AppError::localized(
                    "hermes.config.missing",
                    "Hermes 配置文件不存在",
                    "Hermes configuration file not found",
                ));
            }
            let yaml_config = crate::hermes_config::read_hermes_config()?;
            let config = crate::hermes_config::yaml_to_json(&yaml_config)?;
            Ok(config)
        }
        AppType::Mcode => Ok(json!(crate::mcode_config::get_providers()?)),
        AppType::Kimi => Ok(json!(crate::kimi_config::get_providers()?)),
        AppType::Dsh => Ok(json!(crate::dsh_config::get_providers()?)),
        AppType::WorkBuddy => Ok(json!(crate::workbuddy_config::get_providers()?)),
        AppType::Pi => Err(AppError::InvalidInput(
            "Pi providers are read from Pi's native models file".to_string(),
        )),
        AppType::Agy => crate::agy_config::read_live_settings(),
        AppType::Omp => Err(AppError::InvalidInput(
            "Oh My Pi providers are read from Oh My Pi's native models file".to_string(),
        )),
        AppType::Copilot => crate::copilot_config::read_live_settings(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_managed_oauth_live_auth_matches_codex_cli_shape() {
        assert_eq!(
            codex_managed_oauth_live_auth(
                "acct-managed",
                "access-token",
                Some("id-token"),
                "refresh-token",
                "2026-01-02T03:04:05.000000000Z",
            ),
            json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": {
                    "id_token": "id-token",
                    "access_token": "access-token",
                    "refresh_token": "refresh-token",
                    "account_id": "acct-managed"
                },
                "last_refresh": "2026-01-02T03:04:05.000000000Z"
            }),
            "managed live auth must carry refresh_token + last_refresh so the Codex CLI can self-refresh"
        );
    }

    #[test]
    fn codex_managed_oauth_live_auth_without_id_token_omits_it() {
        assert_eq!(
            codex_managed_oauth_live_auth(
                "acct-managed",
                "access-token",
                None,
                "refresh-token",
                "2026-01-02T03:04:05.000000000Z",
            ),
            json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": {
                    "access_token": "access-token",
                    "refresh_token": "refresh-token",
                    "account_id": "acct-managed"
                },
                "last_refresh": "2026-01-02T03:04:05.000000000Z"
            }),
            "without a stored id_token the field is omitted rather than written as null"
        );
    }
}
