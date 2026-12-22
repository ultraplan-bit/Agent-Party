use super::*;

#[test]
fn load_messages_includes_function_call_and_output() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"list files\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:14Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"name\":\"shell\",\"arguments\":\"{\\\"cmd\\\":[\\\"ls\\\"]}\",\"call_id\":\"call_1\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:15Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"call_1\",\"output\":\"file1.txt\\nfile2.txt\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:16Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Done.\"}]}}\n",
        ),
    )
    .expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 4);

    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[0].content, "list files");

    assert_eq!(msgs[1].role, "assistant");
    assert!(msgs[1].content.contains("[Tool: shell]"));

    assert_eq!(msgs[2].role, "tool");
    assert!(msgs[2].content.contains("file1.txt"));

    assert_eq!(msgs[3].role, "assistant");
    assert_eq!(msgs[3].content, "Done.");
}

#[test]
fn load_messages_maps_messages_and_injections() {
    let (_tmp, path, msgs) = load_fixture(&rollout_fixture());

    // developer → system 注入；AGENTS.md / environment_context → user 注入
    assert_eq!((msgs[0].role.as_str(), msgs[0].injected), ("system", true));
    assert!(msgs[1].injected && msgs[1].content.starts_with("# AGENTS.md"));
    assert!(msgs[2].injected && msgs[2].content.starts_with("<environment_context>"));
    assert_eq!(msgs[0].turn_id.as_deref(), Some(T1));

    // 用户提问：文字 + 图片（剥掉 <image> 包装标签）
    let question = &msgs[3];
    assert_eq!((question.role.as_str(), question.injected), ("user", false));
    assert!(
        matches!(&question.blocks[0], SessionBlock::Text { text, .. } if text == "按截图更新 README")
    );
    let SessionBlock::Image { image } = &question.blocks[1] else {
        panic!("缺图片块: {:?}", question.blocks);
    };
    assert_eq!(image.media_type, "image/png");
    let ImageSource::Inline { content } = &image.source else {
        panic!("应为内联图片");
    };
    assert_eq!(resolve(&path, content), Value::String(PNG.to_string()));
    assert!(question.content.contains("[Image: image/png"));

    // reasoning summary 并入下一条工具调用消息
    let thinking = &msgs[4];
    assert!(matches!(
        &thinking.blocks[0],
        SessionBlock::Thinking { summary: Some(s), redacted: false, .. } if s == "**Inspecting README**"
    ));
    assert!(matches!(&thinking.blocks[1], SessionBlock::ToolCall { id, .. } if id == "call_read"));

    // IDE 上下文提取出真正的提问
    let ide = msgs
        .iter()
        .find(|m| m.role == "user" && m.turn_id.as_deref() == Some(T3))
        .unwrap();
    assert_eq!(ide.content, "检查 docs 死链");
    assert!(!ide.injected);

    // 最终回复挂上模型、token 与 phase
    let reply = msgs
        .iter()
        .find(|m| m.content == "README 已更新。")
        .unwrap();
    let meta = reply.meta.as_ref().unwrap();
    assert_eq!(meta.model.as_deref(), Some("gpt-6.1"));
    assert_eq!(
        (
            meta.input_tokens,
            meta.output_tokens,
            meta.cache_read_tokens,
            meta.cache_write_tokens,
            meta.reasoning_tokens
        ),
        (Some(48211), Some(1290), Some(40960), None, Some(512))
    );
    assert_eq!(meta.stop_reason.as_deref(), Some("final_answer"));

    // 子代理消息
    let sub = msgs.last().unwrap();
    assert!(matches!(
        &sub.blocks[0],
        SessionBlock::Event { kind: EventKind::SubAgent, text: Some(t), .. } if t == "/root/docs: Found 2 broken links"
    ));
    assert!(matches!(&sub.blocks[1], SessionBlock::Text { text, .. } if text == "docs/a.md:14"));
}

/// 输出与契约 fixture 同形：能被模型无损往返，content 等于 blocks 投影，
/// 且每种块用到的字段都在共享 fixture 出现过（或是可选的引用字段）。
#[test]
fn load_messages_output_matches_fixture_shape() {
    let (_tmp, _path, msgs) = load_fixture(&rollout_fixture());
    let json = serde_json::to_value(&msgs).unwrap();
    let round: Vec<SessionMessage> = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(&round).unwrap(), json);
    for msg in &msgs {
        assert_eq!(msg.content, project_content(&msg.blocks));
        assert!(!msg.blocks.is_empty(), "Codex 消息都应有 blocks");
    }

    let mut known: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    for raw in [
        include_str!("../../../../../../../tests/fixtures/sessions/codex.messages.json"),
        include_str!("../../../../../../../tests/fixtures/sessions/claude.messages.json"),
        include_str!("../../../../../../../tests/fixtures/sessions/opencode.messages.json"),
    ] {
        let fixture: Value = serde_json::from_str(raw).unwrap();
        for block in fixture
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|m| m["blocks"].as_array().cloned().unwrap_or_default())
        {
            let ty = block["type"].as_str().unwrap().to_string();
            known
                .entry(ty)
                .or_default()
                .extend(block.as_object().unwrap().keys().cloned());
        }
    }
    for block in json
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["blocks"].as_array().cloned().unwrap_or_default())
    {
        let ty = block["type"].as_str().unwrap();
        let keys = known
            .get(ty)
            .unwrap_or_else(|| panic!("fixture 里没有块类型 {ty}"));
        for key in block.as_object().unwrap().keys() {
            assert!(keys.contains(key), "{ty}.{key} 不在 fixture 字段集合里");
        }
    }
}

#[test]
fn wrapped_tag_text_is_injected() {
    assert!(is_wrapped_in_tag(
        "<recommended_plugins>\nx\n</recommended_plugins>"
    ));
    assert!(is_wrapped_in_tag(
        "<in-app-browser-context src=\"a\">x</in-app-browser-context>"
    ));
    assert!(!is_wrapped_in_tag("<div> 为什么不渲染"));
    assert!(!is_wrapped_in_tag("修一下 <b>x</b>"));
    assert!(!is_wrapped_in_tag("<a>x</b>"));
}
