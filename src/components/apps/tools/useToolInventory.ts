import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import type { ToolInstallation } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import { copyText } from "@/lib/clipboard";
import { isUpdateAvailable } from "@/lib/version";
import {
  ToolVersion,
  TOOL_NAMES,
  ToolName,
  WslShellPreference,
  ONE_CLICK_INSTALL_COMMANDS,
} from "./toolConfig";
import {
  latestToolVersionRequests,
  toolEnvironmentSequence,
  toolManagementState,
  getToolManagementState,
  updateToolManagementState,
  recordVersionCheck,
  beginInstallationCheck,
  recordInstallationCheck,
  recordActionError,
  commitToolVersionsToCache,
  beginRemoteUpdateCheck,
  endRemoteUpdateCheck,
  nextToolVersionRequest,
} from "./toolStore";
export function useToolInventory(
  {
    toolVersionsCache,
    installReports,
    busyTools,
    loadingTools,
    isCheckingUpdates,
    toolCheckErrors,
  }: Pick<
    ReturnType<typeof getToolManagementState>,
    | "toolVersionsCache"
    | "installReports"
    | "busyTools"
    | "loadingTools"
    | "isCheckingUpdates"
    | "toolCheckErrors"
  >,
  toolVersions: ToolVersion[],
) {
  const { t } = useTranslation();
  // 所有工具都已有本地探测结果时直接展示缓存，初始不 loading；仅当仍有工具尚未完成首次本地探测时显示 loading。
  const [isLoadingTools, setIsLoadingTools] = useState(() =>
    TOOL_NAMES.some((name) => !toolVersionsCache?.localCheckedAt[name]),
  );

  const [wslShellByTool, setWslShellByTool] = useState<
    Record<string, WslShellPreference>
  >({});
  // 多处安装冲突诊断结果：按工具存储，有冲突的工具会在其卡片下方展示。
  // 来源两路：顶部「诊断安装冲突」按钮一次性扫全部，或升级后版本未变时自动补诊。
  const [toolDiagnostics, setToolDiagnostics] = useState<
    Partial<Record<ToolName, ToolInstallation[]>>
  >({});
  const currentToolDiagnostics = useMemo(
    () =>
      Object.fromEntries(
        Object.entries(toolDiagnostics).filter(
          ([tool, installs]) =>
            installReports?.[tool as ToolName]?.installs === installs,
        ),
      ) as Partial<Record<ToolName, ToolInstallation[]>>,
    [toolDiagnostics, installReports],
  );
  const [isDiagnosingAll, setIsDiagnosingAll] = useState(false);
  const toolVersionByName = useMemo(() => {
    return new Map(toolVersions.map((tool) => [tool.name, tool]));
  }, [toolVersions]);

  const updatableToolNames = useMemo(
    () =>
      TOOL_NAMES.filter((toolName) => {
        const tool = toolVersionByName.get(toolName);
        return (
          !busyTools.has(toolName) &&
          !loadingTools[toolName] &&
          !toolCheckErrors[toolName] &&
          !tool?.error &&
          !tool?.update_blocked_by_node &&
          isUpdateAvailable(tool?.version, tool?.latest_version)
        );
      }),
    [toolVersionByName, busyTools, loadingTools, toolCheckErrors],
  );

  const refreshToolVersions = useCallback(
    async (
      toolNames: ToolName[],
      wslOverrides?: Record<string, WslShellPreference>,
      options?: { skipRemote?: boolean },
    ): Promise<ToolVersion[]> => {
      if (toolNames.length === 0) return [];
      const skipRemote = options?.skipRemote ?? true;

      // 请求顺序跨组件挂载保留，旧页面的迟到响应不能覆盖后续刷新或升级结果。
      const requestId = nextToolVersionRequest();
      toolNames.forEach((name) =>
        latestToolVersionRequests.set(name, requestId),
      );

      // 单工具刷新使用统一后端入口（get_tool_versions）并带工具过滤。
      updateToolManagementState({
        loadingTools: {
          ...toolManagementState.loadingTools,
          ...Object.fromEntries(toolNames.map((name) => [name, true])),
        },
      });

      try {
        const updated = skipRemote
          ? await settingsApi.getToolVersions(toolNames, wslOverrides, true)
          : await settingsApi.getToolVersions(toolNames, wslOverrides);
        const current = recordVersionCheck(toolNames, requestId, updated);
        if (current.length === 0) return [];

        // 按单工具独立写入缓存与时间戳：切页中断不会丢掉已完成结果。
        commitToolVersionsToCache(current, skipRemote ? "local" : "remote");

        // 返回刷新结果，调用方可据此判断版本是否真的探到（避免读 state 撞 stale closure）。
        return current;
      } catch (error) {
        recordVersionCheck(
          toolNames,
          requestId,
          [],
          extractErrorMessage(error) || String(error),
        );
        console.error("[useToolManagement] Failed to refresh tools", error);
        return [];
      } finally {
        const next = { ...toolManagementState.loadingTools };
        for (const name of toolNames) {
          if (latestToolVersionRequests.get(name) === requestId) {
            next[name] = false;
          }
        }
        updateToolManagementState({ loadingTools: next });
      }
    },
    [],
  );

  // 进入「Agent 管理」默认只补齐尚未完成本地探测的工具（skipRemote=true），绝不自动联网检查远端更新。
  const loadLocalToolVersions = useCallback(async () => {
    const cache = toolManagementState.toolVersionsCache;
    const pendingTools = TOOL_NAMES.filter(
      (toolName) =>
        !toolManagementState.busyTools.has(toolName) &&
        !toolManagementState.loadingTools[toolName] &&
        !cache?.localCheckedAt[toolName],
    );
    if (pendingTools.length === 0) {
      setIsLoadingTools(false);
      return;
    }
    setIsLoadingTools(true);
    try {
      await Promise.all(
        pendingTools.map((toolName) =>
          refreshToolVersions([toolName], wslShellByTool, { skipRemote: true }),
        ),
      );
    } finally {
      setIsLoadingTools(false);
    }
  }, [wslShellByTool, refreshToolVersions]);

  // 仅当用户手动点击「检查更新」时请求远端最新版本，完成后更新全量检查时间戳。
  const loadAllToolVersions = useCallback(async () => {
    setIsLoadingTools(true);
    beginRemoteUpdateCheck();
    const environmentRevision = toolEnvironmentSequence;
    try {
      await Promise.all(
        TOOL_NAMES.filter(
          (toolName) => !toolManagementState.busyTools.has(toolName),
        ).map((toolName) =>
          refreshToolVersions([toolName], wslShellByTool, {
            skipRemote: false,
          }),
        ),
      );
    } finally {
      const latestCache = toolManagementState.toolVersionsCache;
      if (latestCache && environmentRevision === toolEnvironmentSequence) {
        commitToolVersionsToCache([], "remote", {
          completedRemoteAt: Date.now(),
        });
      }
      endRemoteUpdateCheck();
      setIsLoadingTools(false);
    }
  }, [wslShellByTool, refreshToolVersions]);

  const handleToolShellChange = async (toolName: ToolName, value: string) => {
    const wslShell = value === "auto" ? null : value;
    const nextPref: WslShellPreference = {
      ...(wslShellByTool[toolName] ?? {}),
      wslShell,
    };
    setWslShellByTool((prev) => ({ ...prev, [toolName]: nextPref }));
    await refreshToolVersions(
      [toolName],
      { [toolName]: nextPref },
      { skipRemote: true },
    );
  };

  const handleToolShellFlagChange = async (
    toolName: ToolName,
    value: string,
  ) => {
    const wslShellFlag = value === "auto" ? null : value;
    const nextPref: WslShellPreference = {
      ...(wslShellByTool[toolName] ?? {}),
      wslShellFlag,
    };
    setWslShellByTool((prev) => ({ ...prev, [toolName]: nextPref }));
    await refreshToolVersions(
      [toolName],
      { [toolName]: nextPref },
      { skipRemote: true },
    );
  };

  // 安装分布：路径、来源（npm / 原生 / Homebrew…）、有没有多处安装。只在本机探测，不联网。
  const loadInstallations = useCallback(
    async (options?: { force?: boolean }) => {
      if (!options?.force && toolManagementState.installReports) return;
      const requestId = beginInstallationCheck(TOOL_NAMES);
      try {
        const reports = await settingsApi.listToolInstallations([
          ...TOOL_NAMES,
        ]);
        recordInstallationCheck(TOOL_NAMES, requestId, reports);
      } catch (error) {
        recordInstallationCheck(
          TOOL_NAMES,
          requestId,
          [],
          extractErrorMessage(error) || String(error),
        );
        console.error(
          "[useToolManagement] probeToolInstallations failed",
          error,
        );
      }
    },
    [],
  );

  useEffect(() => {
    void loadLocalToolVersions();
    void loadInstallations();
    // Mount-only: 只补探尚未缓存的本地状态，不触发远端版本检查。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const checkForUpdates = useCallback(async () => {
    await Promise.all([
      loadAllToolVersions(),
      loadInstallations({ force: true }),
    ]);
  }, [loadAllToolVersions, loadInstallations]);

  const refreshLocalTools = useCallback(async () => {
    const idleTools = TOOL_NAMES.filter(
      (toolName) => !toolManagementState.busyTools.has(toolName),
    );
    await Promise.all([
      ...idleTools.map((toolName) =>
        refreshToolVersions([toolName], wslShellByTool, { skipRemote: true }),
      ),
      loadInstallations({ force: true }),
    ]);
  }, [wslShellByTool, refreshToolVersions, loadInstallations]);

  const handleCopyInstallCommands = useCallback(async () => {
    try {
      await copyText(ONE_CLICK_INSTALL_COMMANDS);
      toast.success(t("settings.installCommandsCopied"), { closeButton: true });
    } catch (error) {
      console.error(
        "[useToolManagement] Failed to copy install commands",
        error,
      );
      toast.error(t("settings.installCommandsCopyFailed"));
    }
  }, [t]);

  // 升级后自动补诊单个工具：静默后台执行。有冲突写入结果；无冲突则清掉该工具可能残留
  // 的过期冲突展示（外部卸载/修复后冲突可能已消失，不清会一直显示旧列表）。不弹 toast、
  // 不报错打扰——与用户主动点的全量诊断区别对待。
  const diagnoseToolSilently = useCallback(async (toolName: ToolName) => {
    const requestId = beginInstallationCheck([toolName]);
    try {
      const reports = await settingsApi.probeToolInstallations([toolName]);
      const [report] = recordInstallationCheck([toolName], requestId, reports);
      // 没拿到报告代表状态未知，不能把它当成「没有其他安装」。
      if (!report) return false;
      // 同一份报告也是行上的路径 / 来源 / 「另有 N 处安装」：装完、升级完就刷新，
      // 不用等手动「检查更新」
      setToolDiagnostics((prev) => {
        if (report.is_conflict) {
          return { ...prev, [toolName]: report.installs };
        }
        // 无冲突：清掉残留;无旧结果则返回同引用，避免无谓 re-render。
        if (!(toolName in prev)) return prev;
        const next = { ...prev };
        delete next[toolName];
        return next;
      });
      return true;
    } catch (error) {
      recordInstallationCheck(
        [toolName],
        requestId,
        [],
        extractErrorMessage(error) || String(error),
      );
      console.error(
        `[useToolManagement] Auto-diagnose failed for ${toolName}`,
        error,
      );
      return false;
    }
  }, []);

  const checkTool = useCallback(
    async (toolName: ToolName) => {
      if (toolManagementState.busyTools.has(toolName)) return;
      const [versions, installed] = await Promise.all([
        refreshToolVersions([toolName], wslShellByTool),
        diagnoseToolSilently(toolName),
      ]);
      const version = versions.find((tool) => tool.name === toolName);
      if (installed && version?.version && !version.installed_but_broken) {
        recordActionError(toolName);
      }
    },
    [refreshToolVersions, diagnoseToolSilently, wslShellByTool],
  );

  // 顶部按钮：一次性诊断全部 6 个工具，有冲突的写入各自卡片，
  // 全部无冲突时给一条 info toast。后端逐工具枚举所有安装并判定分歧。
  const handleDiagnoseAll = useCallback(async () => {
    setIsDiagnosingAll(true);
    const requestId = beginInstallationCheck(TOOL_NAMES);
    try {
      const reports = recordInstallationCheck(
        TOOL_NAMES,
        requestId,
        await settingsApi.probeToolInstallations([...TOOL_NAMES]),
      );
      const next: Partial<Record<ToolName, ToolInstallation[]>> = {};
      let conflicts = 0;
      for (const report of reports) {
        if (report.is_conflict) {
          next[report.tool as ToolName] = report.installs;
          conflicts += 1;
        }
      }
      setToolDiagnostics((previous) => {
        const merged = { ...previous };
        for (const report of reports) {
          const tool = report.tool as ToolName;
          if (next[tool]) merged[tool] = next[tool];
          else delete merged[tool];
        }
        return merged;
      });
      if (conflicts === 0) {
        toast.info(t("settings.toolDiagnoseNoConflict"), { closeButton: true });
      } else {
        // 冲突列表在对应行里展开（AppsPage 看 toolDiagnostics 自动展开），这里只说一句
        toast.warning(
          t("settings.toolDiagnoseConflicts", { count: conflicts }),
          {
            closeButton: true,
          },
        );
      }
    } catch (error) {
      recordInstallationCheck(
        TOOL_NAMES,
        requestId,
        [],
        extractErrorMessage(error) || String(error),
      );
      console.error("[useToolManagement] Diagnose all failed", error);
      toast.error(t("settings.toolDiagnoseFailed"), {
        description: extractErrorMessage(error) || undefined,
        closeButton: true,
      });
    } finally {
      setIsDiagnosingAll(false);
    }
  }, [t]);

  const loadToolAvailableVersions = useCallback(
    async (toolName: ToolName, options?: { force?: boolean }) => {
      if (
        !options?.force &&
        (toolManagementState.availableVersions[toolName] ||
          toolManagementState.loadingAvailableVersions[toolName])
      ) {
        return;
      }
      if (typeof settingsApi.listToolVersions !== "function") {
        return;
      }
      const nextErrors = { ...toolManagementState.availableVersionsErrors };
      delete nextErrors[toolName];
      updateToolManagementState({
        loadingAvailableVersions: {
          ...toolManagementState.loadingAvailableVersions,
          [toolName]: true,
        },
        availableVersionsErrors: nextErrors,
      });
      try {
        const list = await settingsApi.listToolVersions(toolName);
        updateToolManagementState({
          availableVersions: {
            ...toolManagementState.availableVersions,
            [toolName]: list,
          },
        });
      } catch (error) {
        console.error(
          `[useToolManagement] Failed to load available versions for ${toolName}`,
          error,
        );
        updateToolManagementState({
          availableVersionsErrors: {
            ...toolManagementState.availableVersionsErrors,
            [toolName]: extractErrorMessage(error) || String(error),
          },
        });
      } finally {
        updateToolManagementState({
          loadingAvailableVersions: {
            ...toolManagementState.loadingAvailableVersions,
            [toolName]: false,
          },
        });
      }
    },
    [],
  );

  return {
    isLoadingTools:
      isLoadingTools ||
      isCheckingUpdates ||
      TOOL_NAMES.some(
        (name) =>
          loadingTools[name] &&
          !busyTools.has(name) &&
          !toolVersionsCache?.localCheckedAt[name],
      ),
    wslShellByTool,
    setToolDiagnostics,
    currentToolDiagnostics,
    isDiagnosingAll,
    toolVersionByName,
    updatableToolNames,
    refreshToolVersions,
    loadToolAvailableVersions,
    handleToolShellChange,
    handleToolShellFlagChange,
    checkForUpdates,
    refreshLocalTools,
    handleCopyInstallCommands,
    diagnoseToolSilently,
    checkTool,
    handleDiagnoseAll,
  };
}
export type ToolInventory = ReturnType<typeof useToolInventory>;
