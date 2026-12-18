use super::{launch_provider_terminal, resolve_launch_cwd, ProviderLaunch};

/// Antigravity CLI：官方登录卡跑 `agy`，卡上设了模型就加 `--model`（只对这次会话生效）；
/// Key 卡用它的私有 `--gemini_dir`，Key 和地址只经环境变量传给这一个进程。
pub(super) fn agy_terminal_launch(
    provider: &crate::provider::Provider,
) -> Result<ProviderLaunch, String> {
    let launch = crate::services::provider::agy_direct::terminal_launch(provider)?;
    let Some(dir) = launch.gemini_dir else {
        let (args, batch_command, batch_vars) = match launch.model {
            Some(model) => (
                vec![format!("--model={model}")],
                format!("agy \"--model=%{AGY_MODEL_BATCH_VAR}%\""),
                vec![(AGY_MODEL_BATCH_VAR, model)],
            ),
            None => (Vec::new(), "agy".to_string(), Vec::new()),
        };
        return Ok(ProviderLaunch {
            title: "Starting Antigravity CLI with your signed-in account",
            detail: None,
            program: "agy",
            args,
            batch_command,
            env: launch.env,
            batch_vars,
            cleanup: Vec::new(),
        });
    };
    Ok(ProviderLaunch {
        title: "Using a private Antigravity profile for this provider:",
        detail: Some(dir.clone()),
        program: "agy",
        args: vec![format!("--gemini_dir={}", dir.to_string_lossy())],
        batch_command: format!("agy \"--gemini_dir=%{AGY_DIR_BATCH_VAR}%\""),
        env: launch.env,
        batch_vars: vec![(AGY_DIR_BATCH_VAR, dir.to_string_lossy().into_owned())],
        cleanup: Vec::new(),
    })
}

/// 恢复 Antigravity 第三方 Key 模式的会话：和「打开终端」同样带私有目录和 Key，再接上
/// `--conversation`。卡上已经没有 Key 时私有目录对不上，直接报错，不退回官方登录。
pub(crate) fn open_agy_resume_terminal(
    provider: &crate::provider::Provider,
    conversation: &str,
    cwd: Option<String>,
) -> Result<(), String> {
    let mut launch = agy_terminal_launch(provider)?;
    // 只有 Key 卡有私有目录（启动前打印的那行路径）；官方卡的参数可能只有 `--model`。
    if launch.detail.is_none() {
        return Err(format!(
            "「{}」已不再带 API Key，无法恢复它在私有目录里的会话",
            provider.name
        ));
    }
    let resume = format!("--conversation={conversation}");
    launch.args.push(resume.clone());
    launch.batch_command = format!("{} {resume}", launch.batch_command);
    let cwd = resolve_launch_cwd(cwd)?;
    launch_provider_terminal(&launch, cwd.as_deref()).map_err(|e| format!("启动终端失败: {e}"))
}

/// GitHub Copilot CLI：官方卡跑 `copilot`，卡上设了模型就加 `--model`。自带模型卡要先添加进
/// providers.json，启动时 `--model=<卡片 id>/<第一个模型>`，并清掉所有 `COPILOT_PROVIDER_*`
/// （有它们 Copilot 就不读 providers.json）。
pub(super) fn copilot_terminal_launch(
    provider: &crate::provider::Provider,
) -> Result<ProviderLaunch, String> {
    let launch = crate::services::provider::copilot_direct::terminal_launch(provider)?;
    copilot_launch_command(&provider.name, launch)
}

pub(super) fn copilot_launch_command(
    provider_name: &str,
    launch: crate::copilot_config::CopilotLaunch,
) -> Result<ProviderLaunch, String> {
    let env = launch.env;
    // npm 装的是 copilot.cmd：不加 `call` 跑完不回到启动 .bat，后面删临时文件（含 Key、
    // GitHub 令牌的 .bat 本身）的几行就不执行了。`call` 会把 `%` 再展开一遍、把引号里的 `^`
    // 加倍，cmd 也不认 `\"`，所以模型名里有这些字符时不在 Windows 上启动。
    // 模型名会拼进启动命令：控制字符（换行）在任何平台都拒绝，保存时已经校验过，这里兜底。
    if launch
        .model
        .as_deref()
        .is_some_and(|model| model.chars().any(char::is_control))
    {
        return Err(format!(
            "「{provider_name}」的模型名里有换行等控制字符，不能用来启动"
        ));
    }
    if cfg!(target_os = "windows")
        && launch
            .model
            .as_deref()
            .is_some_and(|model| model.contains(['"', '%', '^']))
    {
        return Err(format!(
            "「{provider_name}」的模型名里有 Windows 终端传不过去的字符（\" % ^）"
        ));
    }
    let (mut args, mut batch_command, batch_vars) = match launch.model {
        Some(model) => (
            vec![format!("--model={model}")],
            format!("call copilot \"--model=%{COPILOT_MODEL_BATCH_VAR}%\""),
            vec![(COPILOT_MODEL_BATCH_VAR, model)],
        ),
        None => (Vec::new(), "call copilot".to_string(), Vec::new()),
    };
    // 只会是 copilot_config::REASONING_EFFORTS 里的小写单词（已校验），可以直接写进命令。
    if let Some(effort) = launch.reasoning_effort {
        args.push(format!("--reasoning-effort={effort}"));
        batch_command.push_str(&format!(" --reasoning-effort={effort}"));
    }
    Ok(ProviderLaunch {
        title: if launch.byok {
            "Starting GitHub Copilot CLI with this provider's model"
        } else {
            "Starting GitHub Copilot CLI with your GitHub sign-in"
        },
        detail: None,
        program: "copilot",
        args,
        batch_command,
        env,
        batch_vars,
        cleanup: Vec::new(),
    })
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) const COPILOT_MODEL_BATCH_VAR: &str = "AGENT_PARTY_COPILOT_MODEL";

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) const AGY_DIR_BATCH_VAR: &str = "AGENT_PARTY_AGY_DIR";
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) const AGY_MODEL_BATCH_VAR: &str = "AGENT_PARTY_AGY_MODEL";
