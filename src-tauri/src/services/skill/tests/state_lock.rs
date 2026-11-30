use super::*;

#[test]
fn skill_state_lock_allows_snapshots_but_excludes_writers() {
    let first_reader = skill_state_read_guard();
    let second_reader = skill_state_read_guard();
    assert!(
        skill_state_lock().try_write().is_err(),
        "a Skill mutation must wait for every snapshot reader"
    );

    drop(second_reader);
    drop(first_reader);
    assert!(skill_state_lock().try_write().is_ok());
}
