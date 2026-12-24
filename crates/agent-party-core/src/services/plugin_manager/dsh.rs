//! DeepSeek Harness（`dsh`，`@deepseek-ai/dsh`）：
//! 完整插件生命周期与官方 `format: 1` 插件市场索引管理。
//!
//! - **Profile 边界**：DSH 的插件按 profile 隔离，npm 版 `dsh` CLI 硬编码拒绝管理
//!   `desktop` profile（且官方 Electron 载体内置 pnpm 11 store，不应与外部 pnpm 混写）。
//!   Agent Party 默认管理 `web`（若未初始化则回退到首个已初始化的 CLI profile：`headless` / `acp`），
//!   绝不触碰 `desktop` profile。
//! - **已安装与启停**：强类型解析 `<profile>/package.json` 的 `dependencies` 与
//!   `dsh.profile.bundles`（并与 `<profile>/cordis.patch.yml` 保持锁与事务一致），过滤核心运行底座；
//!   启停直接持 DSH 原生 `package.json.lock` 原子修改 `dsh.profile.bundles`（保留 `dependencies`），
//!   与 DSH 原生 Plugins 页共享同一份状态源。
//! - **安装 / 卸载 / 更新**：调用 `dsh plugin --profile <profile> add|remove|update`；调用前在
//!   `<profile>/.npmrc` 幂等保证 `confirmModulesPurge=false` 避免无 TTY 中止；卸载后二次核验并清理
//!   `dsh.profile.bundles` 残留；遇到 `engines.dsh` 版本豁免或 Git `allowBuilds` 阻断时返回
//!   `NEEDS_TERMINAL_CONFIRM`，不越权放行。
//! - **插件市场**：内置高可用社区 `format: 1` CDN 索引（`dsh-plugin-catalog`），并读写
//!   `<profile>/cordis.patch.yml` 中 `id: plugin-market` 节点的 `config.indexes` 以与 DSH 原生
//!   Discover 互通；拉取严格禁止重定向、限制体积并按官方 `format: 1` 规范校验。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::{TimeZone, Utc};
use serde::Deserialize;
use serde_json::{Map, Value};
use url::Url;

use super::cli::{run_cli_with_extra_env, CliOutput};
use super::{
    author_field, clean_http_url, failure_detail, is_name_segment, is_package_name, run_cli,
    str_field, PluginActionOutcome, PluginApp, PluginEntry, PluginMarketplace, CLI_NOT_INSTALLED,
    LIST_TIMEOUT, MAX_SOURCE_LEN, NEEDS_TERMINAL_CONFIRM, NETWORK_TIMEOUT,
};

/// 默认社区 `format: 1` 插件索引（由 `dsh-market` 维护并发布到 jsDelivr CDN，加载快且无重定向）。
pub(super) const DEFAULT_MARKETPLACE_NAME: &str = "dsh-plugin-catalog";
pub(super) const DEFAULT_MARKETPLACE_URL: &str =
    "https://cdn.jsdelivr.net/npm/dsh-plugin-catalog/index.json";

/// CLI 可管理的 profile 候选顺序；绝不包含 Electron 专属的 `desktop`。
const CLI_PROFILES: [&str; 3] = ["web", "headless", "acp"];

/// DSH 内置隐藏核心组合包（与 `@deepseek-ai/dsh-official-bundles` `HIDDEN_BUNDLES` 对齐），
/// 不可在插件页卸载或误关。
const HIDDEN_BUNDLES: [&str; 7] = [
    "@deepseek-ai/dsh-base",
    "@deepseek-ai/dsh-web-app",
    "@deepseek-ai/dsh-headless",
    "@deepseek-ai/dsh-sdk-app",
    "@deepseek-ai/dsh-sdk-minimal",
    "@deepseek-ai/dsh-experimental-terminal-bundle",
    "@deepseek-ai/dsh-experimental-tool-worktree",
];

const NPMRC_PURGE_KEY: &str = "confirmModulesPurge=false";
const INDEX_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// 索引缓存 TTL：与 DSH 官方 `@deepseek-ai/dsh-plugin-market` 默认 `cacheTtlMs` 一致（10 分钟）。
const INDEX_CACHE_TTL: Duration = Duration::from_secs(600);
/// 单个索引 JSON 最大体积上限（32 MiB）。
const MAX_INDEX_BYTES: usize = 32 * 1024 * 1024;
const MAX_PUBLISH_TIMESTAMP: i64 = 100_000_000_000;
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);

// ───────────────────────────── Profile 与清单解析 ─────────────────────────────

#[derive(Debug, Default, Deserialize)]
struct ProfilePackageJson {
    #[serde(default)]
    dependencies: HashMap<String, String>,
    #[serde(default)]
    dsh: Option<ProfileDshSection>,
}

#[derive(Debug, Default, Deserialize)]
struct ProfileDshSection {
    #[serde(default)]
    profile: Option<ProfileInner>,
}

#[derive(Debug, Default, Deserialize)]
struct ProfileInner {
    #[serde(default)]
    bundles: Vec<String>,
}

fn is_hidden_bundle(name: &str) -> bool {
    HIDDEN_BUNDLES.contains(&name)
}

/// 选择 CLI 可管理的活动 profile：优先 `web`，若 `web` 未初始化但 `headless`/`acp` 已初始化则用首个，
/// 均未初始化时返回 `"web"`（首次 `dsh plugin --profile web add` 会自动按 `web` 模板初始化）。
pub(super) fn active_cli_profile() -> &'static str {
    let web_pkg = crate::dsh_config::profile_dir("web").join("package.json");
    if web_pkg.exists() {
        return "web";
    }
    for name in &CLI_PROFILES[1..] {
        if crate::dsh_config::profile_dir(name)
            .join("package.json")
            .exists()
        {
            return name;
        }
    }
    "web"
}

fn ensure_dsh_installed() -> Result<(), String> {
    crate::tool_runtime::process::locate_detected_tool("dsh", LIST_TIMEOUT).map_err(|e| {
        if e == "dsh is not installed" {
            CLI_NOT_INSTALLED.to_string()
        } else {
            e
        }
    })?;
    Ok(())
}

/// 幂等向 `<profile>/.npmrc` 追加 `confirmModulesPurge=false`，避免非交互子进程触发
/// `ERR_PNPM_ABORTED_REMOVE_MODULES_DIR_NO_TTY`（保留用户既有 `.npmrc` 内容）。
fn ensure_npmrc_at(npmrc_path: &Path) -> Result<(), String> {
    let existing = match std::fs::read_to_string(npmrc_path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("Failed to read {}: {err}", npmrc_path.display())),
    };
    if existing.lines().any(|line| line.trim() == NPMRC_PURGE_KEY) {
        return Ok(());
    }
    let mut content = existing;
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(NPMRC_PURGE_KEY);
    content.push('\n');
    if let Some(parent) = npmrc_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create {}: {err}", parent.display()))?;
    }
    std::fs::write(npmrc_path, content)
        .map_err(|err| format!("Failed to write {}: {err}", npmrc_path.display()))?;
    Ok(())
}

fn read_profile_manifest(profile_dir: &Path) -> Result<Option<ProfilePackageJson>, String> {
    let path = profile_dir.join("package.json");
    let raw = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Failed to read {}: {err}", path.display())),
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let parsed: ProfilePackageJson = serde_json::from_str(&raw)
        .map_err(|err| format!("Invalid DeepSeek Harness profile package.json: {err}"))?;
    Ok(Some(parsed))
}

fn installed_package_dir(profile_dir: &Path, package_name: &str) -> PathBuf {
    let mut dir = profile_dir.join("node_modules");
    for segment in package_name.split('/') {
        dir.push(segment);
    }
    dir
}

#[derive(Default)]
struct InstalledPkgMeta {
    version: Option<String>,
    display_name: Option<String>,
    description: Option<String>,
    install_path: Option<String>,
    author: Option<String>,
    homepage: Option<String>,
    repository_url: Option<String>,
    license: Option<String>,
}

fn pick_localized_text(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    let obj = value.as_object()?;
    let prefer_zh = sys_locale::get_locale()
        .map(|loc| loc.to_ascii_lowercase().starts_with("zh"))
        .unwrap_or(false);
    let keys: &[&str] = if prefer_zh {
        &["zh", "zh-cn", "zh-hans", "en"]
    } else {
        &["en", "zh", "zh-cn"]
    };
    for key in keys {
        if let Some(s) = obj
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_string());
        }
    }
    obj.values()
        .find_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
}

fn read_installed_pkg_meta(profile_dir: &Path, package_name: &str) -> InstalledPkgMeta {
    let dir = installed_package_dir(profile_dir, package_name);
    let pkg_json = dir.join("package.json");
    let Ok(raw) = std::fs::read_to_string(&pkg_json) else {
        return InstalledPkgMeta::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return InstalledPkgMeta::default();
    };
    let dsh_meta = value
        .get("dsh")
        .and_then(|d| d.get("bundle").or_else(|| d.get("meta")));
    let display_name = dsh_meta
        .and_then(|m| m.get("title"))
        .and_then(pick_localized_text)
        .filter(|title| title != package_name);
    let description = dsh_meta
        .and_then(|m| m.get("description"))
        .and_then(pick_localized_text)
        .or_else(|| str_field(&value, "description"));
    let repository_url = value
        .get("repository")
        .and_then(|r| r.as_str().or_else(|| r.get("url").and_then(Value::as_str)))
        .and_then(clean_http_url);
    InstalledPkgMeta {
        version: str_field(&value, "version"),
        display_name,
        description,
        install_path: Some(dir.to_string_lossy().into_owned()),
        author: author_field(&value, "author"),
        homepage: str_field(&value, "homepage").and_then(|u| clean_http_url(&u)),
        repository_url,
        license: str_field(&value, "license"),
    }
}

fn clean_spec_version(spec: &str) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("link:")
        || trimmed.starts_with("file:")
        || trimmed.starts_with("catalog:")
        || trimmed.starts_with("git+")
        || trimmed.starts_with("github:")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
    {
        return None;
    }
    Some(
        trimmed
            .trim_start_matches(['^', '~', '=', '>', '<', ' '])
            .to_string(),
    )
    .filter(|s| !s.is_empty())
}

// ───────────────────────────── 参数校验 ─────────────────────────────

/// 合法 npm 包名（`foo` 或 `@scope/foo`，兼容 DSH 官方包名规则）。
pub(super) fn validate_installed_id(id: &str) -> Result<(), String> {
    if is_dsh_package_name(id) {
        Ok(())
    } else {
        Err(format!("Invalid DeepSeek Harness plugin id: {id}"))
    }
}

fn is_dsh_package_name(id: &str) -> bool {
    if id.is_empty() || id.len() > 214 || id.starts_with('-') {
        return false;
    }
    is_package_name(id)
}

/// 从 `name@version` 提取包名与版本（兼容 scoped `@scope/name@1.2.3`）。
fn split_npm_spec(spec: &str) -> (&str, Option<&str>) {
    let version_at = if let Some(rest) = spec.strip_prefix('@') {
        rest.find('@').map(|idx| idx + 1)
    } else {
        spec.find('@')
    };
    match version_at {
        Some(idx) => (&spec[..idx], Some(&spec[idx + 1..])),
        None => (spec, None),
    }
}

fn is_hex_commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn is_valid_git_install_spec(spec: &str) -> bool {
    let Some(rest) = spec.strip_prefix("git+https://") else {
        return false;
    };
    let Some((repo_part, fragment)) = rest.split_once('#') else {
        return false;
    };
    if repo_part.is_empty() || repo_part.chars().any(char::is_whitespace) {
        return false;
    }
    let Ok(url) = Url::parse(&format!("https://{repo_part}")) else {
        return false;
    };
    if url.username() != "" || url.password().is_some() || url.query().is_some() {
        return false;
    }
    match fragment.split_once("&path:/") {
        Some((commit, subpath)) => {
            is_hex_commit(commit)
                && !subpath.is_empty()
                && subpath.split('/').all(|seg| {
                    !seg.is_empty()
                        && seg != "."
                        && seg != ".."
                        && seg.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '+' | '-')
                        })
                })
        }
        None => is_hex_commit(fragment),
    }
}

/// 安装参数：接受 npm 包名、`name@version`、`name@latest` 或官方 `format: 1` 构造的 Git commit spec。
pub(super) fn validate_install_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed != id
        || trimmed.is_empty()
        || trimmed.len() > MAX_SOURCE_LEN
        || trimmed.starts_with('-')
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(format!("Invalid DeepSeek Harness plugin source: {id}"));
    }
    if is_valid_git_install_spec(trimmed) {
        return Ok(());
    }
    let (pkg, ver) = split_npm_spec(trimmed);
    if !is_dsh_package_name(pkg) {
        return Err(format!("Invalid DeepSeek Harness plugin source: {id}"));
    }
    if let Some(ver) = ver {
        if ver.is_empty()
            || !ver
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
        {
            return Err(format!("Invalid DeepSeek Harness plugin version: {id}"));
        }
    }
    Ok(())
}

/// 校验并规范化 DSH `format: 1` 索引 URL：
/// - 必须为绝对 `https://` URL（本机 `localhost` / `127.0.0.1` / `[::1]` 允许 `http://`）；
/// - 禁止包含用户名、密码或 `#` 片段。
pub(super) fn validate_marketplace_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SOURCE_LEN
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!("Invalid DSH plugin index URL: {raw}"));
    }
    let url = Url::parse(trimmed).map_err(|_| format!("Invalid DSH plugin index URL: {raw}"))?;
    let scheme = url.scheme();
    let is_local_host = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if scheme != "https" && !(scheme == "http" && is_local_host) {
        return Err(
            "DSH plugin index URL must use https:// (http:// is allowed only for localhost)"
                .to_string(),
        );
    }
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(
            "DSH plugin index URL must not include credentials or a # fragment".to_string(),
        );
    }
    Ok(url.to_string())
}

// ───────────────────────────── SemVer 与 engines.dsh ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Num(u64),
    Alpha(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (PreId::Num(a), PreId::Num(b)) => a.cmp(b),
            (PreId::Num(_), PreId::Alpha(_)) => std::cmp::Ordering::Less,
            (PreId::Alpha(_), PreId::Num(_)) => std::cmp::Ordering::Greater,
            (PreId::Alpha(a), PreId::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl SemVer {
    fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let without_build = s.split('+').next()?;
        let (core, pre_str) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };
        let mut nums = core.split('.');
        let major = parse_numeric_id(nums.next()?)?;
        let minor = parse_numeric_id(nums.next()?)?;
        let patch = parse_numeric_id(nums.next()?)?;
        if nums.next().is_some() {
            return None;
        }
        let pre = match pre_str {
            None => Vec::new(),
            Some(p) => {
                if p.is_empty() {
                    return None;
                }
                let mut parts = Vec::new();
                for seg in p.split('.') {
                    if seg.is_empty() || !seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    {
                        return None;
                    }
                    if seg.bytes().all(|b| b.is_ascii_digit()) {
                        parts.push(PreId::Num(parse_numeric_id(seg)?));
                    } else {
                        parts.push(PreId::Alpha(seg.to_string()));
                    }
                }
                parts
            }
        };
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

fn parse_numeric_id(s: &str) -> Option<u64> {
    if s.is_empty() || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse::<u64>().ok()
}

fn parse_partial_version(raw: &str) -> Option<(SemVer, usize)> {
    let cleaned = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    if let Some(exact) = SemVer::parse(cleaned) {
        return Some((exact, 3));
    }
    let parts: Vec<&str> = cleaned.split('.').collect();
    match parts.as_slice() {
        [maj] => Some((
            SemVer {
                major: parse_numeric_id(maj)?,
                minor: 0,
                patch: 0,
                pre: Vec::new(),
            },
            1,
        )),
        [maj, min] => Some((
            SemVer {
                major: parse_numeric_id(maj)?,
                minor: parse_numeric_id(min)?,
                patch: 0,
                pre: Vec::new(),
            },
            2,
        )),
        _ => None,
    }
}

fn matches_comparator(version: &SemVer, comp: &str) -> bool {
    let comp = comp.trim();
    if comp.is_empty() || comp == "*" || comp.eq_ignore_ascii_case("x") {
        return true;
    }
    if let Some(rest) = comp.strip_prefix(">=") {
        return parse_partial_version(rest).is_some_and(|(v, _)| version >= &v);
    }
    if let Some(rest) = comp.strip_prefix("<=") {
        return parse_partial_version(rest).is_some_and(|(v, _)| version <= &v);
    }
    if let Some(rest) = comp.strip_prefix('>') {
        return parse_partial_version(rest).is_some_and(|(v, _)| version > &v);
    }
    if let Some(rest) = comp.strip_prefix('<') {
        return parse_partial_version(rest).is_some_and(|(v, _)| version < &v);
    }
    if let Some(rest) = comp.strip_prefix('^') {
        let Some((base, _)) = parse_partial_version(rest) else {
            return false;
        };
        let upper = if base.major > 0 {
            SemVer {
                major: base.major + 1,
                minor: 0,
                patch: 0,
                pre: vec![PreId::Num(0)],
            }
        } else if base.minor > 0 {
            SemVer {
                major: 0,
                minor: base.minor + 1,
                patch: 0,
                pre: vec![PreId::Num(0)],
            }
        } else {
            SemVer {
                major: 0,
                minor: 0,
                patch: base.patch + 1,
                pre: vec![PreId::Num(0)],
            }
        };
        return version >= &base && version < &upper;
    }
    if let Some(rest) = comp.strip_prefix('~') {
        let Some((base, precision)) = parse_partial_version(rest) else {
            return false;
        };
        let upper = if precision == 1 {
            SemVer {
                major: base.major + 1,
                minor: 0,
                patch: 0,
                pre: vec![PreId::Num(0)],
            }
        } else {
            SemVer {
                major: base.major,
                minor: base.minor + 1,
                patch: 0,
                pre: vec![PreId::Num(0)],
            }
        };
        return version >= &base && version < &upper;
    }
    let rest = comp.strip_prefix('=').unwrap_or(comp);
    if let Some((base, precision)) = parse_partial_version(rest) {
        return match precision {
            1 => version.major == base.major,
            2 => version.major == base.major && version.minor == base.minor,
            _ => version == &base,
        };
    }
    true
}

/// 检查运行时版本是否满足 `engines.dsh`（与 DSH `semver.satisfies(runtime, range, { includePrerelease: true })` 一致）。
pub(super) fn satisfies_dsh_range(runtime: &str, range: &str) -> bool {
    let Some(version) = SemVer::parse(runtime) else {
        return true;
    };
    let trimmed = range.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return true;
    }
    trimmed.split("||").any(|clause| {
        let clause = clause.trim();
        if clause.is_empty() {
            return false;
        }
        // 支持 "1.0.0 - 2.0.0" 区间语法
        if let Some((left, right)) = clause.split_once(" - ") {
            return matches_comparator(&version, &format!(">={}", left.trim()))
                && matches_comparator(&version, &format!("<={}", right.trim()));
        }
        clause
            .split_whitespace()
            .all(|token| matches_comparator(&version, token))
    })
}

fn cached_dsh_version() -> Option<String> {
    static VERSION_CACHE: OnceLock<Mutex<Option<Option<String>>>> = OnceLock::new();
    let lock = VERSION_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }
    let detected = run_cli(PluginApp::Dsh, &["--version"], VERSION_TIMEOUT)
        .ok()
        .filter(|out| out.success)
        .and_then(|out| {
            out.stdout
                .split_whitespace()
                .find_map(|tok| SemVer::parse(tok).map(|_| tok.trim_start_matches('v').to_string()))
        });
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(detected.clone());
    }
    detected
}

// ───────────────────────────── 官方 format: 1 索引解析 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum MarketVersionSource {
    Npm {
        registry: Option<String>,
    },
    Git {
        url: String,
        commit: String,
        path: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct MarketVersionRecord {
    version: String,
    semver: SemVer,
    publish_timestamp: i64,
    source: MarketVersionSource,
    engines_dsh: Option<String>,
}

#[derive(Debug, Clone)]
struct MarketPluginRecord {
    name: String,
    title: Option<String>,
    description: Option<String>,
    category: Option<String>,
    author: Option<String>,
    homepage: Option<String>,
    repository_url: Option<String>,
    downloads: Option<u64>,
    stars: Option<u64>,
    tags: Vec<String>,
    versions: Vec<MarketVersionRecord>,
}

#[derive(Debug, Clone)]
struct ParsedMarketIndex {
    title: String,
    plugins: Vec<MarketPluginRecord>,
}

fn market_install_target(name: &str, version: &MarketVersionRecord) -> (String, Option<String>) {
    match &version.source {
        MarketVersionSource::Npm { registry } => {
            (format!("{name}@{}", version.version), registry.clone())
        }
        MarketVersionSource::Git { url, commit, path } => {
            let repo = if url.ends_with(".git") {
                url.clone()
            } else {
                format!("{url}.git")
            };
            let spec = match path {
                Some(dir) => format!("git+{repo}#{commit}&path:/{dir}"),
                None => format!("git+{repo}#{commit}"),
            };
            (spec, None)
        }
    }
}

fn validate_localized_field(value: &Value, path: &str) -> Result<String, String> {
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(format!("{path} must be a non-empty string"));
        }
        return Ok(trimmed.to_string());
    }
    let Some(obj) = value.as_object() else {
        return Err(format!("{path} must be a string or localized object"));
    };
    let Some(en) = obj.get("en").and_then(Value::as_str).map(str::trim) else {
        return Err(format!("{path} must contain an 'en' entry"));
    };
    if en.is_empty() {
        return Err(format!("{path}.en must be a non-empty string"));
    }
    Ok(pick_localized_text(value).unwrap_or_else(|| en.to_string()))
}

fn parse_version_source(value: &Value, path: &str) -> Result<MarketVersionSource, String> {
    let Some(obj) = value.as_object() else {
        return Err(format!("{path} must be an object"));
    };
    let Some(kind) = obj.get("type").and_then(Value::as_str) else {
        return Err(format!("{path}.type is required"));
    };
    match kind {
        "npm" => {
            let registry = match obj.get("registry") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => {
                    let parsed = Url::parse(s.trim())
                        .map_err(|_| format!("{path}.registry must be a valid http(s) URL"))?;
                    if !matches!(parsed.scheme(), "http" | "https")
                        || !parsed.username().is_empty()
                        || parsed.password().is_some()
                    {
                        return Err(format!("{path}.registry must be a clean http(s) URL"));
                    }
                    Some(parsed.to_string())
                }
                Some(_) => return Err(format!("{path}.registry must be a string")),
            };
            Ok(MarketVersionSource::Npm { registry })
        }
        "git" => {
            let Some(raw_url) = obj.get("url").and_then(Value::as_str).map(str::trim) else {
                return Err(format!("{path}.url is required for git source"));
            };
            let parsed =
                Url::parse(raw_url).map_err(|_| format!("{path}.url must be a valid https URL"))?;
            if parsed.scheme() != "https"
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(format!("{path}.url must be a clean https URL"));
            }
            let Some(commit) = obj.get("commit").and_then(Value::as_str).map(str::trim) else {
                return Err(format!("{path}.commit is required for git source"));
            };
            if !is_hex_commit(commit) {
                return Err(format!(
                    "{path}.commit must be a 40-character lowercase hex SHA"
                ));
            }
            let subpath = match obj.get("path") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => {
                    let trimmed = s.trim().trim_matches('/');
                    if trimmed.is_empty()
                        || !trimmed.split('/').all(|seg| {
                            !seg.is_empty()
                                && seg != "."
                                && seg != ".."
                                && seg.chars().all(|c| {
                                    c.is_ascii_alphanumeric()
                                        || matches!(c, '.' | '_' | '@' | '+' | '-')
                                })
                        })
                    {
                        return Err(format!("{path}.path is invalid"));
                    }
                    Some(trimmed.to_string())
                }
                Some(_) => return Err(format!("{path}.path must be a string")),
            };
            Ok(MarketVersionSource::Git {
                url: raw_url.to_string(),
                commit: commit.to_string(),
                path: subpath,
            })
        }
        other => Err(format!("{path}.type '{other}' is unsupported")),
    }
}

/// 按 DSH 官方 `@deepseek-ai/dsh-plugin-market-index` `format: 1` 规范解析并校验索引文档。
fn parse_format1_index(value: &Value) -> Result<ParsedMarketIndex, String> {
    let Some(root) = value.as_object() else {
        return Err("DSH plugin index root must be a JSON object".to_string());
    };
    if root.get("format").and_then(Value::as_u64) != Some(1) {
        return Err("DSH plugin index $.format must be 1".to_string());
    }
    let title = match root.get("title") {
        Some(v) => validate_localized_field(v, "$.title")?,
        None => return Err("DSH plugin index $.title is required".to_string()),
    };

    let mut category_titles: HashMap<String, String> = HashMap::new();
    let mut label_titles: HashMap<String, String> = HashMap::new();
    if let Some(meta) = root.get("metadata") {
        if let Some(categories) = meta.get("categories").and_then(Value::as_object) {
            for (id, entry) in categories {
                if let Some(title_val) = entry.get("title") {
                    if let Ok(label) = validate_localized_field(
                        title_val,
                        &format!("$.metadata.categories.{id}.title"),
                    ) {
                        category_titles.insert(id.clone(), label);
                    }
                }
            }
        }
        if let Some(labels) = meta.get("labels").and_then(Value::as_object) {
            for (id, entry) in labels {
                if let Some(title_val) = entry.get("title") {
                    if let Ok(label) =
                        validate_localized_field(title_val, &format!("$.metadata.labels.{id}.title"))
                    {
                        label_titles.insert(id.clone(), label);
                    }
                }
            }
        }
    }

    let Some(raw_plugins) = root.get("plugins").and_then(Value::as_array) else {
        return Err("DSH plugin index $.plugins must be an array".to_string());
    };

    let mut seen_names = HashSet::new();
    let mut plugins = Vec::with_capacity(raw_plugins.len());
    for (idx, item) in raw_plugins.iter().enumerate() {
        let base_path = format!("$.plugins[{idx}]");
        let Some(obj) = item.as_object() else {
            return Err(format!("{base_path} must be an object"));
        };
        let Some(name) = obj.get("name").and_then(Value::as_str).map(str::trim) else {
            return Err(format!("{base_path}.name is required"));
        };
        if !is_dsh_package_name(name) {
            return Err(format!(
                "{base_path}.name '{name}' is not a valid npm package name"
            ));
        }
        if !seen_names.insert(name.to_string()) {
            return Err(format!("{base_path}.name duplicates '{name}'"));
        }

        let plugin_title = match obj.get("title") {
            None | Some(Value::Null) => None,
            Some(v) => Some(validate_localized_field(v, &format!("{base_path}.title"))?),
        };
        let description = match obj.get("description") {
            None | Some(Value::Null) => None,
            Some(v) => Some(validate_localized_field(
                v,
                &format!("{base_path}.description"),
            )?),
        };
        let plugin_meta = obj.get("metadata");
        let category = plugin_meta
            .and_then(|m| m.get("category"))
            .and_then(Value::as_str)
            .map(|cat_id| {
                category_titles
                    .get(cat_id)
                    .cloned()
                    .unwrap_or_else(|| cat_id.to_string())
            });
        let author = obj
            .get("author")
            .and_then(|a| {
                a.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });
        let homepage = obj
            .get("homepage")
            .and_then(Value::as_str)
            .and_then(clean_http_url);
        let repository_url = obj
            .get("repository")
            .and_then(|r| r.get("url").and_then(Value::as_str).or_else(|| r.as_str()))
            .and_then(clean_http_url);

        let sort_keys = plugin_meta
            .and_then(|m| m.get("sortKeys"))
            .and_then(Value::as_object);
        let pick_sort_u64 = |candidates: &[&str]| -> Option<u64> {
            let map = sort_keys?;
            for key in candidates {
                if let Some(val) = map.get(*key).and_then(Value::as_u64).filter(|&n| n > 0) {
                    return Some(val);
                }
            }
            None
        };
        let downloads = pick_sort_u64(&[
            "downloads_30d",
            "downloads",
            "monthly_downloads",
            "downloads_7d",
            "weekly_downloads",
            "installs",
        ]);
        let stars = pick_sort_u64(&["github_stars", "stars"]);

        let mut tags = Vec::new();
        let mut seen_tags = HashSet::new();
        if let Some(labels) = plugin_meta
            .and_then(|m| m.get("labels"))
            .and_then(Value::as_array)
        {
            for lbl in labels {
                if let Some(id) = lbl.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let display = label_titles
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| id.to_string());
                    if seen_tags.insert(display.to_ascii_lowercase()) && tags.len() < 5 {
                        tags.push(display);
                    }
                }
            }
        }
        if let Some(keywords) = plugin_meta
            .and_then(|m| m.get("keywords"))
            .and_then(Value::as_array)
        {
            for kw in keywords {
                if let Some(s) = kw.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    if seen_tags.insert(s.to_ascii_lowercase()) && tags.len() < 5 {
                        tags.push(s.to_string());
                    }
                }
            }
        }

        let Some(raw_versions) = obj.get("versions").and_then(Value::as_array) else {
            return Err(format!("{base_path}.versions must be a non-empty array"));
        };
        if raw_versions.is_empty() {
            return Err(format!("{base_path}.versions must be a non-empty array"));
        }
        let mut seen_versions = HashSet::new();
        let mut versions = Vec::with_capacity(raw_versions.len());
        for (v_idx, raw_ver) in raw_versions.iter().enumerate() {
            let v_path = format!("{base_path}.versions[{v_idx}]");
            let Some(v_obj) = raw_ver.as_object() else {
                return Err(format!("{v_path} must be an object"));
            };
            let Some(ver_str) = v_obj.get("version").and_then(Value::as_str).map(str::trim) else {
                return Err(format!("{v_path}.version is required"));
            };
            let Some(parsed_sem) = SemVer::parse(ver_str) else {
                return Err(format!(
                    "{v_path}.version '{ver_str}' must be an exact SemVer"
                ));
            };
            if !seen_versions.insert(ver_str.to_string()) {
                return Err(format!("{v_path}.version duplicates '{ver_str}'"));
            }
            let Some(ts) = v_obj.get("publishTimestamp").and_then(Value::as_i64) else {
                return Err(format!(
                    "{v_path}.publishTimestamp must be an integer Unix timestamp"
                ));
            };
            if !(0..MAX_PUBLISH_TIMESTAMP).contains(&ts) {
                return Err(format!("{v_path}.publishTimestamp is out of range"));
            }
            let Some(raw_source) = v_obj.get("source") else {
                return Err(format!("{v_path}.source is required"));
            };
            let source = parse_version_source(raw_source, &format!("{v_path}.source"))?;
            let engines_dsh = v_obj
                .get("engines")
                .and_then(|e| e.get("dsh"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            versions.push(MarketVersionRecord {
                version: ver_str.to_string(),
                semver: parsed_sem,
                publish_timestamp: ts,
                source,
                engines_dsh,
            });
        }
        // 按 SemVer 降序排列（与官方 parseMarketIndex 一致）
        versions.sort_by(|a, b| b.semver.cmp(&a.semver));

        plugins.push(MarketPluginRecord {
            name: name.to_string(),
            title: plugin_title,
            description,
            category,
            author,
            homepage,
            repository_url,
            downloads,
            stars,
            tags,
            versions,
        });
    }

    Ok(ParsedMarketIndex { title, plugins })
}

/// 按官方推荐策略选出最佳版本：
/// 1) 与当前 DSH 兼容且非预发布的最高版本；
/// 2) 其次与当前 DSH 兼容的最高预发布版本；
/// 3) 均不兼容时返回最高版本并标为 `compatible = false`。
fn pick_recommended_version<'a>(
    versions: &'a [MarketVersionRecord],
    runtime_version: Option<&str>,
) -> Option<(&'a MarketVersionRecord, bool)> {
    let is_compat = |ver: &MarketVersionRecord| match (runtime_version, ver.engines_dsh.as_deref())
    {
        (Some(rt), Some(range)) => satisfies_dsh_range(rt, range),
        _ => true,
    };
    if let Some(stable) = versions
        .iter()
        .find(|v| !v.semver.is_prerelease() && is_compat(v))
    {
        return Some((stable, true));
    }
    if let Some(pre) = versions.iter().find(|v| is_compat(v)) {
        return Some((pre, true));
    }
    versions.first().map(|v| (v, false))
}

// ───────────────────────────── 市场索引缓存与网络拉取 ─────────────────────────────

struct CachedIndex {
    parsed: ParsedMarketIndex,
    fetched_at: Instant,
}

fn index_cache() -> &'static Mutex<HashMap<String, CachedIndex>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedIndex>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 记录目录中带非默认 npm registry 的安装 spec，安装时自动附带 `--registry`。
fn install_registry_map() -> &'static Mutex<HashMap<String, String>> {
    static MAP: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remember_install_registry(spec: &str, registry: Option<&str>) {
    let Some(reg) = registry else {
        return;
    };
    if let Ok(mut map) = install_registry_map().lock() {
        map.insert(spec.to_string(), reg.to_string());
    }
}

fn lookup_install_registry(spec: &str) -> Option<String> {
    install_registry_map()
        .lock()
        .ok()
        .and_then(|map| map.get(spec).cloned())
}

fn clear_index_cache() {
    if let Ok(mut cache) = index_cache().lock() {
        cache.clear();
    }
}

async fn fetch_index_async(url: &str) -> Result<ParsedMarketIndex, String> {
    let client = crate::proxy::http_client::no_redirect_for_url(url)?;
    let mut response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(INDEX_FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|err| format!("Failed to fetch DSH plugin index ({url}): {err}"))?;

    let status = response.status();
    if status.is_redirection() {
        return Err(format!(
            "DSH plugin index rejected redirect ({status}): {url}"
        ));
    }
    if !status.is_success() {
        return Err(format!(
            "Failed to fetch DSH plugin index ({status}): {url}"
        ));
    }
    if let Some(len) = response.content_length() {
        if len as usize > MAX_INDEX_BYTES {
            return Err(format!(
                "DSH plugin index exceeds {} MiB limit: {url}",
                MAX_INDEX_BYTES / (1024 * 1024)
            ));
        }
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| format!("Failed to read DSH plugin index ({url}): {err}"))?
    {
        if body.len() + chunk.len() > MAX_INDEX_BYTES {
            return Err(format!(
                "DSH plugin index exceeds {} MiB limit: {url}",
                MAX_INDEX_BYTES / (1024 * 1024)
            ));
        }
        body.extend_from_slice(&chunk);
    }

    let value: Value = serde_json::from_slice(&body)
        .map_err(|err| format!("Invalid JSON in DSH plugin index ({url}): {err}"))?;
    parse_format1_index(&value)
}

fn load_index(url: &str, force_refresh: bool) -> Result<ParsedMarketIndex, String> {
    if !force_refresh {
        if let Ok(cache) = index_cache().lock() {
            if let Some(entry) = cache.get(url) {
                if entry.fetched_at.elapsed() < INDEX_CACHE_TTL {
                    return Ok(entry.parsed.clone());
                }
            }
        }
    }
    let parsed = crate::runtime::block_on(fetch_index_async(url))?;
    if let Ok(mut cache) = index_cache().lock() {
        cache.insert(
            url.to_string(),
            CachedIndex {
                parsed: parsed.clone(),
                fetched_at: Instant::now(),
            },
        );
    }
    Ok(parsed)
}

/// 为自定义索引 URL 生成稳定、唯一且满足 `validate_marketplace_name`（`is_name_segment`）的名称。
pub(super) fn marketplace_name_for_url(url: &str, used: &HashSet<String>) -> String {
    if url == DEFAULT_MARKETPLACE_URL {
        return DEFAULT_MARKETPLACE_NAME.to_string();
    }
    let base = Url::parse(url)
        .ok()
        .and_then(|parsed| {
            let host = parsed.host_str()?.trim_start_matches("www.");
            let path_slug = parsed
                .path_segments()
                .map(|segs| {
                    segs.filter(|s| {
                        !s.is_empty()
                            && !s.eq_ignore_ascii_case("index.json")
                            && !s.eq_ignore_ascii_case("main")
                    })
                    .take(2)
                    .collect::<Vec<_>>()
                    .join("-")
                })
                .unwrap_or_default();
            let raw = if path_slug.is_empty() {
                host.to_string()
            } else {
                format!("{host}-{path_slug}")
            };
            let cleaned: String = raw
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let trimmed = cleaned.trim_matches(|c| !char::is_ascii_alphanumeric(&c));
            (!trimmed.is_empty()).then(|| trimmed.chars().take(48).collect::<String>())
        })
        .filter(|candidate| is_name_segment(candidate))
        .unwrap_or_else(|| "dsh-index".to_string());

    if !used.contains(&base) {
        return base;
    }
    for n in 2..=999 {
        let candidate = format!("{base}-{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    format!("{base}-extra")
}

/// 返回当前 profile 的全部市场列表（内置默认源 + `cordis.patch.yml` 中的用户自定义源）。
fn resolve_marketplaces(profile: &str) -> Result<Vec<PluginMarketplace>, String> {
    let custom_urls =
        crate::dsh_config::read_profile_market_indexes(profile).map_err(|err| err.to_string())?;
    let mut result = Vec::with_capacity(1 + custom_urls.len());
    let mut used_names = HashSet::new();
    let mut seen_urls = HashSet::new();

    used_names.insert(DEFAULT_MARKETPLACE_NAME.to_string());
    seen_urls.insert(DEFAULT_MARKETPLACE_URL.to_string());
    result.push(PluginMarketplace {
        name: DEFAULT_MARKETPLACE_NAME.to_string(),
        source: Some(DEFAULT_MARKETPLACE_URL.to_string()),
        location: None,
        removable: false,
    });

    for url in custom_urls {
        let normalized = validate_marketplace_url(&url).unwrap_or(url);
        if !seen_urls.insert(normalized.clone()) {
            continue;
        }
        let name = marketplace_name_for_url(&normalized, &used_names);
        used_names.insert(name.clone());
        result.push(PluginMarketplace {
            name,
            source: Some(normalized),
            location: Some(
                crate::dsh_config::profile_path(profile)
                    .to_string_lossy()
                    .into_owned(),
            ),
            removable: true,
        });
    }
    Ok(result)
}

fn format_timestamp(ts: i64) -> Option<String> {
    Utc.timestamp_opt(ts, 0).single().map(|dt| dt.to_rfc3339())
}

fn entries_from_index(
    marketplace_name: &str,
    index: &ParsedMarketIndex,
    runtime_version: Option<&str>,
) -> Vec<PluginEntry> {
    index
        .plugins
        .iter()
        .filter(|plugin| !is_hidden_bundle(&plugin.name))
        .filter_map(|plugin| {
            let (recommended, compatible) =
                pick_recommended_version(&plugin.versions, runtime_version)?;
            let (install_spec, registry) = market_install_target(&plugin.name, recommended);
            remember_install_registry(&install_spec, registry.as_deref());
            let display_name = plugin.title.clone().filter(|title| title != &plugin.name);
            Some(PluginEntry {
                id: install_spec,
                name: plugin.name.clone(),
                marketplace: marketplace_name.to_string(),
                display_name,
                version: Some(recommended.version.clone()),
                description: plugin.description.clone(),
                category: plugin.category.clone(),
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                installable: compatible,
                installed_id: Some(plugin.name.clone()),
                catalog_id: None,
                install_path: None,
                updated_at: format_timestamp(recommended.publish_timestamp),
                author: plugin.author.clone(),
                downloads: plugin.downloads,
                stars: plugin.stars,
                homepage: plugin.homepage.clone(),
                repository_url: plugin.repository_url.clone(),
                license: None,
                tags: plugin.tags.clone(),
            })
        })
        .collect()
}

// ───────────────────────────── pnpm 解析与兜底 ─────────────────────────────

const PNPM_BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(120);

fn dir_has_executable(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    for name in names {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn pnpm_executable_names() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &["pnpm.cmd", "pnpm.exe", "pnpm.bat"]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &["pnpm"]
    }
}

fn npm_executable_names() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &["npm.cmd", "npm.exe", "npm.bat"]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &["npm"]
    }
}

fn effective_path_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    let raw = crate::tool_runtime::environment::effective_path_string();
    #[cfg(not(target_os = "windows"))]
    let raw = {
        let inherited = std::env::var_os("PATH")
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        match crate::tool_runtime::environment::cached_login_shell_path() {
            Some(login) => crate::tool_runtime::environment::merge_path_segments(&login, &inherited),
            None => inherited,
        }
    };
    std::env::split_paths(&raw)
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

fn common_pnpm_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(pnpm_home) = std::env::var_os("PNPM_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(pnpm_home));
    }
    let home = crate::config::get_home_dir();
    #[cfg(target_os = "windows")]
    {
        if let Some(local_data) = dirs::data_local_dir() {
            dirs.push(local_data.join("pnpm"));
        }
        if let Some(roaming) = dirs::data_dir() {
            dirs.push(roaming.join("npm"));
        }
        dirs.push(home.join(".pnpm-global").join("bin"));
        dirs.push(PathBuf::from(r"C:\Program Files\nodejs"));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(home.join("Library").join("pnpm"));
        dirs.push(home.join(".local").join("share").join("pnpm"));
        dirs.push(home.join(".pnpm-global").join("bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        dirs.push(home.join(".local").join("share").join("pnpm"));
        dirs.push(home.join(".pnpm-global").join("bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

fn managed_pnpm_root_dir() -> PathBuf {
    crate::config::get_app_config_dir()
        .join("runtime")
        .join("dsh-pnpm")
}

fn find_npm_executable() -> Option<PathBuf> {
    let names = npm_executable_names();
    for dir in effective_path_dirs() {
        if let Some(found) = dir_has_executable(&dir, names) {
            return Some(found);
        }
    }
    for dir in common_pnpm_dirs() {
        if let Some(found) = dir_has_executable(&dir, names) {
            return Some(found);
        }
    }
    None
}

fn bootstrap_managed_pnpm(root_dir: &Path) -> Result<PathBuf, String> {
    let bin_dir = root_dir.join("node_modules").join(".bin");
    if dir_has_executable(&bin_dir, pnpm_executable_names()).is_some() {
        return Ok(bin_dir);
    }

    let npm_path = find_npm_executable()
        .ok_or_else(|| "npm was not found while provisioning pnpm for DSH".to_string())?;
    std::fs::create_dir_all(root_dir)
        .map_err(|e| format!("Failed to create managed pnpm directory: {e}"))?;

    let npm_dir = npm_path.parent().map(Path::to_path_buf);
    let prefix = root_dir.to_string_lossy().into_owned();

    let mut cmd = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let is_cmd = npm_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
            let mut c = if is_cmd {
                let mut shell = std::process::Command::new("cmd");
                let npm_str = npm_path.to_string_lossy();
                let clean_npm = npm_str.strip_prefix(r"\\?\").unwrap_or(&npm_str);
                let clean_prefix = prefix.strip_prefix(r"\\?\").unwrap_or(&prefix);
                shell.raw_arg(format!(
                    "/C call \"{clean_npm}\" install --no-audit --no-fund --prefix \"{clean_prefix}\" pnpm"
                ));
                shell
            } else {
                let mut direct = std::process::Command::new(&npm_path);
                direct.args(["install", "--no-audit", "--no-fund", "--prefix", &prefix, "pnpm"]);
                direct
            };
            let current = crate::tool_runtime::environment::effective_path_string();
            let merged = match npm_dir.as_ref() {
                Some(d) => format!("{};{current}", d.display()),
                None => current,
            };
            c.env("PATH", merged);
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            c
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut c = std::process::Command::new(&npm_path);
            c.args(["install", "--no-audit", "--no-fund", "--prefix", &prefix, "pnpm"]);
            let inherited = std::env::var_os("PATH")
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_default();
            let login = crate::tool_runtime::environment::cached_login_shell_path();
            let base = match login {
                Some(l) => crate::tool_runtime::environment::merge_path_segments(&l, &inherited),
                None => inherited,
            };
            let merged = match npm_dir.as_ref() {
                Some(d) => format!("{}:{base}", d.display()),
                None => base,
            };
            c.env("PATH", merged);
            c
        }
    };

    cmd.current_dir(root_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn npm to install pnpm: {e}"))?;
    let deadline =
        crate::tool_runtime::process::CommandDeadline::from_timeout(Some(PNPM_BOOTSTRAP_TIMEOUT));
    let output = crate::tool_runtime::process::wait_child_output(child, deadline)?;
    if !output.status.success() {
        let stderr = crate::tool_runtime::output::decode_command_output(&output.stderr);
        let stdout = crate::tool_runtime::output::decode_command_output(&output.stdout);
        return Err(format!(
            "Failed to provision local pnpm via npm: {}",
            if !stderr.trim().is_empty() {
                stderr.trim()
            } else {
                stdout.trim()
            }
        ));
    }
    if dir_has_executable(&bin_dir, pnpm_executable_names()).is_some() {
        Ok(bin_dir)
    } else {
        Err("npm finished installing pnpm but pnpm executable was not created".to_string())
    }
}

/// 确保 DSH 执行 `plugin add|remove|update` 时能够找到 `pnpm`：
/// 1) 已在有效 PATH 中 → 返回 `None`（无需额外注入）；
/// 2) 存在于常见 pnpm 目录或 Agent Party 私有运行时缓存目录 → 返回该目录用于前置 PATH；
/// 3) 本机完全未安装 pnpm（例如仅装了 Node.js + `npm i -g @deepseek-ai/dsh` 的干净环境）→
///    自动通过 `npm` 安装私有 `pnpm` 到 `<app_config_dir>/runtime/dsh-pnpm` 并注入其 `.bin` 目录。
fn ensure_dsh_pnpm_path_prefix() -> Option<String> {
    if crate::tool_runtime::environment::tool_runs_in_wsl("dsh") {
        return None;
    }
    let names = pnpm_executable_names();
    if effective_path_dirs()
        .iter()
        .any(|dir| dir_has_executable(dir, names).is_some())
    {
        return None;
    }
    for dir in common_pnpm_dirs() {
        if dir_has_executable(&dir, names).is_some() {
            return Some(dir.to_string_lossy().into_owned());
        }
    }

    let managed_root = managed_pnpm_root_dir();
    let managed_bin = managed_root.join("node_modules").join(".bin");
    if dir_has_executable(&managed_bin, names).is_some() {
        return Some(managed_bin.to_string_lossy().into_owned());
    }

    static BOOTSTRAP_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = BOOTSTRAP_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    match bootstrap_managed_pnpm(&managed_root) {
        Ok(bin_dir) => {
            log::info!("Provisioned managed pnpm for DSH at {}", bin_dir.display());
            Some(bin_dir.to_string_lossy().into_owned())
        }
        Err(err) => {
            log::warn!("Could not auto-provision pnpm for DSH: {err}");
            None
        }
    }
}

fn run_dsh_plugin_cli(args: &[&str], timeout: Duration) -> Result<CliOutput, String> {
    let extra_env: Vec<(&'static str, String)> = ensure_dsh_pnpm_path_prefix()
        .into_iter()
        .map(|path| ("PATH", path))
        .collect();
    run_cli_with_extra_env(PluginApp::Dsh, args, timeout, &extra_env)
}

// ───────────────────────────── CLI 错误分类 ─────────────────────────────

pub(super) fn is_pnpm_missing_output(out: &CliOutput) -> bool {
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    let lower = combined.to_ascii_lowercase();
    if lower.contains("pnpm was not found")
        || lower.contains("install pnpm and make it available on path")
        || lower.contains("pnpm: command not found")
        || lower.contains("pnpm: not found")
    {
        return true;
    }
    let mentions_pnpm = lower.contains("'pnpm'")
        || lower.contains("\"pnpm\"")
        || lower.contains("pnpm add")
        || lower.contains("pnpm remove")
        || lower.contains("pnpm update");
    mentions_pnpm
        && (lower.contains("is not recognized as an internal or external command")
            || combined.contains("不是内部或外部命令")
            || lower.contains("spawn pnpm enoent"))
}

fn needs_terminal_confirm_output(out: &CliOutput) -> bool {
    let combined = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
    combined.contains("allow-version")
        || combined.contains("--accept-risk")
        || combined.contains("allowbuilds")
        || combined.contains("ignored build scripts")
        || combined.contains("build on install via their prepare script")
}

fn classify_dsh_cli_error(out: &CliOutput) -> String {
    if is_pnpm_missing_output(out) {
        return "pnpm was not found on PATH. DeepSeek Harness requires pnpm to install, update, or remove plugins.".to_string();
    }
    if needs_terminal_confirm_output(out) {
        return NEEDS_TERMINAL_CONFIRM.to_string();
    }
    failure_detail(out)
}

// ───────────────────────────── 对外生命周期与市场接口 ─────────────────────────────

pub(super) fn list_installed() -> Result<Vec<PluginEntry>, String> {
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let dir = crate::dsh_config::profile_dir(profile);
    let Some(manifest) = read_profile_manifest(&dir)? else {
        return Ok(Vec::new());
    };
    Ok(build_installed_entries(&dir, &manifest))
}

fn build_installed_entries(profile_dir: &Path, manifest: &ProfilePackageJson) -> Vec<PluginEntry> {
    let bundle_set: HashSet<&str> = manifest
        .dsh
        .as_ref()
        .and_then(|d| d.profile.as_ref())
        .map(|p| p.bundles.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    // 1) 所有树外依赖包（dependencies）
    let mut dep_names: Vec<&String> = manifest.dependencies.keys().collect();
    dep_names.sort();
    for pkg_name in dep_names {
        if is_hidden_bundle(pkg_name) || !seen.insert(pkg_name.clone()) {
            continue;
        }
        let spec = manifest
            .dependencies
            .get(pkg_name)
            .map(String::as_str)
            .unwrap_or_default();
        let meta = read_installed_pkg_meta(profile_dir, pkg_name);
        entries.push(PluginEntry {
            id: pkg_name.clone(),
            name: pkg_name.clone(),
            marketplace: String::new(),
            display_name: meta.display_name,
            version: meta.version.or_else(|| clean_spec_version(spec)),
            description: meta.description,
            category: None,
            installed: true,
            enabled: bundle_set.contains(pkg_name.as_str()),
            scope: None,
            manageable: true,
            removable: true,
            installable: true,
            installed_id: None,
            catalog_id: None,
            install_path: meta.install_path,
            updated_at: None,
            author: meta.author,
            downloads: None,
            stars: None,
            homepage: meta.homepage,
            repository_url: meta.repository_url,
            license: meta.license,
            tags: Vec::new(),
        });
    }

    // 2) 在 dsh.profile.bundles 中但不在 dependencies 里的随附可选官方包（只开关，不可卸载）
    if let Some(bundles) = manifest
        .dsh
        .as_ref()
        .and_then(|d| d.profile.as_ref())
        .map(|p| &p.bundles)
    {
        for bundle in bundles {
            if is_hidden_bundle(bundle) || !seen.insert(bundle.clone()) {
                continue;
            }
            let meta = read_installed_pkg_meta(profile_dir, bundle);
            entries.push(PluginEntry {
                id: bundle.clone(),
                name: bundle.clone(),
                marketplace: String::new(),
                display_name: meta.display_name,
                version: meta.version,
                description: meta.description,
                category: None,
                installed: true,
                enabled: true,
                scope: None,
                manageable: true,
                removable: false,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: meta.install_path,
                updated_at: None,
                author: meta.author,
                downloads: None,
                stars: None,
                homepage: meta.homepage,
                repository_url: meta.repository_url,
                license: meta.license,
                tags: Vec::new(),
            });
        }
    }

    entries
}

pub(super) fn list_marketplaces() -> Result<Vec<PluginMarketplace>, String> {
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    resolve_marketplaces(profile)
}

pub(super) fn list_catalog() -> Result<Vec<PluginEntry>, String> {
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let markets = resolve_marketplaces(profile)?;
    let runtime_version = cached_dsh_version();

    let mut catalog = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut errors = Vec::new();

    for market in markets {
        let Some(url) = market.source.as_deref() else {
            continue;
        };
        match load_index(url, false) {
            Ok(parsed) => {
                for entry in entries_from_index(&market.name, &parsed, runtime_version.as_deref()) {
                    if seen_ids.insert(entry.id.clone()) {
                        catalog.push(entry);
                    }
                }
            }
            Err(err) => {
                log::warn!("Skipping DSH plugin index '{}' ({url}): {err}", market.name);
                errors.push(format!("{}: {err}", market.name));
            }
        }
    }

    if catalog.is_empty() && !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(catalog)
}

pub(super) fn add_marketplace(source: &str) -> Result<PluginActionOutcome, String> {
    ensure_dsh_installed()?;
    let normalized = validate_marketplace_url(source)?;
    let profile = active_cli_profile();

    let mut existing =
        crate::dsh_config::read_profile_market_indexes(profile).map_err(|err| err.to_string())?;
    if normalized == DEFAULT_MARKETPLACE_URL || existing.iter().any(|u| u == &normalized) {
        return Ok(PluginActionOutcome {
            changed: false,
            message: Some("This DSH plugin index is already configured.".to_string()),
            ..Default::default()
        });
    }

    // 写入前严格按官方 format: 1 拉取校验，防止写入无效或损坏的索引地址
    let parsed = load_index(&normalized, true)?;
    existing.push(normalized);
    let changed = crate::dsh_config::write_profile_market_indexes(profile, &existing)
        .map_err(|err| err.to_string())?;
    Ok(PluginActionOutcome {
        changed,
        message: Some(parsed.title),
        ..Default::default()
    })
}

pub(super) fn remove_marketplace(name: &str) -> Result<PluginActionOutcome, String> {
    ensure_dsh_installed()?;
    if name == DEFAULT_MARKETPLACE_NAME {
        return Err("Built-in DSH plugin index cannot be removed.".to_string());
    }
    let profile = active_cli_profile();
    let markets = resolve_marketplaces(profile)?;
    let Some(target) = markets.into_iter().find(|m| m.name == name && m.removable) else {
        return Err(format!("DSH plugin marketplace '{name}' not found"));
    };
    let Some(target_url) = target.source else {
        return Err(format!("DSH plugin marketplace '{name}' has no URL"));
    };

    let existing =
        crate::dsh_config::read_profile_market_indexes(profile).map_err(|err| err.to_string())?;
    let next: Vec<String> = existing
        .into_iter()
        .filter(|u| {
            let norm = validate_marketplace_url(u).unwrap_or_else(|_| u.clone());
            norm != target_url
        })
        .collect();
    let changed = crate::dsh_config::write_profile_market_indexes(profile, &next)
        .map_err(|err| err.to_string())?;
    if let Ok(mut cache) = index_cache().lock() {
        cache.remove(&target_url);
    }
    Ok(PluginActionOutcome {
        changed,
        ..Default::default()
    })
}

pub(super) fn refresh_marketplaces() -> Result<PluginActionOutcome, String> {
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let markets = resolve_marketplaces(profile)?;
    clear_index_cache();

    let mut failures = Vec::new();
    for market in &markets {
        let Some(url) = market.source.as_deref() else {
            continue;
        };
        if let Err(err) = load_index(url, true) {
            failures.push(format!("{}: {err}", market.name));
        }
    }
    if failures.is_empty() {
        Ok(PluginActionOutcome {
            changed: !markets.is_empty(),
            ..Default::default()
        })
    } else {
        Err(failures.join("\n"))
    }
}

pub(super) fn install_plugin(spec: &str) -> Result<PluginActionOutcome, String> {
    validate_install_id(spec)?;
    ensure_dsh_installed()?;
    let profile = active_cli_profile();

    // 含 `#` / `&` 等字符（如 Git commit-pinned spec）不绕过安全参数白名单，引导在终端确认安装
    if !crate::tool_runtime::process::is_safe_tool_command_arg(spec) {
        return Err(NEEDS_TERMINAL_CONFIRM.to_string());
    }

    let profile_dir = crate::dsh_config::profile_dir(profile);
    if profile_dir.exists() {
        let _ = ensure_npmrc_at(&profile_dir.join(".npmrc"));
    }

    let registry = lookup_install_registry(spec)
        .filter(|reg| crate::tool_runtime::process::is_safe_tool_command_arg(reg));
    let mut args = vec!["plugin", "--profile", profile, "add", spec];
    if let Some(ref reg) = registry {
        args.push("--registry");
        args.push(reg.as_str());
    }

    let out = run_dsh_plugin_cli(&args, NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(classify_dsh_cli_error(&out));
    }

    // 首次安装后顺带补齐 `.npmrc`，便于后续更新/卸载免受无 TTY 中止
    let _ = ensure_npmrc_at(&profile_dir.join(".npmrc"));
    Ok(PluginActionOutcome {
        changed: true,
        ..Default::default()
    })
}

pub(super) fn uninstall_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    validate_installed_id(id)?;
    if is_hidden_bundle(id) {
        return Err(format!(
            "Core DeepSeek Harness bundle '{id}' cannot be removed"
        ));
    }
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let profile_dir = crate::dsh_config::profile_dir(profile);

    if let Some(manifest) = read_profile_manifest(&profile_dir)? {
        if !manifest.dependencies.contains_key(id) {
            return Err(format!(
                "Built-in DeepSeek Harness bundle '{id}' cannot be uninstalled; disable it instead"
            ));
        }
    }

    let _ = ensure_npmrc_at(&profile_dir.join(".npmrc"));
    let out = run_dsh_plugin_cli(
        &["plugin", "--profile", profile, "remove", id],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(classify_dsh_cli_error(&out));
    }

    // 二次核验：清理可能残留在 dsh.profile.bundles 中的引用
    if let Some(manifest) = read_profile_manifest(&profile_dir)? {
        let still_in_bundles = manifest
            .dsh
            .as_ref()
            .and_then(|d| d.profile.as_ref())
            .is_some_and(|p| p.bundles.iter().any(|b| b == id));
        if still_in_bundles {
            let _ = set_bundle_enabled_in_profile(profile, id, false);
        }
        if manifest.dependencies.contains_key(id) {
            return Err(format!(
                "Plugin '{id}' is still listed in package.json after removal"
            ));
        }
    }

    Ok(PluginActionOutcome {
        changed: true,
        ..Default::default()
    })
}

fn set_bundle_enabled_in_profile(profile: &str, id: &str, enabled: bool) -> Result<bool, String> {
    crate::dsh_config::edit_profile_package_json(profile, |root| {
        Ok(mutate_bundles_value(root, id, enabled))
    })
    .map_err(|err| err.to_string())
}

fn mutate_bundles_value(root: &mut Value, id: &str, enabled: bool) -> bool {
    let Some(obj) = root.as_object_mut() else {
        return false;
    };
    let dsh = obj
        .entry("dsh".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(dsh_obj) = dsh.as_object_mut() else {
        return false;
    };
    let profile_val = dsh_obj
        .entry("profile".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(profile_obj) = profile_val.as_object_mut() else {
        return false;
    };
    let bundles_val = profile_obj
        .entry("bundles".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(bundles) = bundles_val.as_array_mut() else {
        return false;
    };

    let present = bundles.iter().any(|v| v.as_str() == Some(id));
    if enabled {
        if present {
            return false;
        }
        bundles.push(Value::String(id.to_string()));
        true
    } else {
        if !present {
            return false;
        }
        bundles.retain(|v| v.as_str() != Some(id));
        true
    }
}

pub(super) fn set_plugin_enabled(id: &str, enabled: bool) -> Result<PluginActionOutcome, String> {
    validate_installed_id(id)?;
    if is_hidden_bundle(id) {
        return Err(format!(
            "Core DeepSeek Harness bundle '{id}' cannot be toggled"
        ));
    }
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let changed = set_bundle_enabled_in_profile(profile, id, enabled)?;
    Ok(PluginActionOutcome {
        changed,
        ..Default::default()
    })
}

fn find_cached_market_target(package_name: &str) -> Option<(String, Option<String>)> {
    let runtime_version = cached_dsh_version();
    let cache = index_cache().lock().ok()?;
    for entry in cache.values() {
        if let Some(plugin) = entry.parsed.plugins.iter().find(|p| p.name == package_name) {
            if let Some((ver, true)) =
                pick_recommended_version(&plugin.versions, runtime_version.as_deref())
            {
                return Some(market_install_target(package_name, ver));
            }
        }
    }
    None
}

pub(super) fn update_plugin(id: &str) -> Result<PluginActionOutcome, String> {
    validate_installed_id(id)?;
    if is_hidden_bundle(id) {
        return Err(format!(
            "Core DeepSeek Harness bundle '{id}' cannot be updated"
        ));
    }
    ensure_dsh_installed()?;
    let profile = active_cli_profile();
    let profile_dir = crate::dsh_config::profile_dir(profile);
    let manifest = read_profile_manifest(&profile_dir)?
        .ok_or_else(|| format!("DeepSeek Harness profile '{profile}' is not initialized"))?;

    let Some(current_spec) = manifest.dependencies.get(id).cloned() else {
        return Ok(PluginActionOutcome {
            changed: false,
            ..Default::default()
        });
    };
    let lower_spec = current_spec.trim().to_ascii_lowercase();
    if lower_spec.starts_with("link:") || lower_spec.starts_with("file:") {
        return Ok(PluginActionOutcome {
            changed: false,
            ..Default::default()
        });
    }

    let was_disabled = !manifest
        .dsh
        .as_ref()
        .and_then(|d| d.profile.as_ref())
        .is_some_and(|p| p.bundles.iter().any(|b| b == id));
    let version_before = read_installed_pkg_meta(&profile_dir, id).version;
    let _ = ensure_npmrc_at(&profile_dir.join(".npmrc"));

    let is_git_dep = lower_spec.starts_with("git+")
        || lower_spec.starts_with("github:")
        || lower_spec.starts_with("https://codeload.github.com/");

    let out = if is_git_dep {
        // Git 依赖若在市场缓存中已有新的安全安装目标则按新目标升级，否则走 `pnpm update <id>`
        if let Some((target_spec, registry)) = find_cached_market_target(id) {
            if crate::tool_runtime::process::is_safe_tool_command_arg(&target_spec) {
                let mut args = vec!["plugin", "--profile", profile, "add", target_spec.as_str()];
                let safe_reg =
                    registry.filter(|r| crate::tool_runtime::process::is_safe_tool_command_arg(r));
                if let Some(ref reg) = safe_reg {
                    args.push("--registry");
                    args.push(reg.as_str());
                }
                run_dsh_plugin_cli(&args, NETWORK_TIMEOUT)?
            } else {
                return Err(NEEDS_TERMINAL_CONFIRM.to_string());
            }
        } else {
            run_dsh_plugin_cli(
                &["plugin", "--profile", profile, "update", id],
                NETWORK_TIMEOUT,
            )?
        }
    } else {
        let target = format!("{id}@latest");
        let registry = find_cached_market_target(id)
            .and_then(|(_, reg)| reg)
            .filter(|r| crate::tool_runtime::process::is_safe_tool_command_arg(r));
        let mut args = vec!["plugin", "--profile", profile, "add", target.as_str()];
        if let Some(ref reg) = registry {
            args.push("--registry");
            args.push(reg.as_str());
        }
        run_dsh_plugin_cli(&args, NETWORK_TIMEOUT)?
    };

    if !out.success {
        return Err(classify_dsh_cli_error(&out));
    }

    // 停用中的插件更新后维持停用状态（dsh reconcile 可能将其加回 bundles）
    if was_disabled {
        let _ = set_bundle_enabled_in_profile(profile, id, false);
    }

    let version_after = read_installed_pkg_meta(&profile_dir, id).version;
    let spec_after =
        read_profile_manifest(&profile_dir)?.and_then(|m| m.dependencies.get(id).cloned());
    let changed = version_before != version_after || Some(current_spec) != spec_after;

    Ok(PluginActionOutcome {
        changed,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_installed_and_install_specs() {
        assert!(validate_installed_id("dshmarket").is_ok());
        assert!(validate_installed_id("@scope/dsh-plugin").is_ok());
        assert!(validate_installed_id("dshmarket@1.0.0").is_err());
        assert!(validate_installed_id("--flag").is_err());

        assert!(validate_install_id("dshmarket").is_ok());
        assert!(validate_install_id("dshmarket@1.2.3").is_ok());
        assert!(validate_install_id("@scope/dsh-foo@0.2.0-rc.1").is_ok());
        assert!(validate_install_id(
            "git+https://github.com/org/repo.git#3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4"
        )
        .is_ok());
        assert!(validate_install_id(
            "git+https://github.com/org/repo.git#3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4&path:/packages/bar"
        )
        .is_ok());

        for bad in [
            "",
            "-flag",
            "pkg;rm -rf /",
            "pkg@1.0.0&calc",
            "git+http://example.com/r.git#3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4",
            "git+https://github.com/org/repo.git#shortsha",
            "git+https://github.com/org/repo.git#3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4&path:/../escape",
        ] {
            assert!(validate_install_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn validates_marketplace_urls() {
        assert_eq!(
            validate_marketplace_url("  https://dsh-market-pro.com/index.json ").unwrap(),
            "https://dsh-market-pro.com/index.json"
        );
        assert!(validate_marketplace_url("http://127.0.0.1:8080/index.json").is_ok());
        assert!(validate_marketplace_url("http://localhost:3000/index.json").is_ok());

        for bad in [
            "",
            "owner/repo",
            "http://example.com/index.json",
            "https://user:pass@example.com/index.json",
            "https://example.com/index.json#frag",
            "ftp://example.com/index.json",
        ] {
            assert!(validate_marketplace_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn semver_and_engines_range_matching() {
        assert!(satisfies_dsh_range("0.2.2-rc.5", ">=0.2.0-rc.2"));
        assert!(satisfies_dsh_range("0.2.2-rc.5", "^0.2.0-rc.1"));
        assert!(!satisfies_dsh_range("0.2.2-rc.5", "^0.1.0-rc.6"));
        assert!(satisfies_dsh_range("0.2.2", "~0.2.0"));
        assert!(satisfies_dsh_range("0.2.2", ">=0.1.0 <0.3.0"));
        assert!(satisfies_dsh_range("0.2.2", "^0.1.0 || ^0.2.0"));
        assert!(!satisfies_dsh_range("0.3.0", "^0.2.0"));
    }

    #[test]
    fn parses_valid_format1_index_and_picks_recommended_version() {
        let doc = json!({
            "format": 1,
            "title": { "en": "Team Plugins", "zh": "团队插件" },
            "metadata": {
                "categories": {
                    "tools": { "title": { "en": "Tools", "zh": "工具" } }
                }
            },
            "plugins": [
                {
                    "name": "dsh-plugin-foo",
                    "title": "Foo",
                    "author": "alice",
                    "homepage": "https://example.com/foo",
                    "repository": { "url": "https://github.com/alice/dsh-plugin-foo" },
                    "description": { "en": "Adds foo", "zh": "添加 Foo" },
                    "metadata": {
                        "category": "tools",
                        "keywords": ["workflow", "automation"],
                        "sortKeys": { "downloads_30d": 1720, "github_stars": 42 }
                    },
                    "versions": [
                        {
                            "version": "2.0.0-beta.1",
                            "publishTimestamp": 1791000000,
                            "source": { "type": "npm" },
                            "engines": { "dsh": ">=0.2.0-rc.2" }
                        },
                        {
                            "version": "1.1.0",
                            "publishTimestamp": 1790476800,
                            "source": { "type": "npm", "registry": "https://registry.npmjs.org" },
                            "engines": { "dsh": ">=0.2.0-rc.2" }
                        },
                        {
                            "version": "3.0.0",
                            "publishTimestamp": 1792000000,
                            "source": { "type": "npm" },
                            "engines": { "dsh": ">=1.0.0" }
                        }
                    ]
                },
                {
                    "name": "@team/dsh-bar",
                    "versions": [
                        {
                            "version": "0.3.0",
                            "publishTimestamp": 1789000000,
                            "source": {
                                "type": "git",
                                "url": "https://github.com/team/dsh-plugins",
                                "commit": "3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4",
                                "path": "packages/bar"
                            }
                        }
                    ]
                }
            ]
        });

        let parsed = parse_format1_index(&doc).expect("parse format-1 index");
        assert_eq!(parsed.plugins.len(), 2);

        let entries = entries_from_index("team-index", &parsed, Some("0.2.2-rc.5"));
        assert_eq!(entries.len(), 2);

        // 3.0.0 不兼容，2.0.0-beta.1 是预发布，因此选中最高兼容稳定版 1.1.0
        assert_eq!(entries[0].id, "dsh-plugin-foo@1.1.0");
        assert_eq!(entries[0].installed_id.as_deref(), Some("dsh-plugin-foo"));
        assert_eq!(entries[0].version.as_deref(), Some("1.1.0"));
        assert_eq!(entries[0].display_name.as_deref(), Some("Foo"));
        assert_eq!(entries[0].author.as_deref(), Some("alice"));
        assert_eq!(entries[0].downloads, Some(1720));
        assert_eq!(entries[0].stars, Some(42));
        assert_eq!(
            entries[0].homepage.as_deref(),
            Some("https://example.com/foo")
        );
        assert_eq!(
            entries[0].repository_url.as_deref(),
            Some("https://github.com/alice/dsh-plugin-foo")
        );
        assert_eq!(entries[0].tags, vec!["workflow", "automation"]);
        assert!(entries[0].installable);

        assert_eq!(
            entries[1].id,
            "git+https://github.com/team/dsh-plugins.git#3f9c2e1d8a4b6c0e7f1a2b3c4d5e6f708192a3b4&path:/packages/bar"
        );
        assert_eq!(entries[1].installed_id.as_deref(), Some("@team/dsh-bar"));
    }

    #[test]
    fn rejects_invalid_format1_indexes() {
        // format != 1
        assert!(parse_format1_index(&json!({ "format": 2, "title": "X", "plugins": [] })).is_err());
        // 缺少 en
        assert!(parse_format1_index(
            &json!({ "format": 1, "title": { "zh": "无英文" }, "plugins": [] })
        )
        .is_err());
        // 重复包名
        assert!(parse_format1_index(&json!({
            "format": 1,
            "title": "Dup",
            "plugins": [
                { "name": "dup-pkg", "versions": [{ "version": "1.0.0", "publishTimestamp": 1, "source": { "type": "npm" } }] },
                { "name": "dup-pkg", "versions": [{ "version": "1.0.0", "publishTimestamp": 1, "source": { "type": "npm" } }] }
            ]
        }))
        .is_err());
        // 未知 source.type
        assert!(parse_format1_index(&json!({
            "format": 1,
            "title": "BadSource",
            "plugins": [
                { "name": "bad-pkg", "versions": [{ "version": "1.0.0", "publishTimestamp": 1, "source": { "type": "tarball" } }] }
            ]
        }))
        .is_err());
    }

    #[test]
    fn installed_entries_filter_hidden_core_and_distinguish_optional_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_dir = dir.path().join("node_modules").join("dshmarket");
        std::fs::create_dir_all(&pkg_dir).unwrap();
        std::fs::write(
            pkg_dir.join("package.json"),
            json!({
                "name": "dshmarket",
                "version": "1.4.2",
                "description": "Visual plugin market for DSH"
            })
            .to_string(),
        )
        .unwrap();

        let manifest: ProfilePackageJson = serde_json::from_value(json!({
            "dependencies": {
                "dshmarket": "^1.4.0",
                "dsh-disabled-plugin": "0.5.0"
            },
            "dsh": {
                "profile": {
                    "bundles": [
                        "@deepseek-ai/dsh-base",
                        "@deepseek-ai/dsh-web-app",
                        "@deepseek-ai/dsh-experimental-plugin-market-bundle",
                        "dshmarket"
                    ]
                }
            }
        }))
        .unwrap();

        let entries = build_installed_entries(dir.path(), &manifest);
        assert_eq!(entries.len(), 3);

        let disabled = entries
            .iter()
            .find(|e| e.id == "dsh-disabled-plugin")
            .unwrap();
        assert!(!disabled.enabled);
        assert!(disabled.removable);
        assert_eq!(disabled.version.as_deref(), Some("0.5.0"));

        let market = entries.iter().find(|e| e.id == "dshmarket").unwrap();
        assert!(market.enabled);
        assert!(market.removable);
        assert_eq!(market.version.as_deref(), Some("1.4.2"));
        assert_eq!(
            market.description.as_deref(),
            Some("Visual plugin market for DSH")
        );

        let optional = entries
            .iter()
            .find(|e| e.id == "@deepseek-ai/dsh-experimental-plugin-market-bundle")
            .unwrap();
        assert!(optional.enabled);
        assert!(!optional.removable);
        assert!(optional.manageable);
    }

    #[test]
    fn mutate_bundles_toggles_without_losing_other_fields() {
        let mut doc = json!({
            "name": "dsh-profile-web",
            "private": true,
            "dependencies": { "dshmarket": "1.0.0" },
            "dsh": { "profile": { "bundles": ["@deepseek-ai/dsh-base", "dshmarket"] } }
        });

        assert!(mutate_bundles_value(&mut doc, "dshmarket", false));
        assert!(!mutate_bundles_value(&mut doc, "dshmarket", false));
        assert_eq!(doc["dependencies"]["dshmarket"], "1.0.0");
        assert_eq!(
            doc["dsh"]["profile"]["bundles"],
            json!(["@deepseek-ai/dsh-base"])
        );

        assert!(mutate_bundles_value(&mut doc, "dshmarket", true));
        assert!(!mutate_bundles_value(&mut doc, "dshmarket", true));
        assert_eq!(
            doc["dsh"]["profile"]["bundles"],
            json!(["@deepseek-ai/dsh-base", "dshmarket"])
        );
    }

    #[test]
    fn ensure_npmrc_is_idempotent_and_preserves_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let npmrc = dir.path().join(".npmrc");
        std::fs::write(&npmrc, "registry=https://registry.npmmirror.com/\n").unwrap();

        ensure_npmrc_at(&npmrc).unwrap();
        ensure_npmrc_at(&npmrc).unwrap();

        let text = std::fs::read_to_string(&npmrc).unwrap();
        assert!(text.contains("registry=https://registry.npmmirror.com/"));
        assert_eq!(text.matches(NPMRC_PURGE_KEY).count(), 1);
    }

    #[test]
    fn cordis_yaml_market_indexes_roundtrip_preserves_other_nodes() {
        let initial = "\
# keep comment
- id: llm-pi-ai
  config:
    providers: {}
- id: custom-js
  disabled: !!js \"!ctx.get('profileContext')\"
";
        let urls = vec!["https://dsh-market-pro.com/index.json".to_string()];
        let (updated, changed) =
            crate::dsh_config::edit_market_indexes_in_yaml(initial, &urls).unwrap();
        assert!(changed);
        assert!(updated.contains("# keep comment"));
        assert!(updated.contains("!!js"));
        assert_eq!(
            crate::dsh_config::parse_market_indexes_from_yaml(&updated).unwrap(),
            urls
        );

        let (cleared, changed_back) =
            crate::dsh_config::edit_market_indexes_in_yaml(&updated, &[]).unwrap();
        assert!(changed_back);
        assert!(cleared.contains("!!js"));
        assert!(crate::dsh_config::parse_market_indexes_from_yaml(&cleared)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn classifies_pnpm_missing_and_terminal_confirm_errors() {
        let missing = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "dsh: pnpm was not found; install pnpm and make it available on PATH.\n".into(),
        };
        assert!(is_pnpm_missing_output(&missing));
        assert!(classify_dsh_cli_error(&missing).contains("pnpm was not found"));

        let missing_win_zh = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "'pnpm' 不是内部或外部命令，也不是可运行的程序\n或批处理文件。\nCommand failed with exit code 1: pnpm add \"dsh-mmd-pet@0.1.3\"".into(),
        };
        assert!(is_pnpm_missing_output(&missing_win_zh));
        assert!(classify_dsh_cli_error(&missing_win_zh).contains("pnpm was not found"));

        let missing_win_en = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "'pnpm' is not recognized as an internal or external command,\noperable program or batch file.\nCommand failed with exit code 1: pnpm add \"foo@1.0.0\"".into(),
        };
        assert!(is_pnpm_missing_output(&missing_win_en));

        let compat = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "dsh: to accept the risk, run: dsh plugin --profile web allow-version foo@1.0.0 --dsh-version 0.2.2-rc.5 --accept-risk\n".into(),
        };
        assert_eq!(classify_dsh_cli_error(&compat), NEEDS_TERMINAL_CONFIRM);

        let builds = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "dsh: git-hosted plugins build on install via their prepare script, which pnpm blocks until allowed — add the exact key under allowBuilds\n".into(),
        };
        assert_eq!(classify_dsh_cli_error(&builds), NEEDS_TERMINAL_CONFIRM);
    }

    #[test]
    fn generates_stable_unique_marketplace_names() {
        let mut used = HashSet::new();
        used.insert(DEFAULT_MARKETPLACE_NAME.to_string());
        let first = marketplace_name_for_url("https://dsh-market-pro.com/index.json", &used);
        assert!(is_name_segment(&first));
        assert_eq!(first, "dsh-market-pro.com");

        used.insert(first.clone());
        let second = marketplace_name_for_url("https://dsh-market-pro.com/index.json", &used);
        assert_eq!(second, "dsh-market-pro.com-2");
    }

    fn spawn_one_shot_http(response: String) -> String {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/index.json")
    }

    #[test]
    fn fetch_index_accepts_valid_json_and_rejects_redirects() {
        let valid_body = json!({
            "format": 1,
            "title": { "en": "Local Test Index" },
            "plugins": [{
                "name": "dsh-local-test",
                "versions": [{
                    "version": "1.0.0",
                    "publishTimestamp": 1790000000,
                    "source": { "type": "npm" }
                }]
            }]
        })
        .to_string();
        let ok_url = spawn_one_shot_http(format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            valid_body.len(),
            valid_body
        ));
        let parsed = crate::runtime::block_on(fetch_index_async(&ok_url)).expect("fetch 200 index");
        assert_eq!(parsed.title, "Local Test Index");
        assert_eq!(parsed.plugins.len(), 1);
        assert_eq!(parsed.plugins[0].name, "dsh-local-test");

        let redirect_url = spawn_one_shot_http(
            "HTTP/1.1 302 Found\r\nLocation: https://example.com/index.json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
        );
        let err = crate::runtime::block_on(fetch_index_async(&redirect_url)).unwrap_err();
        assert!(err.contains("redirect"), "unexpected error: {err}");
    }
}
