import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import {
  TOOL_ACTION_CANCELLED,
  type ToolInstallMethod,
  type ToolInstallationReport,
  type ToolUninstallPlan,
} from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import { isUpdateAvailable } from "@/lib/version";
import {
  ToolName,
  ToolLifecycleAction,
  hermesUninstallMayLeaveFiles,
  npmBinCollisionPath,
  PendingUpgrade,
  WslShellPreference,
  TOOL_DISPLAY_NAMES,
  toolDisplayName,
} from "./toolConfig";
import {
  toolEnvironmentRevisions,
  toolManagementState,
  updateToolManagementState,
  recordActionError,
} from "./toolStore";
import type { ToolInventory } from "./useToolInventory";
export function useToolLifecycle(
  {
    toolVersionByName,
    refreshToolVersions,
    diagnoseToolSilently,
    setToolDiagnostics,
    wslShellByTool,
  }: Pick<
    ToolInventory,
    | "toolVersionByName"
    | "refreshToolVersions"
    | "diagnoseToolSilently"
    | "setToolDiagnostics"
    | "wslShellByTool"
  >,
  pendingUpgrade: PendingUpgrade | null,
) {
  const { t } = useTranslation();
  // 每个工具独立锁定，覆盖预检、等待确认、执行与版本刷新。
  // 共享状态同步加锁，避免重复点击或重挂后的页面重复提交同一工具。
  const releaseTools = useCallback((toolNames: ToolName[]) => {
    if (toolNames.length === 0) return;
    const next = new Map(toolManagementState.busyTools);
    const cancelling = new Set(toolManagementState.cancellingTools);
    const progress = new Map(toolManagementState.toolProgress);
    toolNames.forEach((name) => {
      next.delete(name);
      cancelling.delete(name);
      progress.delete(name);
    });
    updateToolManagementState({
      busyTools: next,
      cancellingTools: cancelling,
      toolProgress: progress,
    });
  }, []);

  const handleCancelToolAction = useCallback(async (toolName: ToolName) => {
    const busyAction = toolManagementState.busyTools.get(toolName);
    if (!busyAction || busyAction === "uninstall") return;
    if (toolManagementState.cancellingTools.has(toolName)) return;

    const nextCancelling = new Set(toolManagementState.cancellingTools);
    nextCancelling.add(toolName);
    updateToolManagementState({ cancellingTools: nextCancelling });
    try {
      await settingsApi.cancelToolLifecycleAction(toolName);
    } catch (error) {
      console.error(
        `[useToolManagement] Failed to cancel tool action for ${toolName}`,
        error,
      );
    }
  }, []);

  // 已通过必要的确认后，各工具独立提交、刷新和解锁；安装写入由后端串行调度。
  const executeRun = useCallback(
    async (
      toolNames: ToolName[],
      action: ToolLifecycleAction,
      wslOverrides: Record<string, WslShellPreference>,
      uninstallPlan?: ToolUninstallPlan,
      targetOptions?: {
        targetVersion?: string | null;
        installMethod?: ToolInstallMethod | null;
      },
    ) => {
      const isBatch = toolNames.length > 1;
      const targetVersion = targetOptions?.targetVersion ?? null;
      const installMethod = targetOptions?.installMethod ?? null;
      const hasTargetOverride = Boolean(targetVersion || installMethod);

      // 每个工具独立调用后端，一个失败不会中断其它工具。
      // soft=true 表示"命令成功执行但结果仍需用户介入"（版本没变/无法运行/卸载待核实），
      // 与命令本身报错（soft=false）区别对待：前者不算硬失败，toast 降级为 warning。
      const failures: {
        toolName: ToolName;
        detail: string;
        soft: boolean;
        kind?: "notRunnable" | "versionUnchanged";
      }[] = [];
      let succeeded = 0;

      await Promise.all(
        toolNames.map(async (toolName) => {
          let actionError: string | undefined;
          const environmentRevision = toolEnvironmentRevisions.get(toolName);
          const sameEnvironment = () =>
            toolEnvironmentRevisions.get(toolName) === environmentRevision;
          try {
            if (toolManagementState.cancellingTools.has(toolName)) {
              toast.info(
                t("settings.toolActionCancelled", {
                  tool: TOOL_DISPLAY_NAMES[toolName],
                  defaultValue: `Cancelled ${TOOL_DISPLAY_NAMES[toolName]}`,
                }),
                { closeButton: true },
              );
              return;
            }
            const previousTool = toolVersionByName.get(toolName);
            const previousVersion = previousTool?.version ?? null;
            const previousLatestVersion = previousTool?.latest_version ?? null;

            if (action === "uninstall") {
              await settingsApi.runToolLifecycleAction(
                [toolName],
                action,
                wslOverrides,
                uninstallPlan,
              );
            } else if (hasTargetOverride) {
              await settingsApi.runToolLifecycleAction(
                [toolName],
                action,
                wslOverrides,
                undefined,
                {
                  ...(targetVersion ? { targetVersion } : {}),
                  ...(installMethod ? { installMethod } : {}),
                },
              );
            } else {
              await settingsApi.runToolLifecycleAction(
                [toolName],
                action,
                wslOverrides,
              );
            }
            if (!sameEnvironment()) return;
            if (action === "uninstall") {
              const nextReports = { ...toolManagementState.installReports };
              delete nextReports[toolName];
              updateToolManagementState({ installReports: nextReports });
              setToolDiagnostics((prev) => {
                const next = { ...prev };
                delete next[toolName];
                return next;
              });
            }
            // 静默执行真正结束后刷新该工具版本，卡片立即反映结果。
            const refreshed = await refreshToolVersions(
              [toolName],
              wslOverrides,
            );
            if (!sameEnvironment()) return;
            const tool = refreshed.find((t) => t.name === toolName);
            if (action === "uninstall") {
              const diagnosed = await diagnoseToolSilently(toolName);
              if (!sameEnvironment()) return;
              const warnings: string[] = [];
              if (!tool || !diagnosed) {
                warnings.push(t("settings.toolUninstallCheckFailed"));
              }
              if (
                uninstallPlan &&
                hermesUninstallMayLeaveFiles(uninstallPlan)
              ) {
                warnings.push(t("settings.toolUninstallHermesWindowsHint"));
              }
              if (tool?.version || tool?.installed_but_broken) {
                toast.info(t("settings.toolUninstallRemaining"), {
                  description: TOOL_DISPLAY_NAMES[toolName],
                  closeButton: true,
                });
              }
              if (warnings.length > 0) {
                failures.push({
                  toolName,
                  detail: warnings.join("\n"),
                  soft: true,
                });
                return;
              }
              succeeded += 1;
              return;
            }
            if (tool?.version) {
              const latestVersion =
                tool.latest_version ?? previousLatestVersion;
              const isExplicitPinnedVersion =
                Boolean(targetVersion) && targetVersion !== "latest";
              const versionUnchangedAfterUpdate =
                action === "update" &&
                Boolean(previousVersion) &&
                tool.version === previousVersion &&
                (isExplicitPinnedVersion
                  ? previousVersion !== targetVersion
                  : isUpdateAvailable(tool.version, latestVersion));

              if (versionUnchangedAfterUpdate) {
                // 有些上游 updater 会在未实际改动版本时仍返回 0。这里用刷新后的
                // 当前版本 + 目标版本再确认一次，避免给用户误报升级/切换成功。
                failures.push({
                  toolName,
                  detail: t("settings.toolActionVersionUnchanged", {
                    version: tool.version,
                    latest:
                      (isExplicitPinnedVersion
                        ? targetVersion
                        : latestVersion) ?? t("common.unknown"),
                  }),
                  soft: true,
                  kind: "versionUnchanged",
                });
                await diagnoseToolSilently(toolName);
              } else {
                // 安装/升级后都刷新路径、来源与冲突；目标工具复查完成后才解除忙碌状态。
                await diagnoseToolSilently(toolName);
                if (sameEnvironment()) succeeded += 1;
              }
            } else {
              // 命令退出码为 0、但刷新后仍探不到版本：多半是"装上了却跑不起来"
              // （如 openclaw 要求更高的 Node 版本）。refreshToolVersions 的 merge 已把
              // version 置空并写入后端 error，这里只需归类为软失败并展示原因。
              const detail =
                tool?.error?.trim() || t("settings.toolNotRunnable");
              failures.push({
                toolName,
                detail,
                soft: true,
                kind: "notRunnable",
              });
              // 装了却跑不起来同样可能源于多处安装，自动诊断帮用户定位。
              await diagnoseToolSilently(toolName);
            }
          } catch (error) {
            if (!sameEnvironment()) return;
            const detail = extractErrorMessage(error) || String(error);
            if (detail === TOOL_ACTION_CANCELLED) {
              toast.info(
                t("settings.toolActionCancelled", {
                  tool: TOOL_DISPLAY_NAMES[toolName],
                  defaultValue: `Cancelled ${TOOL_DISPLAY_NAMES[toolName]}`,
                }),
                { closeButton: true },
              );
              // 中断后刷新一次本地状态，确保半装或未改动状态准确反映在界面上。
              void refreshToolVersions([toolName], wslOverrides).then(() =>
                diagnoseToolSilently(toolName),
              );
              return;
            }
            if (detail === "TOOL_ACTION_IN_PROGRESS") {
              actionError = t("settings.toolActionInProgressDetail", {
                tool: TOOL_DISPLAY_NAMES[toolName],
              });
              toast.info(t("settings.toolActionInProgress"), {
                description: t("settings.toolActionInProgressDetail", {
                  tool: TOOL_DISPLAY_NAMES[toolName],
                }),
                closeButton: true,
              });
              return;
            }
            console.error(
              `[useToolManagement] Failed to run tool action for ${toolName}`,
              error,
            );
            const collisionPath = npmBinCollisionPath(detail);
            failures.push({
              toolName,
              detail: collisionPath
                ? t("settings.toolActionBinCollision", { path: collisionPath })
                : detail,
              soft: false,
            });
          } finally {
            if (sameEnvironment()) {
              recordActionError(
                toolName,
                failures.find((failure) => failure.toolName === toolName)
                  ?.detail ?? actionError,
              );
            } else {
              const failureIndex = failures.findIndex(
                (failure) => failure.toolName === toolName,
              );
              if (failureIndex >= 0) failures.splice(failureIndex, 1);
            }
            releaseTools([toolName]);
          }
        }),
      );

      const actionLabel =
        action === "install"
          ? t("settings.toolInstall")
          : action === "uninstall"
            ? t("settings.toolUninstall")
            : t("settings.toolUpdate");

      if (failures.length === 0) {
        if (succeeded > 0) {
          toast.success(
            t("settings.toolActionDone", {
              count: succeeded,
              action: actionLabel,
            }),
            { closeButton: true },
          );
        }
        return;
      }

      // 批量场景每个失败只摘取错误末行（最相关），单工具场景给出完整详情。
      const lastLine = (text: string) => {
        const lines = text.trim().split("\n").filter(Boolean);
        return lines[lines.length - 1] ?? text;
      };
      const failureDescription = isBatch
        ? failures
            .map(
              (f) => `${TOOL_DISPLAY_NAMES[f.toolName]}: ${lastLine(f.detail)}`,
            )
            .join("\n")
        : failures[0]?.detail;

      const hardFailures = failures.filter((f) => !f.soft);
      const allSoftVersionUnchanged =
        failures.length > 0 &&
        failures.every((f) => f.soft && f.kind === "versionUnchanged");

      if (succeeded === 0 && hardFailures.length === 0) {
        // 命令均成功执行、但结果需要用户介入（版本没变 / 无法运行 / 卸载待核实）
        // → 降级为 warning 并解释原因。
        toast.warning(
          action === "uninstall"
            ? t("settings.toolUninstallWarningTitle")
            : allSoftVersionUnchanged
              ? t("settings.toolActionVersionUnchangedTitle")
              : t("settings.toolActionInstalledNotRunnable"),
          {
            description: failureDescription || undefined,
            closeButton: true,
          },
        );
      } else if (succeeded === 0) {
        toast.error(
          t(
            action === "uninstall"
              ? "settings.toolUninstallFailed"
              : "settings.toolActionFailed",
          ),
          {
            description: failureDescription || undefined,
            closeButton: true,
          },
        );
      } else {
        // 部分成功：用 warning 汇总成败数量，详情列出失败的工具。
        toast.warning(
          t("settings.toolActionPartial", {
            succeeded,
            failed: failures.length,
            action: actionLabel,
          }),
          { description: failureDescription || undefined, closeButton: true },
        );
      }
    },
    [
      t,
      toolVersionByName,
      refreshToolVersions,
      diagnoseToolSilently,
      releaseTools,
    ],
  );

  // 单独升级与全部升级共用按工具加锁的入口，自动跳过已在处理的工具。
  const handleRunToolAction = useCallback(
    async (
      requestedTools: ToolName[],
      action: ToolLifecycleAction,
      options?: {
        fromBatchEntry?: boolean;
        uninstallPlan?: ToolUninstallPlan;
        targetVersion?: string | null;
        installMethod?: ToolInstallMethod | null;
      },
    ) => {
      const toolNames = requestedTools.filter(
        (name) => !toolManagementState.busyTools.has(name),
      );
      if (toolNames.length === 0) return;
      const targetOptions =
        options?.targetVersion || options?.installMethod
          ? {
              targetVersion: options.targetVersion ?? null,
              installMethod: options.installMethod ?? null,
            }
          : undefined;
      const environments = new Map(
        toolNames.map((tool) => [tool, toolEnvironmentRevisions.get(tool)]),
      );
      const inCurrentEnvironment = (tool: ToolName) =>
        environments.get(tool) === toolEnvironmentRevisions.get(tool);
      // 确认可能发生在重新挂载的页面，执行与结果刷新均使用提交时的参数快照。
      const wslOverrides = Object.fromEntries(
        Object.entries(wslShellByTool).map(([name, pref]) => [
          name,
          { ...pref },
        ]),
      );
      updateToolManagementState({
        busyTools: new Map([
          ...toolManagementState.busyTools,
          ...toolNames.map((name) => [name, action] as const),
        ]),
      });
      // 锁移交给 executeRun 或确认队列后，由其负责释放；入口只释放未移交的工具。
      let toolsToRelease = toolNames;
      // 全部升级即使只剩一个工具，也在预检和执行期间显示进度。
      const fromBatchEntry = options?.fromBatchEntry ?? false;
      if (fromBatchEntry) {
        updateToolManagementState({ batchAction: action });
      }
      try {
        if (action === "install" || action === "uninstall" || targetOptions) {
          toolsToRelease = [];
          await executeRun(
            toolNames,
            action,
            wslOverrides,
            options?.uninstallPlan,
            targetOptions,
          );
          return;
        }
        let reports: ToolInstallationReport[];
        try {
          reports = await settingsApi.probeToolInstallations(toolNames);
        } catch (error) {
          // 探测失败不应阻断升级：退回直接执行（等同旧行为）。
          console.error(
            "[useToolManagement] probeToolInstallations failed",
            error,
          );
          const currentTools = toolNames.filter(inCurrentEnvironment);
          toolsToRelease = toolNames.filter(
            (tool) => !inCurrentEnvironment(tool),
          );
          if (currentTools.length > 0)
            await executeRun(currentTools, action, wslOverrides);
          return;
        }
        reports = reports.filter((report) =>
          inCurrentEnvironment(report.tool as ToolName),
        );
        // 认不出安装渠道的原生安装（winget / Scoop / 手动下载的二进制等）不执行升级：
        // 退回 npm 只会另装一份 npm 版（#7650）。跳过并提示用原安装方式升级，其余照常。
        const unmanaged = reports.filter((r) => r.unmanaged);
        if (unmanaged.length > 0) {
          toast.warning(t("settings.toolUpgradeUnmanagedTitle"), {
            description: unmanaged
              .map((r) =>
                t("settings.toolUpgradeUnmanagedDetail", {
                  tool: toolDisplayName(r.tool),
                  path:
                    (r.installs.find((i) => i.is_path_default) ?? r.installs[0])
                      ?.path ?? "",
                }),
              )
              .join("\n"),
            closeButton: true,
          });
        }
        const runnableTools = toolNames.filter(
          (name) =>
            inCurrentEnvironment(name) &&
            !unmanaged.some((r) => r.tool === name),
        );
        if (runnableTools.length === 0) return;
        toolsToRelease = toolNames.filter(
          (name) => !runnableTools.includes(name),
        );
        const needConfirm = reports.filter(
          (r) => r.needs_confirmation && !r.unmanaged,
        );
        if (needConfirm.length === 0) {
          await executeRun(runnableTools, action, wslOverrides);
          return;
        }
        // 并发探测的确认按到达顺序排队，切页后也能继续确认或取消。
        updateToolManagementState({
          pendingUpgrades: [
            ...toolManagementState.pendingUpgrades,
            {
              toolNames: runnableTools,
              plans: needConfirm,
              fromBatchEntry,
              wslShellByTool: wslOverrides,
            },
          ],
        });
      } finally {
        if (fromBatchEntry) {
          updateToolManagementState({ batchAction: null });
        }
        releaseTools(toolsToRelease);
      }
    },
    [executeRun, releaseTools, t, wslShellByTool],
  );

  const handleConfirmUpgrade = useCallback(() => {
    if (
      !pendingUpgrade ||
      toolManagementState.pendingUpgrades[0] !== pendingUpgrade
    )
      return;
    updateToolManagementState({
      pendingUpgrades: toolManagementState.pendingUpgrades.slice(1),
    });
    const {
      toolNames,
      fromBatchEntry,
      wslShellByTool: wslOverrides,
    } = pendingUpgrade;
    if (fromBatchEntry) {
      updateToolManagementState({ batchAction: "update" });
    }
    void executeRun(toolNames, "update", wslOverrides).finally(() => {
      if (fromBatchEntry) {
        updateToolManagementState({ batchAction: null });
      }
    });
  }, [pendingUpgrade, executeRun]);

  const handleCancelUpgrade = useCallback(() => {
    if (
      !pendingUpgrade ||
      toolManagementState.pendingUpgrades[0] !== pendingUpgrade
    )
      return;
    updateToolManagementState({
      pendingUpgrades: toolManagementState.pendingUpgrades.slice(1),
    });
    releaseTools(pendingUpgrade.toolNames);
  }, [pendingUpgrade, releaseTools]);
  return {
    handleRunToolAction,
    handleCancelToolAction,
    handleConfirmUpgrade,
    handleCancelUpgrade,
  };
}
