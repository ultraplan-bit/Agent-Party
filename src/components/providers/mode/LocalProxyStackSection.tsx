import { Layers, Settings2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import type { ProxyStack } from "@/types/proxy";
import type { AppIdWith } from "@/config/appSpecs";
import { isOfficialAccount } from "@/utils/providerCapabilities";
import { blockedFromRouting } from "@/components/providers/presentation";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DisabledReason } from "@/components/ui/help-tip";
import { Notice } from "@/components/ui/notice";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

interface LocalProxyStackSectionProps {
  app: AppIdWith<"routeMode">;
  providers: Provider[];
  routeId: string | null;
  stack: ProxyStack | undefined;
  stackActive: boolean;
  failoverOn: boolean;
  busy: boolean;
  onToggleStack: (enabled: boolean) => void;
  onToggleMember: (provider: Provider, enabled: boolean) => void;
  onOpenStackSettings?: () => void;
  onAdoptCatalog?: () => void;
  adoptCatalogPending?: boolean;
}

/**
 * Capability area inside Local Proxy: multi-provider model aggregation.
 * Only rendered for Agents with `APP_SPECS[app].stack === true`.
 */
export function LocalProxyStackSection({
  app,
  providers,
  routeId,
  stack,
  stackActive,
  failoverOn,
  busy,
  onToggleStack,
  onToggleMember,
  onOpenStackSettings,
  onAdoptCatalog,
  adoptCatalogPending = false,
}: LocalProxyStackSectionProps) {
  const { t } = useTranslation();

  const memberModelCounts = new Map<string, number>();
  for (const member of stack?.members ?? []) {
    memberModelCounts.set(member.providerId, member.modelIds.length);
  }

  const defaultProvider = providers.find((p) => p.id === routeId);
  const otherProviders = providers.filter((p) => p.id !== routeId);
  const activeExtraMembers = (stack?.members ?? []).filter(
    (member) => member.providerId !== routeId,
  );
  const activeExtraModels = activeExtraMembers.reduce(
    (sum, member) => sum + member.modelIds.length,
    0,
  );

  return (
    <section
      aria-label={t("mode.localProxy.stackTitle")}
      className="mt-6 rounded-panel border border-border bg-surface"
    >
      <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5">
        <div className="min-w-0 flex-1 space-y-0.5">
          <div className="flex flex-wrap items-center gap-2">
            <Layers
              className={cn(
                "h-4 w-4 shrink-0",
                stackActive ? "text-stack-text" : "text-fg-2",
              )}
              strokeWidth={1.75}
              aria-hidden="true"
            />
            <h2 className="m-0 text-body font-semibold text-fg-1">
              {t("mode.localProxy.stackTitle")}
            </h2>
            {stackActive && (
              <Badge
                variant="outline"
                className="border-stack/30 bg-stack-soft text-stack-text"
              >
                {t("mode.localProxy.stackActiveBadge", {
                  count: activeExtraMembers.length,
                  models: activeExtraModels,
                })}
              </Badge>
            )}
          </div>
          <p className="m-0 text-caption text-fg-2">
            {t(
              app === "claude-desktop"
                ? "mode.localProxy.stackDescDesktop"
                : "mode.localProxy.stackDesc",
            )}
          </p>
          {failoverOn && !stackActive && (
            <p className="m-0 text-caption text-fg-3">
              {t("mode.localProxy.stackPausesFailover")}
            </p>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {app === "codex" && onOpenStackSettings && (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={onOpenStackSettings}
              aria-label={t("mode.stackSettings.title")}
            >
              <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("mode.stackSettings.title")}
            </Button>
          )}
          <Switch
            checked={stackActive}
            disabled={busy}
            onCheckedChange={onToggleStack}
            aria-label={t("mode.localProxy.stackTitle")}
          />
        </div>
      </div>

      {stackActive && stack?.notice && (
        <div className="border-t border-border px-4 py-3">
          <Notice
            tone="warning"
            title={t(`provider.${stack.notice}`)}
            actions={
              stack.notice === "routeOwnsCatalog" && onAdoptCatalog ? (
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={adoptCatalogPending}
                  onClick={onAdoptCatalog}
                >
                  {t("provider.adoptCatalog")}
                </Button>
              ) : undefined
            }
          >
            {stack.noticeReasons?.length
              ? stack.noticeReasons.map((reason) => (
                  <div key={reason}>
                    {t(`provider.officialModelsReason.${reason}`)}
                  </div>
                ))
              : undefined}
          </Notice>
        </div>
      )}

      <div className="divide-y divide-border border-t border-border">
        {defaultProvider && (
          <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-body">
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate font-medium text-fg-1">
                {defaultProvider.name}
              </span>
              <Badge variant="outline" className="shrink-0 text-badge">
                {t("providerCard.chip.default")}
              </Badge>
            </div>
            <span className="shrink-0 text-caption text-fg-3">
              {t("mode.localProxy.stackDefaultIncluded")}
            </span>
          </div>
        )}

        {otherProviders.length === 0 ? (
          <div className="px-4 py-3 text-caption text-fg-3">
            {t("mode.localProxy.stackNoOtherProviders")}
          </div>
        ) : (
          otherProviders.map((provider) => {
            const isMember = memberModelCounts.has(provider.id);
            const modelCount = memberModelCounts.get(provider.id) ?? 0;
            const official = isOfficialAccount(app, provider);
            const blockedReason = blockedFromRouting(app, provider)
              ? t("providerCard.reason.noStack")
              : official
                ? t("providerCard.reason.officialStack")
                : undefined;

            return (
              <div
                key={provider.id}
                className={cn(
                  "flex items-center justify-between gap-3 px-4 py-2.5 text-body",
                  blockedReason && "opacity-60",
                )}
              >
                <div className="flex min-w-0 items-center gap-2">
                  <span className="truncate font-medium text-fg-1">
                    {provider.name}
                  </span>
                  {official && (
                    <Badge variant="outline" className="shrink-0 text-badge">
                      {t("providerCard.chip.official")}
                    </Badge>
                  )}
                  {isMember && (
                    <Badge
                      variant="outline"
                      className={cn(
                        "shrink-0 text-badge",
                        modelCount === 0 &&
                          "border-warning/40 bg-warning-soft text-warning-text",
                      )}
                      title={
                        modelCount === 0
                          ? t("provider.stackBadgeNoModels")
                          : undefined
                      }
                    >
                      {modelCount > 0
                        ? t("providerCard.chip.models", { count: modelCount })
                        : t("providerCard.chip.noModels")}
                    </Badge>
                  )}
                </div>

                {blockedReason ? (
                  <DisabledReason reason={blockedReason} align="end">
                    <Switch
                      checked={false}
                      disabled
                      aria-label={t("mode.localProxy.toggleMember", {
                        name: provider.name,
                      })}
                    />
                  </DisabledReason>
                ) : (
                  <Switch
                    data-testid={`stack-toggle-${provider.id}`}
                    checked={isMember}
                    disabled={busy}
                    onCheckedChange={(checked) =>
                      onToggleMember(provider, checked)
                    }
                    aria-label={t("mode.localProxy.toggleMember", {
                      name: provider.name,
                    })}
                  />
                )}
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}
