use super::claude::{claude_action_result, claude_update_outcome};
use super::cli::{failure_detail, run_action, run_cli};
use super::codex::{
    codex_action_result, codex_marketplace_needs_upgrade, codex_plugin_enabled_in_text,
    codex_toggle_epoch, restore_codex_plugin_disabled_if_needed, write_codex_plugin_enabled,
};
use super::{
    agy, codebuddy, copilot, dsh, gemini, grok, hermes, ok_outcome, omp, openclaw, opencode, pi,
    split_id, unsupported, validate_app_plugin_id, validate_install_plugin_id, PluginActionOutcome,
    PluginApp, NETWORK_TIMEOUT, TOGGLE_TIMEOUT,
};
use crate::database::Database;

/// 安装。Grok Build 和 OpenClaw 的 CLI 要求显式确认信任（`--trust` / `--accept-capabilities`）
/// 才肯装：前端对这两个应用先弹确认框，用户确认后才会调到这里。
pub fn install_plugin(app: PluginApp, id: &str) -> Result<PluginActionOutcome, String> {
    validate_install_plugin_id(app, id)?;
    match app {
        // 不传 -y：市场声明了安装命令的插件要用户在终端里亲自确认，Agent Party 不代为同意。
        // CLI 的 stdin 是 null，这种插件会立刻失败（`NEEDS_TERMINAL_CONFIRM`），不会等到超时。
        PluginApp::Claude => run_cli(
            app,
            &["plugin", "install", id, "--scope", "user", "--json"],
            NETWORK_TIMEOUT,
        )
        .and_then(|out| claude_action_result(&out))
        .map(|v| ok_outcome(&v)),
        // Codex 和 MiniMax Code 都是 `plugin add <name@marketplace> --json`
        PluginApp::Codex | PluginApp::Mcode => {
            run_cli(app, &["plugin", "add", id, "--json"], NETWORK_TIMEOUT)
                .and_then(|out| codex_action_result(&out))
                .map(|v| ok_outcome(&v))
        }
        PluginApp::Grok => run_action(app, &["plugin", "install", id, "--trust"], NETWORK_TIMEOUT),
        PluginApp::Openclaw => {
            let spec = openclaw::install_spec(id);
            run_action(
                app,
                &["plugins", "install", &spec, "--accept-capabilities"],
                NETWORK_TIMEOUT,
            )
        }
        // 包能执行代码：前端先弹确认框
        PluginApp::Pi => {
            if !pi::can_pass_to_cli(id) {
                return Err(pi::terminal_hint("install", id));
            }
            run_action(app, &["install", id], NETWORK_TIMEOUT)
        }
        PluginApp::Agy => agy::install_plugin(id),
        PluginApp::Copilot | PluginApp::CodeBuddy => {
            run_action(app, &["plugin", "install", id], NETWORK_TIMEOUT)
        }
        PluginApp::Omp => omp::install_plugin(id),
        PluginApp::Gemini => gemini::install_plugin(id),
        PluginApp::Hermes => hermes::install_plugin(id),
        PluginApp::Opencode => opencode::install_plugin(id),
        PluginApp::Dsh => dsh::install_plugin(id),
    }
}

pub fn uninstall_plugin(
    db: &Database,
    app: PluginApp,
    id: &str,
) -> Result<PluginActionOutcome, String> {
    validate_app_plugin_id(app, id)?;
    match app {
        PluginApp::Claude => run_cli(
            app,
            &[
                "plugin",
                "uninstall",
                id,
                "--scope",
                "user",
                "--keep-data",
                "--json",
            ],
            TOGGLE_TIMEOUT,
        )
        .and_then(|out| claude_action_result(&out))
        .map(|v| ok_outcome(&v)),
        PluginApp::Codex | PluginApp::Mcode => {
            run_cli(app, &["plugin", "remove", id, "--json"], TOGGLE_TIMEOUT)
                .and_then(|out| codex_action_result(&out))
                .map(|v| ok_outcome(&v))
        }
        // 不加 `--confirm` / `--force` 时 CLI 会在终端里等确认；前端已经弹过确认框
        PluginApp::Grok => run_action(
            app,
            &["plugin", "uninstall", id, "--confirm"],
            TOGGLE_TIMEOUT,
        ),
        PluginApp::Openclaw => run_action(
            app,
            &["plugins", "uninstall", id, "--force"],
            TOGGLE_TIMEOUT,
        ),
        // npm / git 来源要删安装目录（npm uninstall 可能要联网）
        PluginApp::Pi if pi::can_pass_to_cli(id) => {
            run_action(app, &["remove", id], NETWORK_TIMEOUT)
        }
        PluginApp::Pi if pi::is_local_source(id) => {
            pi::remove_local_entry(db, id).map(|changed| PluginActionOutcome {
                changed,
                ..Default::default()
            })
        }
        PluginApp::Pi => Err(pi::terminal_hint("remove", id)),
        PluginApp::Agy => agy::uninstall_plugin(id),
        PluginApp::Copilot | PluginApp::CodeBuddy => {
            run_action(app, &["plugin", "uninstall", id], TOGGLE_TIMEOUT)
        }
        PluginApp::Omp => omp::uninstall_plugin(id),
        PluginApp::Gemini => gemini::uninstall_plugin(id),
        PluginApp::Hermes => hermes::uninstall_plugin(id),
        PluginApp::Opencode => opencode::uninstall_plugin(id),
        PluginApp::Dsh => dsh::uninstall_plugin(id),
    }
}

pub fn set_plugin_enabled(
    db: &Database,
    app: PluginApp,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    validate_app_plugin_id(app, id)?;
    let verb = if enabled { "enable" } else { "disable" };
    match app {
        PluginApp::Claude => run_cli(
            app,
            &["plugin", verb, id, "--scope", "user", "--json"],
            TOGGLE_TIMEOUT,
        )
        .and_then(|out| claude_action_result(&out))
        .map(|v| ok_outcome(&v)),
        PluginApp::Codex => {
            write_codex_plugin_enabled(db, id, enabled).map(|changed| PluginActionOutcome {
                changed,
                ..Default::default()
            })
        }
        PluginApp::Mcode => run_cli(app, &["plugin", verb, id, "--json"], TOGGLE_TIMEOUT)
            .and_then(|out| codex_action_result(&out))
            .map(|v| ok_outcome(&v)),
        PluginApp::Grok => run_action(app, &["plugin", verb, id], TOGGLE_TIMEOUT),
        // 不代传 `--accept-capabilities`：要权限确认的插件，CLI 会报错让用户去终端里确认
        PluginApp::Openclaw => run_action(app, &["plugins", verb, id], TOGGLE_TIMEOUT),
        // Pi 没有包级开关命令，改 settings.json 里的资源过滤
        PluginApp::Pi => pi::set_enabled(db, id, enabled).map(|changed| PluginActionOutcome {
            changed,
            ..Default::default()
        }),
        PluginApp::Agy | PluginApp::Copilot | PluginApp::CodeBuddy => {
            run_action(app, &["plugin", verb, id], TOGGLE_TIMEOUT)
        }
        PluginApp::Omp => omp::set_plugin_enabled(id, enabled),
        PluginApp::Gemini => gemini::set_plugin_enabled(id, enabled),
        PluginApp::Hermes => hermes::set_plugin_enabled(id, enabled),
        PluginApp::Opencode => opencode::set_plugin_enabled(id, enabled),
        PluginApp::Dsh => dsh::set_plugin_enabled(id, enabled),
    }
}

/// 更新到市场里的最新版。Claude Code、Grok Build、OpenClaw、Pi 有这个命令；Codex 先刷新市场再
/// 重新安装；MiniMax Code 的 CLI 没有更新命令。
pub fn update_plugin(
    db: &Database,
    app: PluginApp,
    id: &str,
) -> Result<PluginActionOutcome, String> {
    validate_app_plugin_id(app, id)?;
    match app {
        PluginApp::Claude => {
            let out = run_cli(
                app,
                &["plugin", "update", id, "--scope", "user", "--json"],
                NETWORK_TIMEOUT,
            )?;
            claude_action_result(&out).map(|v| claude_update_outcome(&v))
        }
        PluginApp::Codex => {
            let (_, market) = split_id(id);
            let mut epoch_before = codex_toggle_epoch(id);
            let mut config =
                crate::codex_config::read_codex_config_text().map_err(|e| e.to_string())?;
            // upgrade 只适用于配置的 Git 市场；本地和内置/托管市场直接交给 add。
            if codex_marketplace_needs_upgrade(&config, &market)? {
                let out = run_cli(
                    app,
                    &["plugin", "marketplace", "upgrade", &market, "--json"],
                    NETWORK_TIMEOUT,
                )?;
                codex_action_result(&out)?;
                // 市场升级期间开关可能改过，以 `plugin add` 前的最新状态为准。
                epoch_before = codex_toggle_epoch(id);
                config =
                    crate::codex_config::read_codex_config_text().map_err(|e| e.to_string())?;
            }
            // `plugin add` 会把开关写回 enabled = true；停用过且期间没被重新启用的，装完再停用回去。
            let was_disabled = codex_plugin_enabled_in_text(&config, id) == Some(false);
            let outcome = run_cli(app, &["plugin", "add", id, "--json"], NETWORK_TIMEOUT)
                .and_then(|out| codex_action_result(&out))
                .map(|v| ok_outcome(&v))?;
            restore_codex_plugin_disabled_if_needed(db, id, was_disabled, epoch_before)?;
            Ok(outcome)
        }
        PluginApp::Grok => {
            let out = run_cli(app, &["plugin", "update", id], NETWORK_TIMEOUT)?;
            if !out.success {
                return Err(failure_detail(&out));
            }
            Ok(PluginActionOutcome {
                changed: grok::update_changed(&out.stdout),
                ..Default::default()
            })
        }
        PluginApp::Openclaw => {
            let out = run_cli(app, &["plugins", "update", id], NETWORK_TIMEOUT)?;
            if !out.success {
                return Err(failure_detail(&out));
            }
            Ok(PluginActionOutcome {
                changed: openclaw::update_changed(&out.stdout),
                ..Default::default()
            })
        }
        // 本地来源直接加载目录，没有可更新的
        PluginApp::Pi if pi::is_local_source(id) => Ok(PluginActionOutcome {
            changed: false,
            ..Default::default()
        }),
        PluginApp::Pi => {
            if !pi::can_pass_to_cli(id) {
                return Err(pi::terminal_hint("update", id));
            }
            let out = run_cli(app, &["update", id], NETWORK_TIMEOUT)?;
            if !out.success {
                return Err(failure_detail(&out));
            }
            Ok(PluginActionOutcome {
                changed: pi::update_changed(&out.stdout),
                ..Default::default()
            })
        }
        PluginApp::Agy => agy::update_plugin(id),
        PluginApp::Copilot => copilot::update_plugin(id),
        PluginApp::CodeBuddy => codebuddy::update_plugin(id),
        PluginApp::Omp => omp::update_plugin(id),
        PluginApp::Gemini => gemini::update_plugin(id),
        PluginApp::Hermes => hermes::update_plugin(id),
        PluginApp::Opencode => opencode::update_plugin(id),
        PluginApp::Dsh => dsh::update_plugin(id),
        PluginApp::Mcode => Err(unsupported(app, "plugin update")),
    }
}
