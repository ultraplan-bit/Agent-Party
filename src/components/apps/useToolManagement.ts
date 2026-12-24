import { useEffect, useSyncExternalStore } from "react";
import {
  EMPTY_TOOL_VERSIONS,
  getToolManagementState,
  subscribeToolManagement,
  ensureToolProgressListener,
} from "./tools/toolStore";
import { useToolInventory } from "./tools/useToolInventory";
import { useToolLifecycle } from "./tools/useToolLifecycle";
export {
  type ToolVersion,
  TOOL_NAMES,
  type ToolName,
  type ToolLifecycleAction,
  hermesUninstallMayLeaveFiles,
  npmBinCollisionPath,
  type WslShellPreference,
  WSL_SHELL_OPTIONS,
  WSL_SHELL_FLAG_OPTIONS,
  ENV_BADGE_CONFIG,
  ONE_CLICK_INSTALL_COMMANDS,
  TOOL_DISPLAY_NAMES,
  toolDisplayName,
  TOOL_APP_IDS,
} from "./tools/toolConfig";
export {
  type ToolProgress,
  checkToolUpdatesInBackground,
  useToolUpdatesAvailable,
  refreshToolsForDirectoryChanges,
  useInstalledTools,
} from "./tools/toolStore";
export function useToolManagement() {
  const {
    toolVersionsCache,
    installedTools,
    busyTools,
    cancellingTools,
    toolProgress,
    pendingUpgrades,
    batchAction,
    installReports,
    availableVersions,
    loadingAvailableVersions,
    availableVersionsErrors,
    toolCheckErrors,
    installationCheckErrors,
    toolActionErrors,
    loadingTools,
    isCheckingUpdates,
  } = useSyncExternalStore(subscribeToolManagement, getToolManagementState);
  useEffect(ensureToolProgressListener, []);
  const toolVersions = toolVersionsCache?.data ?? EMPTY_TOOL_VERSIONS;
  const pendingUpgrade = pendingUpgrades[0] ?? null;
  const inventory = useToolInventory(
    {
      toolVersionsCache,
      installReports,
      busyTools,
      loadingTools,
      isCheckingUpdates,
      toolCheckErrors,
    },
    toolVersions,
  );
  const {
    isLoadingTools,
    wslShellByTool,
    currentToolDiagnostics,
    isDiagnosingAll,
    toolVersionByName,
    updatableToolNames,
    handleToolShellChange,
    handleToolShellFlagChange,
    checkForUpdates,
    refreshLocalTools,
    handleCopyInstallCommands,
    checkTool,
    handleDiagnoseAll,
    loadToolAvailableVersions,
  } = inventory;
  const {
    handleRunToolAction,
    handleCancelToolAction,
    handleConfirmUpgrade,
    handleCancelUpgrade,
  } = useToolLifecycle(inventory, pendingUpgrade);
  // 全量刷新和诊断仍等待升级结束；各工具的操作只受自身忙碌状态影响。
  const isAnyBusy = busyTools.size > 0;
  // 最近一次全量检查完成的时刻；0 表示还没完整查过一次
  const lastCheckedAt =
    toolVersionsCache && toolVersionsCache.at > 0 ? toolVersionsCache.at : null;

  return {
    toolVersionByName,
    installedTools,
    installReports,
    availableVersions,
    loadingAvailableVersions,
    availableVersionsErrors,
    toolCheckErrors,
    installationCheckErrors,
    toolActionErrors,
    isLoadingTools,
    loadingTools,
    busyTools,
    cancellingTools,
    toolProgress,
    batchAction,
    pendingUpgrade,
    updatableToolNames,
    toolDiagnostics: currentToolDiagnostics,
    isDiagnosingAll,
    isAnyBusy,
    lastCheckedAt,
    wslShellByTool,
    checkForUpdates,
    refreshLocalTools,
    checkTool,
    loadToolAvailableVersions,
    handleToolShellChange,
    handleToolShellFlagChange,
    handleDiagnoseAll,
    handleRunToolAction,
    handleCancelToolAction,
    handleConfirmUpgrade,
    handleCancelUpgrade,
    handleCopyInstallCommands,
  };
}
