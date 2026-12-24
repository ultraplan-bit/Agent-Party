import { lazy, startTransition, Suspense, useState } from "react";
import { KeyRound, Loader2, Plus, Settings2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { GlobalPage } from "@/lib/navigation";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { Button } from "@/components/ui/button";
import { PageSubHeader } from "@/components/ui/page-sub-header";
import { PageTabs } from "@/components/ui/page-tabs";
import { useUnifiedProvidersQuery } from "@/lib/query/providerLibrary";

const CpaAuthCenterPage = lazy(() =>
  import("@/components/cpa-auth/CpaAuthCenterPage").then((m) => ({
    default: m.CpaAuthCenterPage,
  })),
);
const CpaApiKeyProvidersTab = lazy(() =>
  import("@/components/providers/library/CpaApiKeyProvidersTab").then((m) => ({
    default: m.CpaApiKeyProvidersTab,
  })),
);
const CpaPluginsPage = lazy(() =>
  import("@/components/cpa-plugins/CpaPluginsPage").then((m) => ({
    default: m.CpaPluginsPage,
  })),
);

type GatewayTab = "auth" | "cpaChannels" | "cpaPlugins";

interface GatewayHubPageProps {
  currentView: GlobalPage;
  onSelectTab: (tab: GatewayTab) => void;
  onOpenRoutingSettings: () => void;
}

/**
 * 账号与网关聚合页：把官方订阅授权中心、CPA 渠道与网关扩展插件统一在一个清晰入口下，
 * 让 CPA 渠道与官方账号平级，无需再深入资源库三级页签。
 */
export function GatewayHubPage({
  currentView,
  onSelectTab,
  onOpenRoutingSettings,
}: GatewayHubPageProps) {
  const { t } = useTranslation();
  const [cpaCreateSignal, setCpaCreateSignal] = useState(0);
  const activeTab: GatewayTab =
    currentView === "cpaPlugins"
      ? "cpaPlugins"
      : currentView === "cpaChannels"
        ? "cpaChannels"
        : "auth";
  const localProvidersQuery = useUnifiedProvidersQuery(
    activeTab === "cpaChannels",
  );

  return (
    <>
      <AppPageHeader
        icon={<KeyRound className="h-[18px] w-[18px]" strokeWidth={1.75} />}
        title={t("nav.gatewayHub")}
        subtitle={t("gatewayHub.subtitle")}
        actions={
          <div className="flex items-center gap-2">
            {activeTab === "cpaChannels" && (
              <Button
                type="button"
                variant="solid"
                size="regular"
                onClick={() => setCpaCreateSignal((n) => n + 1)}
              >
                <Plus className="h-4 w-4" strokeWidth={1.75} aria-hidden="true" />
                {t("providerLibrary.cpaTab.newChannel", {
                  defaultValue: "新建 CPA 渠道",
                })}
              </Button>
            )}
            <Button
              type="button"
              variant="quiet"
              size="regular"
              onClick={onOpenRoutingSettings}
            >
              <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("mode.routeSettings")}
            </Button>
          </div>
        }
      />
      <PageSubHeader>
        <PageTabs<GatewayTab>
          aria-label={t("nav.gatewayHub")}
          idPrefix="gateway-hub"
          controls="main-content"
          value={activeTab}
          onValueChange={(tab) => startTransition(() => onSelectTab(tab))}
          items={[
            { value: "auth", label: t("gatewayHub.tabs.accounts") },
            {
              value: "cpaChannels",
              label: t("gatewayHub.tabs.channels", {
                defaultValue: "CPA 渠道",
              }),
            },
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
          ) : activeTab === "cpaChannels" ? (
            <CpaApiKeyProvidersTab
              localProvidersById={localProvidersQuery.data ?? {}}
              createSignal={cpaCreateSignal}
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
