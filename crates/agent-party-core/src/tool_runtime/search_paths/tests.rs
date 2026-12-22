use super::*;

use indexmap::IndexSet;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn opencode_extra_search_paths_includes_install_and_fallback_dirs() {
    let home = PathBuf::from("/home/tester");
    let install_dir = Some(std::ffi::OsString::from("/custom/opencode/bin"));
    let xdg_bin_dir = Some(std::ffi::OsString::from("/xdg/bin"));
    let gopath =
        std::env::join_paths([PathBuf::from("/go/path1"), PathBuf::from("/go/path2")]).ok();

    let paths = opencode_extra_search_paths(&home, install_dir, xdg_bin_dir, gopath);

    assert_eq!(paths[0], PathBuf::from("/custom/opencode/bin"));
    assert_eq!(paths[1], PathBuf::from("/xdg/bin"));
    assert!(paths.contains(&PathBuf::from("/home/tester/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/.opencode/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/.bun/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/go/bin")));
    assert!(paths.contains(&PathBuf::from("/go/path1/bin")));
    assert!(paths.contains(&PathBuf::from("/go/path2/bin")));
}

#[test]
fn opencode_extra_search_paths_deduplicates_repeated_entries() {
    let home = PathBuf::from("/home/tester");
    let same_dir = Some(std::ffi::OsString::from("/same/path"));

    let paths = opencode_extra_search_paths(&home, same_dir.clone(), same_dir, None);

    let count = paths
        .iter()
        .filter(|path| path.as_path() == Path::new("/same/path"))
        .count();
    assert_eq!(count, 1);
}

#[test]
fn opencode_extra_search_paths_deduplicates_bun_default_dir() {
    let home = PathBuf::from("/home/tester");
    let paths = opencode_extra_search_paths(&home, None, None, None);

    let count = paths
        .iter()
        .filter(|path| path.as_path() == Path::new("/home/tester/.bun/bin"))
        .count();
    assert_eq!(count, 1);
}

#[test]
fn grok_extra_search_paths_prefers_override_then_default_native_dir() {
    let home = PathBuf::from("/home/tester");
    let paths = grok_extra_search_paths(&home, Some(std::ffi::OsString::from("/custom/grok/bin")));

    assert_eq!(paths[0], PathBuf::from("/custom/grok/bin"));
    assert_eq!(paths[1], PathBuf::from("/home/tester/.grok/bin"));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn mcode_extra_search_paths_use_installer_bin_dir() {
    let home = PathBuf::from("/home/tester");
    let paths = mcode_extra_search_paths(&home, Some(std::ffi::OsString::from("/opt/mcode")));
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/opt/mcode/bin"),
            PathBuf::from("/home/tester/.minimax-code/bin"),
        ]
    );
    // 空的 MCODE_INSTALL_DIR 视同未设置（installer 同样回退默认目录）。
    let paths = mcode_extra_search_paths(&home, Some(std::ffi::OsString::new()));
    assert_eq!(paths, vec![PathBuf::from("/home/tester/.minimax-code/bin")]);
}

#[cfg(target_os = "windows")]
#[test]
fn mcode_extra_search_paths_use_installer_root_on_windows() {
    // Windows installer 把 mcode.cmd / mcode.ps1 放在安装根目录，不在 bin 下。
    let home = PathBuf::from("C:\\Users\\tester");
    let paths = mcode_extra_search_paths(&home, None);
    assert_eq!(paths, vec![home.join(".minimax-code")]);
}

#[test]
fn grok_extra_search_paths_deduplicates_default_override() {
    let home = PathBuf::from("/home/tester");
    let paths = grok_extra_search_paths(
        &home,
        Some(std::ffi::OsString::from("/home/tester/.grok/bin")),
    );

    assert_eq!(paths, vec![PathBuf::from("/home/tester/.grok/bin")]);
}

#[test]
fn unique_search_paths_preserve_order_and_skip_empty_entries() {
    let first = PathBuf::from("first/bin");
    let second = PathBuf::from("second/bin");
    let third = PathBuf::from("third/bin");
    let mut paths = IndexSet::new();

    for path in [
        PathBuf::new(),
        first.clone(),
        second.clone(),
        first.clone(),
        PathBuf::new(),
        third.clone(),
        second.clone(),
    ] {
        push_unique_path(&mut paths, path);
    }

    assert_eq!(
        paths.into_iter().collect::<Vec<_>>(),
        vec![first, second, third]
    );
}

#[test]
fn unique_search_paths_keep_path_equality_and_first_spelling() {
    let first = PathBuf::from("node//bin");
    let equivalent = PathBuf::from("node/./bin");
    let parent = PathBuf::from("node/../node/bin");
    let different_case = PathBuf::from("Node/bin");
    assert_eq!(first, equivalent);
    let mut paths = IndexSet::new();

    for path in [
        first.clone(),
        equivalent,
        parent.clone(),
        different_case.clone(),
    ] {
        push_unique_path(&mut paths, path);
    }

    assert_eq!(paths[0].as_os_str(), first.as_os_str());
    assert_eq!(
        paths.into_iter().collect::<Vec<_>>(),
        vec![first, parent, different_case]
    );
}

#[test]
fn unique_search_paths_handle_many_multishell_paths_and_late_duplicates() {
    let expected: Vec<_> = (0..4096)
        .map(|i| PathBuf::from(format!("fnm_multishells/{i}/bin")))
        .collect();
    let mut paths = IndexSet::new();

    for path in expected.iter().chain(expected.iter().rev()) {
        push_unique_path(&mut paths, path.clone());
    }

    assert_eq!(paths.into_iter().collect::<Vec<_>>(), expected);
}

#[cfg(unix)]
#[test]
fn unique_search_paths_preserve_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;

    let first = PathBuf::from(std::ffi::OsString::from_vec(b"node-\xff/bin".to_vec()));
    let second = PathBuf::from(std::ffi::OsString::from_vec(b"node-\xfe/bin".to_vec()));
    let mut paths = IndexSet::new();
    for path in [first.clone(), second.clone(), first.clone()] {
        push_unique_path(&mut paths, path);
    }

    assert_eq!(paths.into_iter().collect::<Vec<_>>(), vec![first, second]);
}

#[test]
fn cli_path_env_search_paths_include_path_entries_and_dedupe() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    std::fs::create_dir_all(&first).expect("first dir should be created");
    std::fs::create_dir_all(&second).expect("second dir should be created");

    let path_env = std::env::join_paths([first.clone(), second.clone(), first.clone()])
        .expect("test path env should be joinable");
    let mut paths = IndexSet::from([first.clone()]);

    extend_from_cli_path_env(&mut paths, Some(path_env));

    assert!(paths.contains(&second));
    assert_eq!(paths.iter().filter(|path| *path == &first).count(), 1);
}

#[test]
fn child_search_paths_include_existing_children_with_suffix() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let base = temp.path().join("node");
    let bin = base.join("25.8.0").join("bin");
    std::fs::create_dir_all(&bin).expect("version bin should be created");

    let mut paths = IndexSet::new();
    extend_existing_child_search_paths(&mut paths, &base, Some("bin"));

    assert!(paths.contains(&bin));
}

#[test]
fn env_child_dir_appends_child_and_dedupes() {
    let base = std::ffi::OsString::from("/custom/toolchain");
    let mut paths = IndexSet::new();

    push_env_child_dir(&mut paths, Some(base.clone()), "bin");
    push_env_child_dir(&mut paths, Some(base), "bin");

    assert_eq!(
        paths.into_iter().collect::<Vec<_>>(),
        vec![PathBuf::from("/custom/toolchain").join("bin")]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn cli_path_env_skips_windows_apps_alias_dir() {
    assert!(is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Local\Microsoft\WindowsApps"
    )));
    assert!(!is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Roaming\npm"
    )));
}

#[test]
fn fnm_default_alias_dir_candidates_follow_fnm_base_dir_order() {
    let home = Path::new("/home/tester");
    let data_dir = std::path::PathBuf::from("/home/tester/AppData/Roaming");
    let alias = |base: &str| {
        std::path::PathBuf::from(base)
            .join("aliases")
            .join("default")
    };

    assert_eq!(
        fnm_default_alias_dir_candidates(Some("/opt/fnm".into()), home, Some(data_dir.clone())),
        vec![
            alias("/opt/fnm"),
            alias("/home/tester/.fnm"),
            alias("/home/tester/AppData/Roaming/fnm"),
        ]
    );
    // Empty FNM_DIR / home are ignored instead of becoming relative paths.
    assert_eq!(
        fnm_default_alias_dir_candidates(Some("".into()), Path::new(""), Some(data_dir)),
        vec![alias("/home/tester/AppData/Roaming/fnm")]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn build_tool_search_paths_includes_standalone_installer_dirs() {
    // Non-npm installer locations must be scanned even when the process PATH
    // dropped them (regression guard for #6061 / #6278 / #6047).
    let local_data = dirs::data_local_dir().expect("LOCALAPPDATA should resolve");

    let codex_paths = build_tool_search_paths("codex");
    assert!(codex_paths.contains(
        &local_data
            .join("Programs")
            .join("OpenAI")
            .join("Codex")
            .join("bin")
    ));

    let claude_paths = build_tool_search_paths("claude");
    assert!(claude_paths.contains(&local_data.join("Programs").join("claude")));

    assert!(windows_standalone_installer_paths("agy", &local_data)
        .contains(&local_data.join("agy").join("bin")));

    // Check only the tool-specific additions here: the ambient PATH can
    // legitimately contain the Codex directory for every tool.
    assert!(windows_standalone_installer_paths("gemini", &local_data).is_empty());
}

#[test]
#[serial_test::serial]
fn omp_search_paths_include_the_bun_global_bin() {
    // A GUI process does not inherit `~/.bun/bin`: without it a Bun global
    // omp is reported as not installed and updates lose their anchor.
    let home = crate::config::get_home_dir();
    let bun_bin = home.join(".bun").join("bin");
    assert!(build_tool_search_paths("omp").contains(&bun_bin));
    // Other Bun-installable tools keep their previous search set.
    assert!(!build_tool_search_paths("gemini").contains(&bun_bin));
}

#[test]
fn mise_node_search_paths_include_shims_and_installed_node_bins() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let home = temp.path();
    let node_bin = home
        .join(".local/share/mise/installs/node/25.8.0")
        .join("bin");
    std::fs::create_dir_all(&node_bin).expect("node bin should be created");

    let mut paths = IndexSet::new();
    extend_mise_node_search_paths(&mut paths, home);

    assert!(paths.contains(&home.join(".local/share/mise/shims")));
    assert!(paths.contains(&node_bin));
}
