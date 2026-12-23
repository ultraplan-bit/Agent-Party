use super::*;
use crate::tool_runtime::environment::tool_env_type_and_wsl_distro;
use crate::tool_runtime::local_version::extract_version;
use crate::tool_runtime::local_version::probe_local_version;
use crate::tool_runtime::local_version::ShellProbe;
use crate::tool_runtime::local_version::NOT_INSTALLED;
use crate::tool_runtime::registry::known_tool;
use crate::tool_runtime::registry::tool_spec;

pub(super) async fn get_single_tool_version_impl(
    tool: &str,
    wsl_shell: Option<&str>,
    wsl_shell_flag: Option<&str>,
    local_only: bool,
) -> ToolVersion {
    debug_assert!(
        known_tool(tool).is_some(),
        "unexpected tool name in get_single_tool_version_impl: {tool}"
    );

    // 判断该工具的运行环境 & WSL distro（如有）
    let (env_type, wsl_distro) = tool_env_type_and_wsl_distro(tool);

    // 1. 获取本地版本
    let probe = probe_local_version(tool, wsl_distro.as_deref(), wsl_shell, wsl_shell_flag);
    complete_tool_version(tool, env_type, wsl_distro, probe, local_only).await
}

async fn complete_tool_version(
    tool: &str,
    env_type: String,
    wsl_distro: Option<String>,
    probe: ShellProbe,
    local_only: bool,
) -> ToolVersion {
    let (local_version, local_error, installed_but_broken) = match probe {
        ShellProbe::Found(v) => (Some(v), None, false),
        ShellProbe::FoundButFailed(e) => (None, Some(e), true),
        // 纯粹没装不带 error：版本列已显示「未安装」，再显示一行英文原因是重复的。
        // WSL 的 shell 参数非法、执行失败等其它原因仍照常上报。
        ShellProbe::NotFound(e) if e.ends_with(NOT_INSTALLED) => (None, None, false),
        ShellProbe::NotFound(e) => (None, Some(e), false),
    };
    let mut result = ToolVersion {
        name: tool.to_string(),
        version: local_version,
        latest_version: None,
        error: local_error,
        installed_but_broken,
        env_type,
        wsl_distro,
        update_blocked_by_node: None,
    };
    // 侧栏只需要安装状态；不要因此开启更新检查或初始化网络客户端。
    if local_only {
        return result;
    }

    // 使用全局 HTTP 客户端（已包含代理配置）
    let client = crate::proxy::http_client::get();

    // 2. 获取远程最新版本（npm 工具在本地领先 latest 时会按预发布通道补查，见
    //    fetch_npm_latest_for_tool / npm_prerelease_tags）
    let local = result.version.as_deref();
    let latest_version = match (tool, tool_spec(tool).npm_package) {
        ("hermes", _) => fetch_hermes_latest_version(&client, local).await,
        ("agy", _) => fetch_agy_latest_version(&client).await,
        ("opencode", Some(package)) => {
            match fetch_npm_latest_for_tool(&client, package, tool, local).await {
                Some(version) => Some(version),
                None => fetch_github_latest_version(&client, "anomalyco/opencode").await,
            }
        }
        (_, Some(package)) => fetch_npm_latest_for_tool(&client, package, tool, local).await,
        (_, None) => None,
    };

    // 3. 有新版本时，看新版本要求的 Node 与这处安装用的对不对得上
    let update_blocked_by_node = match (local, latest_version.as_deref()) {
        (Some(local), Some(latest))
            if compare_semver(local, latest) == Some(std::cmp::Ordering::Less) =>
        {
            tool_node_requirement::update_node_gap(&client, tool, latest).await
        }
        _ => None,
    };

    result.latest_version = latest_version;
    result.update_blocked_by_node = update_blocked_by_node;
    result
}

/// 解析 "2.1.156" / "2.1.156-beta.1" → (主版本三段, 预发布段)。无法解析返回 None。
/// 与前端 `src/lib/version.ts` 的 parseVersion 语义对称(跨语言各实现一份)。
/// patch 用 u64 以容纳 codex 的 `0.1.2505172116` 时间戳式版本而不溢出。
pub(super) fn parse_semver(v: &str) -> Option<([u64; 3], Vec<String>)> {
    let v = v.trim();
    // `+local` 段命中开发构建形态(git describe `238.g<sha>`,或含 canary /
    // nightly / dev 等开发通道标识,如 Hermes main/canary 自报的
    // `0.22.1+238.g<sha>`)时,版本号可能低于最新 release、内容反而更新,与
    // release 不可比 —— 返回 None,调用方据此保守处理。普通 semver build
    // metadata(如 `1.0.0+linux.1`)按 semver 规范忽略后照常比较。
    if let Some((_, local)) = v.split_once('+') {
        if is_dev_local(local) {
            return None;
        }
    }
    let core_and_pre = v.split('+').next().unwrap_or("");
    let (core, pre) = match core_and_pre.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core_and_pre, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None; // 多于三段,非法
    }
    let pre_segments = pre
        .map(|p| p.split('.').map(|s| s.to_string()).collect())
        .unwrap_or_default();
    Some(([major, minor, patch], pre_segments))
}

/// local version 段的开发构建形态:git describe(`238.g<sha>`)或常见开发通道标识
/// (canary / nightly / dev / dirty / snapshot)。普通 semver build metadata
/// (如 `linux.1`)不命中 —— 与前端 `src/lib/version.ts` 的 DEV_LOCAL_RE 语义对称。
static DEV_LOCAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\d+\.g[0-9a-f]{4,}|(^|\.)(canary|nightly|dev|dirty|snapshot)(\.|$)")
        .expect("Invalid dev-local regex")
});

fn is_dev_local(local: &str) -> bool {
    DEV_LOCAL_RE.is_match(local)
}

/// 比较两个版本号(遵循 semver:主版本三段优先;core 相等时有预发布 < 无预发布;
/// 预发布段逐段比 —— 数字段按数值、数字段 < 非数字段、非数字段按 ASCII、前缀相同
/// 则段更多者更大)。任一无法解析返回 None,调用方据此保守处理。
pub(super) fn compare_semver(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (ac, ap) = parse_semver(a)?;
    let (bc, bp) = parse_semver(b)?;
    for i in 0..3 {
        match ac[i].cmp(&bc[i]) {
            Ordering::Equal => continue,
            other => return Some(other),
        }
    }
    match (ap.is_empty(), bp.is_empty()) {
        (true, true) => return Some(Ordering::Equal),
        (true, false) => return Some(Ordering::Greater),
        (false, true) => return Some(Ordering::Less),
        (false, false) => {}
    }
    for (x, y) in ap.iter().zip(bp.iter()) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(xv), Ok(yv)) => xv.cmp(&yv),
            (Ok(_), Err(_)) => Ordering::Less, // 数字段 < 非数字段
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.as_str().cmp(y.as_str()),
        };
        if ord != Ordering::Equal {
            return Some(ord);
        }
    }
    Some(ap.len().cmp(&bp.len()))
}

/// 从一次 registry 请求得到的完整 dist-tags 出发,挑选要展示的"最新版本"。
///
/// 规则:默认就是 `latest`;仅当本地版本已**严格领先** `latest`(说明用户主动在
/// 抢先通道)时,才把 `prerelease_tags` 指向的版本纳入比较,取其中能被解析、且
/// 高于 `latest` 的最高者。无法解析或不高于 latest 的脏 tag 一律落选。
fn pick_latest_version(
    dist_tags: &serde_json::Map<String, serde_json::Value>,
    prerelease_tags: &[&str],
    local_version: Option<&str>,
) -> Option<String> {
    use std::cmp::Ordering;
    let latest = dist_tags.get("latest").and_then(|v| v.as_str())?;

    // 本地是否严格领先 latest;任一无法解析则按"未领先"保守处理(只看 latest)。
    let local_ahead = local_version
        .and_then(|local| compare_semver(local, latest))
        .map(|ord| ord == Ordering::Greater)
        .unwrap_or(false);
    if prerelease_tags.is_empty() || !local_ahead {
        return Some(latest.to_string());
    }

    let mut best = latest.to_string();
    for tag in prerelease_tags {
        if let Some(candidate) = dist_tags.get(*tag).and_then(|v| v.as_str()) {
            if compare_semver(candidate, &best) == Some(Ordering::Greater) {
                best = candidate.to_string();
            }
        }
    }
    Some(best)
}

/// npm 包 dist-tags 专用端点的 URL。
///
/// 该端点的响应体就是 dist-tags 对象本身(几十到几千字节);而 `/{package}` 返回的是
/// 含每个历史版本元数据的完整 packument,codex / opencode / openclaw 这类高频发版的包
/// 已有十几到二十几 MB,一次刷新要下几十 MB(#7339)。scoped 包名的 `/` 按 registry
/// 约定转义成 `%2f`。
fn npm_dist_tags_url(package: &str) -> String {
    format!(
        "https://registry.npmjs.org/-/package/{}/dist-tags",
        package.replace('/', "%2f")
    )
}

/// 拉取 npm 包的完整 dist-tags(单次请求即含 latest/next/beta/...)。
///
/// 与 GitHub / PyPI 两条来源一样套 `LATEST_PROBE_TIMEOUT`:取不到就返回 None,由调用方
/// 显示「未知」,而不是沿用全局客户端的 600s 总超时让卡片一直「加载中」。包不存在时
/// 端点返回 404 与一个 JSON 字符串体,解析成 Map 失败,同样落到 None。
pub(super) async fn fetch_npm_dist_tags(
    client: &reqwest::Client,
    package: &str,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let resp = client
        .get(npm_dist_tags_url(package))
        .timeout(LATEST_PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    resp.json::<serde_json::Map<String, serde_json::Value>>()
        .await
        .ok()
}

/// 查询某 npm 工具要展示的"最新版本":取 `latest`,并在本地版本领先时按工具的
/// 预发布通道(见 `npm_prerelease_tags`)补查 —— 复用同一次 registry 响应,无额外请求。
async fn fetch_npm_latest_for_tool(
    client: &reqwest::Client,
    package: &str,
    tool: &str,
    local_version: Option<&str>,
) -> Option<String> {
    let dist_tags = fetch_npm_dist_tags(client, package).await?;
    pick_latest_version(
        &dist_tags,
        tool_spec(tool).npm_prerelease_tags,
        local_version,
    )
}

/// 单个可选版本条目的元信息（按需拉取，供前端版本下拉列表展示）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolVersionEntry {
    pub version: String,
    pub tags: Vec<String>,
}

/// 某工具的可选版本列表响应。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolVersionList {
    pub tool: String,
    pub latest: Option<String>,
    pub versions: Vec<ToolVersionEntry>,
}

/// npm 精简元数据头（RFC corgi）：只拉 dist-tags 与每个版本的精简字段，体积远小于完整 packument。
const NPM_ABBREVIATED_ACCEPT: &str = "application/vnd.npm.install-v1+json";
const VERSION_LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const MAX_STABLE_VERSIONS: usize = 160;
const MAX_PRERELEASE_VERSIONS: usize = 40;

pub(super) async fn list_tool_versions_impl(tool: &str) -> Result<ToolVersionList, String> {
    let spec = known_tool(tool).ok_or_else(|| format!("Unsupported tool: {tool}"))?;
    let package = spec
        .npm_package
        .ok_or_else(|| format!("{} does not expose a selectable version list", spec.display_name))?;
    let client = crate::proxy::http_client::get();
    let url = format!(
        "https://registry.npmjs.org/{}",
        package.replace('/', "%2f")
    );
    let resp = client
        .get(&url)
        .header("Accept", NPM_ABBREVIATED_ACCEPT)
        .timeout(VERSION_LIST_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch versions for {}: {e}", spec.display_name))?
        .error_for_status()
        .map_err(|e| format!("Registry error for {}: {e}", spec.display_name))?;
    let json = resp
        .json::<serde_json::Value>()
        .await
        .map_err(|e| format!("Invalid registry response for {}: {e}", spec.display_name))?;
    Ok(parse_npm_version_list(tool, &json))
}

/// 从 npm registry 精简元数据提取可选版本列表：
/// 保留所有 dist-tags 对应版本 + 最近 160 个正式版 + 最近 40 个预发布版，按 semver 倒序排列。
fn parse_npm_version_list(tool: &str, json: &serde_json::Value) -> ToolVersionList {
    let mut tags_by_version: HashMap<String, Vec<String>> = HashMap::new();
    let mut latest: Option<String> = None;

    if let Some(dist_tags) = json.get("dist-tags").and_then(|v| v.as_object()) {
        for (tag, val) in dist_tags {
            let Some(ver) = val.as_str().map(str::trim).filter(|v| !v.is_empty()) else {
                continue;
            };
            if parse_semver(ver).is_none() {
                continue;
            }
            if tag == "latest" {
                latest = Some(ver.to_string());
            }
            tags_by_version
                .entry(ver.to_string())
                .or_default()
                .push(tag.clone());
        }
    }

    for tags in tags_by_version.values_mut() {
        tags.sort_by(|a, b| match (a.as_str(), b.as_str()) {
            ("latest", "latest") => std::cmp::Ordering::Equal,
            ("latest", _) => std::cmp::Ordering::Less,
            (_, "latest") => std::cmp::Ordering::Greater,
            _ => a.cmp(b),
        });
    }

    let mut all_versions: Vec<String> = json
        .get("versions")
        .and_then(|v| v.as_object())
        .map(|map| {
            map.keys()
                .filter(|v| parse_semver(v).is_some())
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    // 确保 dist-tags 指向的版本即便未出现在 versions 里也可见。
    for ver in tags_by_version.keys() {
        if !all_versions.iter().any(|existing| existing == ver) {
            all_versions.push(ver.clone());
        }
    }

    all_versions.sort_by(|a, b| {
        compare_semver(b, a)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.cmp(a))
    });

    let mut selected = Vec::new();
    let mut stable_count = 0usize;
    let mut prerelease_count = 0usize;

    for ver in all_versions {
        let tags = tags_by_version.remove(&ver).unwrap_or_default();
        let has_tags = !tags.is_empty();
        let is_prerelease = parse_semver(&ver).is_some_and(|(_, pre)| !pre.is_empty());

        let keep = if has_tags {
            true
        } else if is_prerelease {
            if prerelease_count < MAX_PRERELEASE_VERSIONS {
                prerelease_count += 1;
                true
            } else {
                false
            }
        } else if stable_count < MAX_STABLE_VERSIONS {
            stable_count += 1;
            true
        } else {
            false
        };

        if keep {
            selected.push(ToolVersionEntry { version: ver, tags });
        }
    }

    ToolVersionList {
        tool: tool.to_string(),
        latest,
        versions: selected,
    }
}

/// 版本探测请求的请求级超时。全局客户端是给代理转发用的（总超时 600s / 连接 30s），
/// 探测 latest 若沿用它，api.github.com / pypi.org 被阻断或握手后挂起时，Hermes 卡片
/// 与「刷新 / 全部升级」按钮会一直等；探测拿不到就退到下一来源或显示未知即可。
pub(super) const LATEST_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Helper function to fetch latest version from GitHub releases
/// Antigravity CLI 的 installer 和自升级共用的发布清单：`manifests/<平台>.json` 的 `version`。
async fn fetch_agy_latest_version(client: &reqwest::Client) -> Option<String> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "windows",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        _ => return None,
    };
    let url = format!(
        "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{os}_{arch}.json"
    );
    let resp = client
        .get(&url)
        .timeout(LATEST_PROBE_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let json = resp.json::<serde_json::Value>().await.ok()?;
    json.get("version")
        .and_then(|v| v.as_str())
        .and_then(release_display_version)
}

async fn fetch_github_latest_version(client: &reqwest::Client, repo: &str) -> Option<String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client
        .get(&url)
        .header("User-Agent", "agent-party")
        .header("Accept", "application/vnd.github+json")
        .timeout(LATEST_PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    let json = resp.json::<serde_json::Value>().await.ok()?;
    github_release_version_from_json(&json)
}

/// 从 GitHub latest release 的 JSON 中提取展示用版本号。
///
/// 优先取 release `name` 里能解析为语义版本的数字，其次才是 `tag_name`（去 `v` 前缀）：
/// Hermes 的 tag 是日历式（`v2026.8.31`），CLI 自报的语义版本 `0.21.0` 只出现在
/// name（"Hermes Agent v0.21.0 (v2026.8.31)"）里。两条路都经 `release_display_version`
/// 过滤——日历式数字若被当成版本号，前端三段解析会成功（2026 > 0）并永久判定
/// "有可用更新"，点升级后版本不变又触发"版本未变"误报；拿不到语义版本宁可返回
/// None，让调用方退到别的来源。限流（403 JSON 只有 message）同样落到 None。
fn github_release_version_from_json(json: &serde_json::Value) -> Option<String> {
    let from_name = json
        .get("name")
        .and_then(|v| v.as_str())
        .and_then(|name| release_display_version(&extract_version(name)));
    from_name.or_else(|| {
        json.get("tag_name")
            .and_then(|v| v.as_str())
            .and_then(|tag| release_display_version(tag.strip_prefix('v').unwrap_or(tag)))
    })
}

/// 只接受能按语义版本解析、且首段不像年份（< 1000）的字符串作展示版本。
fn release_display_version(candidate: &str) -> Option<String> {
    match parse_semver(candidate) {
        Some(([major, ..], _)) if major < 1000 => Some(candidate.to_string()),
        _ => None,
    }
}

/// 兜底来源给出的 latest 若已被本地版本严格超过，则不展示（返回 None）——
/// 展示一个比当前还旧的"最新版本"只会复现用户报告的"最新 < 当前"矛盾。
/// 任一侧无法解析时按"未领先"保守处理，照常展示。
fn drop_latest_behind_local(latest: Option<String>, local_version: Option<&str>) -> Option<String> {
    let latest = latest?;
    let local_leads = local_version
        .and_then(|local| compare_semver(local, &latest))
        .is_some_and(|ord| ord == std::cmp::Ordering::Greater);
    (!local_leads).then_some(latest)
}

/// Hermes 的「最新版本」：GitHub Releases 为主，PyPI 兜底。
///
/// agent-party 安装/升级 Hermes 走的是官方 install.sh（`git clone` main 分支）与
/// `hermes update`（`git pull`），整条链路与 PyPI 无关；而 PyPI 的 `hermes-agent`
/// 自 0.19.0（2026-07-20）起停更，上游只在 GitHub Releases 发版
/// （#6475 / #6618 / #7033：「最新版本」长期停在 0.19.0、比当前还旧、升级按钮不出现）。
/// 仅当 GitHub 不可达或被限流时才退到 PyPI，且该值已被本地超过时不展示，宁可显示未知。
async fn fetch_hermes_latest_version(
    client: &reqwest::Client,
    local_version: Option<&str>,
) -> Option<String> {
    if let Some(version) = fetch_github_latest_version(client, "NousResearch/hermes-agent").await {
        return Some(version);
    }
    let pypi = fetch_pypi_latest_version(client, "hermes-agent").await;
    drop_latest_behind_local(pypi, local_version)
}

/// Helper function to fetch latest version from PyPI
async fn fetch_pypi_latest_version(client: &reqwest::Client, package: &str) -> Option<String> {
    let url = format!("https://pypi.org/pypi/{package}/json");
    match client.get(&url).timeout(LATEST_PROBE_TIMEOUT).send().await {
        Ok(resp) => {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                json.get("info")
                    .and_then(|info| info.get("version"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_only_versions_preserve_presence_and_errors_without_remote_metadata() {
        for (probe, expected_version, expected_error, expected_broken) in [
            (
                ShellProbe::Found("1.2.3".into()),
                Some("1.2.3"),
                None,
                false,
            ),
            (
                ShellProbe::FoundButFailed("missing runtime".into()),
                None,
                Some("missing runtime"),
                true,
            ),
            (
                ShellProbe::NotFound(format!("[WSL:Ubuntu] {NOT_INSTALLED}")),
                None,
                None,
                false,
            ),
            (
                ShellProbe::NotFound("[WSL:Ubuntu] exec failed".into()),
                None,
                Some("[WSL:Ubuntu] exec failed"),
                false,
            ),
        ] {
            let result =
                complete_tool_version("codex", "wsl".into(), Some("Ubuntu".into()), probe, true)
                    .await;
            assert_eq!(result.name, "codex");
            assert_eq!(result.version.as_deref(), expected_version);
            assert_eq!(result.error.as_deref(), expected_error);
            assert_eq!(result.installed_but_broken, expected_broken);
            assert_eq!(result.env_type, "wsl");
            assert_eq!(result.wsl_distro.as_deref(), Some("Ubuntu"));
            assert!(result.latest_version.is_none());
            assert!(result.update_blocked_by_node.is_none());
        }
    }

    #[test]
    fn local_versions_are_dev_builds_and_incomparable() {
        // 开发构建(git describe / 开发通道标识)与任何版本不可比
        assert!(parse_semver("0.22.1+238.g8211bb9").is_none());
        assert!(parse_semver("0.22.1+canary.20261015T070051Z").is_none());
        assert!(compare_semver("0.22.2", "0.22.1+238.g8211bb9").is_none());
        assert!(compare_semver("0.22.1+238.g8211bb9", "0.22.1").is_none());
        // 普通 semver build metadata 按规范忽略后照常比较
        assert_eq!(parse_semver("1.0.0+linux.1"), Some(([1, 0, 0], vec![])));
        assert_eq!(
            compare_semver("1.0.1", "1.0.0+linux.1"),
            Some(std::cmp::Ordering::Greater)
        );
        // 正式版与预发布版不受影响
        assert_eq!(
            compare_semver("0.22.2", "0.22.1"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(
            compare_semver("2.1.156-beta.1", "2.1.156"),
            Some(std::cmp::Ordering::Less)
        );
    }

    #[test]
    fn github_release_version_prefers_semver_in_name_over_calendar_tag() {
        // Hermes 官方 release：tag 日历式，语义版本只在 name 里；2026-08-19 起括号内还多了个 v
        for (name, tag, want) in [
            ("Hermes Agent v0.20.4 (2026.8.18)", "v2026.8.18", "0.20.4"),
            ("Hermes Agent v0.21.0 (v2026.8.31)", "v2026.8.31", "0.21.0"),
            (
                "Hermes Agent v0.20.3 (2026.8.16.2)",
                "v2026.8.16.2",
                "0.20.3",
            ),
        ] {
            let json = serde_json::json!({ "name": name, "tag_name": tag });
            assert_eq!(
                github_release_version_from_json(&json).as_deref(),
                Some(want),
                "{name}"
            );
        }
    }

    #[test]
    fn github_release_version_falls_back_to_semver_tag() {
        // opencode：name == tag，走 name 或 tag 结果一致
        let named = serde_json::json!({ "name": "v1.18.18", "tag_name": "v1.18.18" });
        assert_eq!(
            github_release_version_from_json(&named).as_deref(),
            Some("1.18.18")
        );
        let prose = serde_json::json!({ "name": "August refresh", "tag_name": "v1.18.18" });
        assert_eq!(
            github_release_version_from_json(&prose).as_deref(),
            Some("1.18.18")
        );
        let unnamed = serde_json::json!({ "tag_name": "v1.2.3" });
        assert_eq!(
            github_release_version_from_json(&unnamed).as_deref(),
            Some("1.2.3")
        );
    }

    #[test]
    fn github_release_version_rejects_calendar_versions_and_rate_limit_body() {
        // name 与 tag 都只有日历式数字：不得把 2026.8.31 当版本号（前端会永久判定"可更新"）
        let calendar = serde_json::json!({
            "name": "Hermes Agent (2026.8.31)",
            "tag_name": "v2026.8.31"
        });
        assert_eq!(github_release_version_from_json(&calendar), None);
        let four_seg = serde_json::json!({ "tag_name": "v2026.8.16.2" });
        assert_eq!(github_release_version_from_json(&four_seg), None);
        // GitHub 未认证限流响应只有 message / documentation_url
        let limited = serde_json::json!({
            "message": "API rate limit exceeded for 1.2.3.4.",
            "documentation_url": "https://docs.github.com/rest"
        });
        assert_eq!(github_release_version_from_json(&limited), None);
        assert_eq!(
            github_release_version_from_json(&serde_json::json!({})),
            None
        );
    }

    #[test]
    fn hermes_pypi_fallback_is_hidden_when_local_leads() {
        let pypi = || Some("0.19.0".to_string());
        // GitHub 不可达、PyPI 仍停在 0.19.0：本地 0.21.0 时不展示旧值（否则"最新 < 当前"）
        assert_eq!(drop_latest_behind_local(pypi(), Some("0.21.0")), None);
        // 本地等于 / 落后 PyPI，或本地未知：照常展示
        assert_eq!(
            drop_latest_behind_local(pypi(), Some("0.19.0")).as_deref(),
            Some("0.19.0")
        );
        assert_eq!(
            drop_latest_behind_local(pypi(), Some("0.18.2")).as_deref(),
            Some("0.19.0")
        );
        assert_eq!(
            drop_latest_behind_local(pypi(), None).as_deref(),
            Some("0.19.0")
        );
        // 本地无法解析时保守视为未领先
        assert_eq!(
            drop_latest_behind_local(pypi(), Some("unknown")).as_deref(),
            Some("0.19.0")
        );
        assert_eq!(drop_latest_behind_local(None, Some("0.21.0")), None);
    }

    #[test]
    fn test_compare_semver() {
        use std::cmp::Ordering;
        assert_eq!(
            compare_semver("2.1.156", "2.1.154"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_semver("2.1.154", "2.1.156"), Some(Ordering::Less));
        assert_eq!(compare_semver("2.1.156", "2.1.156"), Some(Ordering::Equal));
        // 预发布 < 同核心正式版
        assert_eq!(
            compare_semver("2.1.156-beta.1", "2.1.156"),
            Some(Ordering::Less)
        );
        // core 更高的预发布仍高于较低的正式版（gemini nightly 场景）
        assert_eq!(
            compare_semver("0.45.0-nightly.1", "0.44.1"),
            Some(Ordering::Greater)
        );
        // 大 patch（codex 时间戳式）不溢出
        assert_eq!(
            compare_semver("0.1.2505172116", "0.135.0"),
            Some(Ordering::Less)
        );
        // 无法解析返回 None（gemini 的 `false` 脏 tag）
        assert_eq!(compare_semver("false", "1.0.0"), None);
    }

    #[test]
    fn test_pick_latest_version() {
        use serde_json::json;
        let tags = json!({
            "latest": "2.1.154",
            "next": "2.1.156",
            "stable": "2.1.145"
        });
        let map = tags.as_object().unwrap();

        // 本地领先 latest（在 next 通道）→ 补查到 next，数字对齐
        assert_eq!(
            pick_latest_version(map, &["next"], Some("2.1.156")),
            Some("2.1.156".to_string())
        );
        // 本地等于 latest → 不补查，仍显示 latest
        assert_eq!(
            pick_latest_version(map, &["next"], Some("2.1.154")),
            Some("2.1.154".to_string())
        );
        // 本地落后 latest（稳定通道用户）→ 不补查，不被推向预发布版
        assert_eq!(
            pick_latest_version(map, &["next"], Some("2.1.145")),
            Some("2.1.154".to_string())
        );
        // 无预发布白名单 → 永远只看 latest（不解析 local，避免脏 local 触发）
        assert_eq!(
            pick_latest_version(map, &[], Some("2.1.156")),
            Some("2.1.154".to_string())
        );
        // 本地版本未知 → 保守只看 latest
        assert_eq!(
            pick_latest_version(map, &["next"], None),
            Some("2.1.154".to_string())
        );
    }

    #[test]
    fn test_pick_latest_version_filters_dirty_prerelease() {
        use serde_json::json;
        // 模拟 codex：beta 是低于 latest 的时间戳式脏版本
        let tags = json!({
            "latest": "0.135.0",
            "beta": "0.1.2505172116"
        });
        let map = tags.as_object().unwrap();
        // 即便本地领先 latest，低于 latest 的脏 beta 也不会被选
        assert_eq!(
            pick_latest_version(map, &["beta"], Some("0.200.0")),
            Some("0.135.0".to_string())
        );
    }

    #[test]
    fn test_npm_dist_tags_url() {
        // 普通包名直接拼进路径
        assert_eq!(
            npm_dist_tags_url("openclaw"),
            "https://registry.npmjs.org/-/package/openclaw/dist-tags"
        );
        // scoped 包名的 `/` 按 registry 约定转义成 %2f
        assert_eq!(
            npm_dist_tags_url("@openai/codex"),
            "https://registry.npmjs.org/-/package/@openai%2fcodex/dist-tags"
        );
    }

    #[test]
    fn parse_npm_version_list_sorts_descending_and_attaches_tags() {
        let packument = serde_json::json!({
            "dist-tags": {
                "latest": "2.1.0",
                "next": "2.2.0-beta.1",
                "stable": "2.1.0",
                "dirty": "false"
            },
            "versions": {
                "1.9.0": {},
                "2.0.0": {},
                "2.1.0": {},
                "2.2.0-beta.1": {},
                "not-semver": {}
            }
        });
        let list = parse_npm_version_list("claude", &packument);
        assert_eq!(list.tool, "claude");
        assert_eq!(list.latest.as_deref(), Some("2.1.0"));
        assert_eq!(
            list.versions,
            vec![
                ToolVersionEntry {
                    version: "2.2.0-beta.1".into(),
                    tags: vec!["next".into()],
                },
                ToolVersionEntry {
                    version: "2.1.0".into(),
                    tags: vec!["latest".into(), "stable".into()],
                },
                ToolVersionEntry {
                    version: "2.0.0".into(),
                    tags: vec![],
                },
                ToolVersionEntry {
                    version: "1.9.0".into(),
                    tags: vec![],
                },
            ]
        );
    }
}
