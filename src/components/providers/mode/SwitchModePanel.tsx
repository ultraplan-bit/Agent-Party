import { Route, Settings2 } from "lucide-react";
import {
  useEffect,
  useMemo,
  useState,
  type RefObject,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import type { Provider } from "@/types";
import type { AppMode, StartupAttachFailure } from "@/types/proxy";
import { proxyApi } from "@/lib/api/proxy";
import { CPA_MANAGED_ROUTE_ID } from "@/lib/api/cpa";
import { proxyKeys, useAppMode, useProxyStatusQuery } from "@/lib/query/proxy";
import {
  useCpaCredentials,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
  useResetCpaCredentialCooldown,
} from "@/lib/query/cpa";
import { useModeActions } from "@/hooks/useModeActions";
import { getRoutingReason } from "@/utils/routingReason";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { ProviderList } from "@/components/providers/ProviderList";
import { blockedFromRouting } from "@/components/providers/presentation";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { ModeTabs, type ConnectionMode } from "./ModeTabs";
import { ModeDialog, type ModeDialogState } from "./ModeDialog";
import { CpaGatewayRoutePanel } from "./CpaGatewayRoutePanel";
import { useCodexPauseOfficialLogin } from "./CodexPauseOfficialLogin";
import { useDesktopConfigMessages } from "./useDesktopConfigMessages";
import { type AppIdWith } from "@/config/appSpecs";

type ListCallbacks = Pick<
  React.ComponentProps<typeof ProviderList>,
  | "onEdit"
  | "onDelete"
  | "onDuplicate"
  | "onConfigureUsage"
  | "onOpenWebsite"
  | "onOpenTerminal"
  | "onCreate"
  | "onCreateWithPreset"
  | "searchOpen"
  | "onSearchOpenChange"
>;

interface SwitchModePanelProps extends ListCallbacks {
  app: AppIdWith<"routeMode">;
  toolbarActions?: ReactNode;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  scrollRef?: RefObject<HTMLDivElement>;
  onSwitch: (
    provider: Provider,
    options?: { acknowledgedRouting?: boolean },
  ) => unknown;
  onOpenRoutingSettings: () => void;
  onAddCpaChannel?: () => void;
  onManageCpaChannels?: () => void;
  startupFailure?: StartupAttachFailure;
  onDismissStartupFailure?: () => void;
  needsRouteRequest?: { providerId: string; nonce: number };
  onNeedsRouteHandled?: () => void;
  onViewChange?: (app: AppIdWith<"routeMode">, view: AppMode) => void;
}

/**
 * 切换式应用的供应商页：极简的「直连模式 / CPA 路由模式」二态切换。
 * 代理模式下客户端直连常驻 CPA（默认 127.0.0.1:8317），调度/故障转移/前缀路由全部由 CPA 原生处理。
 */
export function SwitchModePanel({
  toolbarActions,
  app,
  providers,
  currentProviderId,
  isLoading,
  scrollRef,
  onSwitch,
  onOpenRoutingSettings,
  onAddCpaChannel,
  onManageCpaChannels,
  startupFailure,
  onDismissStartupFailure,
  needsRouteRequest,
  onNeedsRouteHandled,
  onViewChange,
  ...listCallbacks
}: SwitchModePanelProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const appName = APP_DISPLAY_NAME[app];

  const { data: modeView } = useAppMode(app);
  const active: AppMode = modeView?.mode === "route" ? "route" : "direct";
  const isProxy = active !== "direct";
  const connectionMode: ConnectionMode = isProxy ? "proxy" : "direct";
  const directId = modeView?.directProviderId ?? null;
  const routeId = modeView?.routeProviderId ?? null;

  const [searchSlot, setSearchSlot] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    onViewChange?.(app, active);
  }, [app, active, onViewChange]);

  const { data: proxyStatus } = useProxyStatusQuery();
  const { data: residentStatus } = useCpaResidentStatus(true);
  const { data: residentServerConfig } = useCpaResidentServerConfig(true);
  const serviceRunning =
    residentStatus?.running ?? proxyStatus?.running ?? false;
  const isRemoteCpa = residentStatus?.mode === "remote";
  const cpaEndpoint = isRemoteCpa
    ? residentStatus?.remoteUrl ||
      residentServerConfig?.remoteInferenceUrl ||
      residentServerConfig?.remoteManagementUrl ||
      t("providerLibrary.cpaTab.remoteUnconfigured", {
        defaultValue: "远程 CPA",
      })
    : `http://${residentStatus?.host ?? residentStatus?.configuredHost ?? proxyStatus?.address ?? "127.0.0.1"}:${residentStatus?.port ?? residentStatus?.configuredPort ?? proxyStatus?.port ?? 8317}`;
  const proxyTabLabel = isRemoteCpa
    ? t("cpaGateway.tabRemote", { defaultValue: "远程 CPA" })
    : t("cpaGateway.tabLocal", { defaultValue: "CPA 网关" });
  const isGatewayMode = isProxy;
  const { data: cpaCredentials = [] } = useCpaCredentials(
    serviceRunning && isProxy,
  );
  const resetCooldown = useResetCpaCredentialCooldown();
  const pauseOfficialLogin = useCodexPauseOfficialLogin();
  const modeActions = useModeActions(app);
  const desktopMessages = useDesktopConfigMessages(app === "claude-desktop");

  const [dialog, setDialog] = useState<ModeDialogState | null>(null);

  useEffect(() => {
    if (!needsRouteRequest) return;
    const provider = providers[needsRouteRequest.providerId];
    if (!provider) return;
    setDialog({
      kind: "needsRoute",
      providerId: provider.id,
      reason: getRoutingReason(app, provider, t) ?? "",
    });
    onNeedsRouteHandled?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [needsRouteRequest?.nonce, providers]);

  const providerList = useMemo(() => Object.values(providers), [providers]);
  const nameOf = (id: string | null) =>
    (id && providers[id]?.name) || t("mode.noProvider");

  const exitAndUse = (provider: Provider) =>
    setDialog({ kind: "exit", useProviderId: provider.id });

  const switchMode = {
    active: isProxy ? ("route" as const) : ("direct" as const),
    view: isProxy ? ("route" as const) : ("direct" as const),
    directId,
    routeId,
    failoverOn: false,
    queue: [] as string[],
    stackMembers: new Map<string, number>(),
    serviceRunning,
    routingReason: (provider: Provider) =>
      getRoutingReason(app, provider, t) ?? "",
    actions: {
      switchDirect: (provider: Provider) => void onSwitch(provider),
      needsRouteDialog: (provider: Provider) =>
        setDialog({
          kind: "needsRoute",
          providerId: provider.id,
          reason: getRoutingReason(app, provider, t) ?? "",
        }),
      exitAndUse,
      routeTo: (provider: Provider) => void onSwitch(provider),
      queueAdd: () => undefined,
      queueRemove: () => undefined,
      queueMove: () => undefined,
      stackAdd: () => undefined,
      stackRemove: () => undefined,
      stackSetDefault: () => undefined,
    },
  };

  const enterLocalProxy = async (pick: string) => {
    const label =
      pick === CPA_MANAGED_ROUTE_ID ? proxyTabLabel : providers[pick]?.name;
    await modeActions.enter("route", pick, label);
  };

  const eligibleIds = providerList
    .filter((provider) => !blockedFromRouting(app, provider))
    .map((provider) => provider.id);

  const startService = async () => {
    try {
      await proxyApi.startProxyServer();
      await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
    } catch (error) {
      toast.error(
        t("proxy.server.startFailed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    }
  };

  const notices: React.ReactNode[] = [];
  const unhealthyCredentials = cpaCredentials.filter(
    (item) =>
      item.unavailable || item.status === "cooling" || item.status === "error",
  );
  if (serviceRunning && isProxy && unhealthyCredentials.length > 0) {
    notices.push(
      <Notice
        key="cpaCredentialHealth"
        tone="warning"
        title={t("cpaHealth.degradedTitle", {
          count: unhealthyCredentials.length,
        })}
      >
        <div className="space-y-1.5 pt-1">
          {unhealthyCredentials.map((cred) => {
            const label = cred.name || cred.provider || cred.id || "CPA";
            const authIndex = cred.auth_index ?? "";
            const remainSec = cred.next_retry_after
              ? Math.max(
                  0,
                  Math.ceil(
                    (Date.parse(cred.next_retry_after) - Date.now()) / 1000,
                  ),
                )
              : null;
            return (
              <div
                key={`${cred.id ?? label}:${authIndex}`}
                className="flex flex-wrap items-center justify-between gap-2 text-caption"
              >
                <span className="truncate">
                  <strong>{label}</strong>
                  {" · "}
                  {remainSec !== null
                    ? t("cpaHealth.coolingSeconds", { seconds: remainSec })
                    : cred.status_message || t("cpaHealth.errorStatus")}
                </span>
                {authIndex && (
                  <Button
                    variant="neutral"
                    size="compact"
                    disabled={resetCooldown.isPending}
                    onClick={() =>
                      void resetCooldown
                        .mutateAsync(authIndex)
                        .then(() =>
                          toast.success(
                            t("cpaHealth.cooldownReset", { name: label }),
                          ),
                        )
                        .catch((error) =>
                          toast.error(
                            extractErrorMessage(error) || t("cpaCore.failed"),
                          ),
                        )
                    }
                  >
                    {t("cpaHealth.resetCooldown")}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      </Notice>,
    );
  }
  if (isProxy && proxyStatus !== undefined && !serviceRunning) {
    notices.push(
      <Notice
        key="broken"
        tone="warning"
        title={t("mode.notice.serviceDown", {
          app: appName,
          mode: t("mode.names.proxy"),
        })}
        actions={
          <>
            <Button
              variant="neutral"
              size="compact"
              onClick={() => void startService()}
            >
              {t("mode.notice.startService")}
            </Button>
            <Button
              variant="neutral"
              size="compact"
              onClick={() => setDialog({ kind: "exit" })}
            >
              {t("mode.notice.backToDirect")}
            </Button>
          </>
        }
      />,
    );
  }
  if (desktopMessages.length > 0) {
    notices.push(
      <Notice
        key="desktopConfig"
        tone="warning"
        title={t("claudeDesktop.statusTitle")}
      >
        {desktopMessages.map((message) => (
          <span key={message} className="block">
            {message}
          </span>
        ))}
      </Notice>,
    );
  }
  if (startupFailure) {
    notices.push(
      <Notice
        key="startup"
        tone="warning"
        title={t("mode.notice.attachFailed", {
          app: appName,
          mode: t("mode.names.proxy"),
        })}
        onDismiss={onDismissStartupFailure}
        dismissLabel={t("common.close")}
        actions={
          <Button
            variant="neutral"
            size="compact"
            onClick={() =>
              void modeActions
                .enter("route", routeId, nameOf(routeId))
                .then(() => onDismissStartupFailure?.())
                .catch((error) =>
                  toast.error(
                    t("mode.toast.failed", {
                      detail: extractErrorMessage(error) || t("common.unknown"),
                    }),
                  ),
                )
            }
          >
            {t("common.retry")}
          </Button>
        }
      >
        {startupFailure.error}
      </Notice>,
    );
  }
  if (app === "codex" && isProxy && pauseOfficialLogin.paused) {
    notices.push(
      <Notice
        key="officialLoginPaused"
        tone="warning"
        title={t("mode.notice.officialLoginPaused")}
        actions={
          <Button
            variant="neutral"
            size="compact"
            disabled={pauseOfficialLogin.saving}
            onClick={() => void pauseOfficialLogin.setPaused(false)}
          >
            {t("mode.notice.resumeOfficialLogin")}
          </Button>
        }
      >
        {t("mode.notice.officialLoginPausedBody")}
      </Notice>,
    );
  }

  const handleModeSelect = (next: ConnectionMode) => {
    // 除 Claude Desktop（切换需重启桌面端）外，直接执行切换并在 Toast 中提供撤销，消除打断心流的确认弹窗。
    const canInstantSwitch = app !== "claude-desktop";
    if (!canInstantSwitch) {
      setDialog(next === "proxy" ? { kind: "enter" } : { kind: "exit" });
      return;
    }
    const exitToDirect = () =>
      modeActions.exitToDirect({
        directProviderId: directId,
        providerName: nameOf(directId),
      });
    if (next === "proxy") {
      void enterLocalProxy(CPA_MANAGED_ROUTE_ID)
        .then(() => {
          toast.success(
            t("mode.toast.quickSwitchedProxy", {
              app: appName,
              mode: proxyTabLabel,
            }),
            {
              action: {
                label: t("common.undo"),
                onClick: () => void exitToDirect(),
              },
            },
          );
        })
        .catch((error: unknown) => {
          toast.error(
            t("mode.toast.failed", {
              detail: extractErrorMessage(error) || t("common.unknown"),
            }),
          );
        });
    } else {
      void exitToDirect()
        .then(() => {
          toast.success(t("mode.toast.quickSwitchedDirect", { app: appName }), {
            action: {
              label: t("common.undo"),
              onClick: () => void enterLocalProxy(CPA_MANAGED_ROUTE_ID),
            },
          });
        })
        .catch((error: unknown) => {
          toast.error(
            t("mode.toast.failed", {
              detail: extractErrorMessage(error) || t("common.unknown"),
            }),
          );
        });
    }
  };

  return (
    <>
      <ModeTabs
        active={connectionMode}
        proxyLabel={proxyTabLabel}
        supportsStack={false}
        supportsFailover={false}
        pending={modeActions.pending}
        onSelect={handleModeSelect}
        searchSlotRef={isGatewayMode ? undefined : setSearchSlot}
        actions={isGatewayMode ? undefined : toolbarActions}
      />
      <div
        ref={scrollRef}
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable overflow-x-hidden pb-12 pt-3"
      >
        <div className={WORKSPACE_CONTAINER_CLASS}>
          {notices.length > 0 && (
            <div role="status" className="mb-3 flex flex-col gap-2">
              {notices}
            </div>
          )}

          {isGatewayMode ? (
            <CpaGatewayRoutePanel
              key={app}
              app={app}
              routeId={routeId}
              legacyRouteProviderName={
                routeId && routeId !== CPA_MANAGED_ROUTE_ID
                  ? (providers[routeId]?.name ?? routeId)
                  : null
              }
              onSwitchToCpaManaged={() => enterLocalProxy(CPA_MANAGED_ROUTE_ID)}
              onOpenRoutingSettings={onOpenRoutingSettings}
              onAddCpaChannel={onAddCpaChannel ?? listCallbacks.onCreate}
              onManageCpaChannels={onManageCpaChannels}
            />
          ) : (
            <>
              {isProxy && (
                <div className="mb-3 flex flex-wrap items-center justify-between gap-3 rounded-panel border border-black/[0.07] bg-surface px-4 py-3 shadow-v7-card dark:border-white/[0.08]">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <div className="flex items-center gap-2">
                      <Route
                        className="h-4 w-4 shrink-0 text-route-text"
                        strokeWidth={1.75}
                        aria-hidden="true"
                      />
                      <h2 className="m-0 text-body font-semibold text-fg-1">
                        {t("mode.localProxy.routeTitle")}
                      </h2>
                      <span className="font-mono text-caption text-fg-2">
                        {cpaEndpoint}
                      </span>
                    </div>
                    <p className="m-0 text-caption text-fg-2">
                      {t("mode.localProxy.routeDesc")}
                    </p>
                  </div>
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    onClick={onOpenRoutingSettings}
                    aria-label={t("mode.routeSettings")}
                  >
                    <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
                    {t("mode.routeSettings")}
                  </Button>
                </div>
              )}

              <ProviderList
                {...listCallbacks}
                providers={providers}
                currentProviderId={currentProviderId}
                appId={app}
                isLoading={isLoading}
                onSwitch={(provider) => void onSwitch(provider)}
                switchMode={switchMode}
                searchSlot={searchSlot}
              />
            </>
          )}
        </div>
      </div>

      <ModeDialog
        app={app}
        state={dialog}
        active={active}
        providers={providerList}
        cpaTarget={{ isRemote: isRemoteCpa, endpoint: cpaEndpoint }}
        directId={directId}
        eligibleIds={eligibleIds}
        defaultPick={routeId ?? directId}
        onClose={() => setDialog(null)}
        onEnter={enterLocalProxy}
        onExit={(useProviderId) =>
          modeActions.exitToDirect({
            directProviderId: directId,
            useProviderId,
            providerName: nameOf(useProviderId ?? directId),
          })
        }
        onSwitchDirect={(providerId) => {
          const provider = providers[providerId];
          if (provider) void onSwitch(provider, { acknowledgedRouting: true });
        }}
      />
    </>
  );
}
