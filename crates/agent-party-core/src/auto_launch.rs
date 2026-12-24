use crate::error::AppError;
use auto_launch::{AutoLaunch, AutoLaunchBuilder};

/// 获取 macOS 上的 .app bundle 路径
/// 将 `/path/to/Agent Party.app/Contents/MacOS/Agent Party` 转换为 `/path/to/Agent Party.app`
#[cfg(target_os = "macos")]
fn get_macos_app_bundle_path(exe_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let path_str = exe_path.to_string_lossy();
    // 查找 .app/Contents/MacOS/ 模式
    if let Some(app_pos) = path_str.find(".app/Contents/MacOS/") {
        let app_bundle_end = app_pos + 4; // ".app" 的结束位置
        Some(std::path::PathBuf::from(&path_str[..app_bundle_end]))
    } else {
        None
    }
}

/// 初始化 AutoLaunch 实例
fn get_auto_launch() -> Result<AutoLaunch, AppError> {
    let app_name = "Agent Party";
    let exe_path =
        std::env::current_exe().map_err(|e| AppError::Message(format!("无法获取应用路径: {e}")))?;

    // macOS 需要使用 .app bundle 路径，否则 AppleScript login item 会打开终端
    #[cfg(target_os = "macos")]
    let app_path = get_macos_app_bundle_path(&exe_path).unwrap_or(exe_path);

    // Linux AppImage 运行时 `current_exe()` 指向临时挂载点 `/tmp/.mount_...`，重启后会失效；
    // 优先使用外部持久化路径 `$APPIMAGE`。
    #[cfg(target_os = "linux")]
    let app_path = std::env::var_os("APPIMAGE")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or(exe_path);

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let app_path = exe_path;

    // 使用 AutoLaunchBuilder 消除平台差异
    // macOS: 使用 AppleScript 方式（默认），需要 .app bundle 路径
    // Windows/Linux: 使用注册表/XDG autostart
    let auto_launch = AutoLaunchBuilder::new()
        .set_app_name(app_name)
        .set_app_path(&app_path.to_string_lossy())
        .build()
        .map_err(|e| AppError::Message(format!("创建 AutoLaunch 失败: {e}")))?;

    Ok(auto_launch)
}

/// 启用开机自启
pub fn enable_auto_launch() -> Result<(), AppError> {
    #[cfg(target_os = "linux")]
    ensure_linux_autostart_dir()?;

    let auto_launch = get_auto_launch()?;
    auto_launch
        .enable()
        .map_err(|e| AppError::Message(format!("启用开机自启失败: {e}")))?;

    #[cfg(target_os = "linux")]
    quote_linux_desktop_exec_if_needed("Agent Party");

    log::info!("已启用开机自启");
    Ok(())
}

#[cfg(target_os = "linux")]
fn linux_autostart_dir() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|dir| dir.join("autostart"))
}

#[cfg(target_os = "linux")]
fn ensure_linux_autostart_dir() -> Result<(), AppError> {
    if let Some(dir) = linux_autostart_dir() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::Message(format!("创建 autostart 目录失败: {e}")))?;
    }
    Ok(())
}

/// `auto-launch 0.5.0` 生成的 Linux `.desktop` 文件直接拼接 `Exec=<path>` 而不加引号；
/// 若 AppImage 放在含空格的路径中，freedesktop 解析器会截断命令。此处按需补齐引号。
#[cfg(target_os = "linux")]
fn quote_linux_desktop_exec_if_needed(app_name: &str) {
    let Some(dir) = linux_autostart_dir() else {
        return;
    };
    let desktop_file = dir.join(format!("{app_name}.desktop"));
    let Ok(content) = std::fs::read_to_string(&desktop_file) else {
        return;
    };
    let mut changed = false;
    let updated: Vec<String> = content
        .lines()
        .map(|line| {
            if let Some(raw_exec) = line.strip_prefix("Exec=") {
                let trimmed = raw_exec.trim();
                if !trimmed.starts_with('"') && trimmed.contains(char::is_whitespace) {
                    let escaped = trimmed.replace('\\', "\\\\").replace('"', "\\\"");
                    changed = true;
                    return format!("Exec=\"{escaped}\"");
                }
            }
            line.to_string()
        })
        .collect();
    if changed {
        let mut out = updated.join("\n");
        if content.ends_with('\n') {
            out.push('\n');
        }
        let _ = std::fs::write(&desktop_file, out);
    }
}

/// 禁用开机自启
pub fn disable_auto_launch() -> Result<(), AppError> {
    let auto_launch = get_auto_launch()?;
    auto_launch
        .disable()
        .map_err(|e| AppError::Message(format!("禁用开机自启失败: {e}")))?;
    log::info!("已禁用开机自启");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_valid() {
        let exe_path =
            std::path::Path::new("/Applications/Agent Party.app/Contents/MacOS/Agent Party");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(
            result,
            Some(std::path::PathBuf::from("/Applications/Agent Party.app"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_with_spaces() {
        let exe_path =
            std::path::Path::new("/Users/test/My Apps/Agent Party.app/Contents/MacOS/Agent Party");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(
            result,
            Some(std::path::PathBuf::from(
                "/Users/test/My Apps/Agent Party.app"
            ))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_not_in_bundle() {
        let exe_path = std::path::Path::new("/usr/local/bin/agent-party");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(result, None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_dev_build() {
        // 开发环境下的路径通常不在 .app bundle 内
        let exe_path = std::path::Path::new("/Users/dev/project/target/debug/agent-party");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(result, None);
    }
}
