import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import type { ToolInstallation } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import { isUpdateAvailable } from "@/lib/version";
import {
  ToolVersion,
  TOOL_NAMES,
  ToolName,
  WslShellPreference,
  ONE_CLICK_INSTALL_COMMANDS,
} from "./toolConfig";
import {
  TOOL_VERSIONS_CACHE_TTL_MS,
  latestToolVersionRequests,
  toolEnvironmentSequence,
  toolManagementState,
  getToolManagementState,
  updateToolManagementState,
  recordVersionCheck,
  beginInstallationCheck,
  recordInstallationCheck,
  recordActionError,
  mergeToolVersions,
  nextToolVersionRequest,
} from "./toolStore";
export function useToolInventory(
  {
    toolVersionsCache,
    installReports,
    busyTools,
    loadingTools,
    toolCheckErrors,
  }: Pick<
    ReturnType<typeof getToolManagementState>,
    | "toolVersionsCache"
    | "installReports"
    | "busyTools"
    | "loadingTools"
    | "toolCheckErrors"
  >,
  toolVersions: ToolVersion[],
) {
  const { t } = useTranslation();
  // 有缓存（哪怕已超期）就先展示旧值、初始不 loading；超期时由挂载副作用触发后台
  // 重查（stale-while-revalidate）。无缓存（首次）才从 loading 起步。
  const [isLoadingTools, setIsLoadingTools] = useState(
    () => toolVersionsCache === null,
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
    ): Promise<ToolVersion[]> => {
      if (toolNames.length === 0) return [];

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
        const updated = await settingsApi.getToolVersions(
          toolNames,
          wslOverrides,
        );
        const current = recordVersionCheck(toolNames, requestId, updated);
        if (current.length === 0) return [];

        // 同步进模块缓存，供切 Tab 重挂时复用。时间戳沿用上次「全量加载」的（单工具
        // 刷新不算全量、不重置 TTL）；缓存为空时以 at=0 起步——0 是「尚未完成全量加载」
        // 的过期哨兵，确保探测中途切走/切回时，残缺缓存被判过期而触发重查，而非把半套
        // 数据当成完整结果复用。真实时间戳只由 loadAllToolVersions 的 finally 盖上。
        const cache = toolManagementState.toolVersionsCache;
        updateToolManagementState({
          toolVersionsCache: {
            data: mergeToolVersions(cache?.data ?? [], current),
            at: cache?.at ?? 0,
          },
        });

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

  const loadAllToolVersions = useCallback(
    async (options?: { force?: boolean }) => {
      const force = options?.force ?? false;
      const cache = toolManagementState.toolVersionsCache;
      // 命中新鲜缓存：切回「关于」Tab 触发的重挂直接复用上次结果，跳过 6 个 `--version`
      // 子进程 + 6 个 latest 版本网络请求。手动「刷新」传 force 绕过缓存强制重查。
      if (
        !force &&
        cache &&
        Date.now() - cache.at < TOOL_VERSIONS_CACHE_TTL_MS
      ) {
        setIsLoadingTools(false);
        return;
      }
      setIsLoadingTools(true);
      const environmentRevision = toolEnvironmentSequence;
      try {
        // 逐工具并发探测：每个工具一完成就合并进 toolVersions（并写模块缓存）、清掉自己
        // 的 loadingTools 标志，对应卡片随即独立刷新——而非等全部探测完才一次性显示（后端
        // 原本对 6 个工具串行 await，总耗时累加；并发后压成「最慢的那一个」）。refreshTool-
        // Versions 已内建按 name 合并 + per-tool loading + try/catch 兜底（单工具失败返回 []
        // 不拖累其余），故 Promise.all 永不 reject。Respect current shell/flag overrides.
        // 切页后即使缓存已过期，也跳过忙碌工具，由原任务在执行结束后刷新版本。
        await Promise.all(
          TOOL_NAMES.filter(
            (toolName) => !toolManagementState.busyTools.has(toolName),
          ).map((toolName) => refreshToolVersions([toolName], wslShellByTool)),
        );
      } finally {
        // 全量探测结束：把缓存时间戳刷新为现在，标记「刚完成一次全量加载」、重置 TTL。
        const latestCache = toolManagementState.toolVersionsCache;
        if (latestCache && environmentRevision === toolEnvironmentSequence) {
          updateToolManagementState({
            toolVersionsCache: { ...latestCache, at: Date.now() },
          });
        }
        setIsLoadingTools(false);
      }
    },
    [wslShellByTool, refreshToolVersions],
  );

  const handleToolShellChange = async (toolName: ToolName, value: string) => {
    const wslShell = value === "auto" ? null : value;
    const nextPref: WslShellPreference = {
      ...(wslShellByTool[toolName] ?? {}),
      wslShell,
    };
    setWslShellByTool((prev) => ({ ...prev, [toolName]: nextPref }));
    await refreshToolVersions([toolName], { [toolName]: nextPref });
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
    await refreshToolVersions([toolName], { [toolName]: nextPref });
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
    void loadAllToolVersions();
    void loadInstallations();
    // Mount-only: loadAllToolVersions is intentionally excluded to avoid
    // re-fetching all tools whenever wslShellByTool changes. Single-tool
    // refreshes are handled by refreshToolVersions in the shell/flag handlers.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const checkForUpdates = useCallback(async () => {
    await Promise.all([
      loadAllToolVersions({ force: true }),
      loadInstallations({ force: true }),
    ]);
  }, [loadAllToolVersions, loadInstallations]);

  const handleCopyInstallCommands = useCallback(async () => {
    try {
      await navigator.clipboard.writeText(ONE_CLICK_INSTALL_COMMANDS);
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

  return {
    isLoadingTools,
    wslShellByTool,
    setToolDiagnostics,
    currentToolDiagnostics,
    isDiagnosingAll,
    toolVersionByName,
    updatableToolNames,
    refreshToolVersions,
    handleToolShellChange,
    handleToolShellFlagChange,
    checkForUpdates,
    handleCopyInstallCommands,
    diagnoseToolSilently,
    checkTool,
    handleDiagnoseAll,
  };
}
export type ToolInventory = ReturnType<typeof useToolInventory>;
