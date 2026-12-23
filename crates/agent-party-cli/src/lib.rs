//! Official headless CLI for Agent Party (`ap`).
//!
//! Zero GUI / WebView dependencies: links only `agent-party-core` so it runs cleanly
//! across desktop terminals, SSH servers, WSL, Docker, and CI pipelines.

pub mod commands;
pub mod output;

use std::io;
use std::sync::Arc;

use agent_party_core::{AppState, Database};
use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::Shell;

use crate::commands::session::HandoffCliArgs;
use crate::output::Style;

#[derive(Debug, Parser)]
#[command(
    name = "ap",
    version,
    about = "Agent Party CLI — 管理多 Agent 供应商、方案、MCP/Skills/提示词与跨 Agent 会话交接",
    propagate_version = true
)]
pub struct Cli {
    /// 以 JSON 格式输出结果（便于脚本与其他 Agent 消费）
    #[arg(long, global = true)]
    pub json: bool,

    /// 禁用 ANSI 彩色输出
    #[arg(long, global = true)]
    pub no_color: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// 查看 Host 运行态、CPA 代理及各 Agent 当前模式/供应商/生效方案
    Status {
        /// 显示全部受支持的 Agent（默认只展示核心或已配置的 Agent）
        #[arg(long)]
        all: bool,
    },

    /// 检查配置、数据库、Host 控制面、CPA 内核与本机已安装的 Agent CLI
    Doctor,

    /// 管理供应商（列出、查看当前、切换）
    Provider {
        #[command(subcommand)]
        action: ProviderAction,
    },

    /// 查看或切换 Agent 的直连 / CPA 代理模式
    Mode {
        /// 目标模式：direct | proxy（省略则查看当前模式）
        mode: Option<String>,
        /// 目标 Agent（默认: claude）
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },

    /// 管理配置方案（列出、应用全局方案、部署项目方案）
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },

    /// 管理 MCP 服务器（列出、启用、停用）
    Mcp {
        #[command(subcommand)]
        action: ResourceToggleAction,
    },

    /// 管理 Skills（列出、启用、停用）
    Skill {
        #[command(subcommand)]
        action: ResourceToggleAction,
    },

    /// 管理提示词（列出、应用、取消应用）
    Prompt {
        #[command(subcommand)]
        action: PromptAction,
    },

    /// 浏览本地会话、恢复会话与跨 Agent 协议直连交接
    Session {
        #[command(subcommand)]
        action: SessionAction,
    },

    /// 不改写全局配置，以指定供应商临时启动目标 Agent CLI
    Run {
        /// 目标 Agent（如 claude, codex, gemini, opencode）
        agent: String,
        /// 指定供应商名称或 ID（省略则沿用当前 live 配置）
        #[arg(short = 'p', long = "provider")]
        provider: Option<String>,
        /// 透传给目标 Agent CLI 的额外参数（放在 `--` 之后）
        #[arg(last = true)]
        extra_args: Vec<String>,
    },

    /// 输出指定供应商的环境变量（供 Shell 函数或 eval 消费）
    Env {
        /// 目标 Agent
        agent: String,
        /// 指定供应商名称或 ID
        #[arg(short = 'p', long = "provider")]
        provider: Option<String>,
        /// 输出格式: sh | bash | zsh | fish | pwsh | raw
        #[arg(long, default_value = "sh")]
        shell: String,
    },

    /// 查看本地 Token 与费用统计
    Usage {
        /// 时间范围: today | 7 | 30 | all（支持 7d 写法）
        #[arg(short = 'd', long = "days", default_value = "7")]
        days: String,
        /// 按 Agent 过滤
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },

    /// 查询官方订阅剩余额度
    Quota {
        /// 仅查询指定工具（claude, codex, gemini, copilot, grokbuild, agy）
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },

    /// 供 Claude Code / Kimi / Shell 使用的超轻量只读状态栏输出
    Statusline {
        /// 显式指定 Agent（默认按 stdin 自动识别或回落为 claude）
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },

    /// 无头常驻 Host Control 服务（无桌面/远程主机使用）
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },

    /// 生成 Shell 自动补全脚本
    Completions {
        /// 目标 Shell（bash, zsh, fish, powershell, elvish）
        shell: Shell,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProviderAction {
    /// 列出指定 Agent 的供应商
    List {
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
    /// 查看指定 Agent 当前生效的供应商
    Current {
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
    /// 切换指定 Agent 的供应商（支持名称/ID 模糊匹配，歧义报错）
    Use {
        /// 供应商名称、ID 或唯一前缀
        target: String,
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProfileAction {
    /// 列出全部配置方案
    List {
        /// 按作用域/Agent 过滤
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },
    /// 应用全局配置方案
    Apply {
        /// 方案名称或 ID
        name: String,
        /// 作用域（如 claude, codex, gemini, opencode, claude-desktop）
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
    /// 将项目方案部署到指定目录（默认当前目录）
    Deploy {
        /// 项目方案名称或 ID
        name: String,
        /// 作用域
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
        /// 目标项目目录（默认当前工作目录）
        #[arg(long)]
        dir: Option<String>,
        /// 发生冲突时覆盖已有文件
        #[arg(long)]
        overwrite: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ResourceToggleAction {
    /// 列出全部条目
    List {
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },
    /// 在指定 Agent 中启用
    Enable {
        /// 名称或 ID
        name: String,
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
    /// 在指定 Agent 中停用
    Disable {
        /// 名称或 ID
        name: String,
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PromptAction {
    /// 列出全部已保存提示词
    List {
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },
    /// 为指定 Agent 应用提示词
    Use {
        /// 提示词名称或 ID
        name: String,
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
    /// 取消指定 Agent 当前应用的提示词
    Clear {
        #[arg(short = 'a', long = "agent", default_value = "claude")]
        agent: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SessionAction {
    /// 列出最近本地会话
    List {
        /// 按 Agent 过滤
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
        /// 按项目目录子串过滤
        #[arg(long)]
        dir: Option<String>,
        /// 最大返回条数
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// 查看指定会话详情与交接血缘
    Show {
        /// 会话 ID、前缀或标题子串
        id: String,
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },
    /// 在当前终端直接执行该会话的原生 resume 命令
    Resume {
        /// 会话 ID 或前缀
        id: String,
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
    },
    /// 跨 Agent 会话交接（无文件内存预算裁剪 + 官方结构化协议直连）
    Handoff {
        /// 源会话 ID 或前缀
        id: String,
        /// 目标 Agent（如 codex, claude, gemini, opencode）
        #[arg(long = "to")]
        to: String,
        /// 源 Agent 过滤（当多个 Agent 存在相近前缀时用于消歧）
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
        /// 上下文预算档位: compact | standard | extended
        #[arg(long, default_value = "standard")]
        budget: String,
        /// 给目标 Agent 的附加指令（传 `-` 从 stdin 读取；留空时默认只读接管确认）
        #[arg(short = 'p', long = "prompt")]
        prompt: Option<String>,
        /// 不附带目标工作区实时 Git 快照
        #[arg(long)]
        no_git: bool,
        /// 关闭敏感凭据脱敏
        #[arg(long)]
        no_redact: bool,
        /// 强制新建目标会话（不尝试切回原会话增量续接）
        #[arg(long)]
        fresh: bool,
        /// 仅在内存中构建并打印交接上下文与统计，不调用目标 Agent
        #[arg(long)]
        dry_run: bool,
        /// 仅将构建好的交接上下文复制到系统剪贴板
        #[arg(long)]
        clipboard: bool,
        /// 协议交接完成后，立即在当前终端执行原生 resume 接管
        #[arg(long)]
        resume: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DaemonAction {
    /// 在前台运行无头 Host Control 服务
    Run {
        /// 同时启动常驻 CPA 路由内核
        #[arg(long)]
        with_cpa: bool,
    },
    /// 查看当前本机 Host（桌面端或 daemon）运行状态
    Status,
    /// 停止正在运行的无头 daemon
    Stop,
}

/// Open the local SQLite database and construct a headless [`AppState`].
pub fn init_headless_state() -> Result<AppState, String> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        agent_party_core::runtime::set_handle(handle);
    }
    let db = Arc::new(Database::init().map_err(|e| format!("初始化数据库失败: {e}"))?);
    let proxy_url = db.get_global_proxy_url().ok().flatten();
    let _ = agent_party_core::proxy::http_client::init(proxy_url.as_deref());
    Ok(AppState::new(db))
}

/// Execute a parsed [`Cli`] command.
pub async fn execute(cli: Cli) -> Result<(), String> {
    let style = Style::detect(cli.no_color);
    let json = cli.json;

    match cli.command {
        Commands::Completions { shell } => {
            use std::io::Write;
            let mut cmd = Cli::command();
            let mut buf = Vec::new();
            clap_complete::generate(shell, &mut cmd, "ap", &mut buf);
            if let Err(err) = io::stdout().write_all(&buf) {
                if err.kind() != io::ErrorKind::BrokenPipe {
                    return Err(format!("输出补全脚本失败: {err}"));
                }
            }
            return Ok(());
        }
        Commands::Daemon {
            action: DaemonAction::Status,
        } => return commands::runtime::run_daemon_status(json, style).await,
        Commands::Daemon {
            action: DaemonAction::Stop,
        } => return commands::runtime::run_daemon_stop(style).await,
        Commands::Quota { agent } => {
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
            let _ = agent_party_core::proxy::http_client::init(None);
            return commands::usage::run_quota(agent.as_deref(), json, style).await;
        }
        Commands::Session { action } => match action {
            SessionAction::List { agent, dir, limit } => {
                return commands::session::run_session_list(
                    agent.as_deref(),
                    dir.as_deref(),
                    limit,
                    json,
                    style,
                );
            }
            SessionAction::Show { id, agent } => {
                return commands::session::run_session_show(&id, agent.as_deref(), json, style);
            }
            SessionAction::Resume { id, agent } => {
                return commands::session::run_session_resume(&id, agent.as_deref(), style);
            }
            SessionAction::Handoff {
                id,
                to,
                agent,
                budget,
                prompt,
                no_git,
                no_redact,
                fresh,
                dry_run,
                clipboard,
                resume,
            } => {
                return commands::session::run_session_handoff(
                    HandoffCliArgs {
                        session_query: id,
                        from_agent: agent,
                        to_agent: to,
                        budget,
                        prompt,
                        no_git,
                        no_redact,
                        fresh,
                        dry_run,
                        clipboard,
                        resume,
                        json,
                    },
                    style,
                )
                .await;
            }
        },
        _ => {}
    }

    let state = init_headless_state()?;

    match cli.command {
        Commands::Status { all } => commands::status::run_status(&state, all, json, style).await,
        Commands::Doctor => commands::status::run_doctor(&state, json, style).await,
        Commands::Provider { action } => match action {
            ProviderAction::List { agent } => {
                commands::provider::run_provider_list(&state, &agent, json, style)
            }
            ProviderAction::Current { agent } => {
                commands::provider::run_provider_current(&state, &agent, json, style)
            }
            ProviderAction::Use { target, agent } => {
                commands::provider::run_provider_use(&state, &agent, &target, json, style).await
            }
        },
        Commands::Mode { mode, agent } => {
            commands::provider::run_mode(&state, &agent, mode.as_deref(), json, style).await
        }
        Commands::Profile { action } => match action {
            ProfileAction::List { agent } => {
                commands::profile::run_profile_list(&state, agent.as_deref(), json, style)
            }
            ProfileAction::Apply { name, agent } => {
                commands::profile::run_profile_apply(&state, &name, &agent, json, style).await
            }
            ProfileAction::Deploy {
                name,
                agent,
                dir,
                overwrite,
            } => {
                commands::profile::run_profile_deploy(
                    &state,
                    &name,
                    &agent,
                    dir.as_deref(),
                    overwrite,
                    json,
                    style,
                )
                .await
            }
        },
        Commands::Mcp { action } => match action {
            ResourceToggleAction::List { agent } => {
                commands::resources::run_mcp_list(&state, agent.as_deref(), json, style)
            }
            ResourceToggleAction::Enable { name, agent } => {
                commands::resources::run_mcp_toggle(&state, &name, &agent, true, json, style).await
            }
            ResourceToggleAction::Disable { name, agent } => {
                commands::resources::run_mcp_toggle(&state, &name, &agent, false, json, style).await
            }
        },
        Commands::Skill { action } => match action {
            ResourceToggleAction::List { agent } => {
                commands::resources::run_skill_list(&state, agent.as_deref(), json, style)
            }
            ResourceToggleAction::Enable { name, agent } => {
                commands::resources::run_skill_toggle(&state, &name, &agent, true, json, style)
                    .await
            }
            ResourceToggleAction::Disable { name, agent } => {
                commands::resources::run_skill_toggle(&state, &name, &agent, false, json, style)
                    .await
            }
        },
        Commands::Prompt { action } => match action {
            PromptAction::List { agent } => {
                commands::resources::run_prompt_list(&state, agent.as_deref(), json, style)
            }
            PromptAction::Use { name, agent } => {
                commands::resources::run_prompt_use(&state, &name, &agent, json, style).await
            }
            PromptAction::Clear { agent } => {
                commands::resources::run_prompt_clear(&state, &agent, json, style).await
            }
        },
        Commands::Run {
            agent,
            provider,
            extra_args,
        } => commands::runtime::run_agent(&state, &agent, provider.as_deref(), &extra_args, style),
        Commands::Env {
            agent,
            provider,
            shell,
        } => commands::runtime::run_env(&state, &agent, provider.as_deref(), &shell, json),
        Commands::Usage { days, agent } => {
            commands::usage::run_usage(&state, &days, agent.as_deref(), json, style)
        }
        Commands::Statusline { agent } => {
            commands::usage::run_statusline(&state, agent.as_deref()).await
        }
        Commands::Daemon {
            action: DaemonAction::Run { with_cpa },
        } => commands::runtime::run_daemon_start(&state, with_cpa, style).await,
        Commands::Completions { .. }
        | Commands::Quota { .. }
        | Commands::Session { .. }
        | Commands::Daemon { .. } => unreachable!(),
    }
}
