/// Linux: 根据用户首选终端启动
#[cfg(target_os = "linux")]
pub(super) fn launch_linux_terminal(script_file: &std::path::Path) -> Result<(), String> {
    use std::process::Command;

    let preferred = crate::settings::get_preferred_terminal();

    // Default terminal list with their arguments
    let default_terminals = [
        ("gnome-terminal", vec!["--"]),
        ("konsole", vec!["-e"]),
        ("xfce4-terminal", vec!["-x"]),
        ("mate-terminal", vec!["--"]),
        ("lxterminal", vec!["-e"]),
        ("alacritty", vec!["-e"]),
        ("kitty", vec!["-e"]),
        ("ghostty", vec!["-e"]),
    ];

    // Build terminal list: preferred terminal first (if specified), then defaults
    let terminals_to_try: Vec<(&str, Vec<&str>)> = if let Some(ref pref) = preferred {
        // Find the preferred terminal's args from default list
        let pref_args = default_terminals
            .iter()
            .find(|(name, _)| *name == pref.as_str())
            .map(|(_, args)| args.to_vec())
            .unwrap_or_else(|| vec!["-e"]); // Default args for unknown terminals

        let mut list = vec![(pref.as_str(), pref_args)];
        // Add remaining terminals as fallbacks
        for (name, args) in &default_terminals {
            if *name != pref.as_str() {
                list.push((*name, args.to_vec()));
            }
        }
        list
    } else {
        default_terminals
            .iter()
            .map(|(name, args)| (*name, args.to_vec()))
            .collect()
    };

    let mut last_error = String::from("未找到可用的终端");

    for (terminal, args) in terminals_to_try {
        let Some(binary) = resolve_host_terminal(terminal) else {
            continue;
        };

        let mut cmd = Command::new(&binary);
        cmd.args(&args)
            .arg("sh")
            .arg(script_file.to_string_lossy().as_ref());
        crate::tool_runtime::environment::scrub_appimage_env(&mut cmd);

        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => {
                last_error = format!("执行 {} 失败: {}", terminal, e);
            }
        }
    }

    Err(last_error)
}

#[cfg(target_os = "linux")]
fn resolve_host_terminal(terminal: &str) -> Option<std::path::PathBuf> {
    if let Some(found) = crate::tool_runtime::environment::find_host_executable_in_path(terminal) {
        return Some(found);
    }
    for dir in ["/usr/bin", "/bin", "/usr/local/bin"] {
        let candidate = std::path::Path::new(dir).join(terminal);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
