import { lazy, startTransition, Suspense } from "react";
import { Layers, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { GlobalPage } from "@/lib/navigation";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { PageSubHeader } from "@/components/ui/page-sub-header";
import { PageTabs } from "@/components/ui/page-tabs";

const UnifiedProviderLibraryPage = lazy(
  () => import("@/components/providers/library/UnifiedProviderLibraryPage"),
);
const UnifiedMcpPanel = lazy(() => import("@/components/mcp/UnifiedMcpPanel"));
const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
const PromptPanel = lazy(() => import("@/components/prompts/PromptPanel"));

type ResourceTab = "providerLibrary" | "mcp" | "skills" | "prompts";

interface ResourceHubPageProps {
  currentView: GlobalPage;
  promptApps: AppId[];
  promptsApp: AppId;
  onPromptsAppChange: (app: AppId) => void;
  onSelectTab: (tab: ResourceTab) => void;
  onOpenApp: (app: AppId) => void;
  onMcpBusyChange: (busy: boolean) => void;
  onSkillsBusyChange: (busy: boolean) => void;
  onPromptBusyChange: (busy: boolean) => void;
}

/**
 * 统一资源库：将供应商、MCP、Skills 与提示词收拢到单一中心。
 * 核心理念：在此统一维护，按需按对应 Agent 原生格式编译分发。
 */
export function ResourceHubPage({
  currentView,
  promptApps,
  promptsApp,
  onPromptsAppChange,
  onSelectTab,
  onOpenApp,
  onMcpBusyChange,
  onSkillsBusyChange,
  onPromptBusyChange,
}: ResourceHubPageProps) {
  const { t } = useTranslation();
  const activeTab: ResourceTab =
    currentView === "mcp"
      ? "mcp"
      : currentView === "skills" || currentView === "skillsDiscovery"
        ? "skills"
        : currentView === "prompts"
          ? "prompts"
          : "providerLibrary";

  return (
    <>
      <AppPageHeader
        icon={<Layers className="h-[18px] w-[18px]" strokeWidth={1.75} />}
        title={t("nav.resourceHub")}
        subtitle={t("resourceHub.subtitle")}
      />
      <PageSubHeader>
        <PageTabs<ResourceTab>
          aria-label={t("nav.resourceHub")}
          idPrefix="resource-hub"
          controls="main-content"
          value={activeTab}
          onValueChange={(tab) => startTransition(() => onSelectTab(tab))}
          items={[
            {
              value: "providerLibrary",
              label: t("resourceHub.tabs.providers"),
            },
            { value: "mcp", label: "MCP" },
            { value: "skills", label: t("nav.skills") },
            { value: "prompts", label: t("nav.prompts") },
          ]}
        />
      </PageSubHeader>

      <div id="main-content" className="flex min-h-0 flex-1 flex-col">
        <Suspense
          fallback={
            <div
              role="status"
              className="flex flex-1 items-center justify-center gap-2 text-body text-fg-2"
            >
              <Loader2 className="h-4 w-4 animate-spin text-fg-3" />
              <span>{t("common.loading")}</span>
            </div>
          }
        >
          {activeTab === "providerLibrary" ? (
            <UnifiedProviderLibraryPage embedded onOpenApp={onOpenApp} />
          ) : activeTab === "mcp" ? (
            <UnifiedMcpPanel
              libraryOnly
              inHub
              onInteractionBlockedChange={onMcpBusyChange}
            />
          ) : activeTab === "skills" ? (
            <UnifiedSkillsPanel
              libraryOnly
              inHub
              initialView={
                currentView === "skillsDiscovery" ? "discover" : "installed"
              }
              onNavigationBlockedChange={onSkillsBusyChange}
            />
          ) : (
            <PromptPanel
              libraryOnly
              inHub
              appId={promptsApp}
              apps={promptApps}
              onAppChange={onPromptsAppChange}
              onNavigationBlockedChange={onPromptBusyChange}
            />
          )}
        </Suspense>
      </div>
    </>
  );
}
