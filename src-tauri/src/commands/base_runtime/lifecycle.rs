//! 基础运行环境的跨平台安装 / 升级 / 卸载规划与静默执行。

use std::path::{Path, PathBuf};

use super::detect::{detect_host_managers, detect_single_runtime};
use super::{BaseRuntimeAction, BaseRuntimeActionCapability, BaseRuntimeId};
use crate::commands::misc::tool_lifecycle_progress::ToolLifecycleProgress;
use crate::commands::misc::{execute_tool_lifecycle_silently, finish_lifecycle_output};
use crate::tool_runtime::output::decode_command_output;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub(super) enum HostPlatform {
    Windows,
    MacOs,
    Linux,
    #[default]
    Unknown,
}

impl HostPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct HostManagers {
    pub platform: HostPlatform,
    pub winget: Option<PathBuf>,
    pub scoop: Option<PathBuf>,
    pub brew: Option<PathBuf>,
    pub fnm: Option<PathBuf>,
    pub volta: Option<PathBuf>,
    pub npm: Option<PathBuf>,
    pub apt: Option<PathBuf>,
    pub dnf: Option<PathBuf>,
    pub pacman: Option<PathBuf>,
    pub zypper: Option<PathBuf>,
    pub is_root: bool,
}

const WINGET_FLAGS: &str =
    "--exact --silent --accept-package-agreements --accept-source-agreements --disable-interactivity";

fn cap_supported(method: &str, command: impl Into<String>) -> BaseRuntimeActionCapability {
    BaseRuntimeActionCapability {
        supported: true,
        method: method.to_string(),
        command: command.into(),
        unavailable_reason: None,
    }
}

fn cap_manual(command: impl Into<String>, reason: &str) -> BaseRuntimeActionCapability {
    BaseRuntimeActionCapability {
        supported: false,
        method: "manual".to_string(),
        command: command.into(),
        unavailable_reason: Some(reason.to_string()),
    }
}

fn posix_curl_script_cmd(url: &str, interpreter: &str, extra_args: &str) -> String {
    if extra_args.is_empty() {
        format!(
            "bash -c 'tmp=$(mktemp) && curl -fsSL {url} -o \"$tmp\" && {interpreter} \"$tmp\"; status=$?; rm -f \"$tmp\"; exit $status'"
        )
    } else {
        format!(
            "bash -c 'tmp=$(mktemp) && curl -fsSL {url} -o \"$tmp\" && {interpreter} \"$tmp\" {extra_args}; status=$?; rm -f \"$tmp\"; exit $status'"
        )
    }
}

fn posix_fnm_bootstrap_node_cmd() -> String {
    // 无 sudo、无弹窗：把 fnm 安装到用户目录并用它安装最新 Node.js LTS 并设为 default。
    // 同时把 fnm 加入常见 shell 位置（--skip-shell 避免污染未初始化的 rc，直接用绝对路径调用 fnm）。
    concat!(
        "bash -c '",
        "tmp=$(mktemp) && ",
        "curl -fsSL https://fnm.vercel.app/install -o \"$tmp\" && ",
        "bash \"$tmp\" --skip-shell; ",
        "status=$?; rm -f \"$tmp\"; ",
        "if [ $status -ne 0 ]; then exit $status; fi; ",
        "FNM_BIN=\"\"; ",
        "for candidate in ",
        "\"$HOME/.local/share/fnm/fnm\" ",
        "\"$HOME/Library/Application Support/fnm/fnm\" ",
        "\"$HOME/.fnm/fnm\" ",
        "\"$(command -v fnm 2>/dev/null || true)\"; ",
        "do if [ -x \"$candidate\" ]; then FNM_BIN=\"$candidate\"; break; fi; done; ",
        "if [ -z \"$FNM_BIN\" ]; then echo \"fnm binary not found after install\" >&2; exit 1; fi; ",
        "\"$FNM_BIN\" install --lts && \"$FNM_BIN\" default lts-latest",
        "'"
    )
    .to_string()
}

fn linux_distro_cmd(managers: &HostManagers, action: BaseRuntimeAction, pkg: &str) -> (Option<&'static str>, String) {
    let prefix = if managers.is_root { "" } else { "sudo " };
    if managers.apt.is_some() {
        let cmd = match action {
            BaseRuntimeAction::Install => format!("{prefix}apt-get update && {prefix}apt-get install -y {pkg}"),
            BaseRuntimeAction::Upgrade => format!("{prefix}apt-get update && {prefix}apt-get install -y --only-upgrade {pkg}"),
            BaseRuntimeAction::Uninstall => format!("{prefix}apt-get remove -y {pkg}"),
        };
        return (Some("apt"), cmd);
    }
    if managers.dnf.is_some() {
        let cmd = match action {
            BaseRuntimeAction::Install => format!("{prefix}dnf install -y {pkg}"),
            BaseRuntimeAction::Upgrade => format!("{prefix}dnf upgrade -y {pkg}"),
            BaseRuntimeAction::Uninstall => format!("{prefix}dnf remove -y {pkg}"),
        };
        return (Some("dnf"), cmd);
    }
    if managers.pacman.is_some() {
        let cmd = match action {
            BaseRuntimeAction::Install => format!("{prefix}pacman -S --noconfirm {pkg}"),
            BaseRuntimeAction::Upgrade => format!("{prefix}pacman -S --noconfirm {pkg}"),
            BaseRuntimeAction::Uninstall => format!("{prefix}pacman -R --noconfirm {pkg}"),
        };
        return (Some("pacman"), cmd);
    }
    if managers.zypper.is_some() {
        let cmd = match action {
            BaseRuntimeAction::Install => format!("{prefix}zypper install -y {pkg}"),
            BaseRuntimeAction::Upgrade => format!("{prefix}zypper update -y {pkg}"),
            BaseRuntimeAction::Uninstall => format!("{prefix}zypper remove -y {pkg}"),
        };
        return (Some("zypper"), cmd);
    }
    (None, String::new())
}

pub(super) fn plan_capabilities(
    id: BaseRuntimeId,
    installed: bool,
    source: &str,
    real_path: Option<&Path>,
    managers: &HostManagers,
) -> (
    BaseRuntimeActionCapability,
    BaseRuntimeActionCapability,
    BaseRuntimeActionCapability,
) {
    let install = plan_install(id, managers);
    let upgrade = plan_upgrade(id, installed, source, managers);
    let uninstall = plan_uninstall(id, installed, source, real_path, managers);
    (install, upgrade, uninstall)
}

fn plan_install(id: BaseRuntimeId, managers: &HostManagers) -> BaseRuntimeActionCapability {
    match managers.platform {
        HostPlatform::Windows => plan_install_windows(id, managers),
        HostPlatform::MacOs => plan_install_macos(id, managers),
        HostPlatform::Linux => plan_install_linux(id, managers),
        HostPlatform::Unknown => cap_manual(id.official_url(), "no_package_manager"),
    }
}

fn plan_install_windows(id: BaseRuntimeId, managers: &HostManagers) -> BaseRuntimeActionCapability {
    match id {
        BaseRuntimeId::Node => {
            if managers.winget.is_some() {
                cap_supported(
                    "winget",
                    format!("winget install --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
                )
            } else if managers.scoop.is_some() {
                cap_supported("scoop", "scoop install nodejs-lts")
            } else if managers.fnm.is_some() {
                cap_supported("fnm", "fnm install --lts && fnm default lts-latest")
            } else if managers.volta.is_some() {
                cap_supported("volta", "volta install node@lts")
            } else {
                cap_manual(
                    format!("winget install --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
                    "no_package_manager",
                )
            }
        }
        BaseRuntimeId::Git => {
            if managers.winget.is_some() {
                cap_supported(
                    "winget",
                    format!("winget install --id Git.Git {WINGET_FLAGS}"),
                )
            } else if managers.scoop.is_some() {
                cap_supported("scoop", "scoop install git")
            } else {
                cap_manual(
                    format!("winget install --id Git.Git {WINGET_FLAGS}"),
                    "no_package_manager",
                )
            }
        }
        BaseRuntimeId::Uv => cap_supported("official", "irm https://astral.sh/uv/install.ps1 | iex"),
        BaseRuntimeId::Pnpm => {
            if managers.npm.is_some() {
                cap_supported("npm", "npm i -g pnpm@latest")
            } else {
                cap_supported("official", "irm https://get.pnpm.io/install.ps1 | iex")
            }
        }
        BaseRuntimeId::Bun => cap_supported("official", "irm https://bun.sh/install.ps1 | iex"),
    }
}

fn plan_install_macos(id: BaseRuntimeId, managers: &HostManagers) -> BaseRuntimeActionCapability {
    match id {
        BaseRuntimeId::Node => {
            if managers.brew.is_some() {
                cap_supported("homebrew", "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew install node")
            } else if managers.fnm.is_some() {
                cap_supported("fnm", "fnm install --lts && fnm default lts-latest")
            } else if managers.volta.is_some() {
                cap_supported("volta", "volta install node@lts")
            } else {
                cap_supported("fnm", posix_fnm_bootstrap_node_cmd())
            }
        }
        BaseRuntimeId::Git => {
            if managers.brew.is_some() {
                cap_supported("homebrew", "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew install git")
            } else {
                cap_manual("xcode-select --install", "no_package_manager")
            }
        }
        BaseRuntimeId::Uv => cap_supported(
            "official",
            posix_curl_script_cmd("https://astral.sh/uv/install.sh", "sh", ""),
        ),
        BaseRuntimeId::Pnpm => {
            if managers.npm.is_some() {
                cap_supported("npm", "npm i -g pnpm@latest")
            } else if managers.brew.is_some() {
                cap_supported("homebrew", "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew install pnpm")
            } else {
                cap_supported(
                    "official",
                    posix_curl_script_cmd("https://get.pnpm.io/install.sh", "sh", ""),
                )
            }
        }
        BaseRuntimeId::Bun => cap_supported(
            "official",
            posix_curl_script_cmd("https://bun.sh/install", "bash", ""),
        ),
    }
}

fn plan_install_linux(id: BaseRuntimeId, managers: &HostManagers) -> BaseRuntimeActionCapability {
    match id {
        BaseRuntimeId::Node => {
            if managers.brew.is_some() {
                cap_supported("homebrew", "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew install node")
            } else if managers.fnm.is_some() {
                cap_supported("fnm", "fnm install --lts && fnm default lts-latest")
            } else if managers.volta.is_some() {
                cap_supported("volta", "volta install node@lts")
            } else {
                cap_supported("fnm", posix_fnm_bootstrap_node_cmd())
            }
        }
        BaseRuntimeId::Git => {
            if managers.brew.is_some() {
                cap_supported("homebrew", "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew install git")
            } else {
                let (distro_method, cmd) = linux_distro_cmd(managers, BaseRuntimeAction::Install, "git");
                match distro_method {
                    Some(method) if managers.is_root => cap_supported(method, cmd),
                    Some(_) => cap_manual(cmd, "requires_sudo"),
                    None => cap_manual("sudo apt-get update && sudo apt-get install -y git", "no_package_manager"),
                }
            }
        }
        BaseRuntimeId::Uv => cap_supported(
            "official",
            posix_curl_script_cmd("https://astral.sh/uv/install.sh", "sh", ""),
        ),
        BaseRuntimeId::Pnpm => {
            if managers.npm.is_some() {
                cap_supported("npm", "npm i -g pnpm@latest")
            } else {
                cap_supported(
                    "official",
                    posix_curl_script_cmd("https://get.pnpm.io/install.sh", "sh", ""),
                )
            }
        }
        BaseRuntimeId::Bun => cap_supported(
            "official",
            posix_curl_script_cmd("https://bun.sh/install", "bash", ""),
        ),
    }
}

fn plan_upgrade(
    id: BaseRuntimeId,
    installed: bool,
    source: &str,
    managers: &HostManagers,
) -> BaseRuntimeActionCapability {
    if !installed {
        return plan_install(id, managers);
    }

    match id {
        BaseRuntimeId::Node => match source {
            "scoop" => cap_supported("scoop", "scoop update nodejs-lts"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade node",
            ),
            "fnm" => cap_supported("fnm", "fnm install --lts && fnm default lts-latest"),
            "volta" => cap_supported("volta", "volta install node@lts"),
            "nvm" => cap_manual(
                if managers.platform == HostPlatform::Windows {
                    "nvm install lts && nvm use lts"
                } else {
                    "nvm install --lts && nvm alias default lts/*"
                },
                "managed_by_version_manager",
            ),
            "mise" => cap_supported("mise", "mise use --global node@lts"),
            "winget" => cap_supported(
                "winget",
                format!("winget upgrade --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
            ),
            _ => match managers.platform {
                HostPlatform::Windows if managers.winget.is_some() => cap_supported(
                    "winget",
                    format!("winget upgrade --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
                ),
                HostPlatform::Linux => {
                    let (distro_method, cmd) =
                        linux_distro_cmd(managers, BaseRuntimeAction::Upgrade, "nodejs");
                    match distro_method {
                        Some(method) if managers.is_root => cap_supported(method, cmd),
                        Some(_) => cap_manual(cmd, "requires_sudo"),
                        None => cap_manual(id.official_url(), "unmanaged_install"),
                    }
                }
                _ => cap_manual(id.official_url(), "unmanaged_install"),
            },
        },
        BaseRuntimeId::Git => match source {
            "scoop" => cap_supported("scoop", "scoop update git"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade git",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget upgrade --id Git.Git {WINGET_FLAGS}"),
            ),
            "system" if managers.platform == HostPlatform::MacOs => {
                cap_manual("softwareupdate --install -a", "system_managed")
            }
            _ => match managers.platform {
                HostPlatform::Windows if managers.winget.is_some() => cap_supported(
                    "winget",
                    format!("winget upgrade --id Git.Git {WINGET_FLAGS}"),
                ),
                HostPlatform::Linux => {
                    let (distro_method, cmd) =
                        linux_distro_cmd(managers, BaseRuntimeAction::Upgrade, "git");
                    match distro_method {
                        Some(method) if managers.is_root => cap_supported(method, cmd),
                        Some(_) => cap_manual(cmd, "requires_sudo"),
                        None => cap_manual(id.official_url(), "unmanaged_install"),
                    }
                }
                _ => cap_manual(id.official_url(), "unmanaged_install"),
            },
        },
        BaseRuntimeId::Uv => match source {
            "scoop" => cap_supported("scoop", "scoop update uv"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade uv",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget upgrade --id astral-sh.uv {WINGET_FLAGS}"),
            ),
            _ => cap_supported("self", "uv self update"),
        },
        BaseRuntimeId::Pnpm => match source {
            "npm" => cap_supported("npm", "npm i -g pnpm@latest"),
            "scoop" => cap_supported("scoop", "scoop update pnpm"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade pnpm",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget upgrade --id pnpm.pnpm {WINGET_FLAGS}"),
            ),
            "corepack" => cap_supported("corepack", "corepack prepare pnpm@latest --activate"),
            _ => cap_supported("self", "pnpm self-update"),
        },
        BaseRuntimeId::Bun => match source {
            "scoop" => cap_supported("scoop", "scoop update bun"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew upgrade bun",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget upgrade --id Oven-sh.Bun {WINGET_FLAGS}"),
            ),
            _ => cap_supported("self", "bun upgrade"),
        },
    }
}

fn plan_uninstall(
    id: BaseRuntimeId,
    installed: bool,
    source: &str,
    real_path: Option<&Path>,
    managers: &HostManagers,
) -> BaseRuntimeActionCapability {
    if !installed {
        return cap_manual("", "not_installed");
    }

    match id {
        BaseRuntimeId::Node => match source {
            "scoop" => cap_supported("scoop", "scoop uninstall nodejs-lts"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew uninstall node",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget uninstall --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
            ),
            "nvm" | "fnm" | "volta" | "mise" => cap_manual(
                match source {
                    "nvm" => "nvm uninstall <version>",
                    "fnm" => "fnm uninstall <version>",
                    "volta" => "volta uninstall node",
                    _ => "mise uninstall node",
                },
                "managed_by_version_manager",
            ),
            _ => match managers.platform {
                HostPlatform::Windows if managers.winget.is_some() => cap_supported(
                    "winget",
                    format!("winget uninstall --id OpenJS.NodeJS.LTS {WINGET_FLAGS}"),
                ),
                HostPlatform::Linux => {
                    let (distro_method, cmd) =
                        linux_distro_cmd(managers, BaseRuntimeAction::Uninstall, "nodejs");
                    match distro_method {
                        Some(method) if managers.is_root => cap_supported(method, cmd),
                        Some(_) => cap_manual(cmd, "requires_sudo"),
                        None => cap_manual("", "unmanaged_install"),
                    }
                }
                _ => cap_manual("", "unmanaged_install"),
            },
        },
        BaseRuntimeId::Git => match source {
            "scoop" => cap_supported("scoop", "scoop uninstall git"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew uninstall git",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget uninstall --id Git.Git {WINGET_FLAGS}"),
            ),
            "system" if managers.platform == HostPlatform::MacOs => {
                cap_manual("", "system_managed")
            }
            _ => match managers.platform {
                HostPlatform::Windows if managers.winget.is_some() => cap_supported(
                    "winget",
                    format!("winget uninstall --id Git.Git {WINGET_FLAGS}"),
                ),
                HostPlatform::Linux => {
                    let (distro_method, cmd) =
                        linux_distro_cmd(managers, BaseRuntimeAction::Uninstall, "git");
                    match distro_method {
                        Some(method) if managers.is_root => cap_supported(method, cmd),
                        Some(_) => cap_manual(cmd, "requires_sudo"),
                        None => cap_manual("", "unmanaged_install"),
                    }
                }
                _ => cap_manual("", "unmanaged_install"),
            },
        },
        BaseRuntimeId::Uv => match source {
            "scoop" => cap_supported("scoop", "scoop uninstall uv"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew uninstall uv",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget uninstall --id astral-sh.uv {WINGET_FLAGS}"),
            ),
            "official" if real_path.is_some_and(|p| is_safe_standalone_dir(id, p)) => {
                cap_supported(
                    "native",
                    native_uninstall_preview(id, real_path.unwrap()),
                )
            }
            _ => cap_manual(
                if managers.platform == HostPlatform::Windows {
                    r"Remove-Item $HOME\.local\bin\uv.exe, $HOME\.local\bin\uvx.exe -Force"
                } else {
                    "rm -f ~/.local/bin/uv ~/.local/bin/uvx"
                },
                "unmanaged_install",
            ),
        },
        BaseRuntimeId::Pnpm => match source {
            "npm" => cap_supported("npm", "npm uninstall -g pnpm"),
            "scoop" => cap_supported("scoop", "scoop uninstall pnpm"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew uninstall pnpm",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget uninstall --id pnpm.pnpm {WINGET_FLAGS}"),
            ),
            "corepack" => cap_supported("corepack", "corepack disable pnpm"),
            "official" if real_path.is_some_and(|p| is_safe_standalone_dir(id, p)) => {
                cap_supported(
                    "native",
                    native_uninstall_preview(id, real_path.unwrap()),
                )
            }
            _ => cap_manual("npm uninstall -g pnpm", "unmanaged_install"),
        },
        BaseRuntimeId::Bun => match source {
            "scoop" => cap_supported("scoop", "scoop uninstall bun"),
            "homebrew" => cap_supported(
                "homebrew",
                "NONINTERACTIVE=1 HOMEBREW_NO_AUTO_UPDATE=1 brew uninstall bun",
            ),
            "winget" => cap_supported(
                "winget",
                format!("winget uninstall --id Oven-sh.Bun {WINGET_FLAGS}"),
            ),
            "official" if real_path.is_some_and(|p| is_safe_standalone_dir(id, p)) => {
                cap_supported(
                    "native",
                    native_uninstall_preview(id, real_path.unwrap()),
                )
            }
            _ => cap_manual(
                if managers.platform == HostPlatform::Windows {
                    r"Remove-Item $HOME\.bun\bin\bun.exe, $HOME\.bun\bin\bunx.exe -Force"
                } else {
                    "rm -rf ~/.bun"
                },
                "unmanaged_install",
            ),
        },
    }
}

/// 严格校验原生卸载只允许删除用户主目录下已知独立安装目录里的目标可执行文件，
/// 绝不触碰 `/usr/bin`、`C:\Windows` 等系统目录。
pub(super) fn is_safe_standalone_dir(id: BaseRuntimeId, binary_path: &Path) -> bool {
    let Some(parent) = binary_path.parent() else {
        return false;
    };
    let normalized = parent
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .unwrap_or(&parent.to_string_lossy())
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase();

    match id {
        BaseRuntimeId::Uv => {
            normalized.ends_with("/.local/bin") || normalized.ends_with("/.cargo/bin")
        }
        BaseRuntimeId::Bun => normalized.ends_with("/.bun/bin"),
        BaseRuntimeId::Pnpm => {
            normalized.ends_with("/appdata/local/pnpm")
                || normalized.ends_with("/library/pnpm")
                || normalized.ends_with("/.local/share/pnpm")
        }
        BaseRuntimeId::Node | BaseRuntimeId::Git => false,
    }
}

fn native_uninstall_filenames(id: BaseRuntimeId) -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        match id {
            BaseRuntimeId::Uv => &["uv.exe", "uvx.exe", "uvw.exe"],
            BaseRuntimeId::Bun => &["bun.exe", "bunx.exe"],
            BaseRuntimeId::Pnpm => &["pnpm.exe", "pnpx.exe", "pnpm.cmd", "pnpx.cmd"],
            BaseRuntimeId::Node | BaseRuntimeId::Git => &[],
        }
    } else {
        match id {
            BaseRuntimeId::Uv => &["uv", "uvx", "uvw"],
            BaseRuntimeId::Bun => &["bun", "bunx"],
            BaseRuntimeId::Pnpm => &["pnpm", "pnpx"],
            BaseRuntimeId::Node | BaseRuntimeId::Git => &[],
        }
    }
}

fn native_uninstall_preview(id: BaseRuntimeId, binary_path: &Path) -> String {
    let dir = binary_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let files = native_uninstall_filenames(id).join(", ");
    format!("Remove {files} from {dir}")
}

fn execute_native_uninstall(
    id: BaseRuntimeId,
    real_path: &Path,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    if !is_safe_standalone_dir(id, real_path) {
        return Err(format!(
            "Refusing to remove files outside standard user standalone directory: {}",
            real_path.display()
        ));
    }
    let dir = real_path
        .parent()
        .ok_or_else(|| "Unable to resolve standalone directory".to_string())?;
    let mut removed = 0usize;
    for name in native_uninstall_filenames(id) {
        let candidate = dir.join(name);
        if candidate.exists() || candidate.symlink_metadata().is_ok() {
            progress.output(format!("Removing {}", candidate.display()));
            std::fs::remove_file(&candidate)
                .map_err(|e| format!("Failed to remove {}: {e}", candidate.display()))?;
            removed += 1;
        }
    }
    if removed == 0 {
        return Err(format!(
            "No matching standalone binaries found in {}",
            dir.display()
        ));
    }
    Ok(())
}

/// 在锁内重新探测最新状态并静默执行指定的安装 / 升级 / 卸载动作。
pub(super) fn execute_runtime_action(
    id: BaseRuntimeId,
    action: BaseRuntimeAction,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    let current = detect_single_runtime(id);
    let managers = detect_host_managers();

    let cap = match action {
        BaseRuntimeAction::Install => current.install.clone(),
        BaseRuntimeAction::Upgrade => current.upgrade.clone(),
        BaseRuntimeAction::Uninstall => current.uninstall.clone(),
    };

    if !cap.supported {
        return Err(format!(
            "{} cannot {} automatically ({}). Command: {}",
            id.display_name(),
            action.as_str(),
            cap.unavailable_reason.as_deref().unwrap_or("manual"),
            cap.command
        ));
    }

    if action == BaseRuntimeAction::Uninstall && cap.method == "native" {
        let real = current
            .real_path
            .as_deref()
            .or(current.path.as_deref())
            .ok_or_else(|| "Runtime path not found for uninstall".to_string())?;
        return execute_native_uninstall(id, Path::new(real), progress);
    }

    let script = build_execution_script(id, action, &cap, &managers)?;
    let label = format!("base_runtime_{}_{}", id.as_str(), action.as_str());
    let output = execute_tool_lifecycle_silently(&script, &label, progress)?;

    if is_benign_winget_exit(&cap.method, action, &output) {
        return Ok(());
    }

    finish_lifecycle_output(&output)
}

/// winget 在“已是最新版”或“已安装”时会返回特定非零 HRESULT 退出码，不当作错误。
pub(super) fn is_benign_winget_exit(
    method: &str,
    action: BaseRuntimeAction,
    output: &std::process::Output,
) -> bool {
    if method != "winget" {
        return false;
    }
    if output.status.success() {
        return true;
    }
    const WINGET_NO_APPLICABLE_UPGRADE: i32 = -1978335189; // 0x8A15002B
    const WINGET_PACKAGE_ALREADY_INSTALLED: i32 = -1978335212; // 0x8A150014
    const WINGET_NO_UPGRADE_FOUND_ALT: i32 = -1978335190; // 0x8A15002A

    let code = output.status.code();
    let stdout = decode_command_output(&output.stdout).to_ascii_lowercase();
    let stderr = decode_command_output(&output.stderr).to_ascii_lowercase();
    let combined = format!("{stdout}\n{stderr}");

    match action {
        BaseRuntimeAction::Upgrade => {
            matches!(
                code,
                Some(WINGET_NO_APPLICABLE_UPGRADE | WINGET_NO_UPGRADE_FOUND_ALT)
            ) || combined.contains("no available upgrade found")
                || combined.contains("no newer package versions are available")
                || combined.contains("找不到可用的升级")
        }
        BaseRuntimeAction::Install => {
            code == Some(WINGET_PACKAGE_ALREADY_INSTALLED)
                || combined.contains("found an existing package already installed")
                || combined.contains("已安装现有包")
        }
        BaseRuntimeAction::Uninstall => false,
    }
}

#[cfg(target_os = "windows")]
fn powershell_encoded_command(script: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    STANDARD.encode(bytes)
}

#[cfg(target_os = "windows")]
fn windows_proxy_aware_ps_installer(url: &str) -> String {
    let ps = format!(
        r#"[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
$p = @($env:HTTPS_PROXY, $env:https_proxy, $env:HTTP_PROXY, $env:http_proxy) | Where-Object {{ $_ }} | Select-Object -First 1
if ($p) {{ try {{
  $u = [Uri]$p
  if ($u.Scheme -in 'http', 'https') {{
    $w = New-Object Net.WebProxy("$($u.Scheme)://$($u.Authority)")
    if ($u.UserInfo) {{
      $a = $u.UserInfo -split ':', 2
      $pw = if ($a.Length -gt 1) {{ [Uri]::UnescapeDataString($a[1]) }} else {{ '' }}
      $w.Credentials = New-Object Net.NetworkCredential([Uri]::UnescapeDataString($a[0]), $pw)
    }}
    [Net.WebRequest]::DefaultWebProxy = $w
  }}
}} catch {{}} }}
$s = irm {url} -ErrorAction Stop
if ($s -isnot [string] -or $s.TrimStart() -match '^<(!DOCTYPE|html)\b') {{
  Write-Error 'Installer returned HTML (check network or proxy settings).'
  exit 1
}}
iex $s"#
    );
    format!(
        "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
        powershell_encoded_command(&ps)
    )
}

fn build_execution_script(
    id: BaseRuntimeId,
    action: BaseRuntimeAction,
    cap: &BaseRuntimeActionCapability,
    managers: &HostManagers,
) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let mut lines = vec!["@chcp 65001>nul".to_string(), "@echo off".to_string()];

        if cap.method == "winget" {
            if let Some(winget_path) = managers.winget.as_deref() {
                if let Some(dir) = winget_path.parent() {
                    lines.push(format!("set \"PATH={};%PATH%\"", dir.display()));
                }
            }
            if id == BaseRuntimeId::Node && action == BaseRuntimeAction::Uninstall {
                // 某些机器装的是 OpenJS.NodeJS 而非 LTS ID，卸载时依次尝试。
                lines.push(format!(
                    "winget uninstall --id OpenJS.NodeJS.LTS {WINGET_FLAGS} || winget uninstall --id OpenJS.NodeJS {WINGET_FLAGS}"
                ));
            } else {
                lines.push(cap.command.clone());
            }
        } else if cap.method == "official" {
            let url = match id {
                BaseRuntimeId::Uv => "https://astral.sh/uv/install.ps1",
                BaseRuntimeId::Pnpm => "https://get.pnpm.io/install.ps1",
                BaseRuntimeId::Bun => "https://bun.sh/install.ps1",
                _ => return Err(format!("No official Windows script for {}", id.as_str())),
            };
            lines.push(windows_proxy_aware_ps_installer(url));
        } else if cap.method == "self" && id == BaseRuntimeId::Uv {
            lines.push(format!(
                "uv self update || {}",
                windows_proxy_aware_ps_installer("https://astral.sh/uv/install.ps1")
            ));
        } else if cap.method == "self" && id == BaseRuntimeId::Pnpm {
            lines.push(format!(
                "call pnpm self-update || {}",
                windows_proxy_aware_ps_installer("https://get.pnpm.io/install.ps1")
            ));
        } else if cap.method == "npm" || cap.method == "scoop" || cap.method == "corepack" {
            lines.push(format!("call {}", cap.command));
        } else {
            lines.push(cap.command.clone());
        }

        lines.push("exit /b %errorlevel%".to_string());
        Ok(lines.join("\r\n"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = managers;
        let mut lines = vec!["set -e".to_string(), "set -o pipefail".to_string()];
        if cap.method == "self" && id == BaseRuntimeId::Uv {
            lines.push(format!(
                "uv self update || {}",
                posix_curl_script_cmd("https://astral.sh/uv/install.sh", "sh", "")
            ));
        } else if cap.method == "self" && id == BaseRuntimeId::Pnpm {
            lines.push(format!(
                "pnpm self-update || {}",
                posix_curl_script_cmd("https://get.pnpm.io/install.sh", "sh", "")
            ));
        } else {
            lines.push(cap.command.clone());
        }
        Ok(lines.join("\n"))
    }
}
