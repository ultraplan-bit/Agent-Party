use std::path::{Path, PathBuf};

use super::detect::{
    extract_runtime_version, infer_runtime_source, parse_major_version, parse_node_index_tab_lts,
};
use super::lifecycle::{
    is_safe_standalone_dir, plan_capabilities, HostManagers, HostPlatform,
};
use super::{BaseRuntimeAction, BaseRuntimeId};

fn win_managers(with_winget: bool, with_npm: bool) -> HostManagers {
    HostManagers {
        platform: HostPlatform::Windows,
        winget: with_winget.then(|| PathBuf::from(r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\winget.exe")),
        npm: with_npm.then(|| PathBuf::from(r"C:\Program Files\nodejs\npm.cmd")),
        ..Default::default()
    }
}

fn mac_managers(with_brew: bool) -> HostManagers {
    HostManagers {
        platform: HostPlatform::MacOs,
        brew: with_brew.then(|| PathBuf::from("/opt/homebrew/bin/brew")),
        ..Default::default()
    }
}

fn linux_managers(with_apt: bool, is_root: bool) -> HostManagers {
    HostManagers {
        platform: HostPlatform::Linux,
        apt: with_apt.then(|| PathBuf::from("/usr/bin/apt-get")),
        is_root,
        ..Default::default()
    }
}

#[test]
fn extracts_versions_from_all_runtime_formats() {
    assert_eq!(extract_runtime_version("v22.14.0"), Some("22.14.0".into()));
    assert_eq!(
        extract_runtime_version("git version 2.47.1.windows.1"),
        Some("2.47.1".into())
    );
    assert_eq!(
        extract_runtime_version("git version 2.39.5 (Apple Git-154)"),
        Some("2.39.5".into())
    );
    assert_eq!(
        extract_runtime_version("uv 0.6.12 (1234567 2026-03-01)"),
        Some("0.6.12".into())
    );
    assert_eq!(extract_runtime_version("10.6.5\n"), Some("10.6.5".into()));
    assert_eq!(extract_runtime_version("1.2.4"), Some("1.2.4".into()));
    assert_eq!(parse_major_version("22.14.0"), Some(22));
    assert_eq!(parse_major_version("v20.11.1"), Some(20));
}

#[test]
fn parses_latest_lts_from_nodejs_index_tab() {
    let sample = "\
version\tdate\tfiles\tnpm\tv8\tuv\tzlib\topenssl\tmodules\tlts\tsecurity
v25.1.0\t2026-05-01\twin-x64\t11.0.0\t13.0\t1.50\t1.3\t3.5\t133\t-\tfalse
v24.4.0\t2026-04-20\twin-x64\t11.0.0\t13.0\t1.50\t1.3\t3.5\t131\tKrypton\tfalse
v22.16.0\t2026-04-10\twin-x64\t10.9.0\t12.4\t1.48\t1.3\t3.0\t127\tJod\tfalse";
    assert_eq!(parse_node_index_tab_lts(sample), Some("24.4.0".into()));
}

#[test]
fn infers_sources_across_platforms() {
    let win = win_managers(true, true);
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Node,
            r"C:\Program Files\nodejs\node.exe",
            r"C:\Program Files\nodejs\node.exe",
            &win
        ),
        "winget"
    );
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Git,
            r"C:\Users\me\scoop\shims\git.exe",
            r"C:\Users\me\scoop\apps\git\current\cmd\git.exe",
            &win
        ),
        "scoop"
    );
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Pnpm,
            r"C:\Users\me\AppData\Roaming\npm\pnpm.cmd",
            r"C:\Users\me\AppData\Roaming\npm\pnpm.cmd",
            &win
        ),
        "npm"
    );
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Uv,
            r"C:\Users\me\.local\bin\uv.exe",
            r"C:\Users\me\.local\bin\uv.exe",
            &win
        ),
        "official"
    );

    let mac = mac_managers(true);
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Node,
            "/opt/homebrew/bin/node",
            "/opt/homebrew/Cellar/node/24.0.0/bin/node",
            &mac
        ),
        "homebrew"
    );
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Git,
            "/usr/bin/git",
            "/usr/bin/git",
            &mac
        ),
        "system"
    );
    assert_eq!(
        infer_runtime_source(
            BaseRuntimeId::Node,
            "/Users/me/.local/share/fnm/aliases/default/bin/node",
            "/Users/me/.local/share/fnm/node-versions/v22.14.0/installation/bin/node",
            &mac
        ),
        "fnm"
    );
}

#[test]
fn windows_lifecycle_plans_use_silent_winget_and_official_scripts() {
    let win = win_managers(true, false);

    let (install, upgrade, uninstall) =
        plan_capabilities(BaseRuntimeId::Node, false, "unknown", None, &win);
    assert!(install.supported);
    assert_eq!(install.method, "winget");
    assert!(install.command.contains("OpenJS.NodeJS.LTS"));
    assert!(install.command.contains("--silent"));
    assert!(install.command.contains("--disable-interactivity"));
    assert!(!uninstall.supported);
    assert!(upgrade.supported);

    let (git_install, git_upgrade, git_uninstall) = plan_capabilities(
        BaseRuntimeId::Git,
        true,
        "winget",
        Some(Path::new(r"C:\Program Files\Git\cmd\git.exe")),
        &win,
    );
    assert!(git_install.supported);
    assert_eq!(git_upgrade.method, "winget");
    assert!(git_upgrade.command.contains("Git.Git"));
    assert!(git_uninstall.supported);
    assert_eq!(git_uninstall.method, "winget");

    // pnpm without npm falls back to standalone official installer
    let (pnpm_install, _, _) =
        plan_capabilities(BaseRuntimeId::Pnpm, false, "unknown", None, &win);
    assert!(pnpm_install.supported);
    assert_eq!(pnpm_install.method, "official");

    // uv standalone supports native uninstall when in ~/.local/bin
    let (_, uv_upgrade, uv_uninstall) = plan_capabilities(
        BaseRuntimeId::Uv,
        true,
        "official",
        Some(Path::new(r"C:\Users\me\.local\bin\uv.exe")),
        &win,
    );
    assert!(uv_upgrade.supported);
    assert_eq!(uv_upgrade.method, "self");
    assert!(uv_uninstall.supported);
    assert_eq!(uv_uninstall.method, "native");
}

#[test]
fn macos_lifecycle_protects_system_git_and_bootstraps_node_without_brew() {
    let no_brew = mac_managers(false);

    // Node without brew still supports silent user-space install via fnm
    let (node_install, _, _) =
        plan_capabilities(BaseRuntimeId::Node, false, "unknown", None, &no_brew);
    assert!(node_install.supported);
    assert_eq!(node_install.method, "fnm");

    // Apple system git is marked system_managed (never attempts destructive uninstall)
    let (_, git_upgrade, git_uninstall) = plan_capabilities(
        BaseRuntimeId::Git,
        true,
        "system",
        Some(Path::new("/usr/bin/git")),
        &no_brew,
    );
    assert!(!git_upgrade.supported);
    assert_eq!(
        git_upgrade.unavailable_reason.as_deref(),
        Some("system_managed")
    );
    assert!(!git_uninstall.supported);
    assert_eq!(
        git_uninstall.unavailable_reason.as_deref(),
        Some("system_managed")
    );

    // With Homebrew, git install/upgrade/uninstall all work silently
    let with_brew = mac_managers(true);
    let (brew_install, brew_upgrade, brew_uninstall) = plan_capabilities(
        BaseRuntimeId::Git,
        true,
        "homebrew",
        Some(Path::new("/opt/homebrew/bin/git")),
        &with_brew,
    );
    assert!(brew_install.supported);
    assert!(brew_upgrade.supported);
    assert!(brew_uninstall.supported);
    assert!(brew_install.command.contains("NONINTERACTIVE=1"));
}

#[test]
fn linux_lifecycle_never_blocks_on_sudo_and_supports_root_and_userspace() {
    let user_apt = linux_managers(true, false);

    // Git requires sudo for non-root Linux users -> honest manual command, never hangs
    let (git_install, _, _) =
        plan_capabilities(BaseRuntimeId::Git, false, "unknown", None, &user_apt);
    assert!(!git_install.supported);
    assert_eq!(
        git_install.unavailable_reason.as_deref(),
        Some("requires_sudo")
    );
    assert!(git_install.command.contains("sudo apt-get"));

    // Node, uv, pnpm, bun all work silently in user-space without sudo!
    for id in [
        BaseRuntimeId::Node,
        BaseRuntimeId::Uv,
        BaseRuntimeId::Pnpm,
        BaseRuntimeId::Bun,
    ] {
        let (install, _, _) = plan_capabilities(id, false, "unknown", None, &user_apt);
        assert!(install.supported, "{} should auto-install without sudo", id.as_str());
    }

    // Root Linux can run apt-get directly
    let root_apt = linux_managers(true, true);
    let (root_git_install, _, _) =
        plan_capabilities(BaseRuntimeId::Git, false, "unknown", None, &root_apt);
    assert!(root_git_install.supported);
    assert_eq!(root_git_install.method, "apt");
    assert!(!root_git_install.command.contains("sudo"));
}

#[test]
fn native_uninstall_guard_only_allows_user_standalone_dirs() {
    assert!(is_safe_standalone_dir(
        BaseRuntimeId::Uv,
        Path::new("/home/me/.local/bin/uv")
    ));
    assert!(is_safe_standalone_dir(
        BaseRuntimeId::Uv,
        Path::new(r"C:\Users\me\.local\bin\uv.exe")
    ));
    assert!(is_safe_standalone_dir(
        BaseRuntimeId::Bun,
        Path::new("/Users/me/.bun/bin/bun")
    ));
    assert!(is_safe_standalone_dir(
        BaseRuntimeId::Pnpm,
        Path::new(r"C:\Users\me\AppData\Local\pnpm\pnpm.exe")
    ));

    // Must reject system / unexpected paths
    assert!(!is_safe_standalone_dir(
        BaseRuntimeId::Uv,
        Path::new("/usr/bin/uv")
    ));
    assert!(!is_safe_standalone_dir(
        BaseRuntimeId::Bun,
        Path::new(r"C:\Windows\System32\bun.exe")
    ));
    assert!(!is_safe_standalone_dir(
        BaseRuntimeId::Node,
        Path::new("/home/me/.local/bin/node")
    ));
    assert!(!is_safe_standalone_dir(
        BaseRuntimeId::Git,
        Path::new("/home/me/.local/bin/git")
    ));
}

#[test]
fn parses_runtime_and_action_identifiers() {
    assert_eq!("node".parse::<BaseRuntimeId>(), Ok(BaseRuntimeId::Node));
    assert_eq!("nodejs".parse::<BaseRuntimeId>(), Ok(BaseRuntimeId::Node));
    assert_eq!("uvx".parse::<BaseRuntimeId>(), Ok(BaseRuntimeId::Uv));
    assert!("ruby".parse::<BaseRuntimeId>().is_err());

    assert_eq!(
        "install".parse::<BaseRuntimeAction>(),
        Ok(BaseRuntimeAction::Install)
    );
    assert_eq!(
        "update".parse::<BaseRuntimeAction>(),
        Ok(BaseRuntimeAction::Upgrade)
    );
    assert_eq!(
        "uninstall".parse::<BaseRuntimeAction>(),
        Ok(BaseRuntimeAction::Uninstall)
    );
}
