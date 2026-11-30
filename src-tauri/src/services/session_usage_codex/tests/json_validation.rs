use super::*;

#[test]
fn test_usage_line_filter_preserves_existing_predicate() {
    let tags = [
        "\"event_msg\"",
        "\"turn_context\"",
        "\"session_meta\"",
        "\"token_usage_record\"",
        "\"token_count\"",
        "\"thread_settings_applied\"",
    ];
    for mask in 0..(1 << tags.len()) {
        let line = tags
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1 << index) != 0)
            .map(|(_, tag)| *tag)
            .collect::<Vec<_>>()
            .join(" ");
        let event = line.contains(tags[0]);
        let expected =
            (event || line.contains(tags[1]) || line.contains(tags[2]) || line.contains(tags[3]))
                && (!event || line.contains(tags[4]) || line.contains(tags[5]));
        assert_eq!(is_usage_line(&line), expected, "tag mask {mask}");
    }
}

#[test]
fn test_parent_record_preserves_value_projection() {
    let records = [
        r#"{"timestamp":"2026-07-10T03:00:01Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100}}}}"#,
        r#"{"payload":{"info":{"last_token_usage":{"output_tokens":10}},"type":"token_count"},"type":"event_msg","timestamp":"2026-07-10T03:00:01Z"}"#,
        r#"{"timestamp":1,"type":false,"payload":{"type":[],"info":{}}}"#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","payload":"legacy payload"}"#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","payload":[]}"#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","payload":[{"type":"token_count","info":{}},true,1.5,"text",null]}"#,
        r#"{"payload":false,"payload":{"type":"token_count","info":{}}}"#,
        r#"{"payload":[1,2,3],"payload":{"type":"token_count","info":{}}}"#,
        r#"{"payload":{"type":"token_count","info":{}},"payload":42}"#,
        r#"{"payload":{"type":"token_count","info":{}},"payload":[{"type":"token_count","info":{}}]}"#,
        r#"{"type":"response_item","type":"event_msg","timestamp":null,"timestamp":"2026-07-10T03:00:01Z","payload":{"type":"token_count","info":{}}}"#,
        r#"{"payload":{"type":"message","type":"token_count","info":{"old":1},"info":{"last_token_usage":{}}},"type":"event_msg"}"#,
        r#"{"payload":{"type":"token_count","info":{}},"payload":null}"#,
        r#"{"payload":null,"payload":{"type":"token_count","info":{}}}"#,
        r#"{"timestamp":null,"type":null,"payload":{"type":null,"info":null}}"#,
        r#"{"unknown":{"nested":[1,true,null,"text"]}}"#,
        "[]",
        r#"[{"timestamp":"2026-07-10T03:00:01Z","payload":{"type":"token_count","info":{}}}]"#,
        r#""legacy record""#,
        "true",
        "-1",
        "18446744073709551615",
        "1.5",
        "null",
    ];
    for line in records {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let record = parse_parent_record(line).unwrap();
        assert_eq!(
            parse_timestamp(record.timestamp.as_ref()),
            parse_timestamp(value.get("timestamp"))
        );
        assert_eq!(
            record
                .event_type
                .as_ref()
                .and_then(serde_json::Value::as_str),
            value.get("type").and_then(serde_json::Value::as_str)
        );
        assert_eq!(
            record
                .payload
                .as_ref()
                .and_then(|payload| payload.event_type.as_ref())
                .and_then(serde_json::Value::as_str),
            value
                .get("payload")
                .and_then(|payload| payload.get("type"))
                .and_then(serde_json::Value::as_str)
        );
        assert_eq!(
            record
                .payload
                .as_ref()
                .and_then(|payload| payload.info.as_ref())
                .filter(|info| !info.is_null()),
            value
                .get("payload")
                .and_then(|payload| payload.get("info"))
                .filter(|info| !info.is_null())
        );
    }
    for line in [
        r#"{"timestamp":"2026-07-10T03:00:01Z","payload":{ "#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","ignored":{"text":"\ud800"}}"#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","payload":{"text":"\udc00"}}"#,
        r#"{"timestamp":"2026-07-10T03:00:01Z","ignored":[1e999]}"#,
        r#"{"payload":["\ud800"],"payload":{"type":"token_count","info":{}}}"#,
        r#"{"payload":[1e999],"payload":null}"#,
        r#"{"payload":[{"\udc00":null}]}"#,
        r#"["\ud800"]"#,
        "{} {}",
    ] {
        assert!(serde_json::from_str::<serde_json::Value>(line).is_err());
        assert!(parse_parent_record(line).is_err());
    }
}

#[test]
fn test_projected_json_preserves_value_validation() {
    // Exercise all three validation paths: a top-level non-object, a legacy
    // payload, and an ignored field. Even overwritten values must be valid.
    let values = [
        "null",
        "true",
        "false",
        "0",
        "-1",
        "1.5",
        "1e300",
        "1e999",
        "18446744073709551616",
        r#""\ud83d\ude00""#,
        r#""\ud800""#,
        r#""\udc00""#,
        r#"{"\ud800":0}"#,
        "[1,]",
        "{\"a\":}",
        "01",
        "",
    ];
    let nested = (125..=130).map(|depth| format!("{}0{}", "[".repeat(depth), "]".repeat(depth)));
    for value in values.iter().map(|value| value.to_string()).chain(nested) {
        for line in [
            value.clone(),
            format!(r#"{{"payload":{value},"payload":null}}"#),
            format!(r#"{{"ignored":{value}}}"#),
            format!(r#"{{"payload":{{"ignored":{value}}}}}"#),
        ] {
            let expected = serde_json::from_str::<serde_json::Value>(&line).is_ok();
            assert_eq!(parse_parent_record(&line).is_ok(), expected, "{line}");
            assert_eq!(
                serde_json::from_slice::<IgnoredJsonValue>(line.as_bytes()).is_ok(),
                expected,
                "{line}"
            );
        }
    }
    // from_slice must reject invalid UTF-8 too, including object keys.
    for line in [b"\"\xff\"".as_slice(), b"{\"\xff\":0}", b"[\"\xff\"]"] {
        assert!(serde_json::from_slice::<serde_json::Value>(line).is_err());
        assert!(serde_json::from_slice::<IgnoredJsonValue>(line).is_err());
    }
}
