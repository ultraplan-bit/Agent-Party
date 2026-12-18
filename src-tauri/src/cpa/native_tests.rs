//! Real CPA binary, mock localhost upstreams, and synthetic credentials only.
use super::{config::CpaPlan, runtime::CpaRuntime};
use crate::{app_config::AppType, mode::stack, provider::Provider};
use axum::{
    extract::{Path as RoutePath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Upstream {
    calls: Mutex<Vec<(String, Value, String)>>,
    failing: Mutex<HashSet<String>>,
}

struct MockServer {
    origin: String,
    state: Arc<Upstream>,
    task: tokio::task::JoinHandle<()>,
}

impl MockServer {
    async fn start() -> Self {
        let state = Arc::new(Upstream::default());
        let app = Router::new()
            .route("/:target/v1/messages", post(messages))
            .route("/:target/v1/responses", post(responses))
            .route("/:target/v1/chat/completions", post(chat))
            .route("/:target/v1beta/models/*model", post(gemini))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            origin,
            state,
            task,
        }
    }
}

async fn gemini(
    State(state): State<Arc<Upstream>>,
    RoutePath((target, model)): RoutePath<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    record(&state, &target, &body, &headers);
    let data = json!({"candidates":[{"content":{"role":"model","parts":[{"text":format!("probe-{target}")}]},"finishReason":"STOP","index":0}],"usageMetadata":{"promptTokenCount":11,"candidatesTokenCount":7,"totalTokenCount":18},"modelVersion":model.split(':').next().unwrap_or(&model),"responseId":"gemini-probe"});
    if model.ends_with(":streamGenerateContent") {
        return (
            [("content-type", "text/event-stream")],
            format!("data: {data}\n\n"),
        )
            .into_response();
    }
    Json(data).into_response()
}

async fn chat(
    State(state): State<Arc<Upstream>>,
    RoutePath(target): RoutePath<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if record(&state, &target, &body, &headers) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":{"message":"mock unavailable","type":"server_error"}})),
        )
            .into_response();
    }
    let text = format!("probe-{target}");
    let tool = body["tools"].as_array().is_some_and(|tools| {
        tools
            .iter()
            .any(|tool| tool["function"]["name"] == "probe_tool")
    });
    let message = if tool {
        json!({"role":"assistant","content":null,"tool_calls":[{"id":"call-probe","type":"function","function":{"name":"probe_tool","arguments":json!({"target":target}).to_string()}}]})
    } else {
        json!({"role":"assistant","content":text})
    };
    let reason = if tool { "tool_calls" } else { "stop" };
    let response = json!({"id":"chatcmpl-probe","object":"chat.completion","created":1,"model":body["model"],"choices":[{"index":0,"message":message,"finish_reason":reason}],"usage":{"prompt_tokens":11,"completion_tokens":7,"total_tokens":18}});
    if body["stream"] != true {
        return Json(response).into_response();
    }
    let mut delta = message;
    if tool {
        delta["tool_calls"][0]["index"] = json!(0);
    }
    let chunk = json!({"id":"chatcmpl-probe","object":"chat.completion.chunk","created":1,"model":body["model"],"choices":[{"index":0,"delta":delta,"finish_reason":null}]});
    let final_chunk = json!({"id":"chatcmpl-probe","object":"chat.completion.chunk","created":1,"model":body["model"],"choices":[{"index":0,"delta":{},"finish_reason":reason}],"usage":{"prompt_tokens":11,"completion_tokens":7,"total_tokens":18}});
    (
        [("content-type", "text/event-stream")],
        format!("data: {chunk}\n\ndata: {final_chunk}\n\ndata: [DONE]\n\n"),
    )
        .into_response()
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn record(state: &Upstream, target: &str, body: &Value, headers: &HeaderMap) -> bool {
    state.calls.lock().unwrap().push((
        target.to_string(),
        body.clone(),
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string(),
    ));
    state.failing.lock().unwrap().contains(target)
}

fn event(kind: &str, body: Value) -> String {
    format!("event: {kind}\ndata: {body}\n\n")
}

async fn messages(
    State(state): State<Arc<Upstream>>,
    RoutePath(target): RoutePath<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if record(&state, &target, &body, &headers) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":{"type":"overloaded_error","message":"mock unavailable"}})),
        )
            .into_response();
    }
    let tool = body["tools"]
        .as_array()
        .is_some_and(|t| t.iter().any(|v| v["name"] == "probe_tool"));
    let content = if tool {
        json!({"type":"tool_use", "id":"call-probe", "name":"probe_tool", "input":{"target":target}})
    } else {
        json!({"type":"text", "text":format!("probe-{target}")})
    };
    let stop = if tool { "tool_use" } else { "end_turn" };
    let message = json!({"id":"msg-probe", "type":"message", "role":"assistant", "model":body["model"],
        "content":[content.clone()], "stop_reason":stop, "stop_sequence":null,
        "usage":{"input_tokens":11,"output_tokens":7}});
    if body["stream"] != true {
        return Json(message).into_response();
    }
    let mut start = message.clone();
    start["content"] = json!([]);
    start["stop_reason"] = Value::Null;
    start["usage"]["output_tokens"] = json!(0);
    let mut block = content.clone();
    let delta = if tool {
        block["input"] = json!({});
        json!({"type":"input_json_delta","partial_json":content["input"].to_string()})
    } else {
        block["text"] = json!("");
        json!({"type":"text_delta","text":content["text"]})
    };
    let stream = event(
        "message_start",
        json!({"type":"message_start","message":start}),
    ) + &event(
        "content_block_start",
        json!({"type":"content_block_start","index":0,"content_block":block}),
    ) + &event(
        "content_block_delta",
        json!({"type":"content_block_delta","index":0,"delta":delta}),
    ) + &event(
        "content_block_stop",
        json!({"type":"content_block_stop","index":0}),
    ) + &event(
        "message_delta",
        json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":7}}),
    ) + &event("message_stop", json!({"type":"message_stop"}));
    ([("content-type", "text/event-stream")], stream).into_response()
}

async fn responses(
    State(state): State<Arc<Upstream>>,
    RoutePath(target): RoutePath<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if record(&state, &target, &body, &headers) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":{"message":"mock unavailable","type":"server_error"}})),
        )
            .into_response();
    }
    let tool = body["tools"]
        .as_array()
        .is_some_and(|t| t.iter().any(|v| v["name"] == "probe_tool"));
    let text = format!("probe-{target}");
    let part = json!({"type":"output_text","text":text,"annotations":[]});
    let item = if tool {
        json!({"id":"fc-probe","type":"function_call","call_id":"call-probe","name":"probe_tool", "arguments":json!({"target":target}).to_string(),"status":"completed"})
    } else {
        json!({"id":"msg-probe","type":"message","role":"assistant","status":"completed","content":[part.clone()]})
    };
    let response = json!({"id":"resp-probe","object":"response","created_at":1,"status":"completed","model":body["model"],"output":[item.clone()],
        "usage":{"input_tokens":11,"output_tokens":7,"total_tokens":18,"input_tokens_details":{"cached_tokens":0},"output_tokens_details":{"reasoning_tokens":0}}});
    if body["stream"] != true {
        return Json(response).into_response();
    }
    let mut started = response.clone();
    started["output"] = json!([]);
    started["status"] = json!("in_progress");
    let mut adding = item.clone();
    adding["status"] = json!("in_progress");
    if tool {
        adding["arguments"] = json!("");
    } else {
        adding["content"] = json!([]);
    }
    let mut stream = event(
        "response.created",
        json!({"type":"response.created","response":started,"sequence_number":0}),
    ) + &event(
        "response.output_item.added",
        json!({"type":"response.output_item.added","output_index":0,"item":adding,"sequence_number":1}),
    );
    if tool {
        stream += &event(
            "response.function_call_arguments.delta",
            json!({"type":"response.function_call_arguments.delta","item_id":"fc-probe","output_index":0,"delta":item["arguments"],"sequence_number":2}),
        );
        stream += &event(
            "response.function_call_arguments.done",
            json!({"type":"response.function_call_arguments.done","item_id":"fc-probe","output_index":0,"arguments":item["arguments"],"sequence_number":3}),
        );
    } else {
        stream += &event(
            "response.content_part.added",
            json!({"type":"response.content_part.added","item_id":"msg-probe","output_index":0,"content_index":0,"part":{"type":"output_text","text":"","annotations":[]},"sequence_number":2}),
        );
        stream += &event(
            "response.output_text.delta",
            json!({"type":"response.output_text.delta","item_id":"msg-probe","output_index":0,"content_index":0,"delta":text,"sequence_number":3}),
        );
        stream += &event(
            "response.output_text.done",
            json!({"type":"response.output_text.done","item_id":"msg-probe","output_index":0,"content_index":0,"text":text,"sequence_number":4}),
        );
        stream += &event(
            "response.content_part.done",
            json!({"type":"response.content_part.done","item_id":"msg-probe","output_index":0,"content_index":0,"part":part,"sequence_number":5}),
        );
    }
    stream += &event(
        "response.output_item.done",
        json!({"type":"response.output_item.done","output_index":0,"item":item,"sequence_number":6}),
    );
    stream += &event(
        "response.completed",
        json!({"type":"response.completed","response":response,"sequence_number":7}),
    );
    ([("content-type", "text/event-stream")], stream).into_response()
}

fn provider(app: &AppType, id: &str, origin: &str) -> Provider {
    let settings = match app {
        AppType::Claude => json!({"env":{
            "ANTHROPIC_BASE_URL":format!("{origin}/{id}"),
            "ANTHROPIC_AUTH_TOKEN":format!("mock-{id}-key"),"ANTHROPIC_MODEL":"shared-model"
        }}),
        AppType::Codex => json!({"auth":{"OPENAI_API_KEY":format!("mock-{id}-key")},
            "config":format!("model = 'shared-model'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = '{origin}/{id}/v1'\nwire_api = 'responses'\n")}),
        _ => unreachable!(),
    };
    Provider::with_id(id.into(), id.into(), settings, None)
}

fn member(provider: Provider, key: &str) -> stack::Member {
    stack::Member {
        provider,
        key: key.into(),
        route: false,
        model_ids: vec![],
    }
}

fn check_stream(app: &AppType, text: &str, tool: bool, target: &str) {
    let frames: Vec<Value> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim)
        .filter(|line| *line != "[DONE]")
        .map(|line| serde_json::from_str(line).expect("valid JSON in every SSE data frame"))
        .collect();
    assert!(!frames.is_empty());
    if app == &AppType::Claude {
        assert!(frames.iter().any(|frame| frame["type"] == "message_stop"));
        if tool {
            let block = frames
                .iter()
                .find(|frame| frame["type"] == "content_block_start")
                .unwrap();
            assert_eq!(block["content_block"]["name"], "probe_tool");
            assert_eq!(block["content_block"]["id"], "call-probe");
            let arguments: String = frames
                .iter()
                .filter_map(|frame| frame["delta"]["partial_json"].as_str())
                .collect();
            assert_eq!(
                serde_json::from_str::<Value>(&arguments).unwrap(),
                json!({"target":target})
            );
        }
    } else {
        let completed = frames
            .iter()
            .find(|frame| frame["type"] == "response.completed")
            .expect("completed response event");
        if tool {
            let call = &completed["response"]["output"][0];
            assert_eq!(call["name"], "probe_tool");
            assert_eq!(call["call_id"], "call-probe");
            assert_eq!(
                serde_json::from_str::<Value>(call["arguments"].as_str().unwrap()).unwrap(),
                json!({"target":target})
            );
        }
    }
}

async fn request(
    core: &CpaRuntime,
    app: &AppType,
    model: &str,
    stream: bool,
    tool: bool,
) -> reqwest::Response {
    let (path, mut body) = if app == &AppType::Claude {
        (
            "/v1/messages",
            json!({"model":model,"max_tokens":100,"stream":stream,"messages":[{"role":"user","content":"hello"}]}),
        )
    } else {
        (
            "/v1/responses",
            json!({"model":model,"stream":stream,"input":[{"role":"user","content":[{"type":"input_text","text":"hello"}]}]}),
        )
    };
    if tool {
        body["tools"] = if app == &AppType::Claude {
            json!([{"name":"probe_tool","description":"local probe","input_schema":{"type":"object","properties":{"target":{"type":"string"}}}}])
        } else {
            json!([{"type":"function","name":"probe_tool","description":"local probe","parameters":{"type":"object","properties":{"target":{"type":"string"}}}}])
        };
    }
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
        .post(format!("{}{path}", core.origin()))
        .bearer_auth(core.client_key())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires a checksum-verified CPA 8.1.29 binary in AGENT_PARTY_CPA_BIN; localhost mocks only"]
async fn pinned_core_routes_streams_tools_usage_and_stops() {
    let binary =
        PathBuf::from(std::env::var_os("AGENT_PARTY_CPA_BIN").expect("set AGENT_PARTY_CPA_BIN"));
    let upstream = MockServer::start().await;
    for app in [AppType::Claude, AppType::Codex] {
        let a = provider(&app, "a", &upstream.origin);
        let b = provider(&app, "b", &upstream.origin);
        let plan =
            CpaPlan::stack(&app, "a", &[member(a.clone(), "one"), member(b, "two")]).unwrap();
        let mut core = CpaRuntime::start(&binary, &plan).await.unwrap();
        let origin = core.origin().to_string();
        for (model, target) in [
            ("shared-model".to_string(), "a"),
            (stack::encode(&app, "two", "shared-model", false), "b"),
        ] {
            for (stream, tool) in [(false, false), (false, true), (true, false), (true, true)] {
                let response = request(&core, &app, &model, stream, tool).await;
                let status = response.status();
                let text = response.text().await.unwrap();
                assert!(
                    status.is_success(),
                    "{} {model}: {status} {text}",
                    app.as_str()
                );
                assert!(
                    text.contains(if tool {
                        "probe_tool"
                    } else if target == "a" {
                        "probe-a"
                    } else {
                        "probe-b"
                    }),
                    "missing result: {text}"
                );
                if stream {
                    check_stream(&app, &text, tool, target);
                }
                let calls = upstream.state.calls.lock().unwrap();
                let (actual, body, auth) = calls.last().unwrap();
                assert_eq!(actual, target);
                assert_eq!(body["model"], "shared-model");
                assert_eq!(auth, &format!("Bearer mock-{target}-key"));
            }
        }
        let alias = stack::encode(&app, "two", "shared-model", false);
        // Unknown and removed aliases must not fall back to the default provider.
        let before = upstream.state.calls.lock().unwrap().len();
        assert!(!request(
            &core,
            &app,
            &stack::encode(&app, "missing", "shared-model", false),
            false,
            false
        )
        .await
        .status()
        .is_success());
        assert_eq!(upstream.state.calls.lock().unwrap().len(), before);
        core.replace_plan(&CpaPlan::route(&app, &a).unwrap())
            .await
            .unwrap();
        // Hot reload is asynchronous after the accepted config write.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let before = upstream.state.calls.lock().unwrap().len();
            let response = request(&core, &app, &alias, false, false).await;
            if !response.status().is_success() {
                assert_eq!(
                    upstream.state.calls.lock().unwrap().len(),
                    before,
                    "removed alias must not reach any upstream"
                );
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "removed alias remained published"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(request(&core, &app, "shared-model", false, false)
            .await
            .status()
            .is_success());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let usage = loop {
            let usage = core.take_usage().await.unwrap();
            if !usage.is_empty() {
                break usage;
            }
            assert!(tokio::time::Instant::now() < deadline, "no usage telemetry");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        assert!(
            usage
                .iter()
                .any(|record| record.to_string().contains("shared-model")),
            "missing model usage"
        );
        for target in ["a", "b"] {
            let expected_alias = if target == "a" {
                "shared-model".to_string()
            } else {
                stack::encode(&app, "two", "shared-model", false)
            };
            let record = usage
                .iter()
                .find(|record| record["failed"] == false && record["alias"] == expected_alias)
                .expect("successful usage record for each selected provider");
            assert_eq!(record["provider"], app.as_str());
            assert!(
                plan.models.iter().any(|model| model.alias == expected_alias
                    && model.auth_index == record["auth_index"].as_str().unwrap()),
                "CPA auth index differs from pinned contract"
            );
            let expected_base = if app == AppType::Codex {
                format!("{}/{target}/v1", upstream.origin)
            } else {
                format!("{}/{target}", upstream.origin)
            };
            assert_eq!(record["base_url"], expected_base);
            assert_eq!(record["tokens"]["input_tokens"], 11);
            assert_eq!(record["tokens"]["output_tokens"], 7);
            assert_eq!(record["tokens"]["total_tokens"], 18);
        }
        core.replace_plan(&plan).await.unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !request(&core, &app, &alias, false, false)
            .await
            .status()
            .is_success()
        {
            assert!(
                tokio::time::Instant::now() < deadline,
                "restored alias unavailable"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Test failure after deletion/re-addition, so cooldown cannot mask deletion.
        upstream.state.failing.lock().unwrap().insert("b".into());
        let before = upstream.state.calls.lock().unwrap().len();
        assert!(!request(&core, &app, &alias, false, false)
            .await
            .status()
            .is_success());
        let calls = upstream.state.calls.lock().unwrap()[before..].to_vec();
        assert!(
            !calls.is_empty(),
            "the selected member must actually be attempted"
        );
        assert!(calls.iter().all(|(id, _, _)| id == "b"));
        upstream.state.failing.lock().unwrap().clear();
        println!("CPA {}: routing, provider isolation, SSE, tools, errors, reload, usage passed ({} records)", app.as_str(), usage.len());
        core.stop().await.unwrap();
        assert!(reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(500))
            .build()
            .unwrap()
            .get(origin)
            .send()
            .await
            .is_err());
    }
    // Both Agents can use identical provider IDs and model names with different routes.
    let mut claude_provider = provider(&AppType::Claude, "a", &upstream.origin);
    let mut codex_provider = provider(&AppType::Codex, "b", &upstream.origin);
    claude_provider.id = "same-provider-id".into();
    codex_provider.id = "same-provider-id".into();
    let claude_plan = CpaPlan::route(&AppType::Claude, &claude_provider).unwrap();
    let codex_plan = CpaPlan::route(&AppType::Codex, &codex_provider).unwrap();
    let claude = CpaRuntime::start(&binary, &claude_plan).await.unwrap();
    let codex = CpaRuntime::start(&binary, &codex_plan).await.unwrap();
    assert!(
        request(&claude, &AppType::Claude, "shared-model", false, false)
            .await
            .text()
            .await
            .unwrap()
            .contains("probe-a")
    );
    assert!(
        request(&codex, &AppType::Codex, "shared-model", false, false)
            .await
            .text()
            .await
            .unwrap()
            .contains("probe-b")
    );
    claude.stop().await.unwrap();
    let codex_origin = codex.origin().to_string();
    let codex_directory = codex.workspace_path().to_path_buf();
    // Dropping a pending stop future models cancellation before it can reap.
    let pending_stop = codex.stop();
    drop(pending_stop);
    assert!(
        !codex_directory.exists(),
        "cancelled owner left its probe directory"
    );
    assert!(reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap()
        .get(codex_origin)
        .send()
        .await
        .is_err());
    println!("CPA concurrent Agent routing, process shutdown and cancellation cleanup passed");
}

#[tokio::test]
#[ignore = "requires checksum-verified AGENT_PARTY_CPA_BIN; localhost protocol conversion only"]
async fn pinned_core_cross_protocol_conversion_and_tool_arguments() {
    let binary =
        PathBuf::from(std::env::var_os("AGENT_PARTY_CPA_BIN").expect("set AGENT_PARTY_CPA_BIN"));
    let upstream = MockServer::start().await;
    for (app, protocol) in [
        (AppType::Claude, "openai_chat"),
        (AppType::Claude, "openai_responses"),
        (AppType::Codex, "anthropic"),
        (AppType::Codex, "openai_chat"),
    ] {
        let mut provider = provider(&app, "a", &upstream.origin);
        if app == AppType::Claude && matches!(protocol, "openai_chat" | "openai_responses") {
            provider.settings_config["env"]["ANTHROPIC_BASE_URL"] =
                json!(format!("{}/a/v1", upstream.origin));
        }
        provider.meta = Some(crate::provider::ProviderMeta {
            api_format: Some(protocol.into()),
            ..Default::default()
        });
        let plan = CpaPlan::route(&app, &provider).unwrap();
        let mut core = CpaRuntime::start(&binary, &plan).await.unwrap();
        for (stream, tool) in [(false, false), (true, false), (true, true)] {
            let response = request(&core, &app, "shared-model", stream, tool).await;
            let status = response.status();
            let text = response.text().await.unwrap();
            assert!(
                status.is_success(),
                "{} to {protocol}: {status} {text}",
                app.as_str()
            );
            assert!(
                text.contains(if tool { "probe_tool" } else { "probe-a" }),
                "{} to {protocol}: {text}",
                app.as_str()
            );
            if stream {
                check_stream(&app, &text, tool, "a");
            }
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let records = loop {
            let records = core.take_usage().await.unwrap();
            if !records.is_empty() {
                break records;
            }
            assert!(tokio::time::Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        for record in &records {
            assert!(
                plan.models
                    .iter()
                    .any(|model| model.alias == record["alias"].as_str().unwrap()
                        && model.auth_index == record["auth_index"].as_str().unwrap()
                        && model.usage_provider == record["provider"].as_str().unwrap()),
                "cross-protocol usage attribution differs: app={} protocol={protocol} provider={} auth_index={} alias={} expected={:?}",
                app.as_str(),record["provider"],record["auth_index"],record["alias"],plan.models.iter().map(|model|(&model.usage_provider,&model.auth_index,&model.alias)).collect::<Vec<_>>()
            );
        }
        core.stop().await.unwrap();
        println!(
            "CPA {} -> {protocol}: conversion/SSE/tool arguments/attribution passed",
            app.as_str()
        );
    }
}

#[tokio::test]
#[ignore = "requires checksum-verified AGENT_PARTY_CPA_BIN; additional Agent protocols on localhost"]
async fn pinned_core_gemini_grok_and_desktop() {
    let binary =
        PathBuf::from(std::env::var_os("AGENT_PARTY_CPA_BIN").expect("set AGENT_PARTY_CPA_BIN"));
    let upstream = MockServer::start().await;
    let gemini = Provider::with_id(
        "g".into(),
        "G".into(),
        json!({"env":{"GOOGLE_GEMINI_BASE_URL":format!("{}/a/v1beta",upstream.origin),"GEMINI_API_KEY":"mock-g-key","GEMINI_MODEL":"gemini-test"}}),
        None,
    );
    let grok = Provider::with_id(
        "g".into(),
        "G".into(),
        json!({"config":format!("[models]\ndefault = 'selected'\n[model.selected]\nname = 'selected'\nmodel = 'shared-model'\nbase_url = '{}/a/v1'\napi_key = 'mock-g-key'\napi_backend = 'responses'\ncontext_window = 10000\n",upstream.origin)}),
        None,
    );
    let mut desktop = provider(&AppType::Claude, "a", &upstream.origin);
    desktop.meta = Some(crate::provider::ProviderMeta {
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-5".into(),
            crate::provider::ClaudeDesktopModelRoute {
                model: "shared-model".into(),
                label_override: None,
                supports_1m: None,
            },
        )]),
        ..Default::default()
    });
    for (app, provider, path, body) in [
        (
            AppType::Gemini,
            gemini,
            "/v1beta/models/gemini-test:generateContent",
            json!({"contents":[{"role":"user","parts":[{"text":"probe"}]}]}),
        ),
        (
            AppType::GrokBuild,
            grok,
            "/v1/responses",
            json!({"model":"shared-model","input":"probe","stream":false}),
        ),
        (
            AppType::ClaudeDesktop,
            desktop,
            "/v1/messages",
            json!({"model":"claude-sonnet-5","max_tokens":100,"messages":[{"role":"user","content":"probe"}]}),
        ),
    ] {
        let plan = CpaPlan::route(&app, &provider).unwrap();
        let mut core = CpaRuntime::start(&binary, &plan).await.unwrap();
        let response = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap()
            .post(format!("{}{path}", core.origin()))
            .bearer_auth(core.client_key())
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let text = response.text().await.unwrap();
        assert!(
            status.is_success() && text.contains("probe-a"),
            "{}: {status} {text}",
            app.as_str()
        );
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let records = loop {
            let records = core.take_usage().await.unwrap();
            if !records.is_empty() {
                break records;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "missing additional Agent usage"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let db = crate::database::Database::memory().unwrap();
        assert!(super::usage::ingest(&db, &app, &plan, records).unwrap() > 0);
        core.stop().await.unwrap();
        println!("CPA {} API-key native protocol passed", app.as_str());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial]
#[ignore = "requires checksum-verified AGENT_PARTY_CPA_BIN; real gateway and CPA, isolated user files"]
async fn desktop_routing_stack_failover_usage_and_native_restore() {
    use crate::{database::Database, mode::controller, store::AppState};
    let _home = crate::test_support::TestHome::new();
    let upstream = MockServer::start().await;
    let db = Arc::new(Database::memory().unwrap());
    let mut a = provider(&AppType::Claude, "a", &upstream.origin);
    a.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .remove("ANTHROPIC_MODEL");
    let b = provider(&AppType::Claude, "b", &upstream.origin);
    db.save_provider(&AppType::Claude, &a).unwrap();
    db.save_provider(&AppType::Claude, &b).unwrap();
    db.set_current_provider(&AppType::Claude, "a").unwrap();
    crate::settings::set_current_provider(&AppType::Claude, Some("a")).unwrap();
    crate::config::write_json_file_private(
        &crate::config::get_claude_settings_path(),
        &json!({"env":a.settings_config["env"],"unrelated":"preserve-me"}),
    )
    .unwrap();
    let mut global = db.get_global_proxy_config().await.unwrap();
    global.listen_port = 0;
    db.update_global_proxy_config(global).await.unwrap();
    let state = AppState::new(db.clone());
    controller::enter(&state, &AppType::Claude, false)
        .await
        .unwrap();
    let port = state.proxy_service.get_status().await.unwrap().port;
    let url = format!("http://127.0.0.1:{port}/v1/messages");
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap();
    let send = |model: String| {
        client.post(&url).json(
            &json!({"model":model,"max_tokens":100,"messages":[{"role":"user","content":"probe"}]}),
        )
    };
    assert!(send("shared-model".into())
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
        .contains("probe-a"));
    assert_eq!(
        send("shared-model".into())
            .header("Origin", "https://untrusted.example")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let before = std::fs::read(crate::config::get_claude_settings_path()).unwrap();
    let mut invalid = b.clone();
    invalid.id = "invalid".into();
    invalid.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("");
    db.save_provider(&AppType::Claude, &invalid).unwrap();
    assert!(controller::set_route(&state, &AppType::Claude, "invalid")
        .await
        .is_err());
    assert_eq!(
        before,
        std::fs::read(crate::config::get_claude_settings_path()).unwrap()
    );
    assert_eq!(
        crate::mode::current::mode_state(&AppType::Claude)
            .proxy_route
            .as_deref(),
        Some("a")
    );
    // Connections need no model defaults; the first request registered its model.
    // Declare a catalog before testing explicit aggregate model publication.
    a.settings_config["env"]["ANTHROPIC_MODEL"] = json!("shared-model");
    db.save_provider(&AppType::Claude, &a).unwrap();
    controller::enter(&state, &AppType::Claude, true)
        .await
        .unwrap();
    controller::set_stack_member(&state, &AppType::Claude, "b", true)
        .await
        .unwrap();
    let stack_state =
        crate::mode::state::stack(&crate::live::engine::DeviceStore::for_device(), "claude")
            .unwrap();
    let alias = stack::encode(
        &AppType::Claude,
        stack_state.key_of("b").unwrap(),
        "shared-model",
        false,
    );
    assert!(send(alias.clone())
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
        .contains("probe-b"));
    controller::set_stack_member(&state, &AppType::Claude, "b", false)
        .await
        .unwrap();
    let count = upstream.state.calls.lock().unwrap().len();
    assert!(!send(alias).send().await.unwrap().status().is_success());
    assert_eq!(upstream.state.calls.lock().unwrap().len(), count);
    controller::enter(&state, &AppType::Claude, false)
        .await
        .unwrap();
    db.add_to_failover_queue(&AppType::Claude, "a").unwrap();
    db.add_to_failover_queue(&AppType::Claude, "b").unwrap();
    let mut config = db.get_proxy_config_for_app(&AppType::Claude).await.unwrap();
    config.auto_failover_enabled = true;
    config.max_retries = 0;
    db.update_proxy_config_for_app(config).await.unwrap();
    upstream.state.failing.lock().unwrap().insert("a".into());
    let response = send("shared-model".into()).send().await.unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    assert!(
        status.is_success() && text.contains("probe-b"),
        "CPA failover: {status} {text}"
    );
    upstream.state.failing.lock().unwrap().clear();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let count: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE provider_id = 'b'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        if count > 0 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "usage did not reach the existing database: {:?}",
            state.proxy_service.get_status().await.unwrap().last_error
        );
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    controller::exit_all(&state).await.unwrap();
    let restored: Value =
        crate::config::read_json_file(&crate::config::get_claude_settings_path()).unwrap();
    assert_eq!(restored["env"]["ANTHROPIC_AUTH_TOKEN"], "mock-a-key");
    assert_eq!(restored["unrelated"], "preserve-me");
    assert!(!state.proxy_service.is_running().await);
    let saved: String = db.conn.lock().unwrap().query_row("SELECT GROUP_CONCAT(provider_id || ':' || COALESCE(error_message,'')) FROM proxy_request_logs", [], |row| row.get(0)).unwrap();
    assert!(!saved.contains("mock-a-key") && !saved.contains("mock-b-key"));
    println!("Desktop CPA routing/Stack/failover, browser guard, failed switch protection, usage DB and native restore passed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires checksum-verified CPA 8.1.29 binary in AGENT_PARTY_CPA_BIN; real resident daemon integration test"]
async fn resident_cpa_v8129_fixed_port_etag_plugins_and_shutdown() {
    use super::resident::{CpaServerConfig, ResidentCpaManager, BUILTIN_CLIENT_SLOTS};

    let binary =
        PathBuf::from(std::env::var_os("AGENT_PARTY_CPA_BIN").expect("set AGENT_PARTY_CPA_BIN"));
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("cpa");

    // Pick a free loopback port so the test never collides with a user's live 8317 daemon.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let test_port = probe.local_addr().unwrap().port();
    drop(probe);

    let manager = ResidentCpaManager::with_root_and_config(
        root.clone(),
        Some(binary),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: test_port,
        },
    );

    // 1. Startup readiness & fixed-port binding
    let status = manager.ensure_started().await.unwrap();
    assert!(status.running, "resident CPA should be running: {status:?}");
    assert_eq!(status.state, "running");
    assert_eq!(status.version.as_deref(), Some(super::CORE_VERSION));
    assert_eq!(status.host.as_deref(), Some("127.0.0.1"));
    assert_eq!(status.port, Some(test_port));
    assert_eq!(status.configured_port, test_port);
    assert!(status.plugin_support, "standard CPA 8.1.29 must support plugins");
    assert!(status.plugins_enabled, "plugins must be enabled in resident config");

    // 2. Persistent client access keys initialized and synced into CPA config
    let keys_before = manager.client_keys().await.unwrap();
    for &slot in BUILTIN_CLIENT_SLOTS {
        assert!(keys_before.agent_key(slot).is_some(), "missing slot {slot}");
    }
    let mgmt = manager.management_client().await.unwrap();
    let (cfg_before, etag_before) = mgmt.get_config().await.unwrap();
    assert!(etag_before.is_some(), "GET /v8/management/config must return ETag");
    let cpa_keys: Vec<String> = cfg_before["access"]["api-keys"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    for &slot in BUILTIN_CLIENT_SLOTS {
        let expected = keys_before.agent_key(slot).unwrap().to_string();
        assert!(
            cpa_keys.contains(&expected),
            "CPA access.api-keys missing slot {slot}"
        );
    }

    // 3. ETag hot-write via /v8/management/config (patch & section put)
    mgmt.patch_config(&json!({ "requests": { "proxy-url": "http://127.0.0.1:7899" } }))
        .await
        .unwrap();
    mgmt.put_config_section("routing/strategy", &json!("round-robin"))
        .await
        .unwrap();
    let (cfg_after, _) = mgmt.get_config().await.unwrap();
    assert_eq!(cfg_after["requests"]["proxy-url"], "http://127.0.0.1:7899");
    assert_eq!(cfg_after["routing"]["strategy"], "round-robin");

    // 4. Dynamic project key creation & hot-sync to access.api-keys
    let project_key = manager.ensure_project_key("proj-stage1-test").await.unwrap();
    assert!(project_key.starts_with("sk-ap-project-"));
    let (cfg_with_project, _) = mgmt.get_config().await.unwrap();
    let keys_after_project: Vec<&str> = cfg_with_project["access"]["api-keys"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(keys_after_project.contains(&project_key.as_str()));

    // 5. Plugin engine endpoint probe
    let plugins_resp = mgmt.list_plugins().await.unwrap();
    assert!(plugins_resp.status.is_success());
    assert_eq!(plugins_resp.plugin_support, Some(true));

    // 6. Restart preserves fixed port and all persistent client keys
    let restarted = manager.restart().await.unwrap();
    assert!(restarted.running);
    assert_eq!(restarted.port, Some(test_port));
    let keys_after_restart = manager.client_keys().await.unwrap();
    assert_eq!(keys_before.agents, keys_after_restart.agents);
    assert_eq!(
        keys_after_restart.project_key("proj-stage1-test"),
        Some(project_key.as_str())
    );

    // 7. Graceful shutdown releases the port cleanly
    manager.stop().await.unwrap();
    let stopped = manager.status().await;
    assert_eq!(stopped.state, "stopped");
    assert!(!stopped.running);
    std::net::TcpListener::bind(("127.0.0.1", test_port))
        .expect("port must be released cleanly after graceful stop");

    println!("Resident CPA v8.1.29 fixed-port, ETag hot-write, plugins probe, and graceful shutdown passed");
}
