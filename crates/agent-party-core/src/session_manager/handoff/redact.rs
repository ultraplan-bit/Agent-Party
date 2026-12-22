//! 交接上下文脱敏（借鉴 Paseo Ferry：先脱敏再裁剪，避免截断后残留半截密钥）。

use regex::Regex;
use std::sync::LazyLock;

struct RedactionRule {
    regex: Regex,
    replacement: &'static str,
}

static REDACTION_RULES: LazyLock<Vec<RedactionRule>> = LazyLock::new(|| {
    vec![
        // PEM 私钥块（跨行）
        RedactionRule {
            regex: Regex::new(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            )
            .expect("valid pem regex"),
            replacement: "[REDACTED_PRIVATE_KEY]",
        },
        // Anthropic / OpenAI / 常见 sk- 密钥
        RedactionRule {
            regex: Regex::new(r"\bsk-(?:ant-|proj-|svcacct-)?[A-Za-z0-9_\-]{20,}\b")
                .expect("valid sk regex"),
            replacement: "[REDACTED_API_KEY]",
        },
        // GitHub PAT / OAuth / Fine-grained tokens
        RedactionRule {
            regex: Regex::new(
                r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b|\bgithub_pat_[A-Za-z0-9_]{22,}\b",
            )
            .expect("valid github token regex"),
            replacement: "[REDACTED_GITHUB_TOKEN]",
        },
        // AWS Access Key ID
        RedactionRule {
            regex: Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").expect("valid aws key regex"),
            replacement: "[REDACTED_AWS_KEY]",
        },
        // Google API Key
        RedactionRule {
            regex: Regex::new(r"\bAIza[0-9A-Za-z\-_]{35}\b").expect("valid google key regex"),
            replacement: "[REDACTED_GOOGLE_KEY]",
        },
        // Slack tokens
        RedactionRule {
            regex: Regex::new(r"\bxox[baprs]-[0-9A-Za-z\-]{10,}\b").expect("valid slack regex"),
            replacement: "[REDACTED_SLACK_TOKEN]",
        },
        // Authorization: Bearer <token>
        RedactionRule {
            regex: Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._\-+/=]{16,}")
                .expect("valid bearer regex"),
            replacement: "${1}[REDACTED_TOKEN]",
        },
        // URL 内嵌 user:pass@host
        RedactionRule {
            regex: Regex::new(r"([a-zA-Z][a-zA-Z0-9+.\-]*://)([^/\s:@]+):([^/\s@]+)@")
                .expect("valid url creds regex"),
            replacement: "${1}${2}:[REDACTED]@",
        },
    ]
});

/// 对文本执行密钥脱敏，返回 `(脱敏后文本, 命中替换次数)`。
pub fn redact_secrets(input: &str) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }
    let mut current = input.to_string();
    let mut count = 0usize;
    for rule in REDACTION_RULES.iter() {
        let matches = rule.regex.find_iter(&current).count();
        if matches > 0 {
            count += matches;
            current = rule
                .regex
                .replace_all(&current, rule.replacement)
                .into_owned();
        }
    }
    (current, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_api_keys_tokens_and_url_credentials() {
        let sample = "key=sk-ant-api03-abcdefghijklmnopqrstuvwx123456\n\
                      gh=ghp_1234567890abcdefghijklmnop\n\
                      Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload\n\
                      postgres://admin:supersecret@db.internal:5432/app\n\
                      -----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA\n-----END RSA PRIVATE KEY-----";
        let (out, count) = redact_secrets(sample);
        assert!(count >= 5, "expected at least 5 redactions, got {count}");
        assert!(!out.contains("abcdefghijklmnopqrstuvwx123456"));
        assert!(!out.contains("ghp_1234567890"));
        assert!(!out.contains("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"));
        assert!(!out.contains("supersecret"));
        assert!(!out.contains("MIIEpAIBAAKCAQEA"));
        assert!(out.contains("postgres://admin:[REDACTED]@db.internal:5432/app"));
    }

    #[test]
    fn leaves_regular_code_and_paths_untouched() {
        let sample =
            "src-tauri/src/session_manager/model.rs:42 fn build_handoff() -> Result<(), String>";
        let (out, count) = redact_secrets(sample);
        assert_eq!(count, 0);
        assert_eq!(out, sample);
    }
}
