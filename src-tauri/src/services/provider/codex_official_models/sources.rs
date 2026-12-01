//! 实际 Codex 数据来源：本机版本探测、官方 HTTP 列表及原生列表/钥匙串读取。

use std::cmp::Ordering as CmpOrdering;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;

use crate::codex_config::{
    codex_desktop_cli_versions, get_codex_config_dir, load_codex_bundled_models,
    read_codex_config_text, CodexBundledModelsError,
};
use crate::codex_state_db::{codex_state_db_is_lockable, codex_state_db_paths};
use crate::database::Database;

use super::{BundledSkip, Env, Fetch, OfficialLogin};

const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// 取版本时看 Codex 最近创建的这么多个线程：够覆盖最近用过的各个客户端，又不让早已
/// 升级掉的版本混进来。
pub(super) const RECENT_THREADS: u32 = 20;

impl Env {
    pub(super) fn real() -> Self {
        Self {
            codex_version: Box::new(|| {
                newest_codex_version(
                    crate::tool_runtime::local_version::local_tool_version("codex"),
                    recent_thread_versions()
                        .into_iter()
                        .chain(codex_desktop_cli_versions())
                        .chain(models_cache_client_version())
                        .collect(),
                )
            }),
            fetch: Box::new(fetch_models),
            bundled: Box::new(|| {
                load_codex_bundled_models().map_err(|error| {
                    log::warn!("读取 Codex 自带的模型列表失败: {error}");
                    match error {
                        CodexBundledModelsError::NoCli => BundledSkip::NoCli,
                        CodexBundledModelsError::Failed(_) => BundledSkip::CliFailed,
                    }
                })
            }),
            keychain: Box::new(crate::services::subscription::read_codex_keychain_login),
            now: Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs())
                    .unwrap_or_default()
            }),
        }
    }
}

/// 服务端按版本过滤列表：报低了少模型（`0.60.0` 返回 0 条），报高了会列出本机驱动不了的
/// 模型。拿不到版本就不请求，不编一个默认值。
fn usable_version(version: &str) -> bool {
    let version = version.trim();
    let core = version.split(['-', '+']).next().unwrap_or_default();
    !core.is_empty()
        && version.len() <= 64
        && core
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        && core.split('.').any(|part| part.bytes().any(|b| b != b'0'))
}

/// 本机在用的 Codex 里最新的版本：PATH 上的 `codex`，加上别处记下的版本——Codex 最近创建的
/// 线程（每个线程带创建它的客户端的 `cli_version`）、桌面版自带的 CLI、Codex 自己的模型缓存。
/// 桌面版、编辑器插件自带的 Codex 不在 PATH 上，只装桌面版的人 PATH 上又常留着早年装的旧
/// CLI：只看它，`0.140` 及更早拉到的官方模型全是隐藏的。线程要等用新版本建了对话才有，
/// 桌面版刚自动更新时只有它自带的 CLI 是新的。目录是各个客户端共用的，按最新的拉；更旧的
/// 客户端读到驱动不了的模型时该升级。
pub(super) fn newest_codex_version(path: Option<String>, others: Vec<String>) -> Option<String> {
    path.into_iter()
        .chain(others)
        .map(|version| version.trim().to_string())
        .filter(|version| usable_version(version))
        .max_by(|a, b| compare_versions(a, b))
}

/// 按 semver 比较 Codex 版本：先比数字段，同一版本的预发布（`-alpha.2`）比正式版旧，
/// 预发布之间逐段比（数字段按数值）。`+` 之后的构建信息不参与比较。
pub(super) fn compare_versions(a: &str, b: &str) -> CmpOrdering {
    fn split(version: &str) -> (Vec<u64>, Option<&str>) {
        let version = version.split('+').next().unwrap_or_default();
        let (core, pre) = match version.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (version, None),
        };
        let core = core
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect();
        (core, pre)
    }
    fn compare_pre(a: &str, b: &str) -> CmpOrdering {
        let mut a = a.split('.');
        let mut b = b.split('.');
        loop {
            match (a.next(), b.next()) {
                (None, None) => return CmpOrdering::Equal,
                (None, Some(_)) => return CmpOrdering::Less,
                (Some(_), None) => return CmpOrdering::Greater,
                (Some(x), Some(y)) => {
                    let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => CmpOrdering::Less,
                        (Err(_), Ok(_)) => CmpOrdering::Greater,
                        (Err(_), Err(_)) => x.cmp(y),
                    };
                    if order != CmpOrdering::Equal {
                        return order;
                    }
                }
            }
        }
    }
    let (core_a, pre_a) = split(a);
    let (core_b, pre_b) = split(b);
    core_a.cmp(&core_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => CmpOrdering::Equal,
        (None, Some(_)) => CmpOrdering::Greater,
        (Some(_), None) => CmpOrdering::Less,
        (Some(a), Some(b)) => compare_pre(a, b),
    })
}

/// Codex 自己的模型缓存记下的客户端版本：最近一次不带目录启动的 Codex 写的。聚合模式下
/// Codex 读目录、不碰这个缓存，它停在进入聚合之前；关掉聚合跑过一次新版本之后再打开，就靠它。
pub(super) fn models_cache_client_version() -> Option<String> {
    #[derive(Deserialize)]
    struct Head {
        client_version: Option<String>,
    }
    let bytes = std::fs::read(get_codex_config_dir().join("models_cache.json")).ok()?;
    serde_json::from_slice::<Head>(&bytes).ok()?.client_version
}

/// Codex 最近创建的线程记下的客户端版本（各个 state DB 合起来）。读不了就是空的。
fn recent_thread_versions() -> Vec<String> {
    let config_text = read_codex_config_text().unwrap_or_default();
    codex_state_db_paths(&get_codex_config_dir(), &config_text)
        .into_iter()
        .filter(|path| path.exists() && codex_state_db_is_lockable(path))
        .flat_map(|path| thread_versions(&path))
        .collect()
}

pub(super) fn thread_versions(db_path: &Path) -> Vec<String> {
    let read = || -> rusqlite::Result<Vec<String>> {
        let conn = rusqlite::Connection::open_with_flags(
            db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        // Codex 运行时一直开着这个库，写的时候不等一会儿就读不到。
        conn.busy_timeout(Duration::from_secs(2))?;
        let has_columns = Database::has_column(&conn, "threads", "cli_version").unwrap_or(false)
            && Database::has_column(&conn, "threads", "created_at").unwrap_or(false);
        if !has_columns {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare(
            "SELECT cli_version FROM threads WHERE cli_version <> '' \
             ORDER BY created_at DESC LIMIT ?1",
        )?;
        let versions = stmt
            .query_map([RECENT_THREADS], |row| row.get::<_, String>(0))?
            .collect();
        versions
    };
    read().unwrap_or_else(|error| {
        log::debug!(
            "读取 Codex 线程的客户端版本失败 {}: {error}",
            db_path.display()
        );
        Vec::new()
    })
}

fn fetch_models(login: &OfficialLogin, version: &str, etag: Option<&str>) -> Fetch {
    let version = version.to_string();
    let access_token = login.access_token.clone();
    let account_id = login.account_id.clone();
    let etag = etag.map(str::to_string);
    let run = move || {
        tauri::async_runtime::block_on(async move {
            let mut request = crate::proxy::http_client::get()
                .get(crate::services::codex_oauth_models::CODEX_OAUTH_MODELS_URL)
                .query(&[("client_version", version.as_str())])
                .header("Authorization", format!("Bearer {access_token}"))
                .header("ChatGPT-Account-Id", account_id)
                .header("Accept", "application/json")
                .timeout(FETCH_TIMEOUT);
            if let Some(etag) = etag {
                request = request.header("If-None-Match", etag);
            }
            let response = match request.send().await {
                Ok(response) => response,
                Err(error) => {
                    return Fetch::Failed(format!(
                        "网络错误: {}",
                        crate::proxy::error::describe_reqwest_error(error)
                    ))
                }
            };
            // 被重定向到别处（登录页之类）不算数。
            if response.url().host_str() != Some("chatgpt.com") {
                return Fetch::Failed(format!("被重定向到 {}", response.url()));
            }
            let status = response.status();
            if status == reqwest::StatusCode::NOT_MODIFIED {
                return Fetch::NotModified;
            }
            if !status.is_success() {
                return Fetch::Failed(format!("HTTP {status}"));
            }
            let etag = response
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            let bytes = match response.bytes().await {
                Ok(bytes) if bytes.len() <= MAX_BODY_BYTES => bytes,
                Ok(_) => return Fetch::Failed("响应过大".to_string()),
                // reqwest 把读响应体时的任何错误（超时、连接被断开）都报成「error decoding
                // response body」，真正的原因在原因链里。
                Err(error) => {
                    return Fetch::Failed(format!(
                        "读取响应失败: {}",
                        crate::proxy::error::describe_reqwest_error(error)
                    ))
                }
            };
            match serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|body| body.get("models").and_then(Value::as_array).cloned())
            {
                Some(models) => Fetch::Models { models, etag },
                None => Fetch::Failed("响应里没有 models".to_string()),
            }
        })
    };
    std::thread::spawn(run)
        .join()
        .unwrap_or_else(|_| Fetch::Failed("拉取线程异常退出".to_string()))
}
