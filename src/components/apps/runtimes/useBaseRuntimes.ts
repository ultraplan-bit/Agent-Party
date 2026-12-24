import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import {
  BASE_RUNTIME_ACTION_CANCELLED,
  baseRuntimesApi,
  type BaseRuntimeAction,
  type BaseRuntimeId,
  type BaseRuntimeStatus,
} from "@/lib/api/baseRuntimes";
import { extractErrorMessage } from "@/utils/errorUtils";
import { toast } from "@/lib/toast";
import {
  baseRuntimeState,
  ensureBaseRuntimeProgressListener,
  getBaseRuntimeState,
  isLatestBaseRuntimeRequest,
  mergeBaseRuntimes,
  nextBaseRuntimeRequestId,
  subscribeBaseRuntimeStore,
  updateBaseRuntimeState,
} from "./baseRuntimeStore";

export interface UseBaseRuntimesOptions {
  /** 某个基础环境完成安装 / 升级 / 卸载后的联动回调（如刷新 Agent 工具探测）。 */
  onRuntimeMutated?: (runtime: BaseRuntimeStatus) => void | Promise<void>;
}

export function useBaseRuntimes(options?: UseBaseRuntimesOptions) {
  const { t } = useTranslation();
  const state = useSyncExternalStore(
    subscribeBaseRuntimeStore,
    getBaseRuntimeState,
  );
  const onRuntimeMutated = options?.onRuntimeMutated;

  useEffect(ensureBaseRuntimeProgressListener, []);

  const fetchRuntimes = useCallback(async (localOnly: boolean) => {
    const requestId = nextBaseRuntimeRequestId();
    updateBaseRuntimeState({
      isLoading: true,
      isCheckingUpdates: !localOnly,
      loadError: null,
    });
    try {
      const results = await baseRuntimesApi.getBaseRuntimes(
        undefined,
        localOnly,
      );
      if (!isLatestBaseRuntimeRequest(requestId)) return results;
      updateBaseRuntimeState({
        runtimes: mergeBaseRuntimes(results, {
          preserveLatestIfMissing: localOnly,
        }),
        hasLoaded: true,
        checkedAt: Date.now(),
        isLoading: false,
        isCheckingUpdates: false,
        loadError: null,
      });
      return results;
    } catch (error) {
      if (!isLatestBaseRuntimeRequest(requestId)) return [];
      const message = extractErrorMessage(error) || String(error);
      updateBaseRuntimeState({
        hasLoaded: true,
        isLoading: false,
        isCheckingUpdates: false,
        loadError: message,
      });
      return [];
    }
  }, []);

  useEffect(() => {
    if (!baseRuntimeState.hasLoaded && !baseRuntimeState.isLoading) {
      void fetchRuntimes(true);
    }
  }, [fetchRuntimes]);

  const refreshLocal = useCallback(async () => {
    return await fetchRuntimes(true);
  }, [fetchRuntimes]);

  const checkForUpdates = useCallback(async () => {
    return await fetchRuntimes(false);
  }, [fetchRuntimes]);

  const clearError = useCallback((id: BaseRuntimeId) => {
    if (!(id in baseRuntimeState.runtimeErrors)) return;
    const next = { ...baseRuntimeState.runtimeErrors };
    delete next[id];
    updateBaseRuntimeState({ runtimeErrors: next });
  }, []);

  const cancelAction = useCallback(async (id: BaseRuntimeId) => {
    const busyAction = baseRuntimeState.busyRuntimes.get(id);
    if (!busyAction || busyAction === "uninstall") return;
    if (baseRuntimeState.cancellingRuntimes.has(id)) return;

    const nextCancelling = new Set(baseRuntimeState.cancellingRuntimes);
    nextCancelling.add(id);
    updateBaseRuntimeState({ cancellingRuntimes: nextCancelling });
    try {
      await baseRuntimesApi.cancelBaseRuntimeAction(id);
    } catch (error) {
      console.error(
        `[useBaseRuntimes] Failed to cancel action for ${id}`,
        error,
      );
    }
  }, []);

  const runAction = useCallback(
    async (id: BaseRuntimeId, action: BaseRuntimeAction) => {
      if (baseRuntimeState.busyRuntimes.has(id)) return null;

      const nextBusy = new Map(baseRuntimeState.busyRuntimes);
      nextBusy.set(id, action);
      const nextProgress = new Map(baseRuntimeState.runtimeProgress);
      nextProgress.set(id, {
        action,
        stage: "running",
        startedAt: Date.now(),
      });
      const nextErrors = { ...baseRuntimeState.runtimeErrors };
      delete nextErrors[id];
      updateBaseRuntimeState({
        busyRuntimes: nextBusy,
        runtimeProgress: nextProgress,
        runtimeErrors: nextErrors,
      });

      try {
        const updated = await baseRuntimesApi.runBaseRuntimeAction(id, action);
        // 安装或卸载 Node/Git 后，其他运行时的能力也可能变化（例如 pnpm 安装方式依赖 npm），顺带本地重扫一遍。
        let merged = mergeBaseRuntimes([updated], {
          preserveLatestIfMissing: action !== "uninstall",
        });
        if (id === "node") {
          try {
            const allLocal = await baseRuntimesApi.getBaseRuntimes(
              undefined,
              true,
            );
            merged = mergeBaseRuntimes(allLocal, {
              preserveLatestIfMissing: true,
            });
          } catch {
            // 保留单条更新即可
          }
        }
        updateBaseRuntimeState({
          runtimes: merged,
          checkedAt: Date.now(),
        });

        const successKey =
          action === "install"
            ? "appsPage.baseRuntimes.toastInstalled"
            : action === "upgrade"
              ? "appsPage.baseRuntimes.toastUpgraded"
              : "appsPage.baseRuntimes.toastUninstalled";
        toast.success(t(successKey, { name: updated.display_name }), {
          closeButton: true,
        });

        await onRuntimeMutated?.(updated);
        return updated;
      } catch (error) {
        const detail = extractErrorMessage(error) || String(error);
        if (detail === BASE_RUNTIME_ACTION_CANCELLED) {
          const displayName =
            baseRuntimeState.runtimes.find((r) => r.id === id)?.display_name ??
            id;
          toast.info(
            t("appsPage.baseRuntimes.toastCancelled", {
              name: displayName,
              defaultValue: `Cancelled ${displayName}`,
            }),
            { closeButton: true },
          );
          // 取消后重新做一次本地探测，反映本机真实状态。
          void baseRuntimesApi
            .getBaseRuntimes([id], true)
            .then((refreshed) => {
              if (refreshed.length > 0) {
                updateBaseRuntimeState({
                  runtimes: mergeBaseRuntimes(refreshed, {
                    preserveLatestIfMissing: true,
                  }),
                  checkedAt: Date.now(),
                });
              }
            })
            .catch(() => undefined);
          return null;
        }
        if (detail.includes("BASE_RUNTIME_ACTION_IN_PROGRESS")) {
          return null;
        }
        updateBaseRuntimeState({
          runtimeErrors: {
            ...baseRuntimeState.runtimeErrors,
            [id]: detail,
          },
        });
        const failKey =
          action === "install"
            ? "appsPage.baseRuntimes.toastInstallFailed"
            : action === "upgrade"
              ? "appsPage.baseRuntimes.toastUpgradeFailed"
              : "appsPage.baseRuntimes.toastUninstallFailed";
        const displayName =
          baseRuntimeState.runtimes.find((r) => r.id === id)?.display_name ??
          id;
        toast.error(t(failKey, { name: displayName }), {
          description: detail,
          closeButton: true,
        });
        return null;
      } finally {
        const cleanedBusy = new Map(baseRuntimeState.busyRuntimes);
        cleanedBusy.delete(id);
        const cleanedCancelling = new Set(baseRuntimeState.cancellingRuntimes);
        cleanedCancelling.delete(id);
        const cleanedProgress = new Map(baseRuntimeState.runtimeProgress);
        cleanedProgress.delete(id);
        updateBaseRuntimeState({
          busyRuntimes: cleanedBusy,
          cancellingRuntimes: cleanedCancelling,
          runtimeProgress: cleanedProgress,
        });
      }
    },
    [onRuntimeMutated, t],
  );

  const runInstallMissingCore = useCallback(async () => {
    const targets = baseRuntimeState.runtimes.filter(
      (item) =>
        item.tier === "core" &&
        (!item.installed || item.warning_code === "git_bash_missing") &&
        item.install.supported &&
        !baseRuntimeState.busyRuntimes.has(item.id),
    );
    for (const target of targets) {
      await runAction(target.id, "install");
    }
  }, [runAction]);

  const runtimeById = useMemo(
    () => new Map(state.runtimes.map((item) => [item.id, item])),
    [state.runtimes],
  );

  const coreRuntimes = useMemo(
    () => state.runtimes.filter((item) => item.tier === "core"),
    [state.runtimes],
  );

  const coreReadyCount = useMemo(
    () =>
      coreRuntimes.filter(
        (item) => item.installed && !item.broken && !item.warning_code,
      ).length,
    [coreRuntimes],
  );

  const hasCoreIssues = useMemo(
    () =>
      coreRuntimes.some(
        (item) => !item.installed || item.broken || Boolean(item.warning_code),
      ),
    [coreRuntimes],
  );

  const autoInstallableMissingCore = useMemo(
    () =>
      coreRuntimes.filter(
        (item) =>
          (!item.installed || item.warning_code === "git_bash_missing") &&
          item.install.supported,
      ),
    [coreRuntimes],
  );

  return {
    ...state,
    runtimeById,
    coreRuntimes,
    coreReadyCount,
    coreTotalCount: coreRuntimes.length,
    hasCoreIssues,
    autoInstallableMissingCore,
    isAnyBusy: state.busyRuntimes.size > 0,
    refreshLocal,
    checkForUpdates,
    runAction,
    cancelAction,
    runInstallMissingCore,
    clearError,
  };
}

export type BaseRuntimesController = ReturnType<typeof useBaseRuntimes>;
