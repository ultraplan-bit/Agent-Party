//! Local CPA dynamic plugin installation into `~/.agent-party/cpa/plugins/`.
//!
//! Accepts either a platform-native dynamic library (`.dll` on Windows, `.dylib` on macOS,
//! `.so` on Linux) or a `.zip` / `.tar.gz` / `.tgz` archive containing one, validates the
//! plugin filename against CLIProxyAPI's discovery rules, writes it atomically into
//! `plugins_dir`, enables `plugins.configs.<id>.enabled = true` via CPA v8 Management API
//! (preserving existing plugin config keys), and reports whether a CPA restart is needed.

use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::{private_dir, runtime::CpaManagementClient};

const MAX_PLUGIN_FILE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPluginInstallResult {
    pub id: String,
    pub version: Option<String>,
    pub file_name: String,
    pub path: String,
    pub registered: bool,
    pub restart_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExtractedPluginBinary {
    id: String,
    version: Option<String>,
    file_name: String,
    bytes: Vec<u8>,
}

pub fn platform_plugin_extension() -> &'static str {
    if cfg!(target_os = "windows") {
        ".dll"
    } else if cfg!(target_os = "macos") {
        ".dylib"
    } else {
        ".so"
    }
}

fn is_valid_plugin_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 128 {
        return false;
    }
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_valid_plugin_version(version: &str) -> bool {
    if version.is_empty() || version.starts_with('v') {
        return false;
    }
    let mut chars = version.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_digit() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
}

/// Parse `<id>.<ext>` or `<id>-v<version>.<ext>` according to CLIProxyAPI's
/// `pluginhost/platform.go` discovery rules.
pub fn parse_plugin_filename(
    raw_name: &str,
    required_ext: &str,
) -> Result<(String, Option<String>, String), String> {
    let base = Path::new(raw_name)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .unwrap_or("");
    if base.is_empty() || base != raw_name.trim() && raw_name.contains("..") {
        return Err("Invalid plugin filename".into());
    }
    let lower = base.to_ascii_lowercase();
    let ext_lower = required_ext.to_ascii_lowercase();
    if !lower.ends_with(&ext_lower) || base.len() <= required_ext.len() {
        return Err(format!(
            "Plugin binary must have the {required_ext} extension for this platform"
        ));
    }
    let stem = &base[..base.len() - required_ext.len()];
    let mut id = stem;
    let mut version: Option<String> = None;
    if let Some(pos) = stem.rfind("-v") {
        if pos > 0 {
            let candidate_id = &stem[..pos];
            let candidate_version = &stem[pos + 2..];
            if is_valid_plugin_id(candidate_id) && is_valid_plugin_version(candidate_version) {
                id = candidate_id;
                version = Some(candidate_version.to_string());
            }
        }
    }
    if !is_valid_plugin_id(id) {
        return Err(format!(
            "Invalid CPA plugin identifier derived from filename: {base}"
        ));
    }
    Ok((id.to_string(), version, base.to_string()))
}

fn read_plugin_binary_from_path(
    file_path: &Path,
    required_ext: &str,
) -> Result<ExtractedPluginBinary, String> {
    let meta = fs::metadata(file_path)
        .map_err(|e| format!("Cannot read plugin file {}: {e}", file_path.display()))?;
    if !meta.is_file() {
        return Err("Selected plugin path is not a regular file".into());
    }
    if meta.len() == 0 {
        return Err("Selected plugin file is empty".into());
    }
    if meta.len() > MAX_PLUGIN_FILE_BYTES {
        return Err("Selected plugin file exceeds the 128 MiB limit".into());
    }

    let name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid plugin filename".to_string())?;
    let lower = name.to_ascii_lowercase();

    if lower.ends_with(&required_ext.to_ascii_lowercase()) {
        let (id, version, file_name) = parse_plugin_filename(name, required_ext)?;
        let bytes =
            fs::read(file_path).map_err(|e| format!("Failed to read plugin binary: {e}"))?;
        return Ok(ExtractedPluginBinary {
            id,
            version,
            file_name,
            bytes,
        });
    }

    if lower.ends_with(".zip") {
        let raw =
            fs::read(file_path).map_err(|e| format!("Failed to read plugin ZIP archive: {e}"))?;
        return extract_plugin_from_zip(&raw, required_ext);
    }

    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let raw = fs::read(file_path)
            .map_err(|e| format!("Failed to read plugin tar.gz archive: {e}"))?;
        return extract_plugin_from_targz(&raw, required_ext);
    }

    Err(format!(
        "Unsupported plugin package format. Expected a {required_ext} library, .zip, or .tar.gz archive"
    ))
}

fn extract_plugin_from_zip(
    archive_bytes: &[u8],
    required_ext: &str,
) -> Result<ExtractedPluginBinary, String> {
    let cursor = Cursor::new(archive_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid plugin ZIP archive: {e}"))?;
    let ext_lower = required_ext.to_ascii_lowercase();

    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|e| format!("Failed to inspect ZIP entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry.name().to_string();
        if entry_name.contains("..") {
            return Err("Plugin archive contains an unsafe path".into());
        }
        let base = Path::new(&entry_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if !base.to_ascii_lowercase().ends_with(&ext_lower) {
            continue;
        }
        if entry.size() == 0 || entry.size() > MAX_PLUGIN_FILE_BYTES {
            return Err("Plugin binary inside archive has an invalid size".into());
        }
        let (id, version, file_name) = parse_plugin_filename(base, required_ext)?;
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry
            .take(MAX_PLUGIN_FILE_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed to extract plugin binary from ZIP: {e}"))?;
        if buf.len() as u64 > MAX_PLUGIN_FILE_BYTES {
            return Err("Plugin binary inside archive exceeds the 128 MiB limit".into());
        }
        return Ok(ExtractedPluginBinary {
            id,
            version,
            file_name,
            bytes: buf,
        });
    }

    Err(format!(
        "No matching {required_ext} plugin binary found inside ZIP archive"
    ))
}

fn parse_tar_octal(field: &[u8]) -> Result<u64, String> {
    let trimmed = field
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .collect::<Vec<u8>>();
    let text = std::str::from_utf8(&trimmed)
        .map_err(|_| "Invalid tar header field".to_string())?
        .trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).map_err(|_| "Invalid tar header size".to_string())
}

fn extract_plugin_from_targz(
    archive_bytes: &[u8],
    required_ext: &str,
) -> Result<ExtractedPluginBinary, String> {
    let decoder = GzDecoder::new(Cursor::new(archive_bytes));
    let mut tar_data = Vec::new();
    decoder
        .take(MAX_PLUGIN_FILE_BYTES + 1024 * 1024)
        .read_to_end(&mut tar_data)
        .map_err(|e| format!("Failed to decompress plugin tar.gz archive: {e}"))?;

    let ext_lower = required_ext.to_ascii_lowercase();
    let mut offset = 0usize;
    while offset + 512 <= tar_data.len() {
        let header = &tar_data[offset..offset + 512];
        offset += 512;
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name_part = std::str::from_utf8(&header[..name_end])
            .unwrap_or("")
            .trim();
        let prefix_end = header[345..500].iter().position(|&b| b == 0).unwrap_or(155);
        let prefix_part = std::str::from_utf8(&header[345..345 + prefix_end])
            .unwrap_or("")
            .trim();
        let raw_name = if prefix_part.is_empty() {
            name_part.to_string()
        } else {
            format!("{prefix_part}/{name_part}")
        };
        let size = parse_tar_octal(&header[124..136])? as usize;
        let typeflag = header[156];
        let padded = (size + 511) & !511;
        if offset + size > tar_data.len() {
            return Err("Truncated plugin tar.gz archive".into());
        }
        let content = &tar_data[offset..offset + size];
        offset = offset.saturating_add(padded);

        if typeflag != 0 && typeflag != b'0' {
            continue;
        }
        if raw_name.contains("..") {
            return Err("Plugin archive contains an unsafe path".into());
        }
        let base = Path::new(&raw_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if !base.to_ascii_lowercase().ends_with(&ext_lower) {
            continue;
        }
        if size == 0 || size as u64 > MAX_PLUGIN_FILE_BYTES {
            return Err("Plugin binary inside archive has an invalid size".into());
        }
        let (id, version, file_name) = parse_plugin_filename(base, required_ext)?;
        return Ok(ExtractedPluginBinary {
            id,
            version,
            file_name,
            bytes: content.to_vec(),
        });
    }

    Err(format!(
        "No matching {required_ext} plugin binary found inside tar.gz archive"
    ))
}

fn write_plugin_binary_atomic(
    plugins_dir: &Path,
    extracted: &ExtractedPluginBinary,
) -> Result<PathBuf, String> {
    private_dir::ensure_private_dir(plugins_dir)?;
    let dest = plugins_dir.join(&extracted.file_name);
    let tmp = plugins_dir.join(format!(
        ".{}.tmp-{}",
        extracted.file_name,
        uuid::Uuid::new_v4().simple()
    ));

    if let Err(err) = fs::write(&tmp, &extracted.bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to stage plugin binary: {err}"));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755));
    }

    if let Err(err) = fs::rename(&tmp, &dest) {
        // On Windows, replacing an existing destination can fail if rename doesn't overwrite.
        if dest.exists() {
            let _ = fs::remove_file(&dest);
            if let Err(retry_err) = fs::rename(&tmp, &dest) {
                let _ = fs::remove_file(&tmp);
                return Err(format!("Failed to install plugin binary: {retry_err}"));
            }
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Failed to install plugin binary: {err}"));
        }
    }

    Ok(dest)
}

/// Install a local plugin package into `plugins_dir`, enable it in CPA config if
/// the management client is available, and inspect whether CPA has already loaded it.
pub async fn install_local_plugin(
    plugins_dir: PathBuf,
    file_path: PathBuf,
    management: Option<&CpaManagementClient>,
    resident_plugin_support: bool,
    resident_plugins_enabled: bool,
) -> Result<LocalPluginInstallResult, String> {
    let client = management.ok_or_else(|| {
        "CPA plugin management is unavailable. Start a supported CPA instance before installing plugins."
            .to_string()
    })?;
    ensure_plugin_install_capability(client, resident_plugin_support, resident_plugins_enabled)
        .await?;

    let required_ext = platform_plugin_extension();
    let plugins_dir_for_io = plugins_dir.clone();
    let (extracted, installed_path) = tokio::task::spawn_blocking(move || {
        let extracted = read_plugin_binary_from_path(&file_path, required_ext)?;
        let installed_path = write_plugin_binary_atomic(&plugins_dir_for_io, &extracted)?;
        Ok::<_, String>((extracted, installed_path))
    })
    .await
    .map_err(|e| format!("Local plugin installation task failed: {e}"))??;

    let mut registered = false;
    let mut restart_required = true;

    if let Some(client) = management {
        let plugin_id = extracted.id.clone();
        // Enable this plugin instance while preserving the global plugin setting and other config.
        let _ = client
            .update_config_with_etag(|cfg| {
                let root = cfg
                    .as_object_mut()
                    .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
                let plugins_obj = root
                    .entry("plugins".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !plugins_obj.is_object() {
                    *plugins_obj = Value::Object(Map::new());
                }
                let plugins_map = plugins_obj.as_object_mut().unwrap();
                let configs = plugins_map
                    .entry("configs".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !configs.is_object() {
                    *configs = Value::Object(Map::new());
                }
                let configs_map = configs.as_object_mut().unwrap();
                let entry = configs_map
                    .entry(plugin_id.clone())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !entry.is_object() {
                    *entry = Value::Object(Map::new());
                }
                entry
                    .as_object_mut()
                    .unwrap()
                    .insert("enabled".to_string(), json!(true));
                Ok(())
            })
            .await;

        // Give CPA's async reload a brief moment, then check whether the plugin is registered.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        if let Ok(resp) = client.list_plugins().await {
            if let Some(list) = resp.body.get("plugins").and_then(Value::as_array) {
                if let Some(found) = list.iter().find(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id == extracted.id)
                }) {
                    registered = found
                        .get("registered")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    restart_required = !registered;
                }
            }
        }
    }

    Ok(LocalPluginInstallResult {
        id: extracted.id,
        version: extracted.version,
        file_name: extracted.file_name,
        path: installed_path.to_string_lossy().into_owned(),
        registered,
        restart_required,
    })
}

/// Check the live CPA plugin engine and global enablement before mutating plugin files/config.
/// Missing runtime values use the resident status snapshot supplied by the caller.
pub async fn ensure_plugin_install_capability(
    client: &CpaManagementClient,
    resident_plugin_support: bool,
    resident_plugins_enabled: bool,
) -> Result<(), String> {
    let response = client.list_plugins().await?;
    let plugin_support = response.plugin_support.unwrap_or(resident_plugin_support);
    let plugins_enabled = response
        .body
        .get("plugins_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(resident_plugins_enabled);
    validate_plugin_install_capability(plugin_support, plugins_enabled)
}

fn validate_plugin_install_capability(
    plugin_support: bool,
    plugins_enabled: bool,
) -> Result<(), String> {
    if !plugin_support {
        return Err("当前 CPA 内核不支持动态插件，无法安装插件".into());
    }
    if !plugins_enabled {
        return Err("请先在 CPA 中启用插件功能，再安装插件".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn plugin_install_requires_supported_and_enabled_engine() {
        assert!(validate_plugin_install_capability(true, true).is_ok());
        assert!(validate_plugin_install_capability(false, true)
            .unwrap_err()
            .contains("不支持动态插件"));
        assert!(validate_plugin_install_capability(true, false)
            .unwrap_err()
            .contains("启用插件功能"));
    }

    #[test]
    fn parses_plugin_id_and_optional_version() {
        let (id, ver, name) = parse_plugin_filename("demo-oauth-v1.2.3.dll", ".dll").unwrap();
        assert_eq!(id, "demo-oauth");
        assert_eq!(ver.as_deref(), Some("1.2.3"));
        assert_eq!(name, "demo-oauth-v1.2.3.dll");

        let (id2, ver2, name2) = parse_plugin_filename("simple_plugin.so", ".so").unwrap();
        assert_eq!(id2, "simple_plugin");
        assert_eq!(ver2, None);
        assert_eq!(name2, "simple_plugin.so");

        assert!(parse_plugin_filename("wrong.so", ".dll").is_err());
        assert!(parse_plugin_filename("-bad.dll", ".dll").is_err());
        assert!(parse_plugin_filename(".dll", ".dll").is_err());
    }

    #[test]
    fn installs_direct_binary_and_zip_archive() {
        let temp = tempfile::tempdir().unwrap();
        let ext = platform_plugin_extension();

        // Direct binary
        let src_bin = temp.path().join(format!("my-plugin-v2.0.1{ext}"));
        fs::write(&src_bin, b"synthetic-plugin-binary").unwrap();
        let extracted = read_plugin_binary_from_path(&src_bin, ext).unwrap();
        assert_eq!(extracted.id, "my-plugin");
        assert_eq!(extracted.version.as_deref(), Some("2.0.1"));
        assert_eq!(extracted.bytes, b"synthetic-plugin-binary");

        // ZIP archive containing nested binary
        let zip_path = temp.path().join("bundle.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip_writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip_writer
                .start_file(format!("nested/zip-plugin-v0.4.0{ext}"), options)
                .unwrap();
            zip_writer.write_all(b"zipped-plugin-bytes").unwrap();
            zip_writer.finish().unwrap();
        }
        let extracted_zip = read_plugin_binary_from_path(&zip_path, ext).unwrap();
        assert_eq!(extracted_zip.id, "zip-plugin");
        assert_eq!(extracted_zip.version.as_deref(), Some("0.4.0"));
        assert_eq!(extracted_zip.bytes, b"zipped-plugin-bytes");

        // Atomic write into plugins dir
        let plugins_dir = temp.path().join("plugins");
        let dest = write_plugin_binary_atomic(&plugins_dir, &extracted_zip).unwrap();
        assert!(dest.is_file());
        assert_eq!(fs::read(&dest).unwrap(), b"zipped-plugin-bytes");
    }

    #[test]
    fn rejects_zip_with_path_traversal() {
        let temp = tempfile::tempdir().unwrap();
        let ext = platform_plugin_extension();
        let zip_path = temp.path().join("evil.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip_writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip_writer
                .start_file(format!("../escape{ext}"), options)
                .unwrap();
            zip_writer.write_all(b"bad").unwrap();
            zip_writer.finish().unwrap();
        }
        assert!(read_plugin_binary_from_path(&zip_path, ext).is_err());
    }
}
