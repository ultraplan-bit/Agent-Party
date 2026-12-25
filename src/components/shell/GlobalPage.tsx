import { lazy } from "react";
import type { AppId } from "@/lib/api";
import {
  isGatewayHubPage,
  isResourceLibraryPage,
  sharedFeatureAppOf,
  type GlobalPage as GlobalPageId,
  type View,
} from "@/lib/navigation";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { GatewayHubPage } from "./GatewayHubPage";

const AppsPage = lazy(() =>
  import("@/components/apps/AppsPage").then((m) => ({ default: m.AppsPage })),
);
const UsagePage = lazy(() =>
  import("@/components/usage/UsagePage").then((m) => ({
    default: m.UsagePage,
  })),
);
const SessionManagerPage = lazy(() =>
  import("@/components/sessions/SessionManagerPage").then((m) => ({
    default: m.SessionManagerPage,
  })),
);
const UnifiedProviderLibraryPage = lazy(
  () => import("@/components/providers/library/UnifiedProviderLibraryPage"),
);
const UnifiedMcpPanel = lazy(() => import("@/components/mcp/UnifiedMcpPanel"));
const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
const PromptPanel = lazy(() => import("@/components/prompts/PromptPanel"));

export function GlobalPage({
  activeApp,
  currentView,
  promptApps,
  navigation,
}: {
  activeApp: AppId;
  currentView: View;
  promptApps: AppId[];
  navigation: Pick<
    AppNavigation,
    | "usageAppFilter"
    | "openSettings"
    | "openPageFromNav"
    | "selectApp"
    | "setMcpManagementBusy"
    | "setSkillsNavigationBusy"
    | "promptsApp"
    | "setPromptsApp"
    | "setPromptNavigationBusy"
  >;
}) {
  const sharedFeatureApp = sharedFeatureAppOf(activeApp);
  const {
    usageAppFilter,
    openSettings,
    openPageFromNav,
    selectApp,
    setMcpManagementBusy,
    setSkillsNavigationBusy,
    promptsApp,
    setPromptsApp,
    setPromptNavigationBusy,
  } = navigation;

  if (isResourceLibraryPage(currentView)) {
    switch (currentView) {
      case "providerLibrary":
        return <UnifiedProviderLibraryPage onOpenApp={selectApp} />;
      case "mcp":
        return (
          <UnifiedMcpPanel
            libraryOnly
            onInteractionBlockedChange={setMcpManagementBusy}
          />
        );
      case "skills":
      case "skillsDiscovery":
        return (
          <UnifiedSkillsPanel
            libraryOnly
            initialView={
              currentView === "skillsDiscovery" ? "discover" : "installed"
            }
            onNavigationBlockedChange={setSkillsNavigationBusy}
          />
        );
      case "prompts":
        return (
          <PromptPanel
            libraryOnly
            appId={promptsApp}
            apps={promptApps}
            onAppChange={setPromptsApp}
            onNavigationBlockedChange={setPromptNavigationBusy}
          />
        );
    }
  }

  if (isGatewayHubPage(currentView)) {
    return (
      <GatewayHubPage
        currentView={currentView as GlobalPageId}
        onSelectTab={(tab) => openPageFromNav(tab)}
        onOpenRoutingSettings={() => openSettings("routing")}
      />
    );
  }

  switch (currentView) {
    case "usage":
      return (
        <UsagePage
          initialAppType={usageAppFilter}
          onOpenRoutingSettings={() => openSettings("routing")}
        />
      );
    case "sessions":
      // 页头（含 ⋯ 菜单）由会话页自己画：菜单里的操作都在页面状态里
      return (
        <SessionManagerPage
          key={sharedFeatureApp}
          appId={sharedFeatureApp}
          fromApp={activeApp}
          onOpenTerminalSettings={() => openSettings("general")}
        />
      );
    case "apps":
      return <AppsPage />;
    default:
      return null;
  }
}
