import { invoke } from "@tauri-apps/api/core";
import type { AppIdWith } from "@/config/appSpecs";

/** 支持插件的应用（由 `APP_SPECS` 的 `plugins` 派生）。 */
export type PluginApp = AppIdWith<"plugins">;

/** 各应用的 CLI 支持哪些操作；不支持的入口不显示。 */
export interface PluginAppFeatures {
  /** 有「发现」页：有官方目录或市场可供浏览安装 */
  discover: boolean;
  /** 有「市场」页：能添加、移除市场 */
  marketplaces: boolean;
  /** 能从来源刷新市场目录 */
  refresh: boolean;
  /** 能更新已装的插件 */
  update: boolean;
  /** 改动什么时候生效 */
  restartNote: "session" | "gateway";
}

export const PLUGIN_APP_FEATURES: Record<PluginApp, PluginAppFeatures> = {
  claude: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  codex: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 扩展画廊托管在 geminicli.com/extensions.json，无自定义多市场
  gemini: {
    discover: true,
    marketplaces: false,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // `grok plugin install` 传入 --trust 直接安装
  grokbuild: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 官方无插件市场/目录，仅管理已安装插件（列表、启停、更新、卸载）
  opencode: {
    discover: false,
    marketplaces: false,
    refresh: false,
    update: true,
    restartNote: "session",
  },
  // 没有更新命令；正式版只有官方市场
  mcode: {
    discover: true,
    marketplaces: false,
    refresh: false,
    update: false,
    restartNote: "session",
  },
  // 目录是 ClawHub 托管的，不能增删市场
  openclaw: {
    discover: true,
    marketplaces: false,
    refresh: true,
    update: true,
    restartNote: "gateway",
  },
  // 官方审核目录（plugin-catalog），无自定义多市场
  hermes: {
    discover: true,
    marketplaces: false,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 插件是 Pi 包：目录取自 npm（pi-package 关键词），没有市场
  pi: {
    discover: true,
    marketplaces: false,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 完整兼容 Claude Code 市场格式，支持多市场增删与刷新
  omp: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 内置 awesome-copilot 官方市场，支持自定义多市场增删、浏览与刷新
  copilot: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  codebuddy: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 管理 CLI profile（默认 web）的插件生命周期与 DSH format-1 自定义索引市场
  dsh: {
    discover: true,
    marketplaces: true,
    refresh: true,
    update: true,
    restartNote: "session",
  },
  // 官方与合作伙伴目录由 gstatic 托管，没有自定义市场；安装和更新走 `agy plugin install`
  agy: {
    discover: true,
    marketplaces: false,
    refresh: true,
    update: true,
    restartNote: "session",
  },
};

/** 工具没装时后端返回的错误码。 */
export const PLUGIN_CLI_NOT_INSTALLED = "PLUGIN_CLI_NOT_INSTALLED";

/** Claude Code 要用户在终端里亲自确认市场声明的命令时后端返回的错误码（Agent Party 不代为同意）。 */
export const PLUGIN_NEEDS_TERMINAL_CONFIRM = "PLUGIN_NEEDS_TERMINAL_CONFIRM";

/** 插件装在 Agent Party 无法原地更新的位置（Antigravity 旧版的数字目录）时后端返回的错误码。 */
export const PLUGIN_UPDATE_NEEDS_REINSTALL = "PLUGIN_UPDATE_NEEDS_REINSTALL";

/** CLI 要求先登录账号（MiniMax Code 未登录时安装插件）；原样来自 CLI 的 stderr。 */
export const PLUGIN_AUTH_REQUIRED = "PLUGIN_AUTH_REQUIRED";

/** 插件目录正被同应用的其它进程占用（例如 Windows 下运行中的 Antigravity / agy 会话），无法替换或移除目录。 */
export const PLUGIN_IN_USE = "PLUGIN_IN_USE";

/** DeepSeek Harness 管理插件需要本机已安装 `pnpm`。 */
export const PLUGIN_PNPM_MISSING = "PLUGIN_PNPM_MISSING";

/** 各应用对应的 CLI 命令名，用于错误提示文案。 */
export const PLUGIN_CLI_NAME: Record<PluginApp, string> = {
  claude: "claude",
  codex: "codex",
  gemini: "gemini",
  grokbuild: "grok",
  opencode: "opencode",
  mcode: "mcode",
  openclaw: "openclaw",
  hermes: "hermes",
  pi: "pi",
  omp: "omp",
  copilot: "copilot",
  codebuddy: "codebuddy",
  dsh: "dsh",
  agy: "agy",
};

/** 各 CLI 的登录命令，提示用户去终端登录时用。 */
export const PLUGIN_LOGIN_COMMAND: Partial<Record<PluginApp, string>> = {
  mcode: "mcode login",
};

export interface PluginEntry {
  /** 交给 CLI 的 id：多数应用是 `name@marketplace`，Grok Build 是插件名，OpenClaw 是插件 id 或 ClawHub 包名，Pi 是包来源（`npm:<包名>`） */
  id: string;
  name: string;
  /** 来自哪个市场；没有市场概念的为空串 */
  marketplace: string;
  displayName?: string | null;
  version?: string | null;
  description?: string | null;
  category?: string | null;
  installed: boolean;
  enabled: boolean;
  /** Claude Code 的安装范围（user / project / local / managed） */
  scope?: string | null;
  /** Agent Party 能否启停（Claude Code 只管 user 范围） */
  manageable: boolean;
  /** 能否卸载、更新（OpenClaw 自带的插件只能开关）；旧缓存里没有这个字段时按 manageable 算 */
  removable?: boolean;
  /** 市场是否允许安装 */
  installable: boolean;
  /** 目录条目装好后在已安装列表里的 id（和 id 不同时才有：OpenClaw 的包名） */
  installedId?: string | null;
  /** 已安装条目在目录里对应的 id（和 id 不同时才有：Pi 固定版本的 npm 包 `npm:x@1.2.3` → `npm:x`） */
  catalogId?: string | null;
  installPath?: string | null;
  updatedAt?: string | null;
  author?: string | null;
  downloads?: number | null;
  stars?: number | null;
  homepage?: string | null;
  repositoryUrl?: string | null;
  license?: string | null;
  tags?: string[];
}

export interface PluginMarketplace {
  name: string;
  source?: string | null;
  location?: string | null;
  removable: boolean;
}

export interface PluginActionOutcome {
  changed: boolean;
  message?: string | null;
  /** 安装后默认处于停用状态，需先在应用交互界面完成配置（如 Antigravity 的 `/plugin`） */
  needsConfiguration?: boolean;
}

export const PLUGIN_ACTION_CANCELLED = "PLUGIN_ACTION_CANCELLED";

export const pluginsApi = {
  /** 已安装的插件（便宜，每次操作后都会重读） */
  listInstalled: (app: PluginApp) =>
    invoke<PluginEntry[]>("list_installed_plugins", { app }),
  /** 所有市场里的插件（含已安装的；大，只在市场变动后重读） */
  listCatalog: (app: PluginApp) =>
    invoke<PluginEntry[]>("list_plugin_catalog", { app }),
  listMarketplaces: (app: PluginApp) =>
    invoke<PluginMarketplace[]>("list_plugin_marketplaces", { app }),
  install: (app: PluginApp, id: string) =>
    invoke<PluginActionOutcome>("install_plugin", { app, id }),
  cancelAction: (app: PluginApp, id: string) =>
    invoke<boolean>("cancel_plugin_action", { app, id }),
  uninstall: (app: PluginApp, id: string) =>
    invoke<PluginActionOutcome>("uninstall_plugin", { app, id }),
  setEnabled: (app: PluginApp, id: string, enabled: boolean) =>
    invoke<PluginActionOutcome>("set_plugin_enabled", { app, id, enabled }),
  update: (app: PluginApp, id: string) =>
    invoke<PluginActionOutcome>("update_plugin", { app, id }),
  addMarketplace: (app: PluginApp, source: string) =>
    invoke<PluginActionOutcome>("add_plugin_marketplace", { app, source }),
  removeMarketplace: (app: PluginApp, name: string) =>
    invoke<PluginActionOutcome>("remove_plugin_marketplace", { app, name }),
  refreshMarketplaces: (app: PluginApp) =>
    invoke<PluginActionOutcome>("refresh_plugin_marketplaces", { app }),
};
