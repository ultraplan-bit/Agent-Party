use super::*;

#[test]
fn claude_install_prefers_native_with_npm_fallback() {
    // Anthropic 现在主推 native installer(claude.ai/install.sh),
    // 网络不通时短路到 npm 仍能装上;两段都得在,顺序也得对。
    let cmd = install_command_for("claude");
    assert!(
        cmd.contains("https://claude.ai/install.sh"),
        "should include official installer URL: {cmd}"
    );
    assert!(
        cmd.contains("@anthropic-ai/claude-code@latest"),
        "should keep npm package as fallback: {cmd}"
    );
    let parts: Vec<&str> = cmd.split("||").collect();
    assert_eq!(parts.len(), 2, "should be a two-step short-circuit chain");
    assert!(parts[0].contains("install.sh"), "native first: {cmd}");
    assert!(
        !parts[0].contains('|'),
        "native installer should avoid pipe: {cmd}"
    );
    assert!(parts[1].contains("npm i -g"), "npm second: {cmd}");
}

#[test]
fn opencode_install_prefers_native_with_npm_fallback() {
    // SST 自家 install.sh 与 claude 同形态:bash 脚本、网络下载、装到 ~/.opencode/bin。
    let cmd = install_command_for("opencode");
    assert!(
        cmd.contains("https://opencode.ai/install"),
        "should include official installer URL: {cmd}"
    );
    assert!(
        cmd.contains("opencode-ai@latest"),
        "should keep npm package as fallback: {cmd}"
    );
    assert!(cmd.contains("||"), "should chain fallback: {cmd}");
    assert!(
        !cmd.split("||").next().unwrap_or_default().contains('|'),
        "native installer should avoid pipe: {cmd}"
    );
}

#[test]
fn codex_install_keeps_static_npm() {
    // OpenAI 暂无独立 native installer,保持原裸 npm,不引入兜底链(无东西可兜底)。
    let cmd = install_command_for("codex");
    assert_eq!(cmd, "npm i -g @openai/codex@latest");
    assert!(!cmd.contains("||"));
}

#[test]
fn gemini_install_keeps_static_npm() {
    // Google 文档同时支持 brew/npm,但本表保持与 update fallback 一致的 npm。
    // 用户若已装 brew gemini-cli,update 路径的锚定会识别 formula → brew upgrade,
    // 所以 install 端不强行替用户决策"用 brew 还是 npm"。
    let cmd = install_command_for("gemini");
    assert_eq!(cmd, "npm i -g @google/gemini-cli@latest");
}

#[test]
fn grok_install_prefers_native_with_npm_fallback() {
    let cmd = install_command_for("grok");
    assert!(
        cmd.contains("https://x.ai/cli/install.sh"),
        "should include official installer URL: {cmd}"
    );
    assert!(
        cmd.contains("@xai-official/grok@latest"),
        "should keep npm package as fallback: {cmd}"
    );
    let parts: Vec<&str> = cmd.split("||").collect();
    assert_eq!(parts.len(), 2, "should be a two-step short-circuit chain");
    assert!(parts[0].contains("install.sh"), "native first: {cmd}");
    assert!(
        !parts[0].contains('|'),
        "native installer should avoid pipe: {cmd}"
    );
    // npm 12 拦截 postinstall 时升级 exit 0 却留在旧版（#8863）。
    assert_eq!(
        parts[1].trim(),
        tool_spec("grok").npm_install_command().unwrap(),
        "npm second: {cmd}"
    );
}

#[test]
fn mcode_install_prefers_official_installer_with_npm_fallback() {
    let cmd = install_command_for("mcode");
    let (installer, fallback) = cmd
        .split_once(" || ")
        .expect("install should chain an npm fallback");
    assert!(
        installer.contains("https://filecdn.minimax.chat/public/install.sh"),
        "official installer first: {cmd}"
    );
    assert!(
        !installer.contains('|'),
        "native installer should avoid pipe: {cmd}"
    );
    assert_eq!(
        Some(fallback),
        tool_spec("mcode").npm_install_command().as_deref()
    );
}

#[test]
fn openclaw_install_keeps_static_npm() {
    let cmd = install_command_for("openclaw");
    assert_eq!(cmd, "npm i -g openclaw@latest");
}

#[test]
fn pi_install_uses_the_verified_pinned_package() {
    let cmd = install_command_for("pi");
    assert_eq!(cmd, "npm i -g @earendil-works/pi-coding-agent@latest");
    assert!(!cmd.contains("||"));
}

#[test]
fn update_fallbacks_use_official_cli_only_when_supported() {
    assert_eq!(
        static_fallback_command("claude"),
        "claude update || npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"
    );
    assert_eq!(
        static_fallback_command("codex"),
        "npm i -g @openai/codex@latest"
    );
    assert!(!static_fallback_command("codex").contains("codex update"));
    assert_eq!(
        static_fallback_command("gemini"),
        "npm i -g @google/gemini-cli@latest"
    );
    assert!(!static_fallback_command("gemini").contains("gemini update"));
    assert_eq!(
        static_fallback_command("grok"),
        "npm i -g @xai-official/grok@latest --ignore-scripts=false --include=optional --allow-scripts=@xai-official/grok"
    );
    assert!(!static_fallback_command("grok").contains("grok update"));
    assert_eq!(
        static_fallback_command("opencode"),
        "opencode upgrade || npm i -g opencode-ai@latest --ignore-scripts=false --include=optional --allow-scripts=opencode-ai"
    );
    assert_eq!(
        static_fallback_command("openclaw"),
        "openclaw update --yes || npm i -g openclaw@latest"
    );
    assert_eq!(
        static_fallback_command("pi"),
        "npm i -g @earendil-works/pi-coding-agent@latest"
    );
    assert!(!static_fallback_command("pi").contains("pi update"));
    assert_eq!(
        Some(static_fallback_command("mcode")),
        tool_spec("mcode").npm_install_command()
    );
    assert!(!static_fallback_command("mcode").contains("mcode update"));
}

#[test]
fn hermes_install_uses_official_installer() {
    // Hermes 官方 installer 会处理 Python 3.11+/uv 等运行时;不要再从 agent-party
    // 里走 `python3 || python` pip 链。
    let cmd = install_command_for("hermes");
    assert!(
        cmd.starts_with("bash -c 'tmp=$(mktemp) && curl -fsSL ")
            && cmd.contains("install.sh -o $tmp && bash $tmp"),
        "should use official installer: {cmd}"
    );
    assert!(
        !cmd.contains('|') && !cmd.contains("python") && !cmd.contains("pip"),
        "should not depend on pipefail or system Python/pip: {cmd}"
    );
}

#[test]
fn agy_installs_with_official_script_and_updates_without_reinstalling() {
    let cmd = install_command_for("agy");
    assert!(
        cmd.contains("curl -fsSL https://antigravity.google/cli/install.sh -o $tmp")
            && !cmd.contains('|')
            && !cmd.contains("npm"),
        "should use only the official installer: {cmd}"
    );
    // The installer exits 0 when agy already exists, so it must not back up `agy update`.
    assert_eq!(static_fallback_command("agy"), "agy update");
}

#[test]
fn hermes_update_fallback_uses_cli_update_then_installer() {
    // 锚定失败时也不回退 pip:先让 PATH 上的 hermes 自更新,找不到/失败再跑官方
    // installer。这样 pyenv 的 `python` shim 不会参与错误路径。
    let cmd = static_fallback_command("hermes");
    assert!(
        cmd.starts_with("hermes update || bash -c 'tmp=$(mktemp) && curl -fsSL "),
        "should try CLI update before official installer: {cmd}"
    );
    let fallback = cmd
        .split_once("||")
        .map(|(_, fallback)| fallback)
        .expect("update should include installer fallback");
    assert!(
        !fallback.contains('|') && !cmd.contains("python") && !cmd.contains("pip"),
        "should not depend on pipefail or system Python/pip: {cmd}"
    );
}
