import { useTranslation } from "react-i18next";
import type { AppIdWith } from "@/config/appSpecs";
import type { Provider } from "@/types";
import { CPA_MANAGED_ROUTE_ID } from "@/lib/api/cpa";
import {
  useCpaAgentRouteConfig,
  useCpaResidentStatus,
} from "@/lib/query/cpa";
import { useAppMode, useProxyStatusQuery } from "@/lib/query/proxy";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { MODE_TONE } from "@/components/providers/mode/ModeTabs";
import { cn } from "@/lib/utils";

/** The Agent's live connection stays visible independently of the selected tab. */
export function AgentConnectionStatus({
  app,
  providers,
  onOpenProviders,
}: {
  app: AppIdWith<"routeMode">;
  providers: Record<string, Provider>;
  onOpenProviders: () => void;
}) {
  const { t } = useTranslation();
  const { data: modeView } = useAppMode(app);
  const { data: proxyStatus } = useProxyStatusQuery();
  const { data: residentStatus } = useCpaResidentStatus(true);
  const active = modeView?.mode === "route" ? "route" : "direct";
  const isProxy = active !== "direct";
  const providerId = isProxy
    ? modeView?.routeProviderId
    : modeView?.directProviderId;
  const isCpaManaged = isProxy && providerId === CPA_MANAGED_ROUTE_ID;
  const { data: cpaRouteConfig } = useCpaAgentRouteConfig(app, isCpaManaged);
  const isRemoteCpa = residentStatus?.mode === "remote";
  const modeLabel = isProxy
    ? isRemoteCpa
      ? t("cpaGateway.tabRemote", { defaultValue: "远程 CPA" })
      : t("cpaGateway.tabLocal", { defaultValue: "CPA 网关" })
    : t("mode.names.direct");
  const providerName = isCpaManaged
    ? cpaRouteConfig?.model?.trim() ||
      (cpaRouteConfig?.channelPrefix
        ? `${cpaRouteConfig.channelPrefix}/`
        : t("cpaGateway.autoScheduleShort", { defaultValue: "自动调度" }))
    : (providerId && providers[providerId]?.name) || t("mode.noProvider");
  const serviceRunning =
    residentStatus?.running ?? proxyStatus?.running ?? false;
  const connected = isCpaManaged
    ? Boolean(serviceRunning && modeView?.attached)
    : Boolean(providerId && providers[providerId]) &&
      (!isProxy || Boolean(serviceRunning && modeView?.attached));
  const summary = `${modeLabel} · ${providerName}`;

  return (
    <HoverTip content={summary}>
      <Button
        type="button"
        variant="neutral"
        size="compact"
        aria-label={summary}
        onClick={onOpenProviders}
        className="ms-2 max-w-[280px] min-w-0 gap-1 font-normal"
      >
        <span
          aria-hidden="true"
          className={cn(
            "me-1 h-1.5 w-1.5 shrink-0 rounded-full",
            connected ? MODE_TONE[active].dot : "bg-fg-3",
          )}
        />
        <span className="shrink-0 text-fg-2">{modeLabel}</span>
        <span aria-hidden="true" className="text-fg-3">
          ·
        </span>
        <span className="min-w-0 truncate font-medium text-fg-1">
          {providerName}
        </span>
      </Button>
    </HoverTip>
  );
}
