use crate::{handle_deeplink_url, url_for_log};
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

pub(super) fn register(app: &tauri::App) -> bool {
    // 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
    log::info!("=== Registering deep-link URL handler ===");

    // Linux 和 Windows 调试模式需要显式注册
    #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
    {
        #[cfg(target_os = "linux")]
        {
            // tauri-plugin-deep-link writes to `~/.local/share/applications/agent-party-handler.desktop`.
            // Skip overwriting user customizations unless missing or pointing at a moved/updated AppImage.
            let desktop_file = app
                .path()
                .data_dir()
                .ok()
                .map(|d| d.join("applications/agent-party-handler.desktop"));
            let should_register = match desktop_file {
                None => true,
                Some(ref path) if !path.exists() => true,
                Some(ref path) => {
                    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
                        let appimage_str = appimage.to_string_lossy();
                        std::fs::read_to_string(path)
                            .map(|content| !content.contains(appimage_str.as_ref()))
                            .unwrap_or(true)
                    } else {
                        false
                    }
                }
            };

            if should_register {
                if let Err(e) = app.deep_link().register_all() {
                    log::error!("✗ Failed to register deep link schemes: {}", e);
                } else {
                    log::info!("✓ Deep link schemes registered (Linux)");
                }
            } else {
                log::info!("⊘ Deep link handler already exists, skipping registration");
            }
        }

        #[cfg(all(debug_assertions, windows))]
        {
            if let Err(e) = app.deep_link().register_all() {
                log::error!("✗ Failed to register deep link schemes: {}", e);
            } else {
                log::info!("✓ Deep link schemes registered (Windows debug)");
            }
        }
    }

    // 注册 URL 处理回调（所有平台通用）
    app.deep_link().on_open_url({
        let app_handle = app.handle().clone();
        move |event| {
            log::info!("=== Deep Link Event Received (on_open_url) ===");
            let urls = event.urls();
            log::info!("Received {} URL(s)", urls.len());

            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(&app_handle) {
                    log::error!("退出轻量模式重建窗口失败: {e}");
                }
            }

            for (i, url) in urls.iter().enumerate() {
                let url_str = url.as_str();
                log::debug!("  URL[{i}]: {}", url_for_log(url_str));

                if handle_deeplink_url(&app_handle, url_str, true, "on_open_url") {
                    break; // Process only first agentparty:// URL
                }
            }
        }
    });
    log::info!("✓ Deep-link URL handler registered");

    // 冷启动补取：Windows/Linux 上插件在自身初始化时就解析了启动参数并发出事件，
    // macOS 的 Opened 也可能早于这里，都赶在上面的回调注册之前，只能从 get_current 取。
    // 万一两边都处理了同一条链接也无妨：暂存区只留最新一条，前端处理完就清除。
    let mut startup_deeplink = false;
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            for url in urls {
                if handle_deeplink_url(app.handle(), url.as_str(), true, "get_current") {
                    startup_deeplink = true;
                    break;
                }
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("读取启动时的深链接失败: {e}"),
    }
    startup_deeplink
}
