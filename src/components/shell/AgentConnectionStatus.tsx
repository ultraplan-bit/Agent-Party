import { useTranslation } from "react-i18next";
import type { AppIdWith } from "@/config/appSpecs";
import type { Provider } from "@/types";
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
  const active = modeView?.mode === "route" ? "route" : "direct";
  const isProxy = active !== "direct";
  const providerId = isProxy
    ? modeView?.routeProviderId
    : modeView?.directProviderId;
  const providerName =
    (providerId && providers[providerId]?.name) || t("mode.noProvider");
  const connected =
    Boolean(providerId && providers[providerId]) &&
    (!isProxy || Boolean(proxyStatus?.running && modeView?.attached));
  const summary = `${t(`mode.status.${active}Lead`)} ${providerName}`;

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
        <span className="shrink-0 text-fg-2">
          {t(`mode.names.${isProxy ? "proxy" : "direct"}`)}
        </span>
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
