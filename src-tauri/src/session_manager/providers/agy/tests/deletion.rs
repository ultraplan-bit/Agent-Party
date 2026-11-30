use super::*;

#[test]
fn agy_jetbox_drops_only_the_entry_keyed_by_the_session() {
    let parent = jetbox_entry("aaa-1", b"title");
    // A child summary mentions its parent's id; only the key decides which entry goes.
    let child = jetbox_entry("bbb-2", b"parent aaa-1");
    let file = [parent.clone(), child.clone()].concat();

    assert_eq!(jetbox_without(&file, "aaa-1").unwrap(), Some(child.clone()));
    assert_eq!(jetbox_without(&file, "bbb-2").unwrap(), Some(parent));
    assert_eq!(jetbox_without(&file, "ccc-3").unwrap(), None);
    assert_eq!(jetbox_without(&[], "aaa-1").unwrap(), None);
}

#[test]
fn agy_jetbox_refuses_layouts_it_does_not_know() {
    let entry = jetbox_entry("aaa-1", b"title");
    for file in [
        [entry.clone(), len_field(2, b"x")].concat(), // another top-level field
        [entry.clone(), vec![0x08, 0x01]].concat(),   // a varint at top level
        len_field(1, &len_field(2, b"no key first")), // entry without a key
        entry[..entry.len() - 1].to_vec(),            // truncated
    ] {
        assert!(jetbox_without(&file, "aaa-1").is_err());
    }
}

#[test]
fn agy_delete_removes_index_entries_and_files_of_one_cli_conversation() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let fixture = AgyFixture::new("antigravity-cli", &["aaa-1", "bbb-2"]);

    assert_eq!(fixture.delete("aaa-1"), Ok(true));

    assert!(fixture.traces("aaa-1").is_empty());
    assert_eq!(fixture.rows("conversation_summaries", "aaa-1"), 0);
    assert_eq!(fixture.rows("conversations_fts", "aaa-1"), 0);
    assert_eq!(fixture.jetbox(), jetbox_entry("bbb-2", b"summary"));
    assert_eq!(fixture.traces("bbb-2").len(), 4);
    assert_eq!(fixture.rows("conversation_summaries", "bbb-2"), 1);
    assert_eq!(fixture.rows("conversations_fts", "bbb-2"), 1);
}

#[test]
fn agy_delete_refuses_open_ide_and_unrecognized_conversations_without_changes() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let fixture = AgyFixture::new("antigravity-cli", &["aaa-1"]);
    let held = fs::File::open(fixture.app.join("presence/aaa-1.lock")).unwrap();
    held.lock().unwrap();
    assert!(fixture.delete("aaa-1").unwrap_err().contains("open in agy"));
    drop(held);
    assert_eq!(fixture.traces("aaa-1").len(), 4);

    let original = fixture.jetbox();
    fs::write(
        fixture.app.join("jetbox_summaries_proto.pb"),
        [original.clone(), vec![0x08, 0x01]].concat(),
    )
    .unwrap();
    assert!(fixture.delete("aaa-1").is_err());
    assert_eq!(fixture.traces("aaa-1").len(), 4);
    assert_eq!(fixture.rows("conversation_summaries", "aaa-1"), 1);

    let ide = AgyFixture::new("antigravity", &["aaa-1"]);
    assert!(ide.delete("aaa-1").is_err());
    assert_eq!(ide.traces("aaa-1").len(), 4);
}
