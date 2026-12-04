import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import type { Provider } from "@/types";
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import type { ProviderEditorSave } from "@/lib/api/providers";
import { useProvidersQuery } from "@/lib/query";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useProviderActions } from "@/hooks/useProviderActions";
import { useDuplicateProvider } from "@/hooks/useDuplicateProvider";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { openclawKeys, useOpenClawHealth } from "@/hooks/useOpenClaw";
import { hermesKeys } from "@/hooks/useHermes";
import {
  useDisableCurrentOmo,
  useDisableCurrentOmoSlim,
} from "@/lib/query/omo";
import { invalidatePiProviderCaches, usePiCurrentState } from "@/lib/query/pi";
import { useCreateEditProviderStore } from "@/components/providers/editProviderStore";
import { appHas, type AppIdWith } from "@/config/appSpecs";
import type { AppMode } from "@/types/proxy";
import { isAppPage, type View } from "@/lib/navigation";
import {
  extractErrorMessage,
  translateKimiProviderMutationError,
  translatePiProviderMutationError,
} from "@/utils/errorUtils";
import { toast } from "@/lib/toast";

/** State and operations shared by the provider list and its editors. */
export function useProviderWorkspace(activeApp: AppId, currentView: View) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [isAddOpen, setIsAddOpen] = useState(false);
  const [hasOpenedAdd, setHasOpenedAdd] = useState(false);
  useEffect(() => {
    if (isAddOpen) setHasOpenedAdd(true);
  }, [isAddOpen]);
  // 供应商搜索面板：页头按钮和 ⌘F 都能打开；换应用或离开供应商页就收起
  const [providerSearchOpen, setProviderSearchOpen] = useState(false);
  const [connectionStatusSlot, setConnectionStatusSlot] =
    useState<HTMLDivElement | null>(null);
  useEffect(() => {
    setProviderSearchOpen(false);
  }, [activeApp, currentView]);
  // 供应商页顶部正在看的那格（直连 / 路由 / 聚合），由 SwitchModePanel 报上来。打开新增、
  // 编辑时记下当时那格（新增记在 formModeView，编辑随供应商记进 editProviderStore），
  // 表单按它选布局：在聚合那格打开就是聚合的简化表单。
  const [providerModeView, setProviderModeView] = useState<{
    app: AppId;
    view: AppMode;
  } | null>(null);
  const [formModeView, setFormModeView] = useState<AppMode>();
  const [initialPresetId, setInitialPresetId] = useState<string | null>(null);
  const handleProviderModeViewChange = useCallback(
    (app: AppId, view: AppMode) => setProviderModeView({ app, view }),
    [],
  );
  const editProviderStore = useCreateEditProviderStore();
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [confirmAction, setConfirmAction] = useState<{
    provider: Provider;
    action: "remove" | "delete";
  } | null>(null);
  const [terminalProvider, setTerminalProvider] = useState<Provider | null>(
    null,
  );
  const effectiveUsageProvider = useLastValidValue(usageProvider);
  const providerScrollContainerRef = useRef<HTMLDivElement>(null);
  const { isRunning: isProxyRunning, takeoverStatus } = useProxyStatus();
  const modeAppId = appHas(activeApp, "routeMode") ? activeApp : null;
  // 换了应用、新面板还没报上来时为 undefined：表单按应用实际生效的模式
  const currentModeView =
    providerModeView?.app === activeApp ? providerModeView.view : undefined;
  const openAddProvider = (
    modeView: AppMode | undefined,
    presetId?: string | null,
  ) => {
    setFormModeView(modeView);
    setInitialPresetId(presetId ?? null);
    setIsAddOpen(true);
  };
  const currentAppUsesProxy = modeAppId !== null;
  const isCurrentAppTakeoverActive = modeAppId
    ? takeoverStatus?.[modeAppId] || false
    : false;

  const { data, isLoading, refetch } = useProvidersQuery(activeApp, {
    isProxyRunning: currentAppUsesProxy && isProxyRunning,
  });
  const { data: piCurrentState } = usePiCurrentState(activeApp === "pi");
  const providers = useMemo(() => data?.providers ?? {}, [data]);
  const currentProviderId = data?.currentProviderId ?? "";
  const isOpenClawView = activeApp === "openclaw" && isAppPage(currentView);
  const { data: openclawHealthWarnings = [] } =
    useOpenClawHealth(isOpenClawView);
  const {
    addProvider,
    updateProvider,
    switchProvider,
    deleteProvider,
    saveUsageScript,
    setAsDefaultModel,
  } = useProviderActions(
    activeApp,
    isProxyRunning && isCurrentAppTakeoverActive,
  );
  const handleEnablePiProvider = async (
    provider: Provider,
    app: AppIdWith<"piFamily">,
  ) => {
    try {
      await providersApi.switch(provider.id, app);
      await invalidatePiProviderCaches(queryClient, app);
      await providersApi.updateTrayMenu().catch((error) => {
        console.error(
          "Failed to update tray menu after enabling Pi provider",
          error,
        );
      });
      toast.success(
        t(`${app}.provider.enabled`, {
          defaultValue: "已在 Pi 中启用",
        }),
        { closeButton: true },
      );
    } catch (error) {
      const detail = extractErrorMessage(error);
      toast.error(
        t(`${app}.provider.enableFailed`, {
          defaultValue: "无法在 Pi 中启用此供应商",
        }),
        {
          description:
            translatePiProviderMutationError(detail, t) || detail || undefined,
          closeButton: true,
        },
      );
    }
  };

  // Kimi「添加」只写进 config.toml、不改默认模型；「切换」走 switchProvider。
  // Copilot CLI 的自带模型卡同理：「添加」只写进 providers.json，默认模型在 copilot 里用 /model 选
  const handleAddNativeProvider = async (
    provider: Provider,
    app: "kimi" | "copilot",
  ) => {
    try {
      await providersApi.addToLiveConfig(provider.id, app);
    } catch (error) {
      toast.error(
        t("notifications.addFailed", {
          error: extractErrorMessage(error) || t("common.unknown"),
        }),
        { closeButton: true },
      );
      return;
    } finally {
      await queryClient.invalidateQueries({ queryKey: ["providers", app] });
    }
    toast.success(
      t("notifications.addToConfigSuccess", { defaultValue: "已添加到配置" }),
      { closeButton: true },
    );
  };

  const disableOmoMutation = useDisableCurrentOmo();
  const handleDisableOmo = () => {
    disableOmoMutation.mutate(undefined, {
      onSuccess: () => {
        toast.success(t("omo.disabled", { defaultValue: "OMO 已停用" }));
      },
      onError: (error: Error) => {
        toast.error(
          t("omo.disableFailed", {
            defaultValue: "停用 OMO 失败: {{error}}",
            error: extractErrorMessage(error),
          }),
        );
      },
    });
  };

  const disableOmoSlimMutation = useDisableCurrentOmoSlim();
  const handleDisableOmoSlim = () => {
    disableOmoSlimMutation.mutate(undefined, {
      onSuccess: () => {
        toast.success(t("omo.disabled", { defaultValue: "OMO 已停用" }));
      },
      onError: (error: Error) => {
        toast.error(
          t("omo.disableFailed", {
            defaultValue: "停用 OMO 失败: {{error}}",
            error: extractErrorMessage(error),
          }),
        );
      },
    });
  };
  const handleOpenWebsite = async (url: string) => {
    try {
      await settingsApi.openExternal(url);
    } catch (error) {
      const detail =
        extractErrorMessage(error) ||
        t("notifications.openLinkFailed", {
          defaultValue: "链接打开失败",
        });
      toast.error(detail);
    }
  };

  const handleEditProvider = async ({
    provider,
    originalId,
    editorSave,
  }: {
    provider: Provider;
    originalId?: string;
    editorSave?: ProviderEditorSave;
  }) => {
    await updateProvider(provider, originalId, editorSave);
  };

  // 累加式应用的「已添加」和「默认」都现读客户端文件，移除前后重读一遍
  const refreshAdditiveLiveState = async (app: AppId) => {
    if (appHas(app, "piFamily")) {
      await invalidatePiProviderCaches(queryClient, app);
    } else if (app === "opencode") {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: ["opencodeLiveProviderIds"],
        }),
        queryClient.invalidateQueries({ queryKey: ["opencodeDefaultModel"] }),
      ]);
    } else if (app === "openclaw") {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: openclawKeys.liveProviderIds,
        }),
        queryClient.invalidateQueries({ queryKey: openclawKeys.defaultModel }),
        queryClient.invalidateQueries({ queryKey: openclawKeys.health }),
      ]);
    } else if (app === "hermes") {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: hermesKeys.liveProviderIds }),
        queryClient.invalidateQueries({ queryKey: hermesKeys.modelConfig }),
      ]);
    } else if (
      app === "mcode" ||
      app === "dsh" ||
      app === "kimi" ||
      app === "copilot" ||
      app === "workbuddy"
    ) {
      await queryClient.invalidateQueries({ queryKey: ["providers", app] });
    }
  };

  const handleConfirmAction = async () => {
    if (!confirmAction) return;
    const { provider, action } = confirmAction;

    if (action === "remove") {
      // Remove from live config only (for additive mode apps like OpenCode/OpenClaw)
      // Does NOT delete from database - provider remains in the list
      try {
        await providersApi.removeFromLiveConfig(provider.id, activeApp);
      } catch (error) {
        const detail = extractErrorMessage(error);
        const description =
          (appHas(activeApp, "piFamily")
            ? translatePiProviderMutationError(detail, t)
            : activeApp === "kimi"
              ? translateKimiProviderMutationError(detail, t)
              : "") || detail;
        // 默认模型可能在客户端里改过、页面还是旧的：失败了也重读，让「默认」和移除按钮跟上
        void refreshAdditiveLiveState(activeApp).catch(() => undefined);
        toast.error(t("notifications.removeFromConfigFailed"), {
          description: description || t("common.unknown"),
          closeButton: true,
        });
        return;
      }
      await refreshAdditiveLiveState(activeApp);
      toast.success(
        appHas(activeApp, "piFamily")
          ? t(`${activeApp}.provider.removed`, {
              defaultValue: "已从 Pi 移除",
            })
          : t("notifications.removeFromConfigSuccess", {
              defaultValue: "已从配置移除",
            }),
        { closeButton: true },
      );
    } else {
      try {
        await deleteProvider(provider.id);
      } catch {
        // useDeleteProviderMutation 的 onError 已经弹了错误 toast；确认框照样关掉
      }
    }
    setConfirmAction(null);
  };
  const confirmActionMessage = useMemo(() => {
    if (!confirmAction) return "";

    const message =
      confirmAction.action === "remove"
        ? t("confirm.removeProviderMessage", {
            name: confirmAction.provider.name,
          })
        : t("confirm.deleteProviderMessage", {
            name: confirmAction.provider.name,
          });
    const isPiGlobalDefault =
      activeApp === "pi" &&
      piCurrentState?.defaultProviderId === confirmAction.provider.id;

    return isPiGlobalDefault
      ? `${message}\n\n${t("confirm.piDefaultProviderWarning")}`
      : message;
  }, [activeApp, confirmAction, piCurrentState?.defaultProviderId, t]);

  const handleImportSuccess = async () => {
    try {
      await queryClient.invalidateQueries({
        queryKey: ["providers"],
        refetchType: "all",
      });
      await queryClient.refetchQueries({
        queryKey: ["providers"],
        type: "all",
      });
    } catch (error) {
      console.error("[App] Failed to refresh providers after import", error);
      await refetch();
    }
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to refresh tray menu", error);
    }
  };
  const closeProviderPanels = () => {
    setIsAddOpen(false);
    editProviderStore.close();
    setUsageProvider(null);
    setTerminalProvider(null);
  };

  const handleDuplicateProvider = useDuplicateProvider(
    activeApp,
    providers,
    addProvider,
  );
  return {
    providers,
    openclawHealthWarnings,
    currentProviderId,
    isLoading,
    modeAppId,
    currentModeView,
    providerScrollContainerRef,
    connectionStatusSlot,
    setConnectionStatusSlot,
    providerSearchOpen,
    setProviderSearchOpen,
    handleProviderModeViewChange,
    isAddOpen,
    setIsAddOpen,
    hasOpenedAdd,
    openAddProvider,
    formModeView,
    initialPresetId,
    setInitialPresetId,
    editProviderStore,
    usageProvider,
    setUsageProvider,
    effectiveUsageProvider,
    terminalProvider,
    setTerminalProvider,
    confirmAction,
    setConfirmAction,
    confirmActionMessage,
    handleConfirmAction,
    closeProviderPanels,
    isCurrentAppTakeoverActive,
    addProvider,
    handleEditProvider,
    switchProvider,
    saveUsageScript,
    setAsDefaultModel,
    handleDuplicateProvider,
    handleOpenWebsite,
    handleEnablePiProvider,
    handleAddNativeProvider,
    handleDisableOmo,
    handleDisableOmoSlim,
    handleImportSuccess,
  };
}

export type ProviderWorkspace = ReturnType<typeof useProviderWorkspace>;
