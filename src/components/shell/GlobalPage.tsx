import { lazy } from "react";
import { useTranslation } from "react-i18next";
import { KeyRound } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { View } from "@/lib/navigation";
import { sharedFeatureAppOf } from "@/lib/navigation";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { RefreshAllQuotaButton } from "@/components/settings/auth/RefreshAllQuotaButton";
import { Badge } from "@/components/ui/badge";
import { HelpTip } from "@/components/ui/help-tip";

const AuthCenterPanel = lazy(() =>
  import("@/components/settings/AuthCenterPanel").then((m) => ({
    default: m.AuthCenterPanel,
  })),
);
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
const UnifiedMcpPanel = lazy(() => import("@/components/mcp/UnifiedMcpPanel"));
const UnifiedProviderLibraryPage = lazy(
  () => import("@/components/providers/library/UnifiedProviderLibraryPage"),
);
const PromptPanel = lazy(() => import("@/components/prompts/PromptPanel"));
const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);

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
    | "setMcpManagementBusy"
    | "setSkillsNavigationBusy"
    | "promptsApp"
    | "setPromptsApp"
    | "setPromptNavigationBusy"
  >;
}) {
  const { t } = useTranslation();
  const sharedFeatureApp = sharedFeatureAppOf(activeApp);
  const {
    usageAppFilter,
    openSettings,
    setMcpManagementBusy,
    setSkillsNavigationBusy,
    promptsApp,
    setPromptsApp,
    setPromptNavigationBusy,
  } = navigation;
  switch (currentView) {
    case "providerLibrary":
      return <UnifiedProviderLibraryPage />;
    case "usage":
      return (
        <UsagePage
          initialAppType={usageAppFilter}
          onOpenRoutingSettings={() => openSettings("routing")}
        />
      );
    case "auth":
      return (
        <>
          <AppPageHeader
            icon={<KeyRound className="h-5 w-5" strokeWidth={1.5} />}
            title={t("nav.auth")}
            titleExtra={
              <>
                <HelpTip title={t("authCenter.helpTitle")}>
                  {t("settings.authCenter.description")}
                </HelpTip>
                <Badge
                  variant="outline"
                  className="ms-1 h-5 px-1.5 text-badge font-medium"
                >
                  {t("settings.authCenter.beta", { defaultValue: "Beta" })}
                </Badge>
              </>
            }
            actions={<RefreshAllQuotaButton />}
          />
          <div
            id="main-content"
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
          >
            <div className="px-6 pb-10 pt-4">
              <AuthCenterPanel showIntro={false} />
            </div>
          </div>
        </>
      );
    case "mcp":
      return (
        <UnifiedMcpPanel
          libraryOnly
          onInteractionBlockedChange={setMcpManagementBusy}
        />
      );
    case "skills":
    case "skillsDiscovery":
      // 「已安装 / 发现」合成一页；旧的 skillsDiscovery 视图直接打开「发现」段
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
        <div id="main-content" className="flex min-h-0 flex-1 flex-col">
          <PromptPanel
            libraryOnly
            appId={promptsApp}
            apps={promptApps}
            onAppChange={setPromptsApp}
            onNavigationBlockedChange={setPromptNavigationBusy}
          />
        </div>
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
