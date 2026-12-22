use super::command_code::{parse_command_code_quota, query_command_code_at};
use super::mimo::parse_mimo_token_plan_tiers;
use super::minimax::parse_minimax_tiers;
use super::ollama_cloud::parse_ollama_cloud_tiers;
use super::opencode_go::parse_opencode_go_tiers;
use super::volcengine::{
    parse_afp_tiers, parse_coding_plan_tiers, volcengine_canonical_query,
    volcengine_is_auth_error_code, volcengine_region, volcengine_response_error, volcengine_sign,
};
use super::zhipu::{
    parse_zhipu_token_tiers, query_zhipu_at, query_zhipu_team_at, zhipu_outcome_from_body,
    zhipu_quota_base,
};
use super::{
    detect_provider, detect_provider_id, CodingPlanOutcome, CodingPlanProvider, CredentialStatus,
    TIER_CREDITS, TIER_FIVE_HOUR, TIER_MONTHLY, TIER_WEEKLY_LIMIT,
};
use serde_json::json;

#[test]
fn minimax_cn_detects_current_and_legacy_hosts() {
    for base_url in [
        "https://api.minimax.cn/v1",
        "https://API.MINIMAX.CN/anthropic",
        "https://api.minimaxi.com/v1",
    ] {
        assert!(matches!(
            detect_provider(base_url),
            Some(CodingPlanProvider::MiniMaxCn)
        ));
    }
    assert!(matches!(
        detect_provider("https://api.minimax.io/v1"),
        Some(CodingPlanProvider::MiniMaxEn)
    ));
    assert!(detect_provider("https://api.minimax.cn.example.com/v1").is_none());
    assert!(detect_provider("https://api.minimax.io.example.com/v1").is_none());
}

#[test]
fn command_code_detects_both_provider_base_variants() {
    assert!(matches!(
        detect_provider("https://api.commandcode.ai/provider"),
        Some(CodingPlanProvider::CommandCode)
    ));
    assert!(matches!(
        detect_provider("https://api.commandcode.ai/provider/v1"),
        Some(CodingPlanProvider::CommandCode)
    ));
    assert!(matches!(
        detect_provider("https://API.CommandCode.ai/provider?x=1"),
        Some(CodingPlanProvider::CommandCode)
    ));
    assert!(detect_provider("https://commandcode.ai/provider").is_none());
    assert!(detect_provider("https://api.commandcode.ai/providers").is_none());
    assert!(detect_provider("https://api.commandcode.ai/provider-v2").is_none());
}

#[test]
fn opencode_go_detects_current_and_legacy_bases_but_not_zen() {
    // Claude Desktop 预设 base 是 /inference/go/anthropic，Codex/OpenCode/Pi
    // 是 /inference/go/v1；旧入口 /zen/go[/v1] 仍可用，也要命中；Zen 按量版
    // （/zen/v1）无用量 API，不得命中。
    assert!(matches!(
        detect_provider("https://opencode.ai/inference/go/anthropic"),
        Some(CodingPlanProvider::OpencodeGo)
    ));
    assert!(matches!(
        detect_provider("https://opencode.ai/inference/go/v1"),
        Some(CodingPlanProvider::OpencodeGo)
    ));
    assert!(matches!(
        detect_provider("https://opencode.ai/zen/go"),
        Some(CodingPlanProvider::OpencodeGo)
    ));
    assert!(matches!(
        detect_provider("https://opencode.ai/zen/go/v1"),
        Some(CodingPlanProvider::OpencodeGo)
    ));
    assert!(detect_provider("https://opencode.ai/zen/v1").is_none());
    assert!(detect_provider("https://opencode.ai/inference/v1").is_none());
}

#[test]
fn mimo_token_plan_detects_plan_host_only() {
    for base_url in [
        "https://token-plan-cn.xiaomimimo.com/anthropic",
        "https://token-plan-cn.xiaomimimo.com/v1",
        "HTTPS://TOKEN-PLAN-CN.XIAOMIMIMO.COM/",
    ] {
        assert!(matches!(
            detect_provider(base_url),
            Some(CodingPlanProvider::MimoTokenPlan)
        ));
        assert_eq!(detect_provider_id(base_url), Some("mimo"));
    }
    // 按量付费地址走余额查询；中转站路径里带着套餐域名也不算
    assert!(detect_provider("https://api.xiaomimimo.com/anthropic").is_none());
    assert!(detect_provider("https://relay.example.com/token-plan-cn.xiaomimimo.com/v1").is_none());
    assert!(detect_provider("https://token-plan-cn.xiaomimimo.com.example.com/v1").is_none());
}

/// 官方文档示例原文（mimo.mi.com/docs/zh-CN/api/asset/credits-get，2026-11-03）。

#[test]
fn ollama_cloud_detects_cloud_host_only() {
    for base_url in [
        "https://ollama.com",
        "https://ollama.com/v1",
        "https://OLLAMA.com/",
    ] {
        assert!(matches!(
            detect_provider(base_url),
            Some(CodingPlanProvider::OllamaCloud)
        ));
    }
    assert!(detect_provider("http://localhost:11434").is_none());
    assert!(detect_provider("http://127.0.0.1:11434/v1").is_none());
    assert!(detect_provider("https://ollama.com.example.com/v1").is_none());
}

// ── MiniMax ──

// ── 火山方舟 Agent Plan / Coding Plan ──

#[test]
fn volcengine_auth_error_code_detection_and_extraction() {
    assert!(volcengine_is_auth_error_code("AccessDenied"));
    assert!(volcengine_is_auth_error_code("SignatureDoesNotMatch"));
    assert!(volcengine_is_auth_error_code("InvalidAuthorization"));
    assert!(volcengine_is_auth_error_code("Unauthorized"));
    assert!(!volcengine_is_auth_error_code("InvalidParameter.Action"));
    assert!(!volcengine_is_auth_error_code("InternalError"));

    // ResponseMetadata.Error 抽取
    let body = json!({
        "ResponseMetadata": { "RequestId": "x", "Error": { "Code": "AccessDenied", "Message": "no permission" } }
    });
    let (code, msg) = volcengine_response_error(&body).expect("应抽到 Error");
    assert_eq!(code, "AccessDenied");
    assert_eq!(msg, "no permission");

    // 无 Error 时返回 None
    let ok_body = json!({ "ResponseMetadata": { "RequestId": "x" }, "Result": {} });
    assert!(volcengine_response_error(&ok_body).is_none());
}

// ── 传输层错误通道语义：瞬时 → Err（前端 reject/retry），确定性 → Ok(success:false) ──
//
// ZenMux 直接请求 base_url，用本地 listener 驱动它的真实 HTTP
// 路径，锁定 send 失败 / 读体中断 / 4xx / 非法 JSON 各自落在哪条通道。
// balance / subscription 服务与本文件共用同一折叠模式，这里的用例同时充当
// 三个服务的语义回归锚。

use super::{get_coding_plan_quota, query_zenmux};
use std::io::{Read, Write};

/// 测试进程内可能有其他用例临时 set_var HTTP_PROXY（http_client 的
/// loopback 检测测试），NO_PROXY 保证本地回环请求始终直连。
fn ensure_no_proxy_for_loopback() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
    });
}

/// 起一个只服务一次连接的本地 HTTP server。`response=None` 表示读完请求
/// 直接断开（模拟响应前连接中断）。返回它的 base_url。
fn spawn_once_server(response: Option<String>) -> (String, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
    let port = listener.local_addr().expect("local addr").port();
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            if let Some(resp) = response {
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

fn http_response(status_line: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// 起一个本地 HTTP server，按顺序返回 responses，并记录每次请求的 path。
fn spawn_sequence_server(
    responses: Vec<Option<String>>,
) -> (
    String,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    std::thread::JoinHandle<()>,
) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
    let port = listener.local_addr().expect("local addr").port();
    let captured_paths = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured_paths_clone = captured_paths.clone();
    let handle = std::thread::spawn(move || {
        for response in responses {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let text = String::from_utf8_lossy(&buf).to_string();
                let path = text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .map(|path| path.to_string())
                    .unwrap_or_default();
                captured_paths_clone.lock().unwrap().push(path);
                if let Some(response) = response {
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
            }
        }
    });
    (format!("http://127.0.0.1:{port}"), captured_paths, handle)
}

// ── 智谱团队套餐（Team Plan）──

/// 起一个只服务一次连接的本地 HTTP server，捕获原始请求文本（请求行 + 头），
/// 用于断言 team 查询发出的 URL query 与组织/项目请求头。`response=None` 时只捕获不回包。
fn spawn_request_capturing_server(
    response: Option<String>,
) -> (
    String,
    std::sync::Arc<std::sync::Mutex<Option<String>>>,
    std::thread::JoinHandle<()>,
) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
    let port = listener.local_addr().expect("local addr").port();
    let captured = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let captured_clone = captured.clone();
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf: Vec<u8> = Vec::new();
            let mut tmp = [0u8; 4096];
            // GET 无 body，读到 header 末尾（\r\n\r\n）即可
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.len() > 16 * 1024 {
                            break;
                        }
                    }
                }
            }
            *captured_clone.lock().unwrap() = Some(String::from_utf8_lossy(&buf).into_owned());
            if let Some(resp) = response {
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });
    (format!("http://127.0.0.1:{port}/team"), captured, handle)
}

// ── 智谱个人版：没有套餐单独返回，交给用量入口改查余额（#8465）──

/// 2026-10-18 国内站无套餐按量 Key 实测原文。
const ZHIPU_NO_PLAN_BODY: &str =
    r#"{"code":500,"msg":"当前用户不存在coding plan","success":false}"#;

/// 套餐地址按 host 认（含子域、端口、末尾的点），有路径要求的再看紧跟的路径；
/// 中转站路径或查询串里出现的套餐域名不算。
#[test]
fn coding_plan_is_detected_by_host_and_path() {
    for (url, expected) in [
        ("https://api.kimi.com/coding/v1", Some("kimi")),
        ("https://api.kimi.com:443/coding/v1", Some("kimi")),
        ("https://api.kimi.com./coding/v1", Some("kimi")),
        ("https://api.kimi.com/v1", None),
        ("https://relay.example.com/api.kimi.com/coding/v1", None),
        ("https://www.bigmodel.cn/api/anthropic", Some("zhipu")),
        (
            "https://relay.example.com/v1?upstream=https://open.bigmodel.cn",
            None,
        ),
        ("https://api.z.ai.relay.example.com/api/anthropic", None),
        ("https://zenmux.ai/api/anthropic", Some("zenmux")),
        ("https://zenmux.example.com/api", None),
        ("https://opencode.ai:8443/zen/go/v1", Some("opencode_go")),
        ("https://relay.example.com/opencode.ai/zen/go/v1", None),
        (
            "https://api.commandcode.ai/provider?x=1",
            Some("command_code"),
        ),
        (
            "https://relay.example.com/api.commandcode.ai/provider",
            None,
        ),
        (
            "https://ark.cn-beijing.volces.com./api/plan/v3",
            Some("volcengine"),
        ),
        (
            "https://relay.example.com/ark.cn-beijing.volces.com/api/coding",
            None,
        ),
    ] {
        assert_eq!(detect_provider_id(url), expected, "{url}");
    }
    assert_eq!(
        zhipu_quota_base("https://relay.example.com/open.bigmodel.cn/api"),
        "https://api.z.ai"
    );
}

mod zhipu;

mod minimax;

mod opencode_go;

mod ollama_cloud;

mod mimo;

mod command_code;

mod volcengine;

mod transport;
