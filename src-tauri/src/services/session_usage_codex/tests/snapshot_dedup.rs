use super::*;

#[test]
fn test_interleaved_counter_lanes_use_exact_last_usage() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    let bengal_event = token_count_with_last_at(
        87_709_262,
        83_563_008,
        240_919,
        151_258,
        147_200,
        87,
        "codex_bengalfox",
        "2026-07-10T03:00:03Z",
    );
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_with_last_at(
                76_780_408,
                73_010_432,
                243_036,
                175_074,
                169_728,
                6_827,
                "codex",
                "2026-07-10T03:00:02Z",
            ),
            bengal_event.clone(),
            token_count_with_last_at(
                76_962_538,
                73_180_160,
                243_258,
                182_130,
                169_728,
                222,
                "codex",
                "2026-07-10T03:00:04Z",
            ),
            // Repeated snapshots are notifications, not additional API usage.
            bengal_event,
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| {
            (
                event.delta.input,
                event.delta.cached_input,
                event.delta.output,
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(
        deltas,
        vec![
            (175_074, 169_728, 6_827),
            (151_258, 147_200, 87),
            (182_130, 169_728, 222),
        ]
    );
    assert!(parsed.token_events[3].delta.is_zero());
    Ok(())
}

#[test]
fn test_cross_limit_snapshot_replay_is_not_double_counted() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:02Z"),
            token_count_with_last_at(
                1_000,
                0,
                10,
                100,
                0,
                10,
                "codex_bengalfox",
                "2026-07-10T03:00:03Z",
            ),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100]);
    Ok(())
}

#[test]
fn test_adjacent_replay_burst_across_multiple_sources_is_deduped() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:02Z"),
            token_count_with_last_at(
                1_000,
                0,
                10,
                100,
                0,
                10,
                "codex_bengalfox",
                "2026-07-10T03:00:03Z",
            ),
            token_count_with_last_at(
                1_000,
                0,
                10,
                100,
                0,
                10,
                "codex_spark",
                "2026-07-10T03:00:04Z",
            ),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100]);
    Ok(())
}

#[test]
fn test_cross_source_replay_remains_adjacent_across_non_token_events() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:02Z"),
            turn_context_for_model_at("gpt-5.6-sol", "2026-07-10T03:00:03Z"),
            token_count_with_last_at(
                1_000,
                0,
                10,
                100,
                0,
                10,
                "codex_bengalfox",
                "2026-07-10T03:00:04Z",
            ),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100]);
    Ok(())
}

#[test]
fn test_same_source_repeat_is_deduped_after_another_source_advances() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:02Z"),
            token_count_with_last_at(
                2_000,
                0,
                20,
                100,
                0,
                10,
                "codex_bengalfox",
                "2026-07-10T03:00:03Z",
            ),
            // `codex` has not advanced since its X snapshot, so this is a
            // same-source replay even though another source was interleaved.
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:04Z"),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100, 100]);
    Ok(())
}

#[test]
fn test_stale_cross_source_signature_does_not_swallow_reset() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            // `codex` emits snapshot X.
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:02Z"),
            // X is replayed under another rate-limit source.
            token_count_with_last_at(
                1_000,
                0,
                10,
                100,
                0,
                10,
                "codex_bengalfox",
                "2026-07-10T03:00:03Z",
            ),
            // The original source advances to Y.
            token_count_with_last_at(2_000, 0, 20, 100, 0, 10, "codex", "2026-07-10T03:00:04Z"),
            // A genuine reset later reproduces X. The stale copy retained
            // by `codex_bengalfox` must not classify this as a replay.
            token_count_with_last_at(1_000, 0, 10, 100, 0, 10, "codex", "2026-07-10T03:00:05Z"),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100, 100, 100]);
    Ok(())
}

#[test]
fn test_full_snapshot_dedupe_allows_counter_reset() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    let first = token_count_with_last_at(100, 50, 10, 100, 50, 10, "codex", "2026-07-10T03:00:02Z");
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            first.clone(),
            first,
            token_count_with_last_at(200, 100, 20, 100, 50, 10, "codex", "2026-07-10T03:00:04Z"),
            // A restarted counter may legitimately return to an older
            // total after another full snapshot has advanced the source.
            token_count_with_last_at(100, 50, 10, 50, 25, 5, "codex", "2026-07-10T03:00:05Z"),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100, 100, 50]);
    Ok(())
}
