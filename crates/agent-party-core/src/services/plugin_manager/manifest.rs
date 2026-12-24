use super::{author_field, clean_http_url, str_field, tags_field, PluginApp};
use serde_json::Value;
use std::path::{Path, PathBuf};

// ───────────────────────────── 插件清单（plugin.json） ─────────────────────────────

/// 从 WSL UNC 路径取出发行版根（`\\wsl$\Ubuntu` 或 `\\wsl.localhost\Ubuntu`）。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn wsl_unc_root(dir: &Path) -> Option<PathBuf> {
    let text = dir.to_string_lossy();
    let normalized = text.replace('/', "\\");
    let rest = if normalized
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        &normalized[8..]
    } else {
        normalized.strip_prefix(r"\\")?
    };
    let mut parts = rest.split('\\');
    let host = parts.next()?;
    if !(host.eq_ignore_ascii_case("wsl$") || host.eq_ignore_ascii_case("wsl.localhost")) {
        return None;
    }
    let distro = parts.next()?;
    if distro.is_empty() || distro.starts_with('-') || distro == "." || distro == ".." {
        return None;
    }
    Some(PathBuf::from(format!(r"\\{host}\{distro}")))
}

/// 当前应用在 WSL 里跑时返回对应发行版的 Windows UNC 根；本机或非 Windows 返回 `None`。
pub(super) fn wsl_root_for_app(app: PluginApp) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let override_dir = crate::settings::get_override_dir(&app.app_type())?;
        wsl_unc_root(&override_dir)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        None
    }
}

/// 把 CLI 返回的目录路径转成本机文件 API 可直接读的路径。
///
/// Windows 调 WSL 里的 CLI 时，输出里的安装目录是 Linux 路径（`/home/me/…`），
/// 直接交给 `std::fs` 会失败；拼到对应发行版的 UNC 根（`\\wsl.localhost\<distro>`）下即可读到清单。
pub(super) fn resolve_cli_path(raw: &str, wsl_root: Option<&Path>) -> Option<PathBuf> {
    let Some(root) = wsl_root else {
        return Some(PathBuf::from(raw));
    };
    if !raw.starts_with('/') || raw.starts_with("//") {
        return Some(PathBuf::from(raw));
    }
    let mut segments: Vec<&str> = Vec::new();
    for part in raw.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            // 含 Windows 盘符冒号或反斜杠的段不能直接 push 到 PathBuf，避免跳出 UNC 根
            other if other.contains('\\') || other.contains(':') => return None,
            other => segments.push(other),
        }
    }
    let mut path = root.to_path_buf();
    for segment in segments {
        path.push(segment);
    }
    Some(path)
}

#[derive(Default)]
pub(super) struct ManifestInfo {
    pub(super) display_name: Option<String>,
    pub(super) description: Option<String>,
    pub(super) category: Option<String>,
    pub(super) author: Option<String>,
    pub(super) homepage: Option<String>,
    pub(super) repository_url: Option<String>,
    pub(super) license: Option<String>,
    pub(super) tags: Vec<String>,
}

/// 依次找 `<dir>/<manifest_dir>/plugin.json`（空串表示插件根目录），用第一个读得到的。
pub(super) fn read_manifest_any(dir: &Path, manifest_dirs: &[&str]) -> ManifestInfo {
    manifest_dirs
        .iter()
        .find_map(|manifest_dir| read_manifest_file(&dir.join(manifest_dir).join("plugin.json")))
        .unwrap_or_default()
}

pub(super) fn read_manifest(dir: &Path, manifest_dir: &str) -> ManifestInfo {
    read_manifest_file(&dir.join(manifest_dir).join("plugin.json")).unwrap_or_default()
}

pub(super) fn read_manifest_file(path: &Path) -> Option<ManifestInfo> {
    let text = std::fs::read_to_string(path).ok()?;
    let value = serde_json::from_str::<Value>(&text).ok()?;
    let interface = value.get("interface").cloned().unwrap_or(Value::Null);
    let repository_url = value
        .get("repository")
        .and_then(|r| r.as_str().or_else(|| r.get("url").and_then(Value::as_str)))
        .and_then(clean_http_url);
    let tags = {
        let kw = tags_field(&value, "keywords", &[]);
        if !kw.is_empty() {
            kw
        } else {
            tags_field(&value, "tags", &[])
        }
    };
    Some(ManifestInfo {
        display_name: str_field(&interface, "displayName"),
        description: str_field(&interface, "shortDescription")
            .or_else(|| str_field(&value, "description")),
        category: str_field(&interface, "category").or_else(|| str_field(&value, "category")),
        author: author_field(&value, "author").or_else(|| author_field(&interface, "author")),
        homepage: str_field(&value, "homepage").and_then(|u| clean_http_url(&u)),
        repository_url,
        license: str_field(&value, "license"),
        tags,
    })
}
