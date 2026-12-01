//! WBIPC discovery, authenticated transport and read-only quota requests.

use std::path::Path;
use std::time::Duration;

use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

use super::parse::{
    parse_enterprise_usage, parse_packages, parse_summary, slice_period, summary_package_codes,
};
use super::{FetchError, WorkBuddyCreditExpiry, WorkBuddyQuotaSnapshot};

/// 整个会话（连接 + 握手 + 一次后端请求）的超时；WorkBuddy 自己对后端的超时是 50 秒。
const SESSION_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_FRAME: usize = 1024 * 1024;
const PROTOCOL: u32 = 1;
const PIPE: &str = "wb.request";
const METHOD: &str = "http.fetch";
pub(crate) const SUMMARY_PATH: &str = "/billing/meter/get-user-resource-summary";
pub(crate) const ENTERPRISE_USAGE_PATH: &str = "/v2/billing/meter/get-enterprise-user-usage";
pub(crate) const FREE_PACKAGES_PATH: &str = "/billing/meter/get-user-resource-free-packages";
pub(crate) const PAID_PACKAGES_PATH: &str = "/billing/meter/get-user-resource-paid-packages";
/// WorkBuddy 按套餐代码把资源分两个接口查，各自只认自己那组（它的 `Is` / `Fs` 两个列表）。
pub(crate) const FREE_PACKAGE_CODES: &[&str] = &[
    "TCACA_code_001_PqouKr6QWV", // free
    "TCACA_code_008_cfWoLwvjU4", // freeMon（体验版）
    "TCACA_code_035_ArVxJcGDsm", // freeMonIntl
    "TCACA_code_006_DbXS0lrypC", // gift
    "TCACA_code_039_KRcQj7wUat", // proTrialMon
    "TCACA_code_040_mi9rCYg46x", // proTrialYear
    "TCACA_code_007_nzdH5h4Nl0", // activity
    "TCACA_code_028_NtpWi0jzXs", // bonus28
    "TCACA_code_037_WxOD3MpI2o", // bonusIntl
    "TCACA_code_029_6wCGEWquYy", // bonus29
    "TCACA_code_030_BjSt89qTvr", // bonus30（拉新权益包）
];
pub(crate) const PAID_PACKAGE_CODES: &[&str] = &[
    "TCACA_code_002_AkiJS3ZHF5", // proMon
    "TCACA_code_005_maRGyrHhw1", // proMonPlus
    "TCACA_code_003_FAnt7lcmRT", // proYear
    "TCACA_code_023_4xbGhMrE6q", // youth
    "TCACA_code_026_BaESVICNoi", // advanced
    "TCACA_code_027_0FCGVA6vSa", // flagship
    "TCACA_code_043_6oIkxT7Z0S", // buddyOneVip
    "TCACA_code_009_0XmEQc2xOf", // extra（积分包）
    "TCACA_code_038_OhvqZtiPKr", // extra38
    "TCACA_code_036_lupO5WgNdG", // extraIntl
];
/// 一页取多少个资源包（同 WorkBuddy）。只取第一页：一个号两百个以上资源包时到期列表不全，总量不受影响
const PACKAGES_PAGE_SIZE: u32 = 200;
/// 资源状态：有效、已用完（同 WorkBuddy）
const PACKAGE_STATUSES: [u32; 2] = [0, 3];

/// 发现文件里的连接信息。`ticket` 只用来算握手证明，不打印。
struct Discovery {
    endpoint: String,
    ticket: String,
}

impl std::fmt::Debug for Discovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discovery")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

fn read_discovery(path: &Path) -> Result<Discovery, FetchError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(FetchError::NotRunning)
        }
        Err(error) => {
            return Err(FetchError::Failed(format!(
                "读不了 WBIPC 发现文件: {error}"
            )))
        }
    };
    let doc: Value = serde_json::from_slice(&bytes)
        .map_err(|_| FetchError::Failed("WBIPC 发现文件格式不对".into()))?;
    let text = |key: &str| {
        doc.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    match (text("endpoint"), text("ticket")) {
        (Some(endpoint), Some(ticket)) => Ok(Discovery { endpoint, ticket }),
        _ => Err(FetchError::NotRunning),
    }
}

/// 经 WBIPC 查一次额度汇总（企业号查企业限额）。
pub(crate) async fn fetch_summary(
    discovery: &Path,
    enterprise: bool,
) -> Result<WorkBuddyQuotaSnapshot, FetchError> {
    let discovery = read_discovery(discovery)?;
    tokio::time::timeout(SESSION_TIMEOUT, async {
        let stream = connect(&discovery.endpoint).await?;
        session(stream, &discovery, enterprise).await
    })
    .await
    .map_err(|_| FetchError::Failed("WorkBuddy 本地接口超时".into()))?
}

#[cfg(unix)]
async fn connect(endpoint: &str) -> Result<tokio::net::UnixStream, FetchError> {
    if !Path::new(endpoint).is_absolute() {
        return Err(FetchError::Failed("WBIPC 端点不是绝对路径".into()));
    }
    tokio::net::UnixStream::connect(endpoint)
        .await
        .map_err(|error| match error.kind() {
            // socket 没了 / 没人在听：WorkBuddy 已退出，发现文件是上次留下的
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
                FetchError::NotRunning
            }
            _ => FetchError::Failed(format!("连不上 WorkBuddy 本地接口: {error}")),
        })
}

/// 推断（未实测）：Windows 上端点是命名管道 `\\.\pipe\wbipc-<id>`。
#[cfg(windows)]
async fn connect(
    endpoint: &str,
) -> Result<tokio::net::windows::named_pipe::NamedPipeClient, FetchError> {
    if !endpoint.starts_with(r"\\.\pipe\") {
        return Err(FetchError::Failed("WBIPC 端点不是命名管道".into()));
    }
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(endpoint)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => FetchError::NotRunning,
            _ => FetchError::Failed(format!("连不上 WorkBuddy 本地接口: {error}")),
        })
}

pub(crate) fn ticket_id(ticket: &str) -> String {
    Sha256::digest(ticket.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 握手证明：HMAC-SHA256(ticket, 长度前缀拼接的 [域, 协议版本, 端点, 客户端 nonce, 服务端 nonce])。
pub(crate) fn proof_mac(
    ticket: &str,
    server: bool,
    endpoint: &str,
    client_nonce: &str,
    server_nonce: &str,
) -> Hmac<Sha256> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(ticket.as_bytes()).expect("HMAC accepts any key length");
    let protocol = PROTOCOL.to_string();
    let domain = if server { "wbipc-s" } else { "wbipc-c" };
    for part in [
        domain,
        protocol.as_str(),
        endpoint,
        client_nonce,
        server_nonce,
    ] {
        mac.update(&(part.len() as u32).to_be_bytes());
        mac.update(part.as_bytes());
    }
    mac
}

async fn send<W: AsyncWrite + Unpin>(writer: &mut W, frame: &Value) -> Result<(), FetchError> {
    let mut line =
        serde_json::to_vec(frame).map_err(|error| FetchError::Failed(error.to_string()))?;
    line.push(b'\n');
    writer
        .write_all(&line)
        .await
        .map_err(|error| FetchError::Failed(format!("写 WorkBuddy 本地接口失败: {error}")))?;
    writer
        .flush()
        .await
        .map_err(|error| FetchError::Failed(format!("写 WorkBuddy 本地接口失败: {error}")))
}

async fn recv<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Result<Value, FetchError> {
    loop {
        let mut line = Vec::new();
        let read = (&mut *reader)
            .take(MAX_FRAME as u64 + 1)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|error| FetchError::Failed(format!("读 WorkBuddy 本地接口失败: {error}")))?;
        if read == 0 {
            return Err(FetchError::Failed("WorkBuddy 本地接口断开了".into()));
        }
        if line.last() != Some(&b'\n') {
            return Err(FetchError::Failed(if line.len() > MAX_FRAME {
                "WorkBuddy 本地接口的回包太大".into()
            } else {
                "WorkBuddy 本地接口断开了".into()
            }));
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return serde_json::from_slice(&line)
            .map_err(|_| FetchError::Failed("WorkBuddy 本地接口回了看不懂的数据".into()));
    }
}

/// 等某个请求 id 的回包（中间的通知帧跳过）。
async fn response<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    id: u64,
) -> Result<Value, FetchError> {
    loop {
        let frame = recv(reader).await?;
        if frame.get("id").and_then(Value::as_u64) != Some(id) {
            continue;
        }
        if let Some(error) = frame.get("error") {
            let code = error.get("code").and_then(Value::as_str).unwrap_or("");
            return Err(match code {
                "E_NOT_CONNECTED" => FetchError::NotSignedIn,
                _ => FetchError::Failed(format!(
                    "WorkBuddy 本地接口拒绝了请求（{}）",
                    if code.is_empty() { "unknown" } else { code }
                )),
            });
        }
        return Ok(frame.get("result").cloned().unwrap_or(Value::Null));
    }
}

async fn session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    discovery: &Discovery,
    enterprise: bool,
) -> Result<WorkBuddyQuotaSnapshot, FetchError> {
    let (read_half, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let endpoint = discovery.endpoint.as_str();
    let ticket = discovery.ticket.as_str();

    let client_nonce = URL_SAFE_NO_PAD.encode(uuid::Uuid::new_v4().as_bytes());
    send(
        &mut writer,
        &json!({
            "type": "session_hello",
            "protocol_min": PROTOCOL,
            "protocol_max": PROTOCOL,
            "client_nonce": client_nonce,
            "ticket_id": ticket_id(ticket),
            "client": {
                "kind": "external",
                "id": "agent-party",
                "version": env!("CARGO_PKG_VERSION"),
            },
        }),
    )
    .await?;

    let challenge = recv(&mut reader).await?;
    match challenge.get("type").and_then(Value::as_str) {
        Some("session_challenge") => {}
        Some("session_hello_error") => {
            let code = challenge
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("rejected");
            return Err(FetchError::Failed(format!(
                "WorkBuddy 本地接口拒绝了握手（{code}）"
            )));
        }
        _ => return Err(FetchError::Failed("WorkBuddy 本地接口握手异常".into())),
    }
    let server_nonce = challenge
        .get("server_nonce")
        .and_then(Value::as_str)
        .filter(|nonce| !nonce.is_empty())
        .ok_or_else(|| FetchError::Failed("WorkBuddy 本地接口握手异常".into()))?;
    // 对面先证明自己也持有 ticket；证明不了就可能是被抢占的端点，什么都不再发
    let server_proof = challenge
        .get("server_proof")
        .and_then(Value::as_str)
        .and_then(|proof| URL_SAFE_NO_PAD.decode(proof).ok())
        .unwrap_or_default();
    if proof_mac(ticket, true, endpoint, &client_nonce, server_nonce)
        .verify_slice(&server_proof)
        .is_err()
    {
        return Err(FetchError::Failed(
            "WorkBuddy 本地接口没能证明自己，已停止".into(),
        ));
    }
    let client_proof = URL_SAFE_NO_PAD.encode(
        proof_mac(ticket, false, endpoint, &client_nonce, server_nonce)
            .finalize()
            .into_bytes(),
    );
    send(
        &mut writer,
        &json!({ "type": "session_prove", "client_proof": client_proof }),
    )
    .await?;
    let ack = recv(&mut reader).await?;
    if ack.get("type").and_then(Value::as_str) != Some("session_hello_ack") {
        return Err(FetchError::Failed("WorkBuddy 本地接口握手被拒绝".into()));
    }

    send(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "broker/GetPipe",
            "params": { "pipe": PIPE },
        }),
    )
    .await?;
    let pipe = response(&mut reader, 1).await?;
    let channel = pipe
        .get("channel")
        .and_then(Value::as_str)
        .ok_or_else(|| FetchError::Failed("WorkBuddy 本地接口没有可用的请求通道".into()))?
        .to_string();
    let has_method = pipe
        .get("methods")
        .and_then(Value::as_array)
        .is_some_and(|methods| methods.iter().any(|method| method == METHOD));
    if !has_method {
        return Err(FetchError::NotSignedIn);
    }

    let now = chrono::Utc::now().timestamp_millis();
    if enterprise {
        // 企业号没有资源包：一次查完，到期时间就是本周期结束
        let usage = fetch(
            &mut writer,
            &mut reader,
            &channel,
            2,
            ENTERPRISE_USAGE_PATH,
            json!({}),
        )
        .await?;
        let _ = writer.shutdown().await;
        return parse_enterprise_usage(&usage, now);
    }
    let summary = fetch(
        &mut writer,
        &mut reader,
        &channel,
        2,
        SUMMARY_PATH,
        json!({}),
    )
    .await?;
    let mut snapshot = parse_summary(&summary, now)?;
    // 套餐明细只用来补到期时间：查不到就只显示总量，不算这次失败
    snapshot.expiries = match fetch_expiries(&mut writer, &mut reader, &channel, &summary).await {
        Ok(expiries) => Some(expiries),
        Err(error) => {
            log::warn!("[WorkBuddyAccount] 查积分到期时间失败: {error:?}");
            None
        }
    };
    let _ = writer.shutdown().await;
    Ok(snapshot)
}

/// 经 `http.fetch` 让 WorkBuddy 用它当前的身份 POST 一次，返回响应体。
async fn fetch<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    writer: &mut W,
    reader: &mut BufReader<R>,
    channel: &str,
    id: u64,
    path: &str,
    body: Value,
) -> Result<Vec<u8>, FetchError> {
    let body = serde_json::to_vec(&body).map_err(|error| FetchError::Failed(error.to_string()))?;
    send(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": format!("{channel}/{METHOD}"),
            "mode": "call",
            "params": {
                "method": "POST",
                "path": path,
                "headers": {
                    "content-type": "application/json",
                    "accept": "application/json",
                },
                "body_b64": STANDARD.encode(body),
            },
        }),
    )
    .await?;
    let result = response(reader, id).await?;
    let status = result.get("status").and_then(Value::as_u64).unwrap_or(0);
    if status == 401 || status == 403 {
        return Err(FetchError::NotSignedIn);
    }
    if !(200..300).contains(&status) {
        return Err(FetchError::Failed(format!("额度接口返回 HTTP {status}")));
    }
    result
        .get("body_b64")
        .and_then(Value::as_str)
        .and_then(|body| STANDARD.decode(body).ok())
        .ok_or_else(|| FetchError::Failed("额度接口回包为空".into()))
}

/// 汇总里出现了哪类套餐，就查哪个明细接口（WorkBuddy 对只有免费套餐的号也不查 paid）。
async fn fetch_expiries<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    writer: &mut W,
    reader: &mut BufReader<R>,
    channel: &str,
    summary: &[u8],
) -> Result<Vec<WorkBuddyCreditExpiry>, FetchError> {
    let codes = summary_package_codes(summary);
    let has_any = |group: &[&str]| codes.iter().any(|code| group.contains(&code.as_str()));
    let mut bodies = Vec::new();
    if has_any(FREE_PACKAGE_CODES) {
        let (start, end) = slice_period(chrono::Local::now().naive_local().date());
        let body = json!({
            "PageNumber": 1,
            "PageSize": PACKAGES_PAGE_SIZE,
            "PackageCodes": FREE_PACKAGE_CODES,
            "Status": PACKAGE_STATUSES,
            "SlicePeriodStartTime": start,
            "SlicePeriodEndTime": end,
        });
        bodies.push(fetch(writer, reader, channel, 3, FREE_PACKAGES_PATH, body).await?);
    }
    if has_any(PAID_PACKAGE_CODES) {
        let body = json!({
            "PageNumber": 1,
            "PageSize": PACKAGES_PAGE_SIZE,
            "PackageCodes": PAID_PACKAGE_CODES,
            "Status": PACKAGE_STATUSES,
            "NeedRenewInfo": true,
        });
        bodies.push(fetch(writer, reader, channel, 4, PAID_PACKAGES_PATH, body).await?);
    }
    parse_packages(&bodies, chrono::Utc::now().timestamp_millis())
}
