import { lazy, Suspense, useLayoutEffect, useRef, useState } from "react";
import { Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import { APP_IDS } from "@/config/appSpecs";
import {
  APP_STORAGE_KEY,
  isAppPage,
  isGatewayHubPage,
  isResourceLibraryPage,
  readStoredView,
  type View,
} from "@/lib/navigation";
import { useAppStartup } from "@/hooks/useAppStartup";
import { useAppEvents } from "@/hooks/useAppEvents";
import { useAppWindowControls } from "@/hooks/useAppWindowControls";
import { useAppNavigation } from "@/hooks/useAppNavigation";
import { useProviderWorkspace } from "@/hooks/useProviderWorkspace";
import { Sidebar } from "@/components/shell/Sidebar";
import { CommandPalette } from "@/components/shell/CommandPalette";
import { KeyboardShortcutsDialog } from "@/components/shell/KeyboardShortcutsDialog";
import {
  AgentPage,
  type OpenClawConfigTab,
} from "@/components/shell/AgentPage";
import { GlobalPage } from "@/components/shell/GlobalPage";
import { ProviderWorkspaceList } from "@/components/shell/ProviderWorkspaceList";
import { ProviderOverlays } from "@/components/shell/ProviderOverlays";
import { UnsavedLeaveBar } from "@/components/shell/UnsavedLeaveBar";
import { AppEnvironmentBanner } from "@/components/shell/AppEnvironmentBanner";
import { WindowControlsContext } from "@/components/shell/AppPageHeader";
import { WindowControls } from "@/components/shell/WindowControls";
import { AutoUpdatePrompt } from "@/components/AutoUpdatePrompt";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { FirstRunNoticeDialog } from "@/components/FirstRunNoticeDialog";
import { WhatsNewNotice } from "@/components/WhatsNewDialog";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { hermesApi } from "@/lib/api/hermes";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

const SettingsPage = lazy(() =>
  import("@/components/settings/SettingsPage").then((m) => ({
    default: m.SettingsPage,
  })),
);

function PageLoading() {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="flex flex-1 items-center justify-center gap-2 text-body text-fg-2"
    >
      <Loader2 className="h-4 w-4 animate-spin text-fg-3 motion-reduce:animate-none" />
      <span>{t("common.loading")}</span>
    </div>
  );
}

const getInitialApp = (): AppId => {
  const saved = localStorage.getItem(APP_STORAGE_KEY) as AppId | null;
  if (saved && APP_IDS.includes(saved)) {
    return saved;
  }
  return "claude";
};

function App() {
  const { t } = useTranslation();
  const [activeApp, setActiveApp] = useState<AppId>(getInitialApp);
  const [currentView, setCurrentView] = useState<View>(readStoredView);
  const startup = useAppStartup(activeApp);
  const workspace = useProviderWorkspace(activeApp, currentView);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const navigation = useAppNavigation({
    activeApp,
    setActiveApp,
    currentView,
    setCurrentView,
    sidebarVisibleApps: startup.sidebarVisibleApps,
    appOrder: startup.settingsData?.appOrder,
    firstVisibleApp: startup.firstVisibleApp,
    isSettingsPending: startup.isSettingsPending,
    isAvailabilityPending: startup.isAvailabilityPending,
    closeProviderPanels: workspace.closeProviderPanels,
    openAddProvider: workspace.openAddProvider,
    onToggleShortcuts: () => setShortcutsOpen((open) => !open),
  });
  useAppEvents();
  const appWindowControls = useAppWindowControls(startup.settingsData);
  const mainScrollRef = useRef<HTMLElement>(null);
  const { providerScrollContainerRef } = workspace;
  useLayoutEffect(() => {
    if (currentView !== "providers") return;

    for (const container of [
      mainScrollRef.current,
      providerScrollContainerRef.current,
    ]) {
      if (container) {
        container.scrollTop = 0;
        container.scrollLeft = 0;
      }
    }
  }, [activeApp, currentView]);

  const [openclawConfigTab, setOpenclawConfigTab] =
    useState<OpenClawConfigTab>("env");
  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

  const {
    settingsSection,
    setSettingsSection,
    exitSettings,
    selectApp,
    openPageFromNav,
    hasUnsavedEditor,
    pendingLeave,
    setPendingLeave,
  } = navigation;
  const renderContent = () => {
    if (currentView === "settings") {
      return (
        <SettingsPage
          section={settingsSection}
          onImportSuccess={workspace.handleImportSuccess}
          onOpenApps={() => setCurrentView("apps")}
          onOpenApp={selectApp}
        />
      );
    }
    if (isAppPage(currentView)) {
      if (!startup.sidebarVisibleApps[activeApp] && !hasUnsavedEditor)
        return <PageLoading />;
      return (
        <AgentPage
          activeApp={activeApp}
          currentView={currentView}
          setCurrentView={setCurrentView}
          visibleApps={startup.visibleApps}
          workspace={workspace}
          navigation={navigation}
          openclawConfigTab={openclawConfigTab}
          setOpenclawConfigTab={setOpenclawConfigTab}
          openHermesWebUI={openHermesWebUI}
        >
          <ProviderWorkspaceList
            activeApp={activeApp}
            workspace={workspace}
            navigation={navigation}
            startupFailures={startup.startupFailures}
            setStartupFailures={startup.setStartupFailures}
          />
        </AgentPage>
      );
    }
    return (
      <GlobalPage
        activeApp={activeApp}
        currentView={currentView}
        promptApps={startup.promptApps}
        navigation={navigation}
      />
    );
  };
  return (
    <WindowControlsContext.Provider
      value={appWindowControls ? <WindowControls /> : null}
    >
      <div className="flex h-screen overflow-hidden bg-app text-fg-1">
        <Sidebar
          activeApp={activeApp}
          view={currentView}
          visibleApps={startup.sidebarVisibleApps}
          settingsSection={settingsSection}
          onSelectApp={selectApp}
          onSelectAgentPage={(app, page) => {
            const navigate = () => {
              workspace.closeProviderPanels();
              setActiveApp(app);
              localStorage.setItem(APP_STORAGE_KEY, app);
              setCurrentView(page);
            };
            if (!navigation.confirmLeave(navigate)) navigate();
          }}
          onOpenUsageForApp={(appType) => {
            navigation.setUsageAppFilter(appType);
            navigation.openPage("usage");
          }}
          onSelectPage={openPageFromNav}
          onSelectSettingsSection={(section) => {
            setSettingsSection(section);
          }}
          onExitSettings={exitSettings}
          onOpenCommandPalette={() => setCommandPaletteOpen(true)}
          appsUpdateAvailable={startup.appsUpdateAvailable}
        />
        <main
          ref={mainScrollRef}
          id="content-area"
          className="relative isolate flex min-w-0 flex-1 flex-col overflow-hidden bg-app"
        >
          <div
            key={
              currentView === "settings"
                ? "settings"
                : isAppPage(currentView)
                  ? "app"
                  : isResourceLibraryPage(currentView)
                    ? currentView
                    : isGatewayHubPage(currentView)
                      ? "gatewayHub"
                      : currentView
            }
            className="macos-view-enter flex min-h-0 flex-1 flex-col"
          >
            <Suspense fallback={<PageLoading />}>{renderContent()}</Suspense>
          </div>
          <div className="pointer-events-none absolute inset-x-0 top-[52px] z-30 [&>*]:pointer-events-auto">
            <AppEnvironmentBanner
              activeApp={activeApp}
              availableAppIds={startup.availableAppIds}
            />
          </div>
          <AutoUpdatePrompt />
        </main>
      </div>

      <CommandPalette
        open={commandPaletteOpen}
        onOpenChange={setCommandPaletteOpen}
        activeApp={activeApp}
        providers={workspace.providers}
        currentProviderId={workspace.currentProviderId}
        onSwitchProvider={(provider) => {
          selectApp(activeApp);
          void workspace.switchProvider(provider);
        }}
        onEditProvider={(provider) => {
          selectApp(activeApp);
          workspace.editProviderStore.open(provider, workspace.currentModeView);
        }}
        onOpenProviderTerminal={
          activeApp === "claude" ||
          activeApp === "codex" ||
          activeApp === "agy" ||
          activeApp === "grokbuild" ||
          activeApp === "copilot"
            ? (provider) => {
                selectApp(activeApp);
                workspace.setTerminalProvider(provider);
              }
            : undefined
        }
        onCreateProvider={() => {
          selectApp(activeApp);
          workspace.openAddProvider(workspace.currentModeView);
        }}
        visibleApps={startup.sidebarVisibleApps}
        onSelectApp={selectApp}
        onSelectAgentPage={(page) => {
          const navigate = () => {
            workspace.closeProviderPanels();
            setCurrentView(page);
          };
          if (!navigation.confirmLeave(navigate)) navigate();
        }}
        onSelectPage={openPageFromNav}
        onOpenSettings={navigation.openSettings}
        onOpenShortcuts={() => setShortcutsOpen(true)}
      />

      <KeyboardShortcutsDialog
        open={shortcutsOpen}
        onOpenChange={setShortcutsOpen}
      />

      <ProviderOverlays activeApp={activeApp} workspace={workspace} />
      <UnsavedLeaveBar
        pendingLeave={pendingLeave}
        onCancel={() => setPendingLeave(null)}
        onProceed={() => {
          const proceed = pendingLeave;
          setPendingLeave(null);
          proceed?.();
        }}
      />

      <ConfirmDialog
        isOpen={launchDashboardOpen}
        title={t("hermes.webui.launchConfirmTitle")}
        message={t("hermes.webui.launchConfirmMessage")}
        confirmText={t("hermes.webui.launchConfirmAction")}
        variant="info"
        onConfirm={() => {
          setLaunchDashboardOpen(false);
          void (async () => {
            try {
              await hermesApi.launchDashboard();
              toast.success(t("hermes.webui.launching"));
            } catch (error) {
              toast.error(t("hermes.webui.launchFailed"), {
                description: extractErrorMessage(error) || undefined,
              });
            }
          })();
        }}
        onCancel={() => setLaunchDashboardOpen(false)}
      />

      <DeepLinkImportDialog />
      <FirstRunNoticeDialog
        onOpenApps={() => openPageFromNav("apps")}
        onOpenGatewayHub={() => openPageFromNav("auth")}
        onOpenProviderLibrary={() => openPageFromNav("providerLibrary")}
        onStartAddProvider={() => {
          selectApp(activeApp);
          workspace.openAddProvider(workspace.currentModeView);
        }}
      />
      <WhatsNewNotice />
    </WindowControlsContext.Provider>
  );
}

export default App;
