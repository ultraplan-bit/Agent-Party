use super::*;

/// 按 Codex 实际写出的键顺序（timestamp、type、payload）拼一行；`json!` 会把键
/// 按字母排序，行头判断种类靠的是真实顺序
fn raw_line(timestamp: &str, kind: &str, payload: &str) -> String {
    format!(r#"{{"timestamp":"{timestamp}","type":"{kind}","payload":{payload}}}"#)
}

fn raw_item(timestamp: &str, payload: &str) -> String {
    raw_line(timestamp, "response_item", payload)
}

fn raw_usage(input: u64, output: u64) -> String {
    format!(
        r#"{{"input_tokens":{input},"cached_input_tokens":0,"output_tokens":{output},"reasoning_output_tokens":0,"total_tokens":{}}}"#,
        input + output
    )
}

/// `total` 是累计用量，`last` 是这一次请求的用量
fn raw_token_count(timestamp: &str, total: (u64, u64), last: (u64, u64)) -> String {
    raw_line(
        timestamp,
        "event_msg",
        &format!(
            r#"{{"type":"token_count","info":{{"total_token_usage":{},"last_token_usage":{}}},"rate_limits":{{"limit_id":"codex"}}}}"#,
            raw_usage(total.0, total.1),
            raw_usage(last.0, last.1)
        ),
    )
}

fn parsed_timings(lines: &[String]) -> Vec<Option<EstimatedTiming>> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    fs::write(&file, lines.join("\n") + "\n").unwrap();
    parse_codex_file(&file, Some(PARENT_ID.to_string()))
        .unwrap()
        .token_events
        .iter()
        .filter(|event| event.event_index.is_some())
        .map(|event| event.timing)
        .collect()
}

fn parsed_latencies(lines: &[String]) -> Vec<Option<i64>> {
    parsed_timings(lines)
        .into_iter()
        .map(|timing| timing.map(|t| t.latency_ms))
        .collect()
}

fn parsed_first_tokens(lines: &[String]) -> Vec<Option<i64>> {
    parsed_timings(lines)
        .into_iter()
        .map(|timing| timing.and_then(|t| t.first_token_ms))
        .collect()
}

/// 新版 Codex 的 `item_completed`，键顺序照实际日志
fn raw_item_completed(timestamp: &str, item_type: &str, started_at_ms: i64) -> String {
    raw_line(
        timestamp,
        "event_msg",
        &format!(
            r#"{{"type":"item_completed","thread_id":"t","turn_id":"u","item":{{"type":"{item_type}","id":"i1","content":[]}},"started_at_ms":{started_at_ms},"completed_at_ms":{started_at_ms}}}"#
        ),
    )
}

const USER_MESSAGE: &str = r#"{"type":"message","role":"user","content":[]}"#;
const ASSISTANT_MESSAGE: &str = r#"{"type":"message","role":"assistant","content":[]}"#;
const REASONING: &str = r#"{"type":"reasoning","summary":[]}"#;
const TOOL_CALL: &str = r#"{"type":"custom_tool_call","call_id":"c1","name":"shell"}"#;
const TOOL_OUTPUT: &str = r#"{"type":"custom_tool_call_output","call_id":"c1","output":"ok"}"#;

#[test]
fn test_latency_ends_at_usage_record_not_at_delayed_token_count() -> Result<(), AppError> {
    let lines = vec![
        raw_line(
            "2026-10-02T03:00:00.000Z",
            "turn_context",
            r#"{"model":"gpt-5"}"#,
        ),
        raw_item("2026-10-02T03:00:01.000Z", USER_MESSAGE),
        raw_item("2026-10-02T03:00:05.000Z", REASONING),
        raw_item("2026-10-02T03:00:09.000Z", TOOL_CALL),
        // 响应在这里结束；token_count 要等工具跑完才写
        raw_line(
            "2026-10-02T03:00:09.500Z",
            "token_usage_record",
            &format!(r#"{{"turn_id":"t1","usage":{}}}"#, raw_usage(100, 600)),
        ),
        raw_item("2026-10-02T03:00:20.000Z", TOOL_OUTPUT),
        raw_token_count("2026-10-02T03:00:20.001Z", (100, 600), (100, 600)),
        // 第二次请求：用量记录对不上这次请求，不采信，退回 token_count 的时刻
        raw_item("2026-10-02T03:00:25.000Z", REASONING),
        raw_item("2026-10-02T03:00:30.000Z", ASSISTANT_MESSAGE),
        raw_line(
            "2026-10-02T03:00:30.200Z",
            "token_usage_record",
            &format!(r#"{{"turn_id":"other","usage":{}}}"#, raw_usage(1, 999)),
        ),
        raw_token_count("2026-10-02T03:00:30.300Z", (300, 1300), (200, 700)),
    ];

    assert_eq!(parsed_latencies(&lines), vec![Some(8_500), Some(10_299)]);

    // 估出来的耗时要落进库里
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    let mut contents = session_meta(PARENT_ID).to_string();
    contents.push('\n');
    contents.push_str(&(lines.join("\n") + "\n"));
    fs::write(&file, contents).unwrap();
    let db = Database::memory()?;
    sync_test_file(&db, &file, &[&file])?;
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare("SELECT latency_ms FROM proxy_request_logs ORDER BY request_id")
        .unwrap();
    let stored: Vec<i64> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    assert_eq!(stored, vec![8_500, 10_299]);
    Ok(())
}

#[test]
fn test_first_token_is_the_earliest_model_output_item_start() -> Result<(), AppError> {
    // 2026-10-02T03:00:00Z 的毫秒时间戳
    let base = 1_790_910_000_000;
    let lines = vec![
        raw_line(
            "2026-10-02T03:00:00.000Z",
            "turn_context",
            r#"{"model":"gpt-5"}"#,
        ),
        raw_item("2026-10-02T03:00:01.000Z", USER_MESSAGE),
        // 第一次请求：思考从 3.2 秒开始，回复晚一些；工具执行项不算模型输出
        raw_item_completed("2026-10-02T03:00:05.000Z", "Reasoning", base + 3_200),
        raw_item("2026-10-02T03:00:05.001Z", REASONING),
        raw_item_completed("2026-10-02T03:00:06.000Z", "AgentMessage", base + 5_500),
        raw_item("2026-10-02T03:00:06.001Z", ASSISTANT_MESSAGE),
        raw_line(
            "2026-10-02T03:00:06.100Z",
            "token_usage_record",
            &format!(r#"{{"turn_id":"t1","usage":{}}}"#, raw_usage(100, 600)),
        ),
        raw_token_count("2026-10-02T03:00:06.101Z", (100, 600), (100, 600)),
        // 第二次请求一开头就是工具调用，没有思考和回复项，推不出首字
        raw_item_completed("2026-10-02T03:00:07.000Z", "CommandExecution", base + 6_500),
        raw_item("2026-10-02T03:00:09.000Z", TOOL_CALL),
        raw_line(
            "2026-10-02T03:00:09.100Z",
            "token_usage_record",
            &format!(r#"{{"turn_id":"t1","usage":{}}}"#, raw_usage(200, 700)),
        ),
        raw_token_count("2026-10-02T03:00:09.101Z", (300, 1300), (200, 700)),
        // 第三次请求：开始时刻比起点还早，说明对不上，不要
        raw_item_completed("2026-10-02T03:00:11.000Z", "AgentMessage", base + 9_000),
        raw_item("2026-10-02T03:00:11.001Z", ASSISTANT_MESSAGE),
        raw_line(
            "2026-10-02T03:00:11.100Z",
            "token_usage_record",
            &format!(r#"{{"turn_id":"t1","usage":{}}}"#, raw_usage(300, 800)),
        ),
        raw_token_count("2026-10-02T03:00:11.101Z", (600, 2100), (300, 800)),
    ];

    assert_eq!(
        parsed_latencies(&lines),
        vec![Some(5_100), Some(2_999), Some(1_999)]
    );
    assert_eq!(parsed_first_tokens(&lines), vec![Some(2_200), None, None]);

    // 推出来的首字要落进库里
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    let mut contents = session_meta(PARENT_ID).to_string();
    contents.push('\n');
    contents.push_str(&(lines.join("\n") + "\n"));
    fs::write(&file, contents).unwrap();
    let db = Database::memory()?;
    sync_test_file(&db, &file, &[&file])?;
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare("SELECT first_token_ms FROM proxy_request_logs ORDER BY request_id")
        .unwrap();
    let stored: Vec<Option<i64>> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    assert_eq!(stored, vec![Some(2_200), None, None]);
    Ok(())
}

#[test]
fn test_latency_without_usage_record_stops_before_tool_execution() {
    let lines = vec![
        raw_item("2026-08-03T03:00:01.000Z", USER_MESSAGE),
        raw_item("2026-08-03T03:00:06.000Z", TOOL_CALL),
        // 工具跑了 10 秒，token_count 紧跟着工具结果写出
        raw_item("2026-08-03T03:00:16.000Z", TOOL_OUTPUT),
        raw_token_count("2026-08-03T03:00:16.001Z", (100, 600), (100, 600)),
        // 限额刷新时重发的快照不是一次请求，不能把下一次请求的起点往后挪
        raw_token_count("2026-08-03T03:00:17.000Z", (100, 600), (100, 600)),
        raw_item("2026-08-03T03:00:20.000Z", REASONING),
        raw_item("2026-08-03T03:00:22.000Z", ASSISTANT_MESSAGE),
        raw_token_count("2026-08-03T03:00:22.100Z", (300, 1300), (200, 700)),
    ];

    assert_eq!(parsed_latencies(&lines), vec![Some(5_000), Some(6_099)]);
}

#[test]
fn test_latency_ignores_items_written_after_their_token_count() {
    // 2025 年的布局：输出项和工具结果补写在它们那次响应的 token_count 之后
    let lines = vec![
        raw_item("2025-10-30T08:00:01.000Z", USER_MESSAGE),
        raw_token_count("2025-10-30T08:00:08.000Z", (100, 600), (100, 600)),
        raw_item("2025-10-30T08:00:08.000Z", REASONING),
        raw_item("2025-10-30T08:00:08.001Z", TOOL_CALL),
        raw_item("2025-10-30T08:00:08.001Z", TOOL_OUTPUT),
        raw_line(
            "2025-10-30T08:00:08.002Z",
            "turn_context",
            r#"{"model":"gpt-5"}"#,
        ),
        // 用户隔了一分多钟才发下一条消息，这段空闲不算进请求耗时
        raw_item("2025-10-30T08:01:40.000Z", USER_MESSAGE),
        raw_token_count("2025-10-30T08:01:50.000Z", (300, 1300), (200, 700)),
    ];

    assert_eq!(parsed_latencies(&lines), vec![Some(7_000), Some(10_000)]);
}

#[test]
fn test_timing_line_is_classified_from_the_line_head() {
    let long_output = format!(
        r#"{{"type":"function_call_output","call_id":"c1","output":"{}"}}"#,
        "x".repeat(4 * LINE_HEAD_BYTES)
    );
    assert_eq!(
        classify_timing_line(&raw_item("2026-10-02T03:00:00.250Z", &long_output)),
        Some((1_790_910_000_250, TimingLine::ToolOutput))
    );
    // 正文里出现的字样不影响判断：种类只看信封上的 type
    let quoted = r#"{"type":"message","role":"user","content":"\"type\":\"token_usage_record\""}"#;
    assert_eq!(
        classify_timing_line(&raw_item("2026-10-02T03:00:00.250Z", quoted)).map(|line| line.1),
        Some(TimingLine::Boundary)
    );
    assert_eq!(
        classify_timing_line(&raw_line(
            "2026-10-02T03:00:00.250Z",
            "event_msg",
            r#"{"type":"task_started"}"#
        ))
        .map(|line| line.1),
        Some(TimingLine::TurnReset)
    );
    assert_eq!(
        classify_timing_line(&raw_line(
            "2026-10-02T03:00:00.250Z",
            "event_msg",
            r#"{"type":"item_completed"}"#
        )),
        None
    );
}

#[test]
fn test_latency_does_not_inherit_the_start_of_an_aborted_request() {
    const DEVELOPER_MESSAGE: &str = r#"{"type":"message","role":"developer","content":[]}"#;
    let lines = vec![
        raw_item("2026-10-02T03:00:01.000Z", USER_MESSAGE),
        // 这次请求出了一段思考就被用户中断，等不到 token_count
        raw_item("2026-10-02T03:00:10.000Z", REASONING),
        raw_line(
            "2026-10-02T03:00:20.000Z",
            "event_msg",
            r#"{"type":"turn_aborted","reason":"interrupted"}"#,
        ),
        raw_line(
            "2026-10-02T03:02:00.000Z",
            "event_msg",
            r#"{"type":"task_started"}"#,
        ),
        raw_item("2026-10-02T03:02:00.010Z", USER_MESSAGE),
        raw_item("2026-10-02T03:02:20.000Z", REASONING),
        raw_item("2026-10-02T03:02:30.000Z", ASSISTANT_MESSAGE),
        raw_token_count("2026-10-02T03:02:30.100Z", (100, 600), (100, 600)),
        // 响应中途插进来的 developer 消息不是新一轮，起点不动
        raw_item("2026-10-02T03:02:35.000Z", REASONING),
        raw_item("2026-10-02T03:02:36.000Z", DEVELOPER_MESSAGE),
        raw_item("2026-10-02T03:02:40.000Z", ASSISTANT_MESSAGE),
        raw_token_count("2026-10-02T03:02:40.200Z", (300, 1300), (200, 700)),
    ];

    assert_eq!(parsed_latencies(&lines), vec![Some(30_090), Some(10_100)]);
}
