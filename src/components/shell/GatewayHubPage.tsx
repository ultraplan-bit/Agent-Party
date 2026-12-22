import { lazy, Suspense } from "react";
import { KeyRound, Loader2, Settings2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { GlobalPage } from "@/lib/navigation";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { Button } from "@/components/ui/button";
import { PageSubHeader } from "@/components/ui/page-sub-header";
import { PageTabs } from "@/components/ui/page-tabs";

const CpaAuthCenterPage = lazy(() =>
  import("@/components/cpa-auth/CpaAuthCenterPage").then((m) => ({
    default: m.CpaAuthCenterPage,
  })),
);
const CpaPluginsPage = lazy(() =>
  import("@/components/cpa-plugins/CpaPluginsPage").then((m) => ({
    default: m.CpaPluginsPage,
  })),
);

type GatewayTab = "auth" | "cpaPlugins";

interface GatewayHubPageProps {
  currentView: GlobalPage;
  onSelectTab: (tab: GatewayTab) => void;
  onOpenRoutingSettings: () => void;
}

/**
 * 账号与网关聚合页：把官方订阅授权中心与网关扩展插件统一在一个清晰入口下，
 * 不再把低频的 CPA 插件单独平铺在主侧栏。
 */
export function GatewayHubPage({
  currentView,
  onSelectTab,
  onOpenRoutingSettings,
}: GatewayHubPageProps) {
  const { t } = useTranslation();
  const activeTab: GatewayTab =
    currentView === "cpaPlugins" ? "cpaPlugins" : "auth";

  return (
    <>
      <AppPageHeader
        icon={<KeyRound className="h-[18px] w-[18px]" strokeWidth={1.75} />}
        title={t("nav.gatewayHub")}
        subtitle={t("gatewayHub.subtitle")}
        actions={
          <Button
            type="button"
            variant="quiet"
            size="regular"
            onClick={onOpenRoutingSettings}
          >
            <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
            {t("mode.routeSettings")}
          </Button>
        }
      />
      <PageSubHeader>
        <PageTabs<GatewayTab>
          aria-label={t("nav.gatewayHub")}
          idPrefix="gateway-hub"
          controls="main-content"
          value={activeTab}
          onValueChange={onSelectTab}
          items={[
            { value: "auth", label: t("gatewayHub.tabs.accounts") },
            { value: "cpaPlugins", label: t("gatewayHub.tabs.plugins") },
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
          {activeTab === "cpaPlugins" ? (
            <CpaPluginsPage
              embedded
              onOpenAuth={() => onSelectTab("auth")}
              onOpenRoutingSettings={onOpenRoutingSettings}
            />
          ) : (
            <CpaAuthCenterPage
              embedded
              onOpenPlugins={() => onSelectTab("cpaPlugins")}
              onOpenRoutingSettings={onOpenRoutingSettings}
            />
          )}
        </Suspense>
      </div>
    </>
  );
}
