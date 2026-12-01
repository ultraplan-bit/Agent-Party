//! 从各应用的 live 配置（客户端原生配置文件）导入为供应商。
//!
//! 首次启动/手动导入时使用：只导入「默认」配置，已有供应商时跳过；启动路径比手动
//! 导入更严格，避免每次启动都重建 `default`。

use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file};
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;

use super::normalize_claude_models_in_value;

/// Import default configuration from live files
///
/// Returns `Ok(true)` if a provider was actually imported,
/// `Ok(false)` if skipped (providers already exist for this app).
pub fn import_default_config(state: &AppState, app_type: AppType) -> Result<bool, AppError> {
    // Additive mode apps (OpenCode, OpenClaw) should use their dedicated
    // import_xxx_providers_from_live functions, not this generic default config import.
    // Copilot 例外：自带模型卡是累加式，官方登录卡仍从 settings.json 导入。
    if !imports_default_config(&app_type) {
        return Ok(false);
    }

    // 允许 "只有官方 seed 预设" 的情况下继续导入 live：
    // - 启动编排顺序是先 import 后 seed，新用户启动时 providers 为空，导入照常
    // - 老用户已有非 seed provider，跳过导入（正确）
    // - 用户手动点 ProviderEmptyState 的导入按钮时，与官方 seed 共存而不被阻塞
    if state.db.has_non_official_seed_provider(&app_type)? {
        return Ok(false);
    }

    // 拒绝把"代理模式下的 Live"导入为供应商：代理模式下 Live 里只有
    // PROXY_MANAGED 占位符和本地代理地址，不是用户的真实配置。一旦导入，
    // 它会成为直连指针（SSOT），退出代理时会把占位符当真实配置写回 Live。
    // 典型触发场景：代理模式下切换 app_config_dir 并重启，新数据库首启导入。
    if state.proxy_service.live_has_proxy_placeholder(&app_type) {
        return Err(AppError::localized(
            "provider.import.live_taken_over",
            "Live 配置当前处于代理接管状态（包含占位符），不能导入为供应商。请先关闭代理接管或恢复 Live 配置后重试。",
            "The live config is currently taken over by the proxy (contains placeholders) and cannot be imported as a provider. Disable proxy takeover or restore the live config first.",
        ));
    }

    let settings_config = match app_type {
        AppType::Codex => crate::codex_config::read_codex_live_settings()?,
        AppType::GrokBuild => {
            let mut settings = crate::grok_config::read_grok_live_settings()?;
            let config = settings
                .get("config")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // 官方登录态（无自定义模型表）在这里必须报错：本函数也被启动
            // 自动导入调用，而全项目惯例是"启动自动导入只产出 default，
            // 从不产出官方条目"——否则删掉的官方条目每次重启都会复活。
            // 官方态的成功导入（补官方条目并激活）只挂在手动导入的命令层
            // （`import_default_config_internal`）。
            crate::grok_config::validate_config_toml(config)?;
            crate::grok_config::strip_grok_mcp_servers_from_settings(&mut settings)?;
            settings
        }
        AppType::Claude => {
            let settings_path = get_claude_settings_path();
            if !settings_path.exists() {
                return Err(AppError::localized(
                    "claude.live.missing",
                    "Claude Code 配置文件不存在",
                    "Claude settings file is missing",
                ));
            }
            let mut v = read_json_file::<Value>(&settings_path)?;
            let _ = normalize_claude_models_in_value(&mut v);
            v
        }
        AppType::ClaudeDesktop => {
            return Err(AppError::localized(
                "claude_desktop.import_unsupported",
                "Claude Desktop 3P 配置不能通过通用导入读取，请使用“从 Claude 导入兼容供应商”。",
                "Claude Desktop 3P config cannot be imported through the generic import flow. Use 'Import compatible providers from Claude' instead.",
            ));
        }
        AppType::Gemini => {
            use crate::gemini_config::{
                env_to_json, get_gemini_env_path, get_gemini_settings_path, read_gemini_env,
            };

            // Read .env file (environment variables)
            let env_path = get_gemini_env_path();
            if !env_path.exists() {
                return Err(AppError::localized(
                    "gemini.live.missing",
                    "Gemini 配置文件不存在",
                    "Gemini configuration file is missing",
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
            json!({
                "env": env_obj,
                "config": config_obj
            })
        }
        AppType::Agy => {
            let live = crate::agy_config::read_live_settings()?;
            // agy 首次启动就会写出空的 settings.json；没有 Key、端点、模型的配置
            // 不是用户的供应商，不导入。
            if !crate::agy_config::has_managed_content(&live) {
                return Ok(false);
            }
            live
        }
        AppType::Copilot => {
            // 刚装好、还没在 Copilot 里选过模型时没有 settings.json：同样没什么可导入，不报错。
            if !crate::copilot_config::settings_path().exists() {
                return Ok(false);
            }
            let live = crate::copilot_config::read_live_settings()?;
            // Copilot 首次启动写出的 settings.json 没有模型，不是用户的供应商，不导入。
            if !crate::copilot_config::has_managed_content(&live) {
                return Ok(false);
            }
            live
        }
        // OpenCode, OpenClaw and Hermes use additive mode and are handled by early return above
        // (Copilot is additive too, but its official login card is imported above).
        AppType::OpenCode
        | AppType::OpenClaw
        | AppType::Hermes
        | AppType::Pi
        | AppType::Mcode
        | AppType::Kimi
        | AppType::Dsh
        | AppType::Omp
        | AppType::WorkBuddy => {
            unreachable!("additive mode apps are handled by early return")
        }
    };

    let mut provider = Provider::with_id(
        "default".to_string(),
        "default".to_string(),
        settings_config,
        None,
    );
    provider.category = Some(
        if matches!(app_type, AppType::Codex) {
            let config_text = provider
                .settings_config
                .get("config")
                .and_then(Value::as_str);
            let has_provider_key = crate::codex_config::extract_codex_api_key(
                provider.settings_config.get("auth"),
                config_text,
            )
            .is_some();
            let has_login_material = provider
                .settings_config
                .get("auth")
                .is_some_and(crate::codex_config::codex_auth_has_login_material);

            if has_login_material && !has_provider_key {
                "official"
            } else {
                "custom"
            }
        } else if matches!(app_type, AppType::Agy | AppType::Copilot) {
            // Key 只在进程环境里，从不落盘：从 live 导入的一定是客户端自己的登录。
            "official"
        } else {
            "custom"
        }
        .to_string(),
    );

    if matches!(app_type, AppType::Copilot) {
        // 导入的是 Copilot 自己的登录：和预设里的官方卡用同一套名称和图标。
        provider.name = "GitHub Copilot".to_string();
        provider.icon = Some("githubcopilot".to_string());
        provider.website_url = Some("https://github.com/features/copilot/cli".to_string());
    }

    state.db.save_provider(&app_type, &provider)?;
    // Copilot 是累加式，没有直连指针：「默认」看 Copilot 自己的 settings.json。
    if !app_type.spec().additive {
        state.db.set_current_provider(&app_type, &provider.id)?;
        crate::settings::set_current_provider(&app_type, Some(provider.id.as_str()))?;
    }

    // 初次导入已有配置时随手补出官方入口，对齐其它应用"首启动 = 导入 default
    // + 播种官方条目"的观感。grokbuild 种子晚于 `official_providers_seeded`
    // flag 引入，存量库的主播种不会再跑，只能挂在导入动作上补。
    // 只在导入成功时执行；live 完全不可导入（文件缺失/语法错误/残缺配置）
    // 不会到达这里。失败只 warn。
    if matches!(app_type, AppType::GrokBuild) {
        if let Err(e) = state.db.ensure_official_seed_by_id(
            crate::database::GROKBUILD_OFFICIAL_PROVIDER_ID,
            AppType::GrokBuild,
        ) {
            log::warn!("Failed to ensure grokbuild-official seed after import: {e}");
        }
    }

    Ok(true) // 真正导入了
}

/// 这个应用是否从 live 导入 `default` 供应商：切换式应用都导入；累加式应用里只有 Copilot
/// （它的官方登录卡是启动式，从 settings.json 的模型导入，自带模型卡才是累加式）。
pub(crate) fn imports_default_config(app_type: &AppType) -> bool {
    !app_type.spec().additive || matches!(app_type, AppType::Copilot)
}

/// Decide whether startup should auto-import the current live config as `default`.
///
/// This is intentionally stricter than the manual import path:
/// if the app already has any provider row at all (including official seeds),
/// startup must skip auto-import to avoid recreating `default` on each launch.
pub fn should_import_default_config_on_startup(
    state: &AppState,
    app_type: &AppType,
) -> Result<bool, AppError> {
    if !imports_default_config(app_type) {
        return Ok(false);
    }

    Ok(!state.db.has_any_provider_for_app(app_type)?)
}
