import { useEffect, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { settingsApi } from "@/lib/api";
import type { ToolInstallationReport } from "@/lib/api/settings";
import type { AppId } from "@/lib/api/types";
import type { Settings } from "@/types";
import { DIRECTORY_APPS, sanitizeDir } from "@/config/directoryApps";
import { extractErrorMessage } from "@/utils/errorUtils";
import { isUpdateAvailable } from "@/lib/version";
import {
  ToolVersion,
  TOOL_NAMES,
  ToolName,
  ToolLifecycleAction,
  PendingUpgrade,
  TOOL_APP_IDS,
} from "./toolConfig";
// 工具版本探测代价高：每个工具一次 `--version` 子进程 + 一次 npm/github/pypi 网络请求。
// 「应用」页离开就卸载，每次回来都重挂，若都全量重查纯属浪费。用「模块级」缓存（生命周期 = JS 模块 = 应用会话，不随组件卸载销毁）
// 跨重挂存活：重挂时若缓存仍新鲜（距上次全量加载 < TTL）直接复用、跳过探测；超期或用户
// 手动「刷新」才强制重查。at = 最近一次「全量加载」完成时刻；单工具刷新（切 shell / 升级
// 后）只更新数据、不重置 at，避免一次局部刷新把整体 TTL 续命。
export const TOOL_VERSIONS_CACHE_TTL_MS = 10 * 60 * 1000; // 10 分钟
export const EMPTY_TOOL_VERSIONS: ToolVersion[] = [];
let toolVersionRequestSequence = 0;
export const latestToolVersionRequests = new Map<string, number>();
let installationRequestSequence = 0;
const latestInstallationRequests = new Map<string, number>();
export let toolEnvironmentSequence = 0;
export const toolEnvironmentRevisions = new Map<ToolName, number>();

/**
 * 安装 / 升级 / 卸载的进度（后端 `tool-lifecycle-progress` 事件）。所有写入在后端
 * 串行执行，前面有别的工具在跑时先是 queued；轮到它后 running，并带命令最新一行输出。
 */
export type ToolProgress =
  | { stage: "queued" }
  | { stage: "running"; startedAt: number; line?: string };

interface ToolLifecycleProgressEvent {
  tools: string[];
  stage: "queued" | "running" | "output";
  line?: string;
}

interface ToolManagementState {
  toolVersionsCache: { data: ToolVersion[]; at: number } | null;
  installedTools: Partial<Record<ToolName, boolean>>;
  installationStatusChecked: boolean;
  loadingTools: Record<string, boolean>;
  busyTools: ReadonlyMap<ToolName, ToolLifecycleAction>;
  toolProgress: ReadonlyMap<ToolName, ToolProgress>;
  pendingUpgrades: readonly PendingUpgrade[];
  batchAction: ToolLifecycleAction | null;
  /** 每个工具的安装分布（路径、来源、多处安装），页面打开时探测一次 */
  installReports: Partial<Record<ToolName, ToolInstallationReport>> | null;
  toolCheckErrors: Partial<Record<ToolName, string>>;
  installationCheckErrors: Partial<Record<ToolName, string>>;
  toolActionErrors: Partial<Record<ToolName, string>>;
}

// 安装/升级不会随设置页卸载而结束。将任务、确认队列与版本结果一起保留在会话中，
// 让新挂载的页面立即恢复进度，并收到原任务的完成结果。
export let toolManagementState: ToolManagementState = {
  toolVersionsCache: null,
  installedTools: {},
  installationStatusChecked: false,
  loadingTools: {},
  busyTools: new Map(),
  toolProgress: new Map(),
  pendingUpgrades: [],
  batchAction: null,
  installReports: null,
  toolCheckErrors: {},
  installationCheckErrors: {},
  toolActionErrors: {},
};
const toolManagementListeners = new Set<() => void>();
export const getToolManagementState = () => toolManagementState;
export function subscribeToolManagement(listener: () => void) {
  toolManagementListeners.add(listener);
  return () => {
    toolManagementListeners.delete(listener);
  };
}
export function updateToolManagementState(
  update: Partial<ToolManagementState>,
) {
  toolManagementState = { ...toolManagementState, ...update };
  toolManagementListeners.forEach((listener) => listener());
}

export function recordVersionCheck(
  tools: readonly ToolName[],
  requestId: number,
  results: ToolVersion[],
  error?: string,
) {
  const requested = tools.filter(
    (tool) => latestToolVersionRequests.get(tool) === requestId,
  );
  const current = results.filter((result) =>
    requested.includes(result.name as ToolName),
  );
  if (requested.length > 0) {
    const errors = { ...toolManagementState.toolCheckErrors };
    const installedTools = { ...toolManagementState.installedTools };
    for (const tool of requested) {
      const result = current.find((result) => result.name === tool);
      if (result) {
        if (result.error) errors[tool] = result.error;
        else delete errors[tool];
        if (result.version || result.installed_but_broken) {
          installedTools[tool] = true;
        } else if (!result.error) {
          installedTools[tool] = false;
        }
      } else errors[tool] = error || "No version check result was returned.";
    }
    updateToolManagementState({ toolCheckErrors: errors, installedTools });
  }
  return current;
}

export function beginInstallationCheck(tools: readonly ToolName[]) {
  const requestId = ++installationRequestSequence;
  tools.forEach((tool) => latestInstallationRequests.set(tool, requestId));
  return requestId;
}

export function recordInstallationCheck(
  tools: readonly ToolName[],
  requestId: number,
  results: ToolInstallationReport[],
  error?: string,
) {
  const requested = tools.filter(
    (tool) => latestInstallationRequests.get(tool) === requestId,
  );
  const current = results.filter((result) =>
    requested.includes(result.tool as ToolName),
  );
  if (requested.length > 0) {
    const errors = { ...toolManagementState.installationCheckErrors };
    const reports = { ...toolManagementState.installReports };
    for (const tool of requested) {
      const report = current.find((result) => result.tool === tool);
      if (report) {
        reports[tool] = report;
        delete errors[tool];
      } else
        errors[tool] = error || "No installation check result was returned.";
    }
    updateToolManagementState({
      installReports: reports,
      installationCheckErrors: errors,
    });
  }
  return current;
}

export function recordActionError(tool: ToolName, error?: string) {
  const errors = { ...toolManagementState.toolActionErrors };
  if (error) errors[tool] = error;
  else delete errors[tool];
  updateToolManagementState({ toolActionErrors: errors });
}

// 进度只记给仍在忙的工具：任务结束后迟到的输出不会让卡片重新出现进度。
function applyToolProgressEvent(event: ToolLifecycleProgressEvent) {
  const next = new Map(toolManagementState.toolProgress);
  let changed = false;
  for (const name of event.tools) {
    const tool = name as ToolName;
    if (!toolManagementState.busyTools.has(tool)) continue;
    const current = next.get(tool);
    if (event.stage === "queued") {
      next.set(tool, { stage: "queued" });
    } else if (event.stage === "running" || current?.stage !== "running") {
      next.set(tool, {
        stage: "running",
        startedAt: Date.now(),
        line: event.line,
      });
    } else if (event.line) {
      next.set(tool, { ...current, line: event.line });
    } else {
      continue;
    }
    changed = true;
  }
  if (changed) updateToolManagementState({ toolProgress: next });
}

// 与任务一样跟随应用会话：离开「应用」页时任务还在跑，监听也不能停。
let toolProgressListener: Promise<unknown> | null = null;
export function ensureToolProgressListener() {
  toolProgressListener ??= listen<ToolLifecycleProgressEvent>(
    "tool-lifecycle-progress",
    ({ payload }) => applyToolProgressEvent(payload),
  ).catch((error) => {
    toolProgressListener = null;
    console.error("[useToolManagement] Failed to listen for progress", error);
  });
}

// 把探测结果按 name 合并进已有列表：替换同名项、追加新项；空列表时直接采用新结果。
// 组件 state 与模块缓存共用同一套合并语义（单工具与全量探测都经此函数）。
export function mergeToolVersions(
  prev: ToolVersion[],
  updated: ToolVersion[],
): ToolVersion[] {
  if (prev.length === 0) return updated;
  const byName = new Map(updated.map((t) => [t.name, t]));
  const merged = prev.map((t) => byName.get(t.name) ?? t);
  const existing = new Set(prev.map((t) => t.name));
  for (const u of updated) {
    if (!existing.has(u.name)) merged.push(u);
  }
  return merged;
}

/**
 * 设置里打开了「启动时检查应用更新」时，启动后在后台查一次（结果进同一个模块缓存）。
 * 不弹任何提示，只让侧栏「应用」上出现圆点。
 */
export async function checkToolUpdatesInBackground(): Promise<void> {
  const cache = toolManagementState.toolVersionsCache;
  if (cache && Date.now() - cache.at < TOOL_VERSIONS_CACHE_TTL_MS) return;
  const requestId = ++toolVersionRequestSequence;
  const environmentRevision = toolEnvironmentSequence;
  TOOL_NAMES.forEach((name) => latestToolVersionRequests.set(name, requestId));
  try {
    const results = await settingsApi.getToolVersions([...TOOL_NAMES]);
    const current = recordVersionCheck(TOOL_NAMES, requestId, results);
    if (current.length === 0) return;
    const latest = toolManagementState.toolVersionsCache;
    updateToolManagementState({
      toolVersionsCache: {
        data: mergeToolVersions(latest?.data ?? [], current),
        at: environmentRevision === toolEnvironmentSequence ? Date.now() : 0,
      },
    });
  } catch (error) {
    recordVersionCheck(
      TOOL_NAMES,
      requestId,
      [],
      extractErrorMessage(error) || String(error),
    );
    console.error("[useToolManagement] Background update check failed", error);
  }
}

/** 已检查过的命令行应用里有没有可升级的（不触发检查，只读缓存）。 */
export function useToolUpdatesAvailable(): boolean {
  const { toolVersionsCache } = useSyncExternalStore(
    subscribeToolManagement,
    getToolManagementState,
  );
  return (
    toolVersionsCache?.data.some((tool) =>
      isUpdateAvailable(tool.version, tool.latest_version),
    ) ?? false
  );
}

let installedToolsCheck: Promise<void> | null = null;

async function checkLocalToolVersion(tool: ToolName, requestId: number) {
  try {
    const results = await settingsApi.getToolVersions([tool], undefined, true);
    return recordVersionCheck([tool], requestId, results);
  } catch (error) {
    recordVersionCheck(
      [tool],
      requestId,
      [],
      extractErrorMessage(error) || String(error),
    );
    return [];
  }
}

/** Saved directory overrides select the native/WSL environment for every probe. */
export async function refreshToolsForDirectoryChanges(
  previous: Settings | undefined,
  next: Settings,
): Promise<void> {
  const changedApps = DIRECTORY_APPS.filter(
    ({ field }) => sanitizeDir(previous?.[field]) !== sanitizeDir(next[field]),
  ).map(({ app }) => app as AppId);
  const tools = TOOL_NAMES.filter((tool) =>
    changedApps.includes(TOOL_APP_IDS[tool]),
  );
  if (tools.length === 0) return;

  const environmentRevision = ++toolEnvironmentSequence;
  const versionRequest = ++toolVersionRequestSequence;
  const installationRequest = beginInstallationCheck(tools);
  const installedTools = { ...toolManagementState.installedTools };
  const installReports = { ...toolManagementState.installReports };
  const toolCheckErrors = { ...toolManagementState.toolCheckErrors };
  const installationCheckErrors = {
    ...toolManagementState.installationCheckErrors,
  };
  const toolActionErrors = { ...toolManagementState.toolActionErrors };
  const loadingTools = { ...toolManagementState.loadingTools };
  const busyTools = new Map(toolManagementState.busyTools);
  const toolProgress = new Map(toolManagementState.toolProgress);
  // A pending confirmation belongs to the old environment. Running operations
  // keep their lock until they finish, but cannot publish results into the new one.
  const pendingUpgrades = toolManagementState.pendingUpgrades.flatMap(
    (pending) => {
      for (const tool of pending.toolNames) {
        if (tools.includes(tool)) {
          busyTools.delete(tool);
          toolProgress.delete(tool);
        }
      }
      const toolNames = pending.toolNames.filter(
        (tool) => !tools.includes(tool),
      );
      return toolNames.length > 0
        ? [
            {
              ...pending,
              toolNames,
              plans: pending.plans.filter((plan) =>
                toolNames.includes(plan.tool as ToolName),
              ),
            },
          ]
        : [];
    },
  );
  for (const tool of tools) {
    toolEnvironmentRevisions.set(tool, environmentRevision);
    latestToolVersionRequests.set(tool, versionRequest);
    delete installedTools[tool];
    delete installReports[tool];
    delete toolCheckErrors[tool];
    delete installationCheckErrors[tool];
    delete toolActionErrors[tool];
    loadingTools[tool] = true;
  }
  const cache = toolManagementState.toolVersionsCache;
  updateToolManagementState({
    installedTools,
    installReports,
    toolCheckErrors,
    installationCheckErrors,
    toolActionErrors,
    loadingTools,
    busyTools,
    toolProgress,
    pendingUpgrades,
    toolVersionsCache: cache
      ? {
          data: cache.data.filter(
            (entry) => !tools.includes(entry.name as ToolName),
          ),
          at: 0,
        }
      : null,
  });

  for (const tool of tools) {
    if (toolEnvironmentRevisions.get(tool) !== environmentRevision) continue;
    try {
      const current = await checkLocalToolVersion(tool, versionRequest);
      if (
        current.length > 0 &&
        latestToolVersionRequests.get(tool) === versionRequest
      ) {
        const latest = toolManagementState.toolVersionsCache;
        updateToolManagementState({
          toolVersionsCache: {
            data: mergeToolVersions(latest?.data ?? [], current),
            at: 0,
          },
        });
      }
      if (toolEnvironmentRevisions.get(tool) !== environmentRevision) continue;
      try {
        const reports = await settingsApi.listToolInstallations([tool]);
        recordInstallationCheck([tool], installationRequest, reports);
      } catch (error) {
        recordInstallationCheck(
          [tool],
          installationRequest,
          [],
          extractErrorMessage(error) || String(error),
        );
      }
    } finally {
      if (latestToolVersionRequests.get(tool) === versionRequest) {
        updateToolManagementState({
          loadingTools: { ...toolManagementState.loadingTools, [tool]: false },
        });
      }
    }
  }
}

/** Startup presence check shares lifecycle results, but never checks remote updates. */
async function checkInstalledTools() {
  if (toolManagementState.installationStatusChecked) return;
  installedToolsCheck ??= (async () => {
    // Probe one tool at a time; an Apps-page check already in progress takes precedence.
    for (const tool of TOOL_NAMES) {
      if (latestToolVersionRequests.has(tool)) continue;
      const requestId = ++toolVersionRequestSequence;
      latestToolVersionRequests.set(tool, requestId);
      await checkLocalToolVersion(tool, requestId);
    }
    updateToolManagementState({ installationStatusChecked: true });
  })();
  await installedToolsCheck;
}

export function useInstalledTools() {
  const { installedTools, installationStatusChecked, toolCheckErrors } =
    useSyncExternalStore(subscribeToolManagement, getToolManagementState);
  useEffect(() => {
    void checkInstalledTools();
  }, []);
  return {
    installedTools,
    isPending:
      !installationStatusChecked ||
      TOOL_NAMES.some(
        (tool) => installedTools[tool] === undefined && !toolCheckErrors[tool],
      ),
  };
}

export function nextToolVersionRequest() {
  return ++toolVersionRequestSequence;
}
