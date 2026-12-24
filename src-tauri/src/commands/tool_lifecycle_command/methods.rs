use super::actions::LifecycleCommandShell;
use super::installers::{
    claude_install_unix_command_for_version, codex_standalone_install, AGY_INSTALL_UNIX,
    GROK_INSTALL_UNIX, HERMES_INSTALL_UNIX, KIMI_INSTALL_UNIX, MCODE_INSTALL_UNIX,
    OMP_INSTALL_UNIX, OPENCODE_INSTALL_UNIX,
};
#[cfg(target_os = "windows")]
use super::installers::{
    agy_install_windows_command, claude_install_windows_command_for_version,
    grok_install_windows_command, hermes_install_windows_command, kimi_install_windows_command,
    mcode_install_windows_command, omp_install_windows_command,
};
#[cfg(not(target_os = "windows"))]
use super::layout::{
    anchored_npm_command, existing_sibling_bin, is_brew_managed_path, parent_dir,
    quote_path_if_spaced,
};
#[cfg(target_os = "windows")]
use super::layout::sibling_bin_with_ext;
use super::layout::{
    is_grok_native_install, kimi_native_install_root, mcode_receipt_install_root,
    mcode_script_install_root, McodeLayout,
};
#[cfg(target_os = "windows")]
use super::build_wsl_tool_action_line;
use super::{is_unmanaged_native_install, ToolLifecycleAction};
use crate::commands::misc::tool_discovery::{
    default_install, enumerate_tool_installations, infer_install_source, ToolInstallation,
};
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::{
    cached_login_shell_path, effective_path_os, install_probe_base_path,
};
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::{effective_path_string, wsl_distro_for_tool};
#[cfg(target_os = "windows")]
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;
#[cfg(target_os = "windows")]
use crate::tool_runtime::process::{wait_child_output, CommandDeadline};
use crate::tool_runtime::registry::tool_spec;
use crate::tool_runtime::search_paths::{build_tool_search_paths, is_agent_party_prompt_shim_dir};
#[cfg(target_os = "windows")]
use crate::tool_runtime::search_paths::is_windows_app_execution_alias_dir;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::shell::shell_single_quote;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::{
    is_valid_wsl_distro_name, win_quote_path_for_batch, CREATE_NO_WINDOW,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Agent CLI 可选的安装方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolInstallMethod {
    Official,
    Npm,
    Pnpm,
    Bun,
    Volta,
}

/// 单个可用安装方式的元信息（序列化给前端驱动下拉列表）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolInstallMethodOption {
    pub id: ToolInstallMethod,
    pub supports_version: bool,
}

/// 本机（或目标 WSL 发行版）探测到的包管理器可执行路径。
#[derive(Debug, Default, Clone)]
pub(in crate::commands::misc) struct AvailablePackageManagers {
    pub npm: Option<PathBuf>,
    pub pnpm: Option<PathBuf>,
    pub bun: Option<PathBuf>,
    pub volta: Option<PathBuf>,
}

impl AvailablePackageManagers {
    pub(in crate::commands::misc) fn detect_native() -> Self {
        Self {
            npm: find_native_package_manager("npm"),
            pnpm: find_native_package_manager("pnpm"),
            bun: find_native_package_manager("bun"),
            volta: find_native_package_manager("volta"),
        }
    }

    #[cfg(target_os = "windows")]
    pub(in crate::commands::misc) fn detect_wsl(distro: &str) -> Self {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        if !is_valid_wsl_distro_name(distro) {
            return Self::default();
        }
        let mut cmd = Command::new("wsl.exe");
        cmd.args([
            "-d",
            distro,
            "--",
            "sh",
            "-lc",
            r#"for c in npm pnpm bun volta; do command -v "$c" >/dev/null 2>&1 && echo "$c"; done"#,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
        let Ok(child) = cmd.spawn() else {
            return Self::default();
        };
        let Ok(out) = wait_child_output(child, CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT))) else {
            return Self::default();
        };
        if !out.status.success() {
            return Self::default();
        }
        let text = decode_command_output(&out.stdout);
        let mut detected = Self::default();
        for line in text.lines().map(str::trim) {
            match line {
                "npm" => detected.npm = Some(PathBuf::from("npm")),
                "pnpm" => detected.pnpm = Some(PathBuf::from("pnpm")),
                "bun" => detected.bun = Some(PathBuf::from("bun")),
                "volta" => detected.volta = Some(PathBuf::from("volta")),
                _ => {}
            }
        }
        detected
    }

    fn path_for(&self, method: ToolInstallMethod) -> Option<&Path> {
        match method {
            ToolInstallMethod::Npm => self.npm.as_deref(),
            ToolInstallMethod::Pnpm => self.pnpm.as_deref(),
            ToolInstallMethod::Bun => self.bun.as_deref(),
            ToolInstallMethod::Volta => self.volta.as_deref(),
            ToolInstallMethod::Official => None,
        }
    }
}

fn find_native_package_manager(pm: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    #[cfg(target_os = "windows")]
    {
        let effective = effective_path_string();
        for seg in effective.split(';') {
            let trimmed = seg.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            if seen.insert(key) {
                dirs.push(PathBuf::from(trimmed));
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let base = install_probe_base_path(
            cached_login_shell_path().as_deref(),
            &effective_path_os().unwrap_or_default(),
        );
        for dir in std::env::split_paths(&base) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            let key = dir.to_string_lossy().into_owned();
            if seen.insert(key) {
                dirs.push(dir);
            }
        }
    }

    for dir in build_tool_search_paths(pm) {
        let key = if cfg!(target_os = "windows") {
            dir.to_string_lossy().to_ascii_lowercase()
        } else {
            dir.to_string_lossy().into_owned()
        };
        if seen.insert(key) {
            dirs.push(dir);
        }
    }

    for dir in dirs {
        if is_agent_party_prompt_shim_dir(&dir) {
            continue;
        }
        #[cfg(target_os = "windows")]
        {
            if is_windows_app_execution_alias_dir(&dir) {
                continue;
            }
            let exts: &[&str] = match pm {
                "volta" | "bun" => &["exe", "cmd"],
                _ => &["cmd", "exe"],
            };
            for ext in exts {
                let candidate = dir.join(format!("{pm}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let candidate = dir.join(pm);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn tool_has_official_installer(tool: &str, shell: LifecycleCommandShell) -> bool {
    match shell {
        LifecycleCommandShell::Posix => matches!(
            tool,
            "claude" | "grok" | "opencode" | "mcode" | "hermes" | "kimi" | "omp" | "agy"
        ),
        LifecycleCommandShell::WindowsBatch => matches!(
            tool,
            "claude" | "grok" | "mcode" | "hermes" | "kimi" | "omp" | "agy"
        ),
    }
}

pub(super) fn official_installer_supports_version(tool: &str) -> bool {
    tool == "claude"
}

/// 列出该工具在当前环境下真正可用的安装方式（按推荐顺序）。
pub(in crate::commands::misc) fn available_install_methods_for_tool(
    tool: &str,
    shell: LifecycleCommandShell,
    pms: &AvailablePackageManagers,
) -> Vec<ToolInstallMethodOption> {
    let spec = tool_spec(tool);
    let mut methods = Vec::new();

    if tool_has_official_installer(tool, shell) {
        methods.push(ToolInstallMethodOption {
            id: ToolInstallMethod::Official,
            supports_version: official_installer_supports_version(tool),
        });
    }

    if spec.npm_package.is_some() {
        if spec.npm_installable {
            for method in [
                ToolInstallMethod::Npm,
                ToolInstallMethod::Pnpm,
                ToolInstallMethod::Bun,
                ToolInstallMethod::Volta,
            ] {
                if pms.path_for(method).is_some() {
                    methods.push(ToolInstallMethodOption {
                        id: method,
                        supports_version: true,
                    });
                }
            }
            // 纯 npm 工具在本机未探测到任何包管理器时，仍保留 npm 作为默认回退，
            // 让用户可以尝试安装并看到清晰的缺失提示。
            if methods.is_empty() {
                methods.push(ToolInstallMethodOption {
                    id: ToolInstallMethod::Npm,
                    supports_version: true,
                });
            }
        } else if tool == "omp" && pms.bun.is_some() {
            // Oh My Pi 的 npm 包只能由 bun 运行。
            methods.push(ToolInstallMethodOption {
                id: ToolInstallMethod::Bun,
                supports_version: true,
            });
        }
    }

    methods
}

/// 根据当前探测到的默认安装反推其对应的安装方式。
/// Homebrew / 无法识别渠道的原生二进制返回 `None`。
pub(in crate::commands::misc) fn current_install_method_for(
    tool: &str,
    installs: &[ToolInstallation],
) -> Option<ToolInstallMethod> {
    let inst = default_install(installs)?;
    let real = inst.real.to_string_lossy();
    let real_lower = real.replace('\\', "/").to_ascii_lowercase();

    if matches!(tool, "hermes" | "agy") {
        return Some(ToolInstallMethod::Official);
    }
    if tool == "claude"
        && (real_lower.contains("/.local/share/claude/")
            || real_lower.contains("/claude/versions/")
            || (!real_lower.contains("/node_modules/")
                && (real_lower.ends_with("/.local/bin/claude.exe")
                    || real_lower.ends_with("/.local/bin/claude"))))
    {
        return Some(ToolInstallMethod::Official);
    }
    if tool == "grok" && is_grok_native_install(&inst.path, &real) {
        return Some(ToolInstallMethod::Official);
    }
    if tool == "mcode"
        && (mcode_script_install_root(&inst.path, &real, McodeLayout::NATIVE).is_some()
            || [inst.path.as_str(), real.as_ref()]
                .into_iter()
                .any(|entry| mcode_receipt_install_root(entry, McodeLayout::NATIVE).is_some()))
    {
        return Some(ToolInstallMethod::Official);
    }
    if tool == "kimi" && kimi_native_install_root(&inst.path, &real).is_some() {
        return Some(ToolInstallMethod::Official);
    }
    // 独立版 Codex 没有 `official_install_command_for_shell`，与 Homebrew 一样返回 None，
    // 避免 UI 展示不可用的切换选项或在版本更新时触发 "does not have an official installer"。
    if tool == "codex" && codex_standalone_install(&inst.path, &real).is_some() {
        return None;
    }
    #[cfg(not(target_os = "windows"))]
    if is_brew_managed_path(&real) {
        return None;
    }
    if inst.source == "homebrew"
        && (real_lower.contains("/cellar/") || real_lower.contains("/caskroom/"))
    {
        return None;
    }
    // OpenCode（POSIX）与 Oh My Pi（全平台）的官方脚本均写入独立原生二进制（非 node_modules / 非包管理器）
    if tool == "opencode"
        && cfg!(not(target_os = "windows"))
        && !real_lower.contains("/node_modules/")
        && !matches!(inst.source.as_str(), "pnpm" | "bun" | "volta" | "nvm" | "fnm" | "mise")
        && (real_lower.contains("/.opencode/") || is_unmanaged_native_install(inst))
    {
        return Some(ToolInstallMethod::Official);
    }
    if tool == "omp"
        && !real_lower.contains("/node_modules/")
        && !matches!(inst.source.as_str(), "pnpm" | "bun" | "volta" | "nvm" | "fnm" | "mise" | "scoop")
        && is_unmanaged_native_install(inst)
    {
        return Some(ToolInstallMethod::Official);
    }
    if is_unmanaged_native_install(inst) {
        return None;
    }

    let spec = tool_spec(tool);
    match inst.source.as_str() {
        "pnpm" if spec.npm_package.is_some() && spec.npm_installable => {
            Some(ToolInstallMethod::Pnpm)
        }
        "bun" if spec.npm_package.is_some() => Some(ToolInstallMethod::Bun),
        "volta" if spec.npm_package.is_some() && spec.npm_installable => {
            Some(ToolInstallMethod::Volta)
        }
        "nvm" | "fnm" | "mise" | "scoop" | "homebrew" | "system"
            if spec.npm_package.is_some() && spec.npm_installable =>
        {
            Some(ToolInstallMethod::Npm)
        }
        _ => None,
    }
}

/// 严格校验前端传入的目标版本号 / dist-tag，防止在 bash / cmd / PowerShell 中发生命令注入。
/// 只允许 ASCII 字母数字开头，其余字符仅限 ASCII 字母数字和 `.` `-` `+` `_`，最长 128 字符。
pub(in crate::commands::misc) fn validate_target_version(version: &str) -> Result<&str, String> {
    let v = version.trim();
    if v.is_empty() || v.len() > 128 {
        return Err("Invalid target version".to_string());
    }
    let bytes = v.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(format!("Invalid target version: {v}"));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'))
    {
        return Err(format!("Invalid target version: {v}"));
    }
    Ok(v)
}

pub(super) fn official_install_command_for_shell(
    tool: &str,
    shell: LifecycleCommandShell,
    version: Option<&str>,
) -> Result<String, String> {
    if !tool_has_official_installer(tool, shell) {
        return Err(format!(
            "{} does not have an official installer on this platform",
            tool_spec(tool).display_name
        ));
    }
    if version.is_some() && !official_installer_supports_version(tool) {
        return Err(format!(
            "{}'s official installer does not support installing a specific version; switch to npm, pnpm, bun, or volta instead",
            tool_spec(tool).display_name
        ));
    }
    match shell {
        LifecycleCommandShell::Posix => match tool {
            "claude" => Ok(claude_install_unix_command_for_version(version)),
            "grok" => Ok(GROK_INSTALL_UNIX.to_string()),
            "opencode" => Ok(OPENCODE_INSTALL_UNIX.to_string()),
            "mcode" => Ok(MCODE_INSTALL_UNIX.to_string()),
            "hermes" => Ok(HERMES_INSTALL_UNIX.to_string()),
            "kimi" => Ok(KIMI_INSTALL_UNIX.to_string()),
            "omp" => Ok(OMP_INSTALL_UNIX.to_string()),
            "agy" => Ok(AGY_INSTALL_UNIX.to_string()),
            _ => Err(format!("Unsupported official installer target: {tool}")),
        },
        #[cfg(target_os = "windows")]
        LifecycleCommandShell::WindowsBatch => match tool {
            "claude" => Ok(claude_install_windows_command_for_version(version)),
            "grok" => Ok(grok_install_windows_command()),
            "mcode" => Ok(mcode_install_windows_command()),
            "hermes" => Ok(hermes_install_windows_command()),
            "kimi" => Ok(kimi_install_windows_command()),
            "omp" => Ok(omp_install_windows_command()),
            "agy" => Ok(agy_install_windows_command()),
            _ => Err(format!("Unsupported official installer target: {tool}")),
        },
        #[cfg(not(target_os = "windows"))]
        LifecycleCommandShell::WindowsBatch => {
            Err(format!("Unsupported shell for {tool}"))
        }
    }
}

fn validate_package_manager_for_tool(
    tool: &str,
    method: ToolInstallMethod,
) -> Result<&'static str, String> {
    let spec = tool_spec(tool);
    let pkg = spec.npm_package.ok_or_else(|| {
        format!(
            "{} is not distributed as an npm package",
            spec.display_name
        )
    })?;
    if !spec.npm_installable && method != ToolInstallMethod::Bun {
        return Err(format!(
            "{} requires bun or its official installer",
            spec.display_name
        ));
    }
    Ok(pkg)
}

fn bare_package_manager_command(
    tool: &str,
    method: ToolInstallMethod,
    version: Option<&str>,
) -> Result<String, String> {
    let pkg = validate_package_manager_for_tool(tool, method)?;
    let ver = version.unwrap_or("latest");
    let spec = tool_spec(tool);
    Ok(match method {
        ToolInstallMethod::Npm => format!("npm i -g {pkg}@{ver}{}", spec.npm_install_args),
        ToolInstallMethod::Pnpm => format!("pnpm add -g {pkg}@{ver}"),
        ToolInstallMethod::Bun => format!("bun add -g {pkg}@{ver}"),
        ToolInstallMethod::Volta => format!("volta install {pkg}@{ver}"),
        ToolInstallMethod::Official => {
            return Err("Official installer is not a package manager".to_string())
        }
    })
}

#[cfg(not(target_os = "windows"))]
fn anchored_package_manager_command(
    tool: &str,
    method: ToolInstallMethod,
    version: Option<&str>,
    installs: &[ToolInstallation],
    pms: &AvailablePackageManagers,
) -> Result<String, String> {
    let pkg = validate_package_manager_for_tool(tool, method)?;
    let ver = version.unwrap_or("latest");
    let spec = tool_spec(tool);

    // 若已有默认安装且与所选安装方式一致，继续锚定到原安装目录真实存在的包管理器；
    // 若同目录不存在对应管理器（如 Homebrew 装的 pnpm/bun/volta），落到下方 `pms.path_for(method)`。
    if let Some(inst) = default_install(installs) {
        let source = infer_install_source(Path::new(&inst.path));
        let real = inst.real.to_string_lossy();
        match method {
            ToolInstallMethod::Npm
                if matches!(source, "nvm" | "fnm" | "mise" | "homebrew")
                    && !is_brew_managed_path(&real)
                    && existing_sibling_bin(&inst.path, "npm").is_some() =>
            {
                if let Some(cmd) = anchored_npm_command(
                    &inst.path,
                    &format!("i -g {pkg}@{ver}{}", spec.npm_install_args),
                ) {
                    return Ok(cmd);
                }
            }
            ToolInstallMethod::Pnpm if source == "pnpm" => {
                if let Some(pnpm) = existing_sibling_bin(&inst.path, "pnpm") {
                    let dir = parent_dir(&inst.path);
                    return Ok(format!(
                        "PATH={}:\"$PATH\" {} add -g {pkg}@{ver}",
                        shell_single_quote(&dir),
                        quote_path_if_spaced(&pnpm)
                    ));
                }
            }
            ToolInstallMethod::Bun if source == "bun" => {
                if let Some(bun) = existing_sibling_bin(&inst.path, "bun") {
                    return Ok(format!(
                        "{} add -g {pkg}@{ver}",
                        quote_path_if_spaced(&bun)
                    ));
                }
            }
            ToolInstallMethod::Volta if source == "volta" => {
                if let Some(volta) = existing_sibling_bin(&inst.path, "volta") {
                    return Ok(format!(
                        "{} install {pkg}@{ver}",
                        quote_path_if_spaced(&volta)
                    ));
                }
            }
            _ => {}
        }
    }

    if let Some(pm_path) = pms.path_for(method) {
        let pm_str = pm_path.to_string_lossy();
        let dir = parent_dir(&pm_str);
        return Ok(match method {
            ToolInstallMethod::Npm if !dir.is_empty() => format!(
                "PATH={}:\"$PATH\" {} i -g {pkg}@{ver}{}",
                shell_single_quote(&dir),
                quote_path_if_spaced(&pm_str),
                spec.npm_install_args
            ),
            ToolInstallMethod::Pnpm if !dir.is_empty() => format!(
                "PATH={}:\"$PATH\" {} add -g {pkg}@{ver}",
                shell_single_quote(&dir),
                quote_path_if_spaced(&pm_str)
            ),
            ToolInstallMethod::Bun => format!(
                "{} add -g {pkg}@{ver}",
                quote_path_if_spaced(&pm_str)
            ),
            ToolInstallMethod::Volta => format!(
                "{} install {pkg}@{ver}",
                quote_path_if_spaced(&pm_str)
            ),
            _ => bare_package_manager_command(tool, method, version)?,
        });
    }

    bare_package_manager_command(tool, method, version)
}

#[cfg(target_os = "windows")]
fn anchored_package_manager_command(
    tool: &str,
    method: ToolInstallMethod,
    version: Option<&str>,
    installs: &[ToolInstallation],
    pms: &AvailablePackageManagers,
) -> Result<String, String> {
    let pkg = validate_package_manager_for_tool(tool, method)?;
    let ver = version.unwrap_or("latest");
    let spec = tool_spec(tool);

    if let Some(inst) = default_install(installs) {
        let source = infer_install_source(Path::new(&inst.path));
        match method {
            ToolInstallMethod::Volta if source == "volta" => {
                if let Some(volta) = sibling_bin_with_ext(&inst.path, "volta", &["exe", "cmd"]) {
                    return Ok(format!(
                        "{} install {pkg}@{ver}",
                        win_quote_path_for_batch(&volta)
                    ));
                }
            }
            ToolInstallMethod::Pnpm if source == "pnpm" => {
                if let Some(pnpm) = sibling_bin_with_ext(&inst.path, "pnpm", &["cmd", "exe"]) {
                    return Ok(format!(
                        "{} add -g {pkg}@{ver}",
                        win_quote_path_for_batch(&pnpm)
                    ));
                }
            }
            ToolInstallMethod::Bun if source == "bun" => {
                if let Some(bun) = sibling_bin_with_ext(&inst.path, "bun", &["exe", "cmd"]) {
                    return Ok(format!(
                        "{} add -g {pkg}@{ver}",
                        win_quote_path_for_batch(&bun)
                    ));
                }
            }
            ToolInstallMethod::Npm
                if !matches!(source, "volta" | "pnpm" | "bun" | "homebrew") =>
            {
                if let Some(npm) = sibling_bin_with_ext(&inst.path, "npm", &["cmd", "exe"]) {
                    return Ok(format!(
                        "{} i -g {pkg}@{ver}{}",
                        win_quote_path_for_batch(&npm),
                        spec.npm_install_args
                    ));
                }
            }
            _ => {}
        }
    }

    if let Some(pm_path) = pms.path_for(method) {
        let quoted = win_quote_path_for_batch(&pm_path.to_string_lossy());
        return Ok(match method {
            ToolInstallMethod::Npm => {
                format!("{quoted} i -g {pkg}@{ver}{}", spec.npm_install_args)
            }
            ToolInstallMethod::Pnpm => format!("{quoted} add -g {pkg}@{ver}"),
            ToolInstallMethod::Bun => format!("{quoted} add -g {pkg}@{ver}"),
            ToolInstallMethod::Volta => format!("{quoted} install {pkg}@{ver}"),
            ToolInstallMethod::Official => {
                return Err("Official installer is not a package manager".to_string())
            }
        });
    }

    bare_package_manager_command(tool, method, version)
}

/// 构造带显式版本或显式安装方式的单工具执行行。
pub(super) fn build_targeted_tool_action_line(
    tool: &str,
    action: ToolLifecycleAction,
    target_version: Option<&str>,
    install_method: Option<ToolInstallMethod>,
    wsl_shell: Option<&str>,
    wsl_shell_flag: Option<&str>,
) -> Result<String, String> {
    let version = match target_version {
        Some(raw) => {
            let v = validate_target_version(raw)?;
            if v == "latest" {
                None
            } else {
                Some(v)
            }
        }
        None => None,
    };

    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        let method = match install_method {
            Some(m) => m,
            None => default_method_for_version_only(tool, LifecycleCommandShell::Posix),
        };
        let command = match method {
            ToolInstallMethod::Official => {
                official_install_command_for_shell(tool, LifecycleCommandShell::Posix, version)?
            }
            _ => bare_package_manager_command(tool, method, version)?,
        };
        return build_wsl_tool_action_line(&distro, &command, wsl_shell, wsl_shell_flag);
    }

    #[cfg(not(target_os = "windows"))]
    let _ = (wsl_shell, wsl_shell_flag);

    #[cfg(target_os = "windows")]
    let shell = LifecycleCommandShell::WindowsBatch;
    #[cfg(not(target_os = "windows"))]
    let shell = LifecycleCommandShell::Posix;

    let installs = enumerate_tool_installations(tool);
    let pms = AvailablePackageManagers::detect_native();

    let resolved_method = match install_method {
        Some(m) => m,
        None => match action {
            ToolLifecycleAction::Update => match current_install_method_for(tool, &installs) {
                Some(m) => m,
                None => {
                    if default_install(&installs).is_some() {
                        return Err(format!(
                            "{} cannot switch versions with its current installation source; choose an available install method instead",
                            tool_spec(tool).display_name
                        ));
                    }
                    default_method_for_version_only(tool, shell)
                }
            },
            ToolLifecycleAction::Install => default_method_for_version_only(tool, shell),
        },
    };

    let command = match resolved_method {
        ToolInstallMethod::Official => official_install_command_for_shell(tool, shell, version)?,
        _ => anchored_package_manager_command(tool, resolved_method, version, &installs, &pms)?,
    };

    #[cfg(target_os = "windows")]
    {
        Ok(format!("call {command}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(command)
    }
}

fn default_method_for_version_only(
    tool: &str,
    shell: LifecycleCommandShell,
) -> ToolInstallMethod {
    if tool == "claude" && tool_has_official_installer(tool, shell) {
        ToolInstallMethod::Official
    } else if tool == "omp" {
        ToolInstallMethod::Bun
    } else if tool_spec(tool).npm_package.is_some() && tool_spec(tool).npm_installable {
        ToolInstallMethod::Npm
    } else {
        ToolInstallMethod::Official
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_pms() -> AvailablePackageManagers {
        AvailablePackageManagers {
            npm: Some(PathBuf::from("/usr/bin/npm")),
            pnpm: Some(PathBuf::from("/usr/bin/pnpm")),
            bun: Some(PathBuf::from("/usr/bin/bun")),
            volta: Some(PathBuf::from("/usr/bin/volta")),
        }
    }

    #[test]
    fn validate_target_version_accepts_semver_and_rejects_shell_metacharacters() {
        for ok in [
            "latest",
            "2.1.150",
            "0.135.0-alpha.1",
            "1.0.0+build.1",
            "next",
            "2026.8.18_1",
        ] {
            assert_eq!(validate_target_version(ok).unwrap(), ok);
        }

        for bad in [
            "",
            "   ",
            "-flag",
            "--version",
            "1.0.0; rm -rf /",
            "1.0.0 && whoami",
            "1.0.0 | cat",
            "$(whoami)",
            "1.0.0'foo",
            "1.0.0\"foo",
            "1.0.0 foo",
            "../1.0.0",
        ] {
            assert!(validate_target_version(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn available_methods_respect_tool_capabilities_and_detected_managers() {
        let pms = all_pms();
        let claude_posix =
            available_install_methods_for_tool("claude", LifecycleCommandShell::Posix, &pms);
        assert_eq!(
            claude_posix,
            vec![
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Official,
                    supports_version: true,
                },
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Npm,
                    supports_version: true,
                },
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Pnpm,
                    supports_version: true,
                },
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Bun,
                    supports_version: true,
                },
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Volta,
                    supports_version: true,
                },
            ]
        );

        let omp = available_install_methods_for_tool("omp", LifecycleCommandShell::Posix, &pms);
        assert_eq!(
            omp,
            vec![
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Official,
                    supports_version: false,
                },
                ToolInstallMethodOption {
                    id: ToolInstallMethod::Bun,
                    supports_version: true,
                },
            ]
        );

        let hermes =
            available_install_methods_for_tool("hermes", LifecycleCommandShell::Posix, &pms);
        assert_eq!(
            hermes,
            vec![ToolInstallMethodOption {
                id: ToolInstallMethod::Official,
                supports_version: false,
            }]
        );

        let only_bun = AvailablePackageManagers {
            bun: Some(PathBuf::from("/usr/bin/bun")),
            ..Default::default()
        };
        let codex_bun_only =
            available_install_methods_for_tool("codex", LifecycleCommandShell::Posix, &only_bun);
        assert_eq!(
            codex_bun_only,
            vec![ToolInstallMethodOption {
                id: ToolInstallMethod::Bun,
                supports_version: true,
            }]
        );

        let none = AvailablePackageManagers::default();
        let codex_none =
            available_install_methods_for_tool("codex", LifecycleCommandShell::Posix, &none);
        assert_eq!(
            codex_none,
            vec![ToolInstallMethodOption {
                id: ToolInstallMethod::Npm,
                supports_version: true,
            }]
        );
    }

    #[test]
    fn official_installer_version_pinning_only_allows_claude() {
        let claude = official_install_command_for_shell(
            "claude",
            LifecycleCommandShell::Posix,
            Some("2.1.150"),
        )
        .unwrap();
        assert!(claude.contains("bash $tmp 2.1.150"));

        assert!(official_install_command_for_shell(
            "grok",
            LifecycleCommandShell::Posix,
            Some("0.2.100"),
        )
        .is_err());
    }

    #[test]
    fn bare_package_manager_commands_include_version_and_npm_flags_only_for_npm() {
        assert_eq!(
            bare_package_manager_command("claude", ToolInstallMethod::Npm, Some("2.1.150"))
                .unwrap(),
            "npm i -g @anthropic-ai/claude-code@2.1.150 --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"
        );
        assert_eq!(
            bare_package_manager_command("claude", ToolInstallMethod::Pnpm, Some("2.1.150"))
                .unwrap(),
            "pnpm add -g @anthropic-ai/claude-code@2.1.150"
        );
        assert_eq!(
            bare_package_manager_command("codex", ToolInstallMethod::Bun, Some("0.135.0"))
                .unwrap(),
            "bun add -g @openai/codex@0.135.0"
        );
        assert_eq!(
            bare_package_manager_command("gemini", ToolInstallMethod::Volta, None).unwrap(),
            "volta install @google/gemini-cli@latest"
        );
        assert!(
            bare_package_manager_command("omp", ToolInstallMethod::Npm, Some("1.0.0")).is_err()
        );
        assert_eq!(
            bare_package_manager_command("omp", ToolInstallMethod::Bun, Some("1.0.0")).unwrap(),
            "bun add -g @oh-my-pi/pi-coding-agent@1.0.0"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn claude_windows_command_embeds_version_argument_in_encoded_script() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};

        let cmd = claude_install_windows_command_for_version(Some("2.1.150"));
        let b64 = cmd
            .rsplit_once("-EncodedCommand ")
            .expect("encoded command")
            .1;
        let bytes = STANDARD.decode(b64).expect("valid base64");
        let utf16: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let script = String::from_utf16(&utf16).expect("valid utf16");
        assert!(script.contains("& ([scriptblock]::Create($s)) '2.1.150'"));
        assert!(!script.contains("iex $s"));
    }
}
