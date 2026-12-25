import type {
  NodeRequirementGap,
  ToolInstallationReport,
  ToolUninstallPlan,
} from "@/lib/api/settings";
import type { AppId } from "@/lib/api/types";
import { isWindows } from "@/lib/platform";
import claudeWindowsInstallScript from "./installClaudeWindows.ps1?raw";
export interface ToolVersion {
  name: string;
  version: string | null;
  latest_version: string | null;
  error: string | null;
  // 后端已定位到可执行文件但 --version 报错（装了却跑不起来）。直接读此字段，
  // 不要靠匹配 error 文案反推——避免前端与后端字符串硬耦合。
  installed_but_broken: boolean;
  env_type: "windows" | "wsl" | "macos" | "linux" | "unknown";
  wsl_distro: string | null;
  // 有新版本、但这处安装用的 Node 达不到新版本的要求：不给升级，提示先升级 Node。
  update_blocked_by_node: NodeRequirementGap | null;
}

export const TOOL_NAMES = [
  "claude",
  "codex",
  "gemini",
  "grok",
  "opencode",
  "openclaw",
  "hermes",
  "pi",
  "mcode",
  "kimi",
  "dsh",
  "agy",
  "omp",
  "copilot",
  "codebuddy",
] as const;
export type ToolName = (typeof TOOL_NAMES)[number];
export type ToolLifecycleAction = "install" | "update" | "uninstall";

export function hermesUninstallMayLeaveFiles(plan: ToolUninstallPlan) {
  return isWindows() && plan.tool === "hermes" && !plan.wsl_distro;
}

/**
 * npm 全局安装在链接可执行文件时撞到不归它管的同名文件会以 EEXIST 退出（#9173），
 * 原样输出的结尾却是 npm 建议的 `--force`，照做会覆盖用户另一种安装方式的启动脚本。
 * 认出这类失败并取出冲突路径，交给调用方换成可操作的提示。
 */
export function npmBinCollisionPath(detail: string): string | null {
  if (!detail.includes("EEXIST")) return null;
  const match = detail.match(/File exists:\s*(.+?)\s*$/m);
  return match?.[1] ?? null;
}

export interface PendingUpgrade {
  toolNames: ToolName[];
  plans: ToolInstallationReport[];
  fromBatchEntry: boolean;
  wslShellByTool: Record<string, WslShellPreference>;
}

export type WslShellPreference = {
  wslShell?: string | null;
  wslShellFlag?: string | null;
};

export const WSL_SHELL_OPTIONS = ["sh", "bash", "zsh", "fish", "dash"] as const;
// UI-friendly order: login shell first.
export const WSL_SHELL_FLAG_OPTIONS = ["-lic", "-lc", "-c"] as const;

export const ENV_BADGE_CONFIG: Record<
  string,
  { labelKey: string; className: string }
> = {
  wsl: {
    labelKey: "settings.envBadge.wsl",
    className:
      "bg-orange-500/10 text-orange-600 dark:text-orange-400 border-orange-500/20",
  },
  windows: {
    labelKey: "settings.envBadge.windows",
    className:
      "bg-blue-500/10 text-blue-600 dark:text-blue-400 border-blue-500/20",
  },
  macos: {
    labelKey: "settings.envBadge.macos",
    className:
      "bg-gray-500/10 text-gray-600 dark:text-gray-400 border-gray-500/20",
  },
  linux: {
    labelKey: "settings.envBadge.linux",
    className:
      "bg-green-500/10 text-green-600 dark:text-green-400 border-green-500/20",
  },
};

const posixScriptInstallCommand = (url: string) =>
  `bash -c 'tmp=$(mktemp) && curl -fsSL ${url} -o $tmp && bash $tmp; status=$?; rm -f $tmp; exit $status'`;

const HERMES_WINDOWS_INSTALL_SCRIPT =
  "irm https://raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.ps1 | iex";

const powershellEncodedCommand = (script: string): string => {
  let binary = "";
  for (let i = 0; i < script.length; i += 1) {
    const code = script.charCodeAt(i);
    binary += String.fromCharCode(code & 0xff, code >> 8);
  }
  return btoa(binary);
};

const CLAUDE_WINDOWS_INSTALL_COMMAND = `powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand ${powershellEncodedCommand(
  claudeWindowsInstallScript,
)}`;

const HERMES_WINDOWS_INSTALL_COMMAND = `powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand ${powershellEncodedCommand(
  HERMES_WINDOWS_INSTALL_SCRIPT,
)}`;

const MCODE_WINDOWS_INSTALL_COMMAND = `powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand ${powershellEncodedCommand(
  "irm https://filecdn.minimax.chat/public/install.ps1 | iex",
)}`;

const KIMI_WINDOWS_INSTALL_COMMAND = `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand ${powershellEncodedCommand(
  "irm https://code.kimi.com/kimi-code/install.ps1 | iex",
)}`;

const AGY_WINDOWS_INSTALL_COMMAND = `powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand ${powershellEncodedCommand(
  "irm https://antigravity.google/cli/install.ps1 | iex",
)}`;

// 与后端 npm_install_command_for("claude") 保持一致：原生依赖和 postinstall 缺一不可，
// 否则 bin/claude.exe 会保留文本占位文件，在 Windows 上报兼容性错误。
const CLAUDE_NPM_INSTALL_COMMAND =
  "npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code";

// 与后端 npm_install_command_for("mcode") 保持一致：npm 12 默认拦截依赖的 install
// 脚本，不放行 better-sqlite3 时 SQLite 不可用。
const MCODE_NPM_INSTALL_COMMAND =
  'npm i -g @minimax-ai/code@latest --ignore-scripts=false --include=optional "--allow-scripts=@minimax-ai/code,better-sqlite3"';

// 与后端 npm_install_command_for("opencode") 保持一致：postinstall 负责把平台二进制
// 铺到 bin/opencode.exe，npm 12 拦截后只剩文本占位文件。
const OPENCODE_NPM_INSTALL_COMMAND =
  "npm i -g opencode-ai@latest --ignore-scripts=false --include=optional --allow-scripts=opencode-ai";

// 与后端 npm_install_command_for("grok") 保持一致：postinstall 负责把平台二进制解到
// ~/.grok/bin 并 relink，npm 12 拦截后升级会一直跑旧版。
const GROK_NPM_INSTALL_COMMAND =
  "npm i -g @xai-official/grok@latest --ignore-scripts=false --include=optional --allow-scripts=@xai-official/grok";

const POSIX_ONE_CLICK_INSTALL_COMMANDS = `# Claude Code
${posixScriptInstallCommand("https://claude.ai/install.sh")} || ${CLAUDE_NPM_INSTALL_COMMAND}
# Codex
npm i -g @openai/codex@latest
# Gemini CLI
npm i -g @google/gemini-cli@latest
# Grok Build
${GROK_NPM_INSTALL_COMMAND}
# OpenCode
${posixScriptInstallCommand("https://opencode.ai/install")} || ${OPENCODE_NPM_INSTALL_COMMAND}
# OpenClaw
npm i -g openclaw@latest
# Hermes
${posixScriptInstallCommand("https://raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.sh")}
# Pi
npm i -g @earendil-works/pi-coding-agent@latest
# MiniMax Code
${posixScriptInstallCommand("https://filecdn.minimax.chat/public/install.sh")} || ${MCODE_NPM_INSTALL_COMMAND}
# DeepSeek Harness
npm i -g @deepseek-ai/dsh@latest --engine-strict
# Kimi Code
${posixScriptInstallCommand("https://code.kimi.com/kimi-code/install.sh")}
# Antigravity CLI
${posixScriptInstallCommand("https://antigravity.google/cli/install.sh")}
# Oh My Pi
bun install -g @oh-my-pi/pi-coding-agent@latest
# GitHub Copilot CLI
npm i -g @github/copilot@latest
# WorkBuddy Code
npm i -g @tencent-ai/codebuddy-code@latest`;

const WINDOWS_ONE_CLICK_INSTALL_COMMANDS = `# Claude Code
${CLAUDE_WINDOWS_INSTALL_COMMAND}
if ($LASTEXITCODE -ne 0) { ${CLAUDE_NPM_INSTALL_COMMAND} }
# Codex
npm i -g @openai/codex@latest
# Gemini CLI
npm i -g @google/gemini-cli@latest
# Grok Build
${GROK_NPM_INSTALL_COMMAND}
# OpenCode
${OPENCODE_NPM_INSTALL_COMMAND}
# OpenClaw
npm i -g openclaw@latest
# Hermes
${HERMES_WINDOWS_INSTALL_COMMAND}
# Pi
npm i -g @earendil-works/pi-coding-agent@latest
# MiniMax Code
${MCODE_WINDOWS_INSTALL_COMMAND}
# DeepSeek Harness
npm i -g @deepseek-ai/dsh@latest --engine-strict
# Kimi Code
${KIMI_WINDOWS_INSTALL_COMMAND}
# Antigravity CLI
${AGY_WINDOWS_INSTALL_COMMAND}
# Oh My Pi
bun install -g @oh-my-pi/pi-coding-agent@latest
# GitHub Copilot CLI
npm i -g @github/copilot@latest
# WorkBuddy Code
npm i -g @tencent-ai/codebuddy-code@latest`;

export const ONE_CLICK_INSTALL_COMMANDS = isWindows()
  ? WINDOWS_ONE_CLICK_INSTALL_COMMANDS
  : POSIX_ONE_CLICK_INSTALL_COMMANDS;

export const TOOL_DISPLAY_NAMES: Record<ToolName, string> = {
  claude: "Claude Code",
  codex: "Codex",
  gemini: "Gemini CLI",
  grok: "Grok Build",
  opencode: "OpenCode",
  openclaw: "OpenClaw",
  hermes: "Hermes",
  pi: "Pi",
  mcode: "MiniMax Code",
  kimi: "Kimi Code",
  dsh: "DeepSeek Harness",
  agy: "Antigravity CLI",
  omp: "Oh My Pi",
  copilot: "GitHub Copilot CLI",
  codebuddy: "WorkBuddy Code",
};

// 后端返回的 tool 是 string；这里收敛唯一的 ToolName 断言与兜底，供升级确认
// 对话框按工具名展示（避免在 JSX 里内联 cast、且每次渲染都新建闭包）。
export function toolDisplayName(tool: string): string {
  return TOOL_DISPLAY_NAMES[tool as ToolName] ?? tool;
}

export const TOOL_APP_IDS: Record<ToolName, AppId> = {
  claude: "claude",
  codex: "codex",
  gemini: "gemini",
  grok: "grokbuild",
  opencode: "opencode",
  openclaw: "openclaw",
  hermes: "hermes",
  pi: "pi",
  mcode: "mcode",
  kimi: "kimi",
  dsh: "dsh",
  agy: "agy",
  omp: "omp",
  copilot: "copilot",
  codebuddy: "codebuddy",
};
