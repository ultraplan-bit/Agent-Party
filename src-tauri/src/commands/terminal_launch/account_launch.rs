use super::{launch_provider_terminal, resolve_launch_cwd, ProviderLaunch};

/// 官方卡绑了授权中心的账号时，先把 agy 的全局登录切到它（已经是它就不写）。没绑的卡跟着
/// agy 当前的登录走。不能切号的平台忽略绑定，照常打开。
pub(super) async fn switch_agy_to_bound_account(
    accounts: &crate::services::agy_account::AgyAccountManager,
    provider: &crate::provider::Provider,
) -> Result<(), String> {
    if !crate::services::provider::agy_direct::is_official(provider) {
        return Ok(());
    }
    let Some(account_id) = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.managed_account_id_for("agy_oauth"))
        .filter(|id| !id.trim().is_empty())
    else {
        return Ok(());
    };
    if !crate::services::agy_account::keychain::supported() {
        log::info!("[AgyAccount] 这个平台不能切号，忽略卡片绑定的账号");
        return Ok(());
    }
    if !accounts
        .list()
        .await
        .iter()
        .any(|account| account.id == account_id)
    {
        return Err(crate::error::AppError::localized(
            "agy.account.bound_missing",
            format!(
                "「{}」绑定的 Antigravity 账号不在这台电脑的授权中心里：请先在授权中心添加它，或编辑这张卡改选账号",
                provider.name
            ),
            format!(
                "The Antigravity account bound to \"{}\" is not in this computer's Auth Center. Add it there, or edit the card to choose another account.",
                provider.name
            ),
        )
        .to_string());
    }
    accounts
        .switch_to(&account_id)
        .await
        .map_err(|error| error.to_string())
}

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

/// 官方卡绑定的授权中心 GitHub 账号的 Token 和域名；没绑时为 `None`，跟着 Copilot CLI 自己的登录走。
pub(super) async fn copilot_bound_account(
    auth: &crate::commands::CopilotAuthState,
    provider: &crate::provider::Provider,
) -> Result<Option<(String, String)>, String> {
    let Some(account_id) = crate::services::provider::copilot_direct::bound_account_id(provider)
    else {
        return Ok(None);
    };
    let credentials = auth
        .0
        .read()
        .await
        .github_credentials_for_account(&account_id)
        .await;
    match credentials {
        Some(credentials) => Ok(Some(credentials)),
        None => Err(crate::error::AppError::localized(
            "copilot.account.bound_missing",
            format!(
                "「{}」绑定的 GitHub 账号不在授权中心里：请先在授权中心添加它，或编辑这张卡改选账号",
                provider.name
            ),
            format!(
                "The GitHub account bound to \"{}\" is not in the Auth Center. Add it there, or edit the card to choose another account.",
                provider.name
            ),
        )
        .to_string()),
    }
}

/// GitHub Copilot CLI：官方卡跑 `copilot`，卡上设了模型就加 `--model`；绑了授权中心账号时
/// 经 `COPILOT_GITHUB_TOKEN` 只给这一个进程。自带模型卡要先添加进 providers.json，启动时
/// `--model=<卡片 id>/<第一个模型>`，并清掉所有 `COPILOT_PROVIDER_*`（有它们 Copilot 就不读
/// providers.json）。
pub(super) fn copilot_terminal_launch(
    provider: &crate::provider::Provider,
    account: Option<(String, String)>,
) -> Result<ProviderLaunch, String> {
    let launch = crate::services::provider::copilot_direct::terminal_launch(provider)?;
    copilot_launch_command(&provider.name, launch, account)
}

pub(super) fn copilot_launch_command(
    provider_name: &str,
    launch: crate::copilot_config::CopilotLaunch,
    account: Option<(String, String)>,
) -> Result<ProviderLaunch, String> {
    let mut env = launch.env;
    if !launch.byok {
        if let Some((token, domain)) = account {
            env.push(("COPILOT_GITHUB_TOKEN", Some(token)));
            env.push(("COPILOT_GH_HOST", Some(domain)));
        }
    }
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
