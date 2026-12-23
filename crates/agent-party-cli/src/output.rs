//! Shared formatting, fuzzy resolution, and terminal styling utilities for `ap`.

use std::io::IsTerminal;
use std::path::Path;

use agent_party_core::AppType;
use serde::Serialize;

/// Controls whether stdout emits ANSI styling.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub color: bool,
}

impl Style {
    pub fn detect(no_color_flag: bool) -> Self {
        let env_no_color = std::env::var_os("NO_COLOR").is_some();
        let is_tty = std::io::stdout().is_terminal();
        Self {
            color: !no_color_flag && !env_no_color && is_tty,
        }
    }

    pub fn bold(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[1m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn dim(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[2m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn green(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[32m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn amber(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[33m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn red(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[31m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn cyan(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[36m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }
}

/// Print pretty JSON to stdout.
pub fn print_json<T: Serialize>(value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| format!("JSON 序列化失败: {e}"))?;
    println!("{text}");
    Ok(())
}

/// Parse an agent identifier (supports common aliases like `cc`, `claude-code`, `oc`, etc.).
pub fn parse_app_type(raw: &str) -> Result<AppType, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let canonical = match trimmed.as_str() {
        "cc" | "claude-code" | "claudecode" => "claude",
        "cd" | "claude_desktop" => "claude-desktop",
        "cx" | "openai" => "codex",
        "gm" | "gemini-cli" => "gemini",
        "oc" | "open-code" => "opencode",
        "grok" | "grok-build" => "grokbuild",
        "antigravity" => "agy",
        "oh-my-pi" => "omp",
        "minimax" => "mcode",
        "deepseek" => "dsh",
        other => other,
    };
    canonical.parse::<AppType>().map_err(|_| {
        let valid: Vec<String> = AppType::all().map(|a| a.as_str().to_string()).collect();
        format!("未知的 Agent '{raw}'，可选: {}", valid.join(", "))
    })
}

/// Progressive fuzzy resolver (inspired by `yetone/magpie`'s `resolve`):
/// 1. Exact ID match
/// 2. Exact name match (case-sensitive)
/// 3. Case-insensitive ID or name match
/// 4. Prefix match on ID or name
/// 5. Substring match on ID or name
///
/// Ambiguous matches at any tier fail loudly with the candidate list instead of guessing.
pub fn resolve_named<'a, T>(
    kind: &str,
    query: &str,
    items: &'a [(String, String, T)],
) -> Result<&'a (String, String, T), String> {
    let q = query.trim();
    if q.is_empty() {
        return Err(format!("{kind} 名称不能为空"));
    }

    // Reject flag-like input accidentally passed as a value (magpie guardrail).
    if q.starts_with('-') && q != "-" && q.parse::<f64>().is_err() {
        return Err(format!(
            "'{q}' 看起来像参数标志而非{kind}名称，未做任何更改"
        ));
    }

    // Tier 1: exact ID
    if let Some(found) = items.iter().find(|(id, _, _)| id == q) {
        return Ok(found);
    }

    // Tier 2: exact name
    let exact_names: Vec<_> = items.iter().filter(|(_, name, _)| name == q).collect();
    if exact_names.len() == 1 {
        return Ok(exact_names[0]);
    }
    if exact_names.len() > 1 {
        return Err(ambiguous_err(kind, q, &exact_names));
    }

    let q_lower = q.to_ascii_lowercase();

    // Tier 3: case-insensitive exact ID or name
    let ci_exact: Vec<_> = items
        .iter()
        .filter(|(id, name, _)| {
            id.eq_ignore_ascii_case(&q_lower) || name.eq_ignore_ascii_case(&q_lower)
        })
        .collect();
    if ci_exact.len() == 1 {
        return Ok(ci_exact[0]);
    }
    if ci_exact.len() > 1 {
        return Err(ambiguous_err(kind, q, &ci_exact));
    }

    // Tier 4: prefix match on ID or name
    let prefix: Vec<_> = items
        .iter()
        .filter(|(id, name, _)| {
            id.to_ascii_lowercase().starts_with(&q_lower)
                || name.to_ascii_lowercase().starts_with(&q_lower)
        })
        .collect();
    if prefix.len() == 1 {
        return Ok(prefix[0]);
    }
    if prefix.len() > 1 {
        return Err(ambiguous_err(kind, q, &prefix));
    }

    // Tier 5: substring match on ID or name
    let substr: Vec<_> = items
        .iter()
        .filter(|(id, name, _)| {
            id.to_ascii_lowercase().contains(&q_lower)
                || name.to_ascii_lowercase().contains(&q_lower)
        })
        .collect();
    if substr.len() == 1 {
        return Ok(substr[0]);
    }
    if substr.len() > 1 {
        return Err(ambiguous_err(kind, q, &substr));
    }

    if items.is_empty() {
        Err(format!("未找到{kind} '{q}'（当前列表为空）"))
    } else {
        let available: Vec<String> = items
            .iter()
            .take(10)
            .map(|(id, name, _)| {
                if id == name {
                    id.clone()
                } else {
                    format!("{name} ({id})")
                }
            })
            .collect();
        let suffix = if items.len() > 10 {
            format!(" 等共 {} 项", items.len())
        } else {
            String::new()
        };
        Err(format!(
            "未找到{kind} '{q}'，可用项: {}{suffix}",
            available.join(", ")
        ))
    }
}

fn ambiguous_err<T>(kind: &str, query: &str, candidates: &[&(String, String, T)]) -> String {
    let list: Vec<String> = candidates
        .iter()
        .take(8)
        .map(|(id, name, _)| {
            if id == name {
                id.clone()
            } else {
                format!("{name} ({id})")
            }
        })
        .collect();
    format!(
        "'{query}' 匹配到多个{kind}（请指定更精确的名称或 ID）: {}",
        list.join(", ")
    )
}

/// Shorten a path by replacing the user's home directory prefix with `~`.
pub fn tilde_path(path: &str) -> String {
    let home = agent_party_core::config::get_home_dir();
    let home_str = home.to_string_lossy();
    if !home_str.is_empty() && path.starts_with(home_str.as_ref()) {
        let rest = &path[home_str.len()..];
        if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

/// Format a path's basename or fallback to the full string.
pub fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string())
}

/// Truncate a string to at most `max_chars` Unicode scalar values, adding `…` when clipped.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let single_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = single_line.chars().count();
    if count <= max_chars {
        return single_line;
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = single_line.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Format token counts compactly (`1.2M`, `42.3K`, `850`).
pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Format a millisecond or second Unix timestamp as a compact relative time (`5m ago`, `3h ago`).
pub fn fmt_relative_ts(ts: i64) -> String {
    // Timestamps > 10^12 are milliseconds (SessionMeta uses ms); convert to seconds.
    let secs = if ts > 1_000_000_000_000 {
        ts / 1000
    } else {
        ts
    };
    let now = chrono::Utc::now().timestamp();
    let diff = now.saturating_sub(secs);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 48 * 3600 {
        format!("{}h ago", diff / 3600)
    } else if diff < 60 * 86400 {
        format!("{}d ago", diff / 86400)
    } else {
        chrono::DateTime::from_timestamp(secs, 0)
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "-".to_string())
    }
}

/// Unicode horizontal bar (`█`..`▏`) inspired by `magpie`'s `hbar`.
pub fn hbar(value: u64, max_value: u64, width: usize) -> String {
    if value == 0 || max_value == 0 || width == 0 {
        return String::new();
    }
    let eighths = ((value as u128 * width as u128 * 8) / max_value as u128).max(1) as usize;
    let full = eighths / 8;
    let rem = eighths % 8;
    let mut s = "█".repeat(full);
    if rem > 0 {
        let partials = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
        s.push(partials[rem]);
    }
    s
}

/// Shell-quote an argument for POSIX sh (`'...'`).
pub fn shell_quote_sh(val: &str) -> String {
    format!("'{}'", val.replace('\'', "'\\''"))
}

/// Shell-quote an argument for fish (`'...'`, escaping `\` and `'`).
pub fn shell_quote_fish(val: &str) -> String {
    format!("'{}'", val.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Shell-quote an argument for PowerShell (`'...'`).
pub fn shell_quote_pwsh(val: &str) -> String {
    format!("'{}'", val.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_named_handles_exact_fuzzy_and_ambiguity() {
        let items = vec![
            ("p1".to_string(), "Claude Official".to_string(), 1),
            ("p2".to_string(), "DeepSeek Coding".to_string(), 2),
            ("p3".to_string(), "DeepSeek Backup".to_string(), 3),
        ];

        assert_eq!(resolve_named("供应商", "p2", &items).unwrap().2, 2);
        assert_eq!(
            resolve_named("供应商", "claude official", &items)
                .unwrap()
                .2,
            1
        );
        assert_eq!(resolve_named("供应商", "Backup", &items).unwrap().2, 3);
        let amb = resolve_named("供应商", "DeepSeek", &items).unwrap_err();
        assert!(amb.contains("匹配到多个"), "{amb}");
        let flag = resolve_named("供应商", "--force", &items).unwrap_err();
        assert!(flag.contains("参数标志"), "{flag}");
    }

    #[test]
    fn parse_app_type_supports_aliases() {
        assert_eq!(parse_app_type("cc").unwrap(), AppType::Claude);
        assert_eq!(parse_app_type("claude-code").unwrap(), AppType::Claude);
        assert_eq!(parse_app_type("cx").unwrap(), AppType::Codex);
        assert_eq!(parse_app_type("oc").unwrap(), AppType::OpenCode);
        assert!(parse_app_type("nonexistent").is_err());
    }

    #[test]
    fn shell_quote_fish_escapes_backslashes_and_single_quotes() {
        assert_eq!(shell_quote_fish(r"C:\foo\bar's\"), r"'C:\\foo\\bar\'s\\'");
        assert_eq!(shell_quote_fish("plain-value"), "'plain-value'");
    }
}
