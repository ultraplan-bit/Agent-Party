//! 用量查询密钥的环境变量和dotenv解析。

use super::paths::get_omp_config_root;
use super::{get_omp_agent_dir, read_bytes};
use crate::config::get_home_dir;
use std::path::{Path, PathBuf};

/// The key Agent Party's own usage queries should send for an omp `apiKey` value.
///
/// omp reads the value as an environment variable name first and falls back to the literal
/// string when that variable is unset or empty; unlike Pi there is no `$NAME` syntax. Besides
/// the process environment it reads `.env` in the agent dir, the config root and home, in that
/// order. Values starting with `!` are shell commands, which Agent Party never runs, so they give
/// an empty key instead of being sent as the credential.
pub(crate) fn resolve_usage_api_key(value: &str) -> String {
    let dotenv_files: Vec<PathBuf> = [get_omp_agent_dir(), get_omp_config_root()]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(".env"))
        .chain([get_home_dir().join(".env")])
        .collect();
    resolve_usage_api_key_with(value, |name| {
        // omp matches names exactly; Windows' own lookup would ignore case.
        std::env::vars_os()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.into_string().ok())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                // Only shell identifiers are imported from dotenv files.
                let identifier = name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
                    && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
                identifier
                    .then(|| {
                        dotenv_files
                            .iter()
                            .find_map(|path| dotenv_value(path, name))
                    })
                    .flatten()
            })
    })
}

pub(super) fn resolve_usage_api_key_with(
    value: &str,
    env: impl Fn(&str) -> Option<String>,
) -> String {
    if value.starts_with('!') {
        return String::new();
    }
    env(value).unwrap_or_else(|| value.to_string())
}

/// One variable from a dotenv file: `[export ]NAME=value`. The last assignment wins, and an empty
/// one leaves the variable unset for this file. Quotes are stripped and an unquoted value ends at
/// `#`. Multi-line values are not read.
pub(super) fn dotenv_value(path: &Path, name: &str) -> Option<String> {
    let text = String::from_utf8(read_bytes(path).ok()??).ok()?;
    let raw = text.lines().rev().find_map(|line| {
        let line = line.trim();
        let (key, raw) = line
            .strip_prefix("export ")
            .unwrap_or(line)
            .split_once('=')?;
        (key.trim() == name).then(|| raw.trim())
    })?;
    let value = match raw.chars().next() {
        Some(quote @ ('"' | '\'' | '`')) => raw[1..].split(quote).next().unwrap_or_default(),
        _ => raw.split('#').next().unwrap_or_default().trim(),
    };
    (!value.is_empty()).then(|| value.to_string())
}
