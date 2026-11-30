use super::*;

#[test]
fn unknown_executable_is_not_removed_or_assumed_to_be_npm() {
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("codex.exe");
    std::fs::write(&executable, "MZ").unwrap();
    let inst = installation(&executable);
    assert!(package_uninstall_command("codex", &inst).unwrap().is_none());
    assert!(!known_native_install("codex", &inst));
    assert!(executable.exists());
}

#[test]
fn omp_installer_binary_is_a_known_native_install() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let binary = bin.join("omp");
    std::fs::write(&binary, [0xcf, 0xfa, 0xed, 0xfe]).unwrap();
    assert!(known_native_install("omp", &installation(&binary)));
    // A same-named script elsewhere is never claimed.
    let other = temp.path().join("omp");
    std::fs::write(&other, "#!/usr/bin/env bun\n").unwrap();
    assert!(!known_native_install("omp", &installation(&other)));
}

#[test]
fn confirmation_rejects_a_changed_target_or_command() {
    let temp = tempfile::tempdir().unwrap();
    let entry = temp.path().join("hermes");
    std::fs::write(&entry, "launcher").unwrap();
    let plan = plan_for_install("hermes", &installation(&entry)).unwrap();
    assert!(validate_confirmed_plan(&plan, &plan).is_ok());
    let mut changed = plan.clone();
    changed.path.push_str("-other");
    assert!(validate_confirmed_plan(&changed, &plan).is_err());
    changed = plan.clone();
    changed.real_path.push_str("-other");
    assert!(validate_confirmed_plan(&changed, &plan).is_err());
    changed = plan.clone();
    changed.command.push_str(" --full");
    assert!(validate_confirmed_plan(&changed, &plan).is_err());
    changed = plan.clone();
    changed.wsl_distro = Some("Ubuntu".into());
    assert!(validate_confirmed_plan(&changed, &plan).is_err());
    assert!(entry.exists());
}

#[test]
fn claude_native_plan_rejects_a_user_wrapper() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let entry = bin.join("claude");
    std::fs::write(&entry, "#!/bin/sh\necho my wrapper\n").unwrap();
    assert!(plan_for_install("claude", &installation(&entry)).is_err());
    assert!(entry.exists());
    std::fs::write(&entry, b"\x7fELF").unwrap();
    assert!(
        plan_for_install("claude", &installation(&entry))
            .unwrap()
            .native
    );
}

#[test]
fn native_layout_requires_the_real_target_to_belong_to_the_installer() {
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("unrelated.exe");
    std::fs::write(&executable, "MZ").unwrap();
    for (tool, launcher) in [
        ("grok", ".grok/bin/grok"),
        ("codex", "Programs/OpenAI/Codex/bin/codex.exe"),
    ] {
        let inst = ToolInstallation {
            path: temp.path().join(launcher).to_string_lossy().into_owned(),
            ..installation(&executable)
        };
        assert!(!known_native_install(tool, &inst));
    }
    for (tool, binary) in [
        ("grok", ".grok/downloads/grok-linux-x86_64"),
        ("grok", ".grok/downloads/grok-1.0.3-macos-aarch64"),
        ("grok", ".grok/bin/grok-1.0.50"),
        ("grok", ".grok/bin/grok-1.1.0-beta.1.exe"),
        (
            "codex",
            ".codex/packages/standalone/releases/0.157.0-linux/bin/codex",
        ),
        (
            "codex",
            ".codex/packages/standalone/releases/0.150.0-linux/codex",
        ),
        ("opencode", ".opencode/bin/opencode"),
        ("agy", ".local/bin/agy"),
        ("agy", "AppData/Local/agy/bin/agy.exe"),
    ] {
        let path = temp.path().join(binary);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"\x7fELF").unwrap();
        assert!(known_native_install(tool, &installation(&path)));
    }
    assert!(executable.exists());
}

#[cfg(unix)]
#[test]
fn removal_verification_rejects_dangling_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let entry = temp.path().join("codex");
    std::os::unix::fs::symlink(temp.path().join("missing-mise"), &entry).unwrap();
    assert!(!entry.exists());
    assert!(verify_removed("codex", &entry.to_string_lossy()).is_err());
    std::fs::remove_file(&entry).unwrap();
    assert!(verify_removed("codex", &entry.to_string_lossy()).is_ok());
}

#[test]
fn native_uninstall_keeps_configuration_and_other_files() {
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("claude.exe");
    let config = temp.path().join("settings.json");
    std::fs::write(&executable, "MZ").unwrap();
    std::fs::write(&config, "settings").unwrap();
    let inst = installation(&executable);
    remove_native_files(&inst, std::slice::from_ref(&inst.real)).unwrap();
    assert!(!executable.exists());
    assert_eq!(std::fs::read_to_string(config).unwrap(), "settings");
}

#[test]
fn native_uninstall_rejects_changed_target() {
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("claude.exe");
    std::fs::write(&executable, "MZ").unwrap();
    let mut inst = installation(&executable);
    inst.real = temp.path().join("another.exe");
    assert!(remove_native_files(&inst, std::slice::from_ref(&executable)).is_err());
    assert!(executable.exists());
}

#[test]
fn grok_binary_names_follow_the_installer_layout() {
    for (dir, name) in [
        ("bin", "grok"),
        ("bin", "grok.exe"),
        ("bin", "grok-1.0.50"),
        ("downloads", "grok-macos-aarch64"),
        ("downloads", "grok-1.0.3-linux-x86_64"),
        ("downloads", "grok-1.0.3-windows-x86_64.exe"),
    ] {
        assert!(is_grok_binary_name(dir, name), "{dir}/{name}");
    }
    for (dir, name) in [
        ("bin", "agent"),
        ("bin", "grok-latest"),
        ("bin", "grok-macos-aarch64"),
        ("downloads", "grok-1.0.3"),
        ("downloads", "grok-1.0.3-freebsd-x86_64"),
        ("downloads", "grok"),
        ("lib", "grok-1.0.50"),
    ] {
        assert!(!is_grok_binary_name(dir, name), "{dir}/{name}");
    }
    let temp = tempfile::tempdir().unwrap();
    let other = temp.path().join("tools/bin/grok-1.0.50");
    assert!(grok_native_root(&other).is_none());
}

#[cfg(unix)]
#[test]
fn grok_native_removal_covers_every_installer_binary_and_launcher() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap().join(".grok");
    let bin = root.join("bin");
    let downloads = root.join("downloads");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&downloads).unwrap();
    let current = bin.join("grok-1.0.50");
    let previous = bin.join("grok-1.0.46");
    let fetched = downloads.join("grok-1.0.3-macos-aarch64");
    let legacy = downloads.join("grok-macos-aarch64");
    for binary in [&current, &previous, &fetched, &legacy] {
        std::fs::write(binary, [0xcf, 0xfa, 0xed, 0xfe]).unwrap();
    }
    let config = root.join("config.toml");
    let session = root.join("sessions/one.json");
    std::fs::create_dir_all(session.parent().unwrap()).unwrap();
    std::fs::write(&config, "[cli]\ninstaller = \"internal\"\n").unwrap();
    std::fs::write(&session, "{}").unwrap();
    let notes = bin.join("grok-notes.txt");
    std::fs::write(&notes, "user file").unwrap();
    let unrelated = temp.path().join("elsewhere");
    std::fs::write(&unrelated, [0x7f, b'E', b'L', b'F']).unwrap();
    symlink("grok-1.0.50", bin.join("grok")).unwrap();
    symlink("../downloads/grok-1.0.3-macos-aarch64", bin.join("agent")).unwrap();
    let foreign_agent = root.join("bin/agent.exe");
    symlink(&unrelated, &foreign_agent).unwrap();

    let inst = ToolInstallation {
        path: bin.join("grok").to_string_lossy().into_owned(),
        ..installation(&current)
    };
    assert!(known_native_install("grok", &inst));
    let (plan, removals) = plan_and_removals("grok", &inst).unwrap();
    assert!(plan.native);
    assert_eq!(removals.first(), Some(&bin.join("grok")));
    for path in [&current, &previous, &fetched, &legacy, &bin.join("agent")] {
        assert!(removals.contains(path), "{}", path.display());
        assert!(plan.command.contains(&*path.to_string_lossy()));
    }
    for kept in [&config, &session, &notes, &unrelated, &foreign_agent] {
        assert!(!removals.contains(kept), "{}", kept.display());
    }

    remove_native_files(&inst, &removals).unwrap();
    assert!(std::fs::symlink_metadata(bin.join("grok")).is_err());
    assert!(std::fs::symlink_metadata(bin.join("agent")).is_err());
    for path in [&current, &previous, &fetched, &legacy] {
        assert!(!path.exists());
    }
    for kept in [&config, &session, &notes, &unrelated] {
        assert!(kept.exists());
    }
    assert!(std::fs::symlink_metadata(&foreign_agent).is_ok());
}
