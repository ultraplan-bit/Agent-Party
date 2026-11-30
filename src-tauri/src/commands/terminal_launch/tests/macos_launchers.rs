use super::*;

#[cfg(target_os = "macos")]
#[test]
fn iterm2_applescript_cold_start_avoids_current_window_before_one_exists() {
    let script = build_macos_iterm2_applescript(Path::new("/tmp/agent_party_launcher.sh"));

    let cold_start_branch = script
        .split("else\n        activate")
        .nth(1)
        .expect("cold start branch should be present")
        .split("    end if\n    tell current session")
        .next()
        .expect("cold start branch should end before writing command");

    assert!(cold_start_branch.contains("repeat while (count of windows) = 0"));
    assert!(cold_start_branch.contains("create window with default profile"));
    assert!(!cold_start_branch.contains("tell current window"));
    assert!(!cold_start_branch.contains("create tab with default profile"));
}

#[cfg(target_os = "macos")]
#[test]
fn iterm2_applescript_keeps_new_tab_behavior_for_existing_windows() {
    let script = build_macos_iterm2_applescript(Path::new("/tmp/agent_party_launcher.sh"));

    let running_branch = script
        .split("if was_running then")
        .nth(1)
        .expect("already-running branch should be present")
        .split("else\n        activate")
        .next()
        .expect("already-running branch should end before cold start branch");

    assert!(running_branch.contains("if (count of windows) = 0 then"));
    assert!(running_branch.contains("create window with default profile"));
    assert!(running_branch.contains("create tab with default profile"));
}

/// Terminal `activate` creates a default empty window on cold start; `launch` does not.
#[cfg(target_os = "macos")]
#[test]
fn terminal_applescript_cold_start_uses_launch_before_do_script() {
    let script = build_macos_terminal_applescript(Path::new("/tmp/agent_party_launcher.sh"));

    assert!(
        script.contains(r#"set was_running to application "Terminal" is running"#),
        "missing was_running detection:\n{script}"
    );
    // Cold launches avoid `activate` until after `do script`, so no default empty window is created first.
    assert!(
        script
            .contains("else\n        launch\n        do script launcher_script\n        activate"),
        "cold start should launch before activating:\n{script}"
    );
    // Already-running launches should create a fresh session.
    assert!(
        script
            .contains("if was_running then\n        activate\n        do script launcher_script\n"),
        "already-running branch should use bare do script:\n{script}"
    );
    assert!(
        script.contains(r#"set launcher_script to "exec sh '/tmp/agent_party_launcher.sh'""#),
        "Terminal should replace the auto-created shell:\n{script}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn otty_launcher_command_executes_the_temporary_script() {
    assert_eq!(
        build_macos_dash_c_command(Path::new("/tmp/agent_party_launcher.sh")),
        "exec sh '/tmp/agent_party_launcher.sh'"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn otty_cli_candidates_include_bundle_and_installed_cli_locations() {
    let candidates = macos_otty_cli_candidates();

    assert!(candidates.contains(&PathBuf::from(
        "/Applications/Otty.app/Contents/MacOS/otty-cli"
    )));
    assert!(candidates.contains(&PathBuf::from("/usr/local/bin/otty")));
    assert!(candidates.contains(&PathBuf::from("/opt/homebrew/bin/otty")));
}

/// Restored windows should not receive the launcher command.
#[cfg(target_os = "macos")]
#[test]
fn terminal_applescript_does_not_hijack_restored_windows() {
    let script = build_macos_terminal_applescript(Path::new("/tmp/agent_party_launcher.sh"));
    assert!(
        !script.contains(" in window 1"),
        "should not inject into an existing/restored Terminal window:\n{script}"
    );
    assert!(
        !script.contains("count of windows"),
        "should not infer restored-window safety from window count:\n{script}"
    );
}

/// Ghostty cold starts use `initial-command`; warm starts use the scripting dictionary.
#[cfg(target_os = "macos")]
#[test]
fn ghostty_applescript_cold_start_uses_initial_command() {
    let script = build_macos_ghostty_applescript(Path::new("/tmp/agent_party_launcher.sh"));

    // Warm launches execute through the AppleScript command property, not `open -na ... -e`.
    assert!(
        script.contains(r#"set launcher_command to "sh '/tmp/agent_party_launcher.sh'""#),
        "missing launcher_command:\n{script}"
    );
    assert!(script.contains("if was_running then"));
    assert!(script.contains("new window with configuration {command:launcher_command}"));
    assert!(
        !script.contains(" --args -e"),
        "should not execute through open -na -e:\n{script}"
    );
    // Cold launches make Ghostty's first default surface execute the launcher.
    assert!(script.contains(r#"set was_running to application "Ghostty" is running"#));
    assert!(
        script.contains(
            r#"do shell script "open -na Ghostty --args --quit-after-last-window-closed=true " & quoted form of ("--initial-command=" & launcher_command)"#
        ),
        "cold start should use initial-command:\n{script}"
    );
    assert!(
        !script.contains("--initial-window=false"),
        "should not rely on initial-window=false:\n{script}"
    );
    assert!(
        !script.contains("delay 0.5"),
        "should not rely on a fixed delay:\n{script}"
    );
    assert!(
        !script.contains("old_ids"),
        "should not track default windows for closing:\n{script}"
    );
    assert!(
        !script.contains("close window"),
        "should not close a default window:\n{script}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn dash_c_command_wraps_script_path_inside_quoted_arg() {
    // The script path must stay inside the `-c` string, not as a bare argv.
    let s = build_macos_dash_c_command(Path::new("/tmp/agent_party_launcher_1.sh"));
    assert_eq!(s, "exec sh '/tmp/agent_party_launcher_1.sh'");

    // Spaces and single quotes must stay shell-safe too.
    let s2 = build_macos_dash_c_command(Path::new("/Users/me/it's dir/x.sh"));
    assert_eq!(s2, r#"exec sh '/Users/me/it'"'"'s dir/x.sh'"#);
}

/// AppleScript launchers need both shell-path quoting and AppleScript string quoting.
#[cfg(target_os = "macos")]
#[test]
fn applescript_builders_safely_quote_special_paths() {
    // First shell-quote the path, then wrap the whole command as an AppleScript string.
    let expected = r#""sh '/Users/me/it'\"'\"'s dir/x.sh'""#;
    let p = Path::new("/Users/me/it's dir/x.sh");
    assert_eq!(applescript_launcher_command(p), expected);
    assert_eq!(
        applescript_exec_launcher_command(p),
        r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#
    );
    assert!(
        build_macos_terminal_applescript(p)
            .contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
        "Terminal did not quote safely"
    );
    assert!(
        build_macos_iterm2_applescript(p).contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
        "iTerm2 did not quote safely"
    );
    assert!(
        build_macos_ghostty_applescript(p).contains(expected),
        "Ghostty did not keep the non-exec launcher"
    );
}
