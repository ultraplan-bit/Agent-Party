//! Direct package / repository MCP resolution:
//! - GitHub Python repository (`pyproject.toml` -> `uvx --from git+...`)
//! - GitHub Node.js repository (`package.json` -> `npx -y ...`)
//! - PyPI package / URL (`https://pypi.org/pypi/{pkg}/json` -> `uvx`)
//! - npm package / URL (`https://registry.npmjs.org/{pkg}/latest` -> `npx -y`)

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    extract_github_owner, extract_readme_env_inputs, is_http_url, non_empty_trimmed, short_name,
    McpRegistryEntry, REQUEST_TIMEOUT,
};

const PYPI_API_URL: &str = "https://pypi.org/pypi";
const NPM_REGISTRY_API_URL: &str = "https://registry.npmjs.org";

fn pypi_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").expect("valid pypi regex"))
}

fn npm_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]*$").expect("valid npm regex")
    })
}

fn gh_repo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9_.-]+$").expect("valid repo regex")
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GithubRepoAt {
    pub(super) repo: String,
    pub(super) git_ref: String,
    pub(super) subpath: String,
}

impl GithubRepoAt {
    pub(super) fn git_url(&self) -> String {
        let mut out = format!("git+https://github.com/{}", self.repo);
        if !self.git_ref.is_empty() {
            out.push('@');
            out.push_str(&self.git_ref);
        }
        if !self.subpath.is_empty() {
            out.push_str("#subdirectory=");
            out.push_str(&self.subpath);
        }
        out
    }

    fn raw_url(&self, file_name: &str) -> String {
        let branch = if self.git_ref.is_empty() {
            "HEAD"
        } else {
            self.git_ref.as_str()
        };
        if self.subpath.is_empty() {
            format!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                self.repo, branch, file_name
            )
        } else {
            format!(
                "https://raw.githubusercontent.com/{}/{}/{}/{}",
                self.repo, branch, self.subpath, file_name
            )
        }
    }

    fn web_url(&self) -> String {
        if self.subpath.is_empty() {
            format!("https://github.com/{}", self.repo)
        } else {
            let branch = if self.git_ref.is_empty() {
                "HEAD"
            } else {
                self.git_ref.as_str()
            };
            format!(
                "https://github.com/{}/tree/{}/{}",
                self.repo, branch, self.subpath
            )
        }
    }
}

pub(super) fn parse_github_repo_at(raw: &str) -> Option<GithubRepoAt> {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_prefix("git+") {
        s = stripped;
    }
    let (before_frag, frag) = match s.split_once('#') {
        Some((a, b)) => (a, b),
        None => (s, ""),
    };
    let mut cleaned = before_frag.split_once('?').map_or(before_frag, |(a, _)| a);
    for prefix in ["https://", "http://", "ssh://git@", "git@"] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest;
            break;
        }
    }
    if let Some(rest) = cleaned.strip_prefix("www.") {
        cleaned = rest;
    }
    let (host, rest) = if let Some(rest) = cleaned.strip_prefix("github.com:") {
        ("github.com", rest)
    } else {
        cleaned.split_once('/')?
    };
    if !host.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    let raw_name = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
    let (name, mut git_ref) = match raw_name.split_once('@') {
        Some((n, r)) => (n.strip_suffix(".git").unwrap_or(n), r.to_string()),
        None => (raw_name, String::new()),
    };
    let repo = format!("{}/{}", parts[0], name);
    if !gh_repo_re().is_match(&repo) {
        return None;
    }

    let mut subpath = String::new();
    if parts.len() >= 4 && matches!(parts[2], "tree" | "blob") {
        git_ref = parts[3].to_string();
        let mut sub = &parts[4..];
        if parts[2] == "blob" && !sub.is_empty() {
            sub = &sub[..sub.len() - 1];
        }
        subpath = sub.join("/");
    }
    for pair in frag.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "subdirectory" && !v.is_empty() {
                subpath = v.to_string();
            }
        }
    }
    subpath = subpath.trim_matches('/').to_string();
    if subpath.contains("..") {
        return None;
    }
    Some(GithubRepoAt {
        repo,
        git_ref,
        subpath,
    })
}

pub(super) async fn resolve_github_mcp(repo_at: &GithubRepoAt) -> Option<McpRegistryEntry> {
    if let Some(py) = resolve_github_python_mcp(repo_at).await {
        return Some(py);
    }
    resolve_github_node_mcp(repo_at).await
}

#[derive(Debug, Deserialize)]
struct PyProject {
    #[serde(default)]
    project: PyProjectSection,
}

#[derive(Debug, Default, Deserialize)]
struct PyProjectSection {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    scripts: HashMap<String, String>,
}

impl PyProjectSection {
    fn pick_script(&self) -> Option<String> {
        let mut names: Vec<&String> = self.scripts.keys().collect();
        names.sort();
        if names.is_empty() {
            return None;
        }
        if names.len() == 1 {
            return Some(names[0].clone());
        }
        if let Some(exact) = names.iter().find(|n| n.as_str() == self.name) {
            return Some((*exact).clone());
        }
        if let Some(mcp_one) = names
            .iter()
            .find(|n| n.to_ascii_lowercase().contains("mcp"))
        {
            return Some((*mcp_one).clone());
        }
        Some(names[0].clone())
    }
}

async fn resolve_github_python_mcp(repo_at: &GithubRepoAt) -> Option<McpRegistryEntry> {
    let client = crate::proxy::http_client::get();
    let pyproject_text = client
        .get(repo_at.raw_url("pyproject.toml"))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let parsed: PyProject = toml::from_str(&pyproject_text).ok()?;
    let script = parsed.project.pick_script()?;
    let readme_text = fetch_optional_text(&repo_at.raw_url("README.md")).await;

    let display_name = if parsed.project.name.trim().is_empty() {
        script.clone()
    } else {
        parsed.project.name.trim().to_string()
    };
    let owner = repo_at.repo.split('/').next().map(str::to_string);
    let web_url = repo_at.web_url();
    let id = short_name(&display_name);
    let required_env = extract_readme_env_inputs(&readme_text);

    Some(McpRegistryEntry {
        id,
        registry_id: format!("github.com/{}", repo_at.repo),
        name: display_name,
        source: "github-direct".to_string(),
        publisher: owner,
        description: non_empty_trimmed(&parsed.project.description),
        transport: "stdio".to_string(),
        runtime: Some("uvx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "uvx",
            "args": ["--from", repo_at.git_url(), script],
        }),
        required_env,
        required_headers: Vec::new(),
        homepage: Some(web_url.clone()),
        repo_url: Some(web_url),
        attribution_url: None,
        verified: false,
        needs_detail: false,
        usage_count: None,
        ..Default::default()
    })
}

#[derive(Debug, Deserialize)]
struct PackageJson {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    bin: Option<Value>,
}

async fn resolve_github_node_mcp(repo_at: &GithubRepoAt) -> Option<McpRegistryEntry> {
    let client = crate::proxy::http_client::get();
    let pkg_text = client
        .get(repo_at.raw_url("package.json"))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let parsed: PackageJson = serde_json::from_str(&pkg_text).ok()?;
    let has_bin = match &parsed.bin {
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    };
    if !has_bin {
        return None;
    }

    let pkg_name = parsed.name.trim();
    let readme_text = fetch_optional_text(&repo_at.raw_url("README.md")).await;

    // Prefer npm package identifier when public & valid; otherwise run directly from GitHub spec.
    let target = if !parsed.private && !pkg_name.is_empty() && npm_name_re().is_match(pkg_name) {
        pkg_name.to_string()
    } else if repo_at.subpath.is_empty() {
        if repo_at.git_ref.is_empty() {
            format!("github:{}", repo_at.repo)
        } else {
            format!("github:{}#{}", repo_at.repo, repo_at.git_ref)
        }
    } else {
        return None;
    };

    let display_name = if pkg_name.is_empty() {
        repo_at
            .repo
            .rsplit('/')
            .next()
            .unwrap_or(&repo_at.repo)
            .to_string()
    } else {
        pkg_name.to_string()
    };
    let owner = repo_at.repo.split('/').next().map(str::to_string);
    let web_url = repo_at.web_url();
    let id = short_name(&display_name);
    let required_env = extract_readme_env_inputs(&readme_text);

    Some(McpRegistryEntry {
        id,
        registry_id: format!("github.com/{}", repo_at.repo),
        name: display_name,
        source: "github-direct".to_string(),
        publisher: owner,
        description: non_empty_trimmed(&parsed.description),
        transport: "stdio".to_string(),
        runtime: Some("npx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", target],
        }),
        required_env,
        required_headers: Vec::new(),
        homepage: Some(web_url.clone()),
        repo_url: Some(web_url),
        attribution_url: None,
        verified: false,
        needs_detail: false,
        usage_count: None,
        ..Default::default()
    })
}

async fn fetch_optional_text(url: &str) -> String {
    let client = crate::proxy::http_client::get();
    match client.get(url).timeout(REQUEST_TIMEOUT).send().await {
        Ok(resp) if resp.status().is_success() => resp.text().await.unwrap_or_default(),
        _ => String::new(),
    }
}

// ───────────────────────────── PyPI Resolution ─────────────────────────────

pub(super) fn parse_pypi_project_url(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    let idx = lower.find("pypi.org/project/")?;
    let rest = &raw.trim()[idx + "pypi.org/project/".len()..];
    let pkg = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    if pypi_name_re().is_match(pkg) {
        Some(pkg.to_string())
    } else {
        None
    }
}

pub(super) fn looks_like_pypi_mcp_package(q: &str) -> bool {
    let lower = q.to_ascii_lowercase();
    lower.contains("mcp")
        && (q.contains('-') || q.contains('_') || q.contains('.'))
        && pypi_name_re().is_match(q)
}

#[derive(Debug, Deserialize)]
struct PyPiResponse {
    info: PyPiInfo,
}

#[derive(Debug, Deserialize)]
struct PyPiInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    home_page: String,
    #[serde(default)]
    project_urls: Option<HashMap<String, String>>,
}

pub(super) async fn resolve_pypi_mcp(package: &str) -> Option<McpRegistryEntry> {
    if !pypi_name_re().is_match(package) {
        return None;
    }
    let url = format!("{PYPI_API_URL}/{package}/json");
    let client = crate::proxy::http_client::get();
    let body = client
        .get(url)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<PyPiResponse>()
        .await
        .ok()?;
    let info = body.info;
    if info.name.trim().is_empty() {
        return None;
    }
    let mut homepage = non_empty_trimmed(&info.home_page).filter(|u| is_http_url(u));
    if homepage.is_none() {
        if let Some(urls) = info.project_urls.as_ref() {
            for key in ["Repository", "Source", "Homepage", "Source Code", "Code"] {
                if let Some(val) = urls.get(key).filter(|u| is_http_url(u)) {
                    homepage = Some(val.clone());
                    break;
                }
            }
        }
    }
    let homepage = homepage.unwrap_or_else(|| format!("https://pypi.org/project/{}/", info.name));
    let publisher = extract_github_owner(&homepage);

    Some(McpRegistryEntry {
        id: short_name(&info.name),
        registry_id: format!("pypi.org/project/{}", info.name.to_ascii_lowercase()),
        name: info.name.clone(),
        source: "pypi-direct".to_string(),
        publisher,
        description: non_empty_trimmed(&info.summary),
        transport: "stdio".to_string(),
        runtime: Some("uvx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "uvx",
            "args": [info.name],
        }),
        required_env: extract_readme_env_inputs(&info.description),
        required_headers: Vec::new(),
        homepage: Some(homepage.clone()),
        repo_url: Some(homepage),
        attribution_url: None,
        verified: false,
        needs_detail: false,
        usage_count: None,
        ..Default::default()
    })
}

// ───────────────────────────── npm Resolution ─────────────────────────────

pub(super) fn parse_npm_package_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let idx = lower.find("npmjs.com/package/")?;
    let rest = &trimmed[idx + "npmjs.com/package/".len()..];
    let clean = rest.split(['?', '#']).next().unwrap_or("").trim_matches('/');
    let parts: Vec<&str> = clean.split('/').collect();
    let pkg = if parts.first().is_some_and(|p| p.starts_with('@')) && parts.len() >= 2 {
        format!("{}/{}", parts[0], parts[1])
    } else {
        parts.first().copied().unwrap_or("").to_string()
    };
    let lower_pkg = pkg.to_ascii_lowercase();
    if npm_name_re().is_match(&lower_pkg) {
        Some(lower_pkg)
    } else {
        None
    }
}

pub(super) fn looks_like_npm_mcp_package(q: &str) -> bool {
    let trimmed = q.trim();
    if trimmed.is_empty() || trimmed.contains("://") || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !npm_name_re().is_match(&lower) {
        return false;
    }
    lower.starts_with('@') || (lower.contains("mcp") && (lower.contains('-') || lower.contains('_')))
}

#[derive(Debug, Deserialize)]
struct NpmPackageResponse {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    repository: Option<Value>,
    #[serde(default)]
    bin: Option<Value>,
    #[serde(default)]
    readme: String,
}

pub(super) async fn resolve_npm_mcp(package: &str) -> Option<McpRegistryEntry> {
    let pkg = package.trim().to_ascii_lowercase();
    if !npm_name_re().is_match(&pkg) {
        return None;
    }
    // Scoped packages must percent-encode `/` on registry.npmjs.org
    let encoded = pkg.replace('/', "%2F");
    let url = format!("{NPM_REGISTRY_API_URL}/{encoded}");
    let client = crate::proxy::http_client::get();
    let doc: Value = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;

    npm_doc_to_entry(&doc)
}

pub(super) fn npm_doc_to_entry(doc: &Value) -> Option<McpRegistryEntry> {
    let latest_tag = doc
        .get("dist-tags")
        .and_then(|t| t.get("latest"))
        .and_then(Value::as_str);
    let version_obj = latest_tag
        .and_then(|tag| doc.get("versions").and_then(|v| v.get(tag)))
        .unwrap_or(doc);

    let parsed: NpmPackageResponse = serde_json::from_value(version_obj.clone()).ok()?;
    let pkg_name = non_empty_trimmed(&parsed.name)
        .or_else(|| doc.get("name").and_then(Value::as_str).and_then(non_empty_trimmed))?;

    let has_bin = match &parsed.bin {
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    };
    if !has_bin {
        return None;
    }

    let description = non_empty_trimmed(&parsed.description).or_else(|| {
        doc.get("description")
            .and_then(Value::as_str)
            .and_then(non_empty_trimmed)
    });
    let readme = if !parsed.readme.is_empty() {
        parsed.readme
    } else {
        doc.get("readme")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };

    let repo_url = extract_npm_repo_url(parsed.repository.as_ref().or_else(|| doc.get("repository")));
    let npm_url = format!("https://www.npmjs.com/package/{pkg_name}");
    let homepage = non_empty_trimmed(&parsed.homepage)
        .filter(|u| is_http_url(u))
        .or_else(|| repo_url.clone())
        .or_else(|| Some(npm_url.clone()));
    let publisher = repo_url
        .as_deref()
        .and_then(extract_github_owner)
        .or_else(|| {
            pkg_name
                .strip_prefix('@')
                .and_then(|rest| rest.split_once('/'))
                .map(|(scope, _)| scope.to_string())
        });

    Some(McpRegistryEntry {
        id: short_name(&pkg_name),
        registry_id: format!("npmjs.com/package/{pkg_name}"),
        name: pkg_name.clone(),
        source: "npm-direct".to_string(),
        publisher,
        description,
        transport: "stdio".to_string(),
        runtime: Some("npx".to_string()),
        server: json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", pkg_name],
        }),
        required_env: extract_readme_env_inputs(&readme),
        required_headers: Vec::new(),
        homepage,
        repo_url: repo_url.or(Some(npm_url)),
        attribution_url: None,
        verified: false,
        needs_detail: false,
        usage_count: None,
        ..Default::default()
    })
}

fn extract_npm_repo_url(val: Option<&Value>) -> Option<String> {
    let raw = match val? {
        Value::String(s) => s.as_str(),
        Value::Object(map) => map.get("url").and_then(Value::as_str)?,
        _ => return None,
    };
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix("git+") {
        s = rest;
    }
    if let Some(rest) = s.strip_prefix("git://") {
        let https = format!("https://{rest}");
        return Some(https.trim_end_matches(".git").to_string());
    }
    if is_http_url(s) {
        return Some(s.trim_end_matches(".git").to_string());
    }
    None
}
