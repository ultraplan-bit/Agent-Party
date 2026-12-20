import type { Dispatch, SetStateAction } from "react";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import type { StartupAttachFailure } from "@/types/proxy";
import type { ProviderWorkspace } from "@/hooks/useProviderWorkspace";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { appHas } from "@/config/appSpecs";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { ProviderList } from "@/components/providers/ProviderList";
import { SwitchModePanel } from "@/components/providers/mode/SwitchModePanel";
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
    "openSettings" | "trayNeedsRoute" | "setTrayNeedsRoute"
  >;
  startupFailures: StartupAttachFailure[];
  setStartupFailures: Dispatch<SetStateAction<StartupAttachFailure[]>>;
}) {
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
  const { openSettings, trayNeedsRoute, setTrayNeedsRoute } = navigation;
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
      onToggleSearch={() => setProviderSearchOpen((open) => !open)}
      onCreate={listCallbacks.onCreate}
    />
  );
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

  return (
    <>
      <div
        className={cn(
          WORKSPACE_CONTAINER_CLASS,
          "flex min-h-12 shrink-0 items-center justify-end gap-2 pt-3",
        )}
      >
        {toolbarActions}
      </div>
      <div
        ref={providerScrollContainerRef}
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable overflow-x-hidden pb-12 pt-4"
      >
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-4")}>
          <ProviderList
            {...listCallbacks}
            providers={providers}
            currentProviderId={currentProviderId}
            appId={activeApp}
            isLoading={isLoading}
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
        </div>
      </div>
    </>
  );
}
