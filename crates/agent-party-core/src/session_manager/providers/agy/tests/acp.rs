use super::*;

#[test]
fn agy_discovers_t3_code_and_standalone_acp_roots_deduplicating_t3_home_and_skipping_symlinks() {
    let home = tempfile::tempdir().unwrap();
    let default_t3 = home.path().join(".t3");
    let custom_t3 = home.path().join("custom-t3");
    let key_profiles = home.path().join(".agent-party/agy");
    let key_profile = key_profiles.join("relay");
    let userdata_inst_b = default_t3.join("userdata/providers/antigravity/inst-b");
    let userdata_inst_a = default_t3.join("userdata/providers/antigravity/inst-a");
    let dev_inst = custom_t3.join("dev/providers/antigravity/dev-inst");
    for dir in [&key_profile, &userdata_inst_b, &userdata_inst_a, &dev_inst] {
        fs::create_dir_all(dir).unwrap();
    }
    // Non-directory entries and symlinked instance directories must be skipped.
    fs::write(
        default_t3.join("userdata/providers/antigravity/not-a-dir"),
        b"",
    )
    .unwrap();
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            outside.path(),
            default_t3.join("userdata/providers/antigravity/symlink-inst"),
        )
        .unwrap();
        let t3_link = home.path().join("t3-link");
        std::os::unix::fs::symlink(&default_t3, &t3_link).unwrap();
        assert_eq!(
            collect_t3_code_homes(home.path(), Some(t3_link)),
            vec![home.path().join("t3-link")]
        );
    }

    assert_eq!(
        collect_t3_code_homes(home.path(), Some(default_t3.clone())),
        vec![default_t3.clone()]
    );
    let t3_homes = collect_t3_code_homes(home.path(), Some(custom_t3.clone()));
    assert_eq!(t3_homes, vec![custom_t3.clone(), default_t3.clone()]);

    let cli = home.path().join(".gemini/antigravity-cli");
    let sources = session_sources_for(cli.clone(), &key_profiles, &t3_homes);
    assert_eq!(
        sources,
        vec![
            SessionSource {
                root: cli.join("brain"),
                resume: ResumeMode::Default,
            },
            SessionSource {
                root: home.path().join(".gemini/antigravity/brain"),
                resume: ResumeMode::Default,
            },
            SessionSource {
                root: home.path().join(".gemini/antigravity-acp/brain"),
                resume: ResumeMode::Unsupported,
            },
            SessionSource {
                root: key_profile.join("antigravity-cli/brain"),
                resume: ResumeMode::PrivateProfile(key_profile),
            },
            SessionSource {
                root: dev_inst.join("antigravity-acp/brain"),
                resume: ResumeMode::Unsupported,
            },
            SessionSource {
                root: userdata_inst_a.join("antigravity-acp/brain"),
                resume: ResumeMode::Unsupported,
            },
            SessionSource {
                root: userdata_inst_b.join("antigravity-acp/brain"),
                resume: ResumeMode::Unsupported,
            },
        ]
    );
}

#[test]
#[serial_test::serial]
fn agy_scans_t3_code_acp_sessions_without_resume_command_unwraps_t3_prompts_and_refuses_delete() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let home = crate::test_support::TestHome::new();
    let acp_app = home
        .path()
        .join(".t3/userdata/providers/antigravity/inst-hash-1/antigravity-acp");
    let brain = acp_app.join("brain");
    let convs = acp_app.join("conversations");
    let project = home.path().join("workspace").join("demo");
    fs::create_dir_all(&convs).unwrap();
    fs::create_dir_all(&project).unwrap();
    let workspace_uris =
        serde_json::to_string(&[url::Url::from_file_path(&project).unwrap().to_string()]).unwrap();

    for id in ["t3-titled", "t3-untitled"] {
        fs::write(convs.join(format!("{id}.db")), b"").unwrap();
    }
    let db = rusqlite::Connection::open(acp_app.join("conversation_summaries.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE conversation_summaries(
                conversation_id TEXT,
                title TEXT,
                workspace_uris TEXT,
                preview TEXT,
                last_modified_time TEXT,
                step_count INTEGER,
                nesting_depth INTEGER,
                agent_name TEXT
            );",
    )
    .unwrap();
    db.execute(
            "INSERT INTO conversation_summaries VALUES ('t3-titled','Titled T3 Thread',?1,'<t3_code_instructions>','2026-11-21 10:00:00+00:00',4,0,'')",
            [&workspace_uris],
        )
        .unwrap();
    db.execute(
            "INSERT INTO conversation_summaries VALUES ('t3-untitled','',?1,'<t3_code_instructions>','2026-11-21 10:05:00+00:00',2,0,'')",
            [&workspace_uris],
        )
        .unwrap();
    drop(db);

    let titled_file = brain.join("t3-titled/.system_generated/logs/transcript_full.jsonl");
    write_jsonl(
        &titled_file,
        &[
            json!({
                "step_index": 0,
                "type": "USER_INPUT",
                "created_at": "2026-11-21T10:00:00Z",
                "content": "<USER_REQUEST>\n<t3_code_instructions>\n## T3 Code rules\n</t3_code_instructions>\n\n<user_request>\nCheck Antigravity usage\n</user_request><runtime_info>info</runtime_info>\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\ntime\n</ADDITIONAL_METADATA>"
            }),
            json!({
                "step_index": 1,
                "type": "PLANNER_RESPONSE",
                "status": "DONE",
                "content": "Checking now.",
                "input_tokens": 100,
                "output_tokens": 20
            }),
            json!({
                "step_index": 2,
                "type": "USER_INPUT",
                "created_at": "2026-11-21T10:01:00Z",
                "content": "<USER_REQUEST>\nFollow up question\n</USER_REQUEST>"
            }),
        ],
    );
    write_jsonl(
        &brain.join("t3-untitled/.system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0,
            "type": "USER_INPUT",
            "created_at": "2026-11-21T10:05:00Z",
            "content": "<USER_REQUEST>\n<t3_code_instructions>\nrules\n</t3_code_instructions>\n\n<user_request>\nUntitled prompt text\n</user_request>\n</USER_REQUEST>"
        })],
    );
    write_jsonl(
        &brain.join("t3-subagent/.system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0,
            "type": "SYSTEM_MESSAGE",
            "content": "subagent task"
        })],
    );

    let mut sessions = scan_sessions();
    sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    assert_eq!(sessions.len(), 2);

    assert_eq!(sessions[0].session_id, "t3-titled");
    assert_eq!(sessions[0].title.as_deref(), Some("Titled T3 Thread"));
    assert_eq!(sessions[0].summary, None);
    assert_eq!(sessions[0].resume_command, None);
    assert_eq!(
        sessions[0].project_dir.as_deref().map(Path::new),
        Some(project.as_path())
    );

    assert_eq!(sessions[1].session_id, "t3-untitled");
    assert_eq!(sessions[1].title.as_deref(), Some("Untitled prompt text"));
    assert_eq!(sessions[1].summary.as_deref(), Some("Untitled prompt text"));
    assert_eq!(sessions[1].resume_command, None);

    // validate_source accepts the discovered T3 Code ACP transcript via session_roots().
    let source_path = sessions[0].source_path.as_deref().unwrap();
    assert!(crate::session_manager::content::validate_source("agy", source_path).is_ok());

    let messages = load_messages(Path::new(source_path)).unwrap();
    assert_eq!(messages[0].content, "Check Antigravity usage");
    assert_eq!(messages[2].content, "Follow up question");

    // Usage sync sees main and subagent transcripts alike.
    let mut transcript_ids: Vec<_> = transcript_files().into_iter().map(|(id, _)| id).collect();
    transcript_ids.sort();
    assert_eq!(transcript_ids, ["t3-subagent", "t3-titled", "t3-untitled"]);

    // ACP sessions remain read-only for deletion.
    let delete_err = delete_session(
        &brain.canonicalize().unwrap(),
        &titled_file.canonicalize().unwrap(),
        "t3-titled",
    )
    .unwrap_err();
    assert!(delete_err.contains("Delete this session in Antigravity"));
    assert!(titled_file.is_file());
}
