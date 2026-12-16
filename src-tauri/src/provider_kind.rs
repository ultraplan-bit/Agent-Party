//! The only place that decides which managed-account upstream a provider is.
//!
//! GitHub Copilot, Codex OAuth and xAI OAuth providers declare themselves in
//! `meta.providerType`. Provider identity is explicit and independent of endpoint URLs.
//! `tests::identity_checks_stay_in_provider_kind` keeps raw identity checks centralized.

use crate::provider::{AuthBindingSource, Provider};

const COPILOT_URL_MARKER: &str = "githubcopilot.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    GitHubCopilot,
    CodexOAuth,
    XaiOAuth,
}

impl ProviderKind {
    /// The kind written in `meta.providerType`, with no URL fallback.
    pub fn declared(provider: &Provider) -> Option<Self> {
        Self::from_name(provider.meta.as_ref()?.provider_type.as_deref()?)
    }

    /// The upstream named by a managed `authBinding`, independently of `providerType`.
    pub fn managed_binding(provider: &Provider) -> Option<Self> {
        let binding = provider.meta.as_ref()?.auth_binding.as_ref()?;
        if binding.source != AuthBindingSource::ManagedAccount {
            return None;
        }
        Self::from_name(binding.auth_provider.as_deref()?)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "github_copilot" => Some(Self::GitHubCopilot),
            "codex_oauth" => Some(Self::CodexOAuth),
            "xai_oauth" => Some(Self::XaiOAuth),
            _ => None,
        }
    }

    /// The declared managed-account provider kind.
    pub fn of(provider: &Provider) -> Option<Self> {
        Self::declared(provider)
    }
}

/// Whether a resolved upstream URL is a GitHub Copilot endpoint. Call sites
/// that check a URL other than `env.ANTHROPIC_BASE_URL` use this next to
/// `ProviderKind::of` so the extra source stays visible.
pub fn is_copilot_url(url: &str) -> bool {
    url.contains(COPILOT_URL_MARKER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{AuthBinding, ProviderMeta};
    use serde_json::json;

    fn provider(provider_type: Option<&str>, settings: serde_json::Value) -> Provider {
        let mut provider = Provider::with_id("p".into(), "P".into(), settings, None);
        provider.meta = provider_type.map(|kind| ProviderMeta {
            provider_type: Some(kind.to_string()),
            ..Default::default()
        });
        provider
    }

    fn env_url(url: &str) -> serde_json::Value {
        json!({ "env": { "ANTHROPIC_BASE_URL": url } })
    }

    #[test]
    fn declared_reads_only_provider_type() {
        let cases = [
            (Some("github_copilot"), Some(ProviderKind::GitHubCopilot)),
            (Some("codex_oauth"), Some(ProviderKind::CodexOAuth)),
            (Some("xai_oauth"), Some(ProviderKind::XaiOAuth)),
            (Some("newapi"), None),
            (None, None),
        ];
        for (provider_type, expected) in cases {
            let p = provider(provider_type, env_url("https://api.githubcopilot.com"));
            assert_eq!(ProviderKind::declared(&p), expected, "{provider_type:?}");
        }
    }

    #[test]
    fn endpoint_urls_do_not_infer_or_override_provider_identity() {
        for declared in [
            None,
            Some("newapi"),
            Some("codex_oauth"),
            Some("github_copilot"),
        ] {
            let row = provider(declared, env_url("https://api.githubcopilot.com"));
            assert_eq!(ProviderKind::of(&row), ProviderKind::declared(&row));
        }
    }

    #[test]
    fn managed_binding_does_not_infer_from_or_override_declared_kind() {
        let mut row = provider(Some("github_copilot"), json!({}));
        assert_eq!(ProviderKind::managed_binding(&row), None);
        row.meta.as_mut().unwrap().auth_binding = Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".into()),
            account_id: None,
        });
        assert_eq!(
            ProviderKind::managed_binding(&row),
            Some(ProviderKind::CodexOAuth)
        );
        assert_eq!(ProviderKind::of(&row), Some(ProviderKind::GitHubCopilot));

        row.meta.as_mut().unwrap().provider_type = None;
        assert_eq!(
            ProviderKind::managed_binding(&row),
            Some(ProviderKind::CodexOAuth)
        );
        assert_eq!(ProviderKind::of(&row), None);

        row.meta
            .as_mut()
            .unwrap()
            .auth_binding
            .as_mut()
            .unwrap()
            .source = AuthBindingSource::ProviderConfig;
        assert_eq!(ProviderKind::managed_binding(&row), None);
    }

    /// Rust files allowed to spell the raw checks: this module only.
    const OWNER: &str = "provider_kind.rs";
    const FORBIDDEN: &[&str] = &[
        "contains(\"githubcopilot.com\")",
        "Some(\"github_copilot\")",
        "Some(\"codex_oauth\")",
        "Some(\"xai_oauth\")",
        "\"github_copilot\" | ",
    ];

    /// Production code before the first `#[cfg(test)]`; test fixtures may
    /// still build providers with raw `providerType` strings.
    fn production_part(source: &str) -> &str {
        source
            .find("#[cfg(test)]")
            .map_or(source, |end| &source[..end])
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn identity_checks_stay_in_provider_kind() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        files.sort();

        let mut violations = Vec::new();
        for path in files {
            // `tests.rs` files are `#[cfg(test)]` child modules: all test code.
            if path
                .file_name()
                .is_some_and(|name| name == OWNER || name == "tests.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("read source");
            for (index, line) in production_part(&source).lines().enumerate() {
                if let Some(pattern) = FORBIDDEN.iter().find(|p| line.contains(*p)) {
                    let relative = path.strip_prefix(&src).unwrap_or(&path);
                    violations.push(format!(
                        "src/{}:{}: `{pattern}`",
                        relative.display(),
                        index + 1
                    ));
                }
            }
        }

        assert!(
            violations.is_empty(),
            "provider identity checked outside src/provider_kind.rs:\n  {}\n\
             Use ProviderKind::of(provider) or ProviderKind::managed_binding(provider). For a resolved request URL, use \
             provider_kind::is_copilot_url next to ProviderKind::of.",
            violations.join("\n  ")
        );
    }
}
