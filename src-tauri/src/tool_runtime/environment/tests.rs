use super::*;

#[cfg(target_os = "windows")]
#[test]
fn merge_path_segments_win_preserves_order_and_dedupes_case_insensitively() {
    let merged = merge_path_segments_win(&[
        r"C:\a;C:\B;%SystemRoot%\system32",
        r"C:\b;C:\a", // dup of C:\a (case-insensitive) and C:\B
        "",
    ]);
    assert_eq!(merged, r"C:\a;C:\B;%SystemRoot%\system32");
}

#[cfg(target_os = "windows")]
#[test]
fn effective_path_keeps_process_entries_with_non_unicode_path() {
    use std::os::windows::ffi::OsStringExt;

    const CHILD: &str = "AGENT_PARTY_TEST_NON_UNICODE_PATH";
    if std::env::var_os(CHILD).is_some() {
        assert!(std::env::var("PATH").is_err());
        let effective = effective_path_string();
        assert!(effective.starts_with(r"C:\agent-party-path-test;"));
        assert!(effective.contains(r";D:\agent-party-path-test"));
        return;
    }
    // Use a subprocess so other tests never observe a modified process PATH.
    let mut path: Vec<u16> = r"C:\agent-party-path-test;C:\".encode_utf16().collect();
    path.push(0xD800); // Unpaired UTF-16 surrogate.
    path.extend(r";D:\agent-party-path-test".encode_utf16());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tool_runtime::environment::tests::effective_path_keeps_process_entries_with_non_unicode_path",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("PATH", std::ffi::OsString::from_wide(&path))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

#[cfg(unix)]
#[test]
fn prepend_search_dir_to_path_preserves_non_utf8_bytes() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let current = std::ffi::OsString::from_vec(b"/usr/bin:/tmp/\xff/bin".to_vec());
    let combined = prepend_search_dir_to_path(Path::new("/candidate/bin"), &current);

    assert_eq!(
        combined.as_os_str().as_bytes(),
        b"/candidate/bin:/usr/bin:/tmp/\xff/bin"
    );
}

#[cfg(unix)]
#[test]
fn install_probe_base_path_puts_login_path_before_inherited() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let inherited = std::ffi::OsString::from_vec(b"/usr/bin:/tmp/\xff/bin".to_vec());
    assert_eq!(
        install_probe_base_path(Some("/opt/homebrew/bin:/usr/bin"), &inherited)
            .as_os_str()
            .as_bytes(),
        b"/opt/homebrew/bin:/usr/bin:/usr/bin:/tmp/\xff/bin"
    );
    // 解析不到登录 shell：沿用继承的 PATH。
    assert_eq!(install_probe_base_path(None, &inherited), inherited);
    assert_eq!(install_probe_base_path(Some(""), &inherited), inherited);
    assert_eq!(
        install_probe_base_path(Some("/login/bin"), std::ffi::OsStr::new("")),
        std::ffi::OsString::from("/login/bin")
    );
}

#[cfg(target_os = "windows")]
#[test]
fn expand_env_chars_preserves_unknown_vars_and_plain_text() {
    // No percent signs -> verbatim.
    assert_eq!(
        expand_env_chars(r"C:\Program Files\nodejs"),
        r"C:\Program Files\nodejs"
    );
    // Undefined variable is preserved verbatim (nothing dropped).
    assert_eq!(
        expand_env_chars(r"D:\npm-global\%DEFINITELY_NOT_A_REAL_VAR_xyz%\bin"),
        r"D:\npm-global\%DEFINITELY_NOT_A_REAL_VAR_xyz%\bin"
    );
    // Empty percent pair is not treated as a variable name.
    assert_eq!(expand_env_chars(r"C:\path\%%\tail"), r"C:\path\%%\tail");
}

#[cfg(target_os = "windows")]
#[test]
fn expand_env_chars_recovers_missing_user_variables_and_nested_references() {
    let process = |name: &str| match name.to_ascii_uppercase().as_str() {
        "USERPROFILE" => Some(r"C:\Users\tester".into()),
        "OVERRIDE" => Some(r"D:\runtime".into()),
        _ => None,
    };
    let registry = |name: &str| match name.to_ascii_uppercase().as_str() {
        "PNPM_HOME" => Some(r"%LOCALAPPDATA%\pnpm".into()),
        "LOCALAPPDATA" => Some(r"%USERPROFILE%\AppData\Local".into()),
        "OVERRIDE" => Some(r"D:\registry".into()),
        "CYCLE_A" => Some("%CYCLE_B%".into()),
        "CYCLE_B" => Some("%cycle_a%".into()),
        _ => None,
    };
    let expanded = expand_env_chars_with_lookup(
        r"%pnpm_home%;%OVERRIDE%;%MISSING%;%CYCLE_A%;%PNPM_HOME%;unfinished%",
        &process,
        &registry,
        &mut Vec::new(),
    );
    assert_eq!(
        expanded,
        r"C:\Users\tester\AppData\Local\pnpm;D:\runtime;%MISSING%;%cycle_a%;C:\Users\tester\AppData\Local\pnpm;unfinished%"
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn path_line_from_env_output_survives_shell_noise() {
    // `$SHELL -lic /usr/bin/env` 的 stdout 前面可能有交互式 rc 的欢迎语。
    let raw = "🚀 Welcome back, Jason!\nSHELL=/bin/zsh\nPATH=/opt/homebrew/bin:/usr/bin\nHOME=/Users/me\n";
    assert_eq!(
        path_line_from_env_output(raw),
        Some("/opt/homebrew/bin:/usr/bin")
    );
    // 多行值的环境变量里恰好有一行以 `PATH=` 开头时，「值须以 / 开头」把它筛掉。
    let poisoned = "SOME_SCRIPT=line1\nPATH=not-a-path\nPATH=/usr/bin:/bin\n";
    assert_eq!(path_line_from_env_output(poisoned), Some("/usr/bin:/bin"));
    // 完全没有 PATH 行 → None，调用方保持不注入。
    assert_eq!(path_line_from_env_output("HOME=/Users/me\n"), None);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn merge_path_segments_dedupes_preserving_login_order() {
    // 登录 shell 的段全部在前且保序；继承 PATH 里的新段追加在后。
    assert_eq!(
        merge_path_segments(
            "/Users/me/.nvm/versions/node/v22/bin:/usr/bin:/bin",
            "/usr/bin:/bin:/usr/sbin"
        ),
        "/Users/me/.nvm/versions/node/v22/bin:/usr/bin:/bin:/usr/sbin"
    );
    // 空段（`a::b` 在 POSIX 下意为当前目录）不该被注入。
    assert_eq!(merge_path_segments("/usr/bin::/bin", ""), "/usr/bin:/bin");
}
