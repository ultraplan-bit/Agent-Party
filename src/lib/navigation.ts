import type { AppId } from "@/lib/api";
import { appHas } from "@/config/appSpecs";

/**
 * 主窗口的导航模型（v7）：侧栏选一个应用或一个全局页；设置单独占一屏。
 *
 * - 应用页：按 APP_SPECS 能力在 Agent 页内聚合 供应商 / 配置方案 / MCP / Skills / 提示词 / 插件，
 *   以及 OpenClaw（工作区/配置）、Hermes（记忆）专属页。
 * - 全局页：共享资源库（MCP 库、Skills 库、提示词库）+ 会话、授权中心、用量统计、应用（安装与显示）。
 * - 设置：侧栏换成设置目录，6 个分组。
 */

export type AppPage =
  | "providers"
  | "profiles"
  | "agentMcp"
  | "agentSkills"
  | "agentPrompts"
  | "agentPlugins"
  | "workspace"
  | "openclawConfig"
  | "hermesMemory";

export type GlobalPage =
  | "usage"
  | "auth"
  | "mcp"
  | "skills"
  | "skillsDiscovery"
  | "prompts"
  | "sessions"
  | "apps";

export type View = AppPage | GlobalPage | "settings";

export type SettingsSection =
  | "general"
  | "appConfig"
  | "routing"
  | "network"
  | "data"
  | "about";

export const SETTINGS_SECTIONS: SettingsSection[] = [
  "general",
  "appConfig",
  "routing",
  "network",
  "data",
  "about",
];

const APP_PAGES: AppPage[] = [
  "providers",
  "profiles",
  "agentMcp",
  "agentSkills",
  "agentPrompts",
  "agentPlugins",
  "workspace",
  "openclawConfig",
  "hermesMemory",
];

const GLOBAL_PAGES: GlobalPage[] = [
  "usage",
  "auth",
  "mcp",
  "skills",
  "skillsDiscovery",
  "prompts",
  "sessions",
  "apps",
];

export const VIEW_STORAGE_KEY = "agent-party-last-view";
export const APP_STORAGE_KEY = "agent-party-last-app";

export function isAppPage(view: View): view is AppPage {
  return (APP_PAGES as string[]).includes(view);
}

export function parseView(value: string | null | undefined): View | null {
  if (!value) return null;
  if (value === "settings") return "settings";
  if ((APP_PAGES as string[]).includes(value)) return value as AppPage;
  if ((GLOBAL_PAGES as string[]).includes(value)) return value as GlobalPage;
  return null;
}

/** 应用专属页只对它所属的应用成立；换了应用就回到供应商页。 */
export function appPageBelongsTo(page: AppPage, app: AppId): boolean {
  switch (page) {
    case "providers":
      return true;
    case "profiles":
      return app === "claude" || app === "codex" || app === "claude-desktop";
    case "agentMcp":
      return appHas(app, "mcp");
    case "agentSkills":
      return appHas(app, "skills");
    case "agentPrompts":
      return appHas(app, "prompts");
    case "agentPlugins":
      return appHas(app, "plugins");
    case "workspace":
    case "openclawConfig":
      return app === "openclaw";
    case "hermesMemory":
      return app === "hermes";
  }
}

/** 按 APP_SPECS 能力返回指定 Agent 工作台应展示的全部页签。 */
export function agentPagesFor(app: AppId): AppPage[] {
  return APP_PAGES.filter((page) => appPageBelongsTo(page, app));
}

export function readStoredView(): View {
  try {
    return parseView(localStorage.getItem(VIEW_STORAGE_KEY)) ?? "providers";
  } catch {
    return "providers";
  }
}

export function storeView(view: View) {
  try {
    localStorage.setItem(VIEW_STORAGE_KEY, view);
  } catch {
    // 存不了就算了：下次启动回到供应商页
  }
}

/** 提示词、会话页在 Claude Desktop 上看的是 Claude Code 的内容（两者共用）。 */
export function sharedFeatureAppOf(app: AppId): AppId {
  return app === "claude-desktop" ? "claude" : app;
}
