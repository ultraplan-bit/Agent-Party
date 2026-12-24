import { useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import { CPA_GATEWAY_PROVIDER_ID } from "@/lib/api/cpa";
import { useCpaResidentStatus } from "@/lib/query/cpa";
import type { Provider } from "@/types";
import type { StartupAttachFailure } from "@/types/proxy";
import type { ProviderWorkspace } from "@/hooks/useProviderWorkspace";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { appHas } from "@/config/appSpecs";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { ProviderList } from "@/components/providers/ProviderList";
import { SwitchModePanel } from "@/components/providers/mode/SwitchModePanel";
import { ModeTabs, type ConnectionMode } from "@/components/providers/mode/ModeTabs";
import { CpaGatewayRoutePanel } from "@/components/providers/mode/CpaGatewayRoutePanel";
import { ProviderToolbarActions } from "@/components/providers/ProviderToolbarActions";

export function ProviderWorkspaceList({
  activeApp,
  workspace,
  navigation,
  startupFailures,
  setStartupFailures,
}: {
  activeApp: AppId;
  workspace: ProviderWorkspace;
  navigation: Pick<
    AppNavigation,
    "openSettings" | "openPageFromNav" | "trayNeedsRoute" | "setTrayNeedsRoute"
  >;
  startupFailures: StartupAttachFailure[];
  setStartupFailures: Dispatch<SetStateAction<StartupAttachFailure[]>>;
}) {
  const { t } = useTranslation();
  const [additiveModeByApp, setAdditiveModeByApp] = useState<
    Partial<Record<AppId, ConnectionMode>>
  >({});
  const [additiveSearchSlot, setAdditiveSearchSlot] =
    useState<HTMLDivElement | null>(null);
  const {
    editProviderStore,
    currentModeView,
    setConfirmAction,
    handleDuplicateProvider,
    setUsageProvider,
    handleOpenWebsite,
    setTerminalProvider,
    openAddProvider,
    providerSearchOpen,
    setProviderSearchOpen,
    modeAppId,
    providers,
    currentProviderId,
    isLoading,
    providerScrollContainerRef,
    switchProvider,
    handleProviderModeViewChange,
    handleEnablePiProvider,
    handleAddNativeProvider,
    handleDisableOmo,
    handleDisableOmoSlim,
    setAsDefaultModel,
  } = workspace;
  const { openSettings, openPageFromNav, trayNeedsRoute, setTrayNeedsRoute } =
    navigation;
  const listCallbacks = {
    onEdit: (provider: Provider) =>
      editProviderStore.open(provider, currentModeView),
    onDelete: (provider: Provider) =>
      setConfirmAction({ provider, action: "delete" }),
    onDuplicate: handleDuplicateProvider,
    onConfigureUsage: setUsageProvider,
    onOpenWebsite: handleOpenWebsite,
    onOpenTerminal:
      activeApp === "claude" ||
      activeApp === "codex" ||
      activeApp === "agy" ||
      activeApp === "grokbuild" ||
      activeApp === "copilot"
        ? setTerminalProvider
        : undefined,
    onCreate: () => openAddProvider(currentModeView),
    onCreateWithPreset: (presetId: string) =>
      openAddProvider(currentModeView, presetId),
    searchOpen: providerSearchOpen,
    onSearchOpenChange: setProviderSearchOpen,
  };
  const toolbarActions = (
    <ProviderToolbarActions
      searchOpen={providerSearchOpen}
      hideSearchToggle={Object.keys(providers).length >= 4}
      onToggleSearch={() => setProviderSearchOpen((open) => !open)}
      onCreate={
        appHas(activeApp, "piFamily") ? undefined : listCallbacks.onCreate
      }
    />
  );
  const { data: residentStatus } = useCpaResidentStatus(!modeAppId);
  const proxyTabLabel =
    residentStatus?.mode === "remote"
      ? t("cpaGateway.tabRemote", { defaultValue: "远程 CPA" })
      : t("cpaGateway.tabLocal", { defaultValue: "CPA 网关" });

  if (modeAppId) {
    const startupFailure = startupFailures.find(
      (failure) => failure.appType === modeAppId,
    );
    return (
      <SwitchModePanel
        key={modeAppId}
        app={modeAppId}
        toolbarActions={toolbarActions}
        providers={providers}
        currentProviderId={currentProviderId}
        isLoading={isLoading}
        scrollRef={providerScrollContainerRef}
        onSwitch={switchProvider}
        onOpenRoutingSettings={() => openSettings("routing")}
        onAddCpaChannel={() => openAddProvider("route")}
        onManageCpaChannels={() => openPageFromNav("cpaChannels")}
        needsRouteRequest={
          trayNeedsRoute?.app === modeAppId ? trayNeedsRoute : undefined
        }
        onNeedsRouteHandled={() => setTrayNeedsRoute(null)}
        onViewChange={handleProviderModeViewChange}
        startupFailure={startupFailure}
        onDismissStartupFailure={() =>
          setStartupFailures((list) =>
            list.filter((failure) => failure.appType !== modeAppId),
          )
        }
        {...listCallbacks}
      />
    );
  }

  const additiveConnectionMode: ConnectionMode =
    additiveModeByApp[activeApp] ?? "direct";
  const isAdditiveGatewayView = additiveConnectionMode === "proxy";

  return (
    <>
      <ModeTabs
        active={additiveConnectionMode}
        proxyLabel={proxyTabLabel}
        supportsStack={false}
        supportsFailover={false}
        onSelect={(mode) =>
          setAdditiveModeByApp((prev) => ({ ...prev, [activeApp]: mode }))
        }
        searchSlotRef={isAdditiveGatewayView ? undefined : setAdditiveSearchSlot}
        actions={isAdditiveGatewayView ? undefined : toolbarActions}
      />
      <div
        ref={providerScrollContainerRef}
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable overflow-x-hidden pb-12 pt-3"
      >
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-4")}>
          {isAdditiveGatewayView ? (
            <CpaGatewayRoutePanel
              key={activeApp}
              app={activeApp}
              syncedProvider={providers[CPA_GATEWAY_PROVIDER_ID] ?? null}
              onOpenRoutingSettings={() => openSettings("routing")}
              onAddCpaChannel={() => openAddProvider("route")}
              onManageCpaChannels={() => openPageFromNav("cpaChannels")}
              onOpenTerminal={
                activeApp === "agy" || activeApp === "copilot"
                  ? setTerminalProvider
                  : undefined
              }
            />
          ) : (
            <ProviderList
              {...listCallbacks}
              providers={providers}
              currentProviderId={currentProviderId}
              appId={activeApp}
              isLoading={isLoading}
              searchSlot={additiveSearchSlot}
              onSwitch={(provider) =>
                void (appHas(activeApp, "piFamily")
                  ? handleEnablePiProvider(provider, activeApp)
                  : activeApp === "kimi" || activeApp === "copilot"
                    ? handleAddNativeProvider(provider, activeApp)
                    : switchProvider(provider))
              }
              onRemoveFromConfig={
                appHas(activeApp, "additive")
                  ? (provider) => setConfirmAction({ provider, action: "remove" })
                  : undefined
              }
              onDisableOmo={
                activeApp === "opencode" ? handleDisableOmo : undefined
              }
              onDisableOmoSlim={
                activeApp === "opencode" ? handleDisableOmoSlim : undefined
              }
              onSetAsDefault={
                activeApp === "openclaw" || activeApp === "opencode"
                  ? (provider, modelId) =>
                      void setAsDefaultModel(provider, modelId)
                  : activeApp === "hermes" || activeApp === "kimi"
                    ? (provider) => void switchProvider(provider)
                    : undefined
              }
            />
          )}
        </div>
      </div>
    </>
  );
}
