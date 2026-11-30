import {
  lazy,
  Suspense,
  type Dispatch,
  type SetStateAction,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ExternalLink, MoreHorizontal, Plus, Search } from "lucide-react";
import { settingsApi, type AppId } from "@/lib/api";
import type { Settings, VisibleApps } from "@/types";
import { KNOWN_APP_TYPES, type AppTypeFilter } from "@/types/usage";
import {
  appPageBelongsTo,
  sharedFeatureAppOf,
  type View,
} from "@/lib/navigation";
import { isMac } from "@/lib/platform";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { ProfilesPage } from "@/components/profiles/ProfilesPage";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import type { ProviderWorkspace } from "@/hooks/useProviderWorkspace";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { PageTabs } from "@/components/ui/page-tabs";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

const WorkspaceFilesPanel = lazy(
  () => import("@/components/workspace/WorkspaceFilesPanel"),
);
const EnvPanel = lazy(() => import("@/components/openclaw/EnvPanel"));
const ToolsPanel = lazy(() => import("@/components/openclaw/ToolsPanel"));
const AgentsDefaultsPanel = lazy(
  () => import("@/components/openclaw/AgentsDefaultsPanel"),
);
const HermesMemoryPanel = lazy(
  () => import("@/components/hermes/HermesMemoryPanel"),
);
const HermesMemorySaveButton = lazy(() =>
  import("@/components/hermes/HermesMemoryPanel").then((m) => ({
    default: m.HermesMemorySaveButton,
  })),
);

export type OpenClawConfigTab = "env" | "tools" | "agents";
interface AgentPageProps {
  activeApp: AppId;
  currentView: View;
  setCurrentView: Dispatch<SetStateAction<View>>;
  settingsData: Settings | undefined;
  visibleApps: VisibleApps;
  workspace: Pick<
    ProviderWorkspace,
    | "openclawHealthWarnings"
    | "modeAppId"
    | "setConnectionStatusSlot"
    | "providerSearchOpen"
    | "setProviderSearchOpen"
    | "openAddProvider"
    | "currentModeView"
    | "closeProviderPanels"
  >;
  navigation: Pick<
    AppNavigation,
    "openPage" | "openSettings" | "setUsageAppFilter" | "confirmLeave"
  >;
  openclawConfigTab: OpenClawConfigTab;
  setOpenclawConfigTab: Dispatch<SetStateAction<OpenClawConfigTab>>;
  openHermesWebUI: () => Promise<void>;
  children: ReactNode;
}

/** Agent header, local page tabs, and the selected Agent's content. */
export function AgentPage({
  activeApp,
  currentView,
  setCurrentView,
  settingsData,
  visibleApps,
  workspace,
  navigation,
  openclawConfigTab,
  setOpenclawConfigTab,
  openHermesWebUI,
  children,
}: AgentPageProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const {
    openclawHealthWarnings,
    modeAppId,
    setConnectionStatusSlot,
    providerSearchOpen,
    setProviderSearchOpen,
    openAddProvider,
    currentModeView,
    closeProviderPanels,
  } = workspace;
  const { openPage, openSettings, setUsageAppFilter, confirmLeave } =
    navigation;
  const isOpenClawView = activeApp === "openclaw";
  const handleHideActiveApp = async () => {
    try {
      const current = await settingsApi.get();
      await settingsApi.save({
        ...current,
        visibleApps: { ...visibleApps, [activeApp]: false },
      });
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
    } catch (error) {
      toast.error(
        t("settings.saveFailedGeneric", { defaultValue: "保存失败，请重试" }),
        { description: extractErrorMessage(error) || undefined },
      );
    }
  };

  // ─── 应用页 ─────────────────────────────────────────────────────────────

  // 应用页 ⋯ →「查看此应用的用量」：带上这个应用的筛选（Claude Desktop 的流量并在 Claude 里）
  const usageAppOf = (app: AppId): AppTypeFilter | null => {
    const type = sharedFeatureAppOf(app);
    return (KNOWN_APP_TYPES as ReadonlyArray<string>).includes(type)
      ? (type as AppTypeFilter)
      : null;
  };
  const activeUsageApp = usageAppOf(activeApp);

  const appMenu = (
    <DropdownMenu>
      <HoverTip content={t("common.more")}>
        <DropdownMenuTrigger asChild>
          <Button
            variant="quiet"
            size="icon-compact"
            className="h-8 w-8"
            aria-label={t("appPage.moreActions", {
              name: APP_DISPLAY_NAME[activeApp],
            })}
          >
            <MoreHorizontal className="h-4 w-4" />
          </Button>
        </DropdownMenuTrigger>
      </HoverTip>
      <DropdownMenuContent align="end" className="min-w-[180px]">
        <DropdownMenuItem onSelect={() => openPage("sessions")}>
          {t("appPage.viewSessions")}
        </DropdownMenuItem>
        {activeUsageApp && (
          <DropdownMenuItem
            onSelect={() => {
              setUsageAppFilter(activeUsageApp);
              openPage("usage");
            }}
          >
            {t("appPage.viewUsage")}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onSelect={() => openSettings("appConfig", activeApp)}>
          {t("appPage.configDirectory")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => openPage("apps")}>
          {t("appPage.installAndUpgrade")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => void handleHideActiveApp()}>
          {t("appPage.hideFromSidebar")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const appPageName =
    currentView === "workspace"
      ? t("appPage.workspace")
      : currentView === "openclawConfig"
        ? t("appPage.openclawConfig")
        : currentView === "hermesMemory"
          ? t("appPage.memory")
          : undefined;

  const renderAppPageHeader = () => (
    <AppPageHeader
      variant="app"
      icon={<AppGlyph app={activeApp} size={20} badgeClassName="bg-app" />}
      title={APP_DISPLAY_NAME[activeApp]}
      truncateTitle={currentView === "providers" && Boolean(modeAppId)}
      titleExtra={
        currentView === "providers" && modeAppId ? (
          <div
            ref={setConnectionStatusSlot}
            className="ms-2 flex min-w-0 max-w-[280px] items-center"
          />
        ) : undefined
      }
      subtitle={
        activeApp === "openclaw" ||
        activeApp === "hermes" ||
        (currentView === "providers" && modeAppId)
          ? undefined
          : appPageName
      }
      actions={
        <>
          {activeApp === "hermes" && (
            <Button
              variant="quiet"
              size="regular"
              onClick={() => void openHermesWebUI()}
            >
              {t("appPage.webUi")}
              <ExternalLink className="h-3.5 w-3.5" />
            </Button>
          )}
          {currentView === "providers" &&
            (settingsData?.showProviderSearch ?? true) && (
              <HoverTip
                content={t("provider.searchButtonTip", {
                  shortcut: isMac() ? "⌘F" : "Ctrl+F",
                })}
              >
                <Button
                  variant="quiet"
                  size="icon-compact"
                  className="h-8 w-8"
                  aria-label={t("provider.searchAriaLabel")}
                  aria-pressed={providerSearchOpen}
                  onClick={() => setProviderSearchOpen((open) => !open)}
                >
                  <Search className="h-4 w-4" />
                </Button>
              </HoverTip>
            )}
          {currentView === "providers" && (
            <Button
              variant="solid"
              size="regular"
              onClick={() => openAddProvider(currentModeView)}
            >
              <Plus className="h-4 w-4" />
              {t("provider.addProvider")}
            </Button>
          )}
          {currentView === "hermesMemory" && (
            <Suspense fallback={null}>
              <HermesMemorySaveButton />
            </Suspense>
          )}
          {appMenu}
        </>
      }
    />
  );

  // OpenClaw / Hermes 没有模式 tab，那一行放它们自己的页面导航。
  // 换整块内容的是页面导航，用下划线页签；分段控件只留给模式和页内筛选。
  const renderAppSegments = () => {
    if (appPageBelongsTo("profiles", activeApp)) {
      return (
        <div className="shrink-0 px-6 pt-2">
          <PageTabs<"providers" | "profiles">
            aria-label={APP_DISPLAY_NAME[activeApp]}
            idPrefix="agent-configuration"
            controls="main-content"
            value={currentView === "profiles" ? "profiles" : "providers"}
            onValueChange={(view) => {
              if (view === currentView) return;
              const navigate = () => {
                closeProviderPanels();
                setCurrentView(view);
              };
              if (!confirmLeave(navigate)) navigate();
            }}
            items={[
              { value: "providers", label: t("appPage.providers") },
              { value: "profiles", label: t("profiles.title") },
            ]}
          />
        </div>
      );
    }
    if (activeApp === "openclaw") {
      return (
        <div className="shrink-0 px-6 pt-2">
          <PageTabs
            aria-label={APP_DISPLAY_NAME.openclaw}
            idPrefix="openclaw-page"
            value={currentView}
            onValueChange={(view) => setCurrentView(view)}
            items={[
              { value: "providers", label: t("appPage.providers") },
              { value: "workspace", label: t("appPage.workspace") },
              { value: "openclawConfig", label: t("appPage.openclawConfig") },
            ]}
          />
        </div>
      );
    }
    if (activeApp === "hermes") {
      return (
        <div className="shrink-0 px-6 pt-2">
          <PageTabs
            aria-label={APP_DISPLAY_NAME.hermes}
            idPrefix="hermes-page"
            value={currentView}
            onValueChange={(view) => setCurrentView(view)}
            items={[
              { value: "providers", label: t("appPage.providers") },
              { value: "hermesMemory", label: t("appPage.memory") },
            ]}
          />
        </div>
      );
    }
    return null;
  };

  const body = (() => {
    switch (currentView) {
      case "profiles":
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-profiles"
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
          >
            <ProfilesPage activeApp={activeApp} />
          </div>
        );
      case "workspace":
        return <WorkspaceFilesPanel />;
      case "openclawConfig":
        return (
          <>
            {/* 二级页签：小一号、不画整行底线，挂在一级页签下面 */}
            <div className="shrink-0 px-6 pt-1">
              <PageTabs
                size="sm"
                aria-label={t("appPage.openclawConfig")}
                idPrefix="openclaw-config"
                controls="main-content"
                value={openclawConfigTab}
                onValueChange={setOpenclawConfigTab}
                items={[
                  { value: "env", label: t("openclaw.env.title") },
                  { value: "tools", label: t("openclaw.tools.title") },
                  { value: "agents", label: t("openclaw.agents.title") },
                ]}
              />
            </div>
            <div
              id="main-content"
              role="tabpanel"
              aria-labelledby={`openclaw-config-${openclawConfigTab}`}
              className="min-h-0 flex-1 overflow-y-auto scroll-stable"
            >
              {openclawConfigTab === "env" ? (
                <EnvPanel />
              ) : openclawConfigTab === "tools" ? (
                <ToolsPanel />
              ) : (
                <AgentsDefaultsPanel />
              )}
            </div>
          </>
        );
      case "hermesMemory":
        return (
          <div
            id="main-content"
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
          >
            <HermesMemoryPanel onOpenWebUI={openHermesWebUI} />
          </div>
        );
      default:
        return children;
    }
  })();

  return (
    <>
      {renderAppPageHeader()}
      {renderAppSegments()}
      {isOpenClawView && openclawHealthWarnings.length > 0 && (
        <OpenClawHealthBanner warnings={openclawHealthWarnings} />
      )}
      {body}
    </>
  );
}
