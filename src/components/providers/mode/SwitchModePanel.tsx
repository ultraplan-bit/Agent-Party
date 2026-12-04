import { createPortal } from "react-dom";
import { ListPlus, Route, Settings2 } from "lucide-react";
import { badgeVariants } from "@/components/ui/badge";
import { HoverTip } from "@/components/ui/hover-tip";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { useEffect, useMemo, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import type { Provider } from "@/types";
import type { AppMode, StartupAttachFailure } from "@/types/proxy";
import { settingsApi } from "@/lib/api";
import { cpaApi, cpaCoreQueryKey } from "@/lib/api/cpa";
import { failoverApi } from "@/lib/api/failover";
import { providersApi } from "@/lib/api/providers";
import { proxyApi } from "@/lib/api/proxy";
import { useSettingsQuery } from "@/lib/query";
import {
  proxyKeys,
  useAdoptCodexStackCatalog,
  useAppMode,
  useProxyStack,
  useProxyStatusQuery,
  useSetProxyStackMember,
} from "@/lib/query/proxy";
import {
  useAddToFailoverQueue,
  useAutoFailoverEnabled,
  useFailoverQueue,
  useRemoveFromFailoverQueue,
  useSetAutoFailoverEnabled,
} from "@/lib/query/failover";
import {
  useCpaProviderHealth,
  useResetCpaProviderCooldown,
} from "@/lib/query/cpa";
import { useModeActions } from "@/hooks/useModeActions";
import { getRoutingReason } from "@/utils/routingReason";
import {
  CODEX_OFFICIAL_PROVIDER_ID,
  supportsFailover,
} from "@/utils/providerCapabilities";
import { routeSwitchNotification } from "@/utils/routeSwitchNotification";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ProviderList } from "@/components/providers/ProviderList";
import { CodexStaleClientsNotice } from "@/components/providers/CodexStaleClientsNotice";
import {
  blockedFromRouting,
  queueMoveSortUpdates,
} from "@/components/providers/presentation";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { ModeTabs, MODE_TONE, type ConnectionMode } from "./ModeTabs";
import { ModeDialog, type ModeDialogState } from "./ModeDialog";
import { CpaInstallBanner } from "./CpaInstallBanner";
import { LocalProxyStackSection } from "./LocalProxyStackSection";
import { RouteSettingsSheet } from "./RouteSettingsSheet";
import { StackSettingsSheet } from "./StackSettingsSheet";
import { useCodexPauseOfficialLogin } from "./CodexPauseOfficialLogin";
import { useDesktopConfigMessages } from "./useDesktopConfigMessages";
import { type AppIdWith, appHas } from "@/config/appSpecs";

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
  statusSlot?: HTMLDivElement | null;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  scrollRef?: RefObject<HTMLDivElement>;
  onSwitch: (
    provider: Provider,
    options?: { acknowledgedRouting?: boolean },
  ) => unknown;
  onOpenRoutingSettings: () => void;
  startupFailure?: StartupAttachFailure;
  onDismissStartupFailure?: () => void;
  /** 托盘里点了直连下需要路由的那家：到这页后弹同一个「需要本地代理」对话框 */
  needsRouteRequest?: { providerId: string; nonce: number };
  onNeedsRouteHandled?: () => void;
  /** 生效模式变了：新增 / 编辑供应商按它选表单布局。需要是稳定的回调 */
  onViewChange?: (app: AppIdWith<"routeMode">, view: AppMode) => void;
}

/**
 * 切换式应用的供应商页：顶层简化为「直连 / 本地代理」二态切换，不再有预览三段跳。
 * 在「本地代理」内部呈现两块清晰能力区：
 * 1. 默认线路与自动故障转移
 * 2. 多供应商模型聚合（按 APP_SPECS.stack 按需呈现）
 */
export function SwitchModePanel({
  statusSlot,
  app,
  providers,
  currentProviderId,
  isLoading,
  scrollRef,
  onSwitch,
  onOpenRoutingSettings,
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
  const supportsStack = appHas(app, "stack");

  const { data: modeView } = useAppMode(app);
  const active: AppMode =
    modeView &&
    (modeView.mode === "direct" ||
      modeView.mode === "route" ||
      (modeView.mode === "stack" && supportsStack))
      ? modeView.mode
      : "direct";
  const isProxy = active !== "direct";
  const stackActive = active === "stack";
  const connectionMode: ConnectionMode = isProxy ? "proxy" : "direct";
  const directId = modeView?.directProviderId ?? null;
  const routeId = modeView?.routeProviderId ?? null;

  const [searchSlot, setSearchSlot] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    onViewChange?.(app, active);
  }, [app, active, onViewChange]);

  const { data: proxyStatus } = useProxyStatusQuery();
  const serviceRunning = proxyStatus?.running ?? false;
  const cpaStatusQuery = useQuery({
    queryKey: cpaCoreQueryKey,
    queryFn: cpaApi.status,
    staleTime: 30_000,
    retry: false,
  });
  const cpaInstallMutation = useMutation({
    mutationFn: cpaApi.install,
    onSuccess: (data) => queryClient.setQueryData(cpaCoreQueryKey, data),
  });
  const { data: cpaHealth = [] } = useCpaProviderHealth(
    app,
    serviceRunning && isProxy,
  );
  const resetCooldown = useResetCpaProviderCooldown();
  const { data: settings } = useSettingsQuery();
  const pauseOfficialLogin = useCodexPauseOfficialLogin();
  // Claude Desktop 没有故障转移和路由设置（没有 proxy_config 行）
  const hasFailover = appHas(app, "localProxy");
  const { data: failoverOn = false } = useAutoFailoverEnabled(app, hasFailover);
  const effectiveFailoverOn = hasFailover && failoverOn && !stackActive;
  const { data: queue } = useFailoverQueue(app, hasFailover);
  const setFailover = useSetAutoFailoverEnabled();
  const addToQueue = useAddToFailoverQueue();
  const removeFromQueue = useRemoveFromFailoverQueue();
  const { data: stack } = useProxyStack(app, supportsStack);
  const setStackMember = useSetProxyStackMember();
  const adoptCatalog = useAdoptCodexStackCatalog();
  const modeActions = useModeActions(app);
  const desktopMessages = useDesktopConfigMessages(app === "claude-desktop");

  const [dialog, setDialog] = useState<ModeDialogState | null>(null);
  const [routeSettingsOpen, setRouteSettingsOpen] = useState(false);
  const [stackSettingsOpen, setStackSettingsOpen] = useState(false);
  const [confirmFailover, setConfirmFailover] = useState(false);
  const [capabilityBusy, setCapabilityBusy] = useState(false);
  // 关掉的是哪一份提示（后端的 staleRevision）：目录或登录又变了就是新的一份，重新显示。
  const [staleDismissed, setStaleDismissed] = useState<string | null>(null);
  useEffect(() => {
    setStaleDismissed(null);
  }, [app, active, directId, routeId, stack?.staleClients?.auth]);
  const staleRevision = stack?.staleRevision ?? "";

  // 供应商还没加载完时先等着，到了再弹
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

  const stackMembers = useMemo(() => {
    const members = new Map<string, number>();
    for (const member of stack?.members ?? []) {
      members.set(member.providerId, member.modelIds.length);
    }
    return members;
  }, [stack?.members]);

  const queueIds = useMemo(
    () => (queue ?? []).map((item) => item.providerId),
    [queue],
  );

  const exitAndUse = (provider: Provider) =>
    setDialog({ kind: "exit", useProviderId: provider.id });

  const queueMove = async (provider: Provider, delta: -1 | 1) => {
    const updates = queueMoveSortUpdates(
      queue ?? [],
      providers,
      provider.id,
      delta,
    );
    if (!updates) return;
    const target = updates.findIndex((update) => update.id === provider.id);
    try {
      await providersApi.updateSortOrder(updates, app);
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["failoverQueue", app] }),
        queryClient.invalidateQueries({ queryKey: ["providers", app] }),
      ]);
      toast.success(
        t("mode.queueMoved", { name: provider.name, position: target + 1 }),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("provider.sortUpdateFailed"));
    }
  };

  const rememberDefault = async (provider: Provider) => {
    try {
      const result = await proxyApi.setProxyRoute(app, provider.id);
      await queryClient.invalidateQueries({ queryKey: ["providers", app] });
      await queryClient.invalidateQueries({ queryKey: ["profiles"] });
      toast.success(routeSwitchNotification(result, app, provider.name, t), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(
        t("mode.toast.failed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    }
  };

  const switchMode = {
    active: isProxy ? ("route" as const) : ("direct" as const),
    view: isProxy ? ("route" as const) : ("direct" as const),
    directId,
    routeId,
    failoverOn: effectiveFailoverOn,
    queue: queueIds,
    stackMembers,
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
      queueAdd: (provider: Provider) =>
        addToQueue.mutate({ appType: app, providerId: provider.id }),
      queueRemove: (provider: Provider) =>
        removeFromQueue.mutate({ appType: app, providerId: provider.id }),
      queueMove: (provider: Provider, delta: -1 | 1) =>
        void queueMove(provider, delta),
      stackAdd: (provider: Provider) => {
        setStackMember.mutate({
          appType: app,
          providerId: provider.id,
          enabled: true,
        });
      },
      stackRemove: (provider: Provider) => {
        setStackMember.mutate({
          appType: app,
          providerId: provider.id,
          enabled: false,
        });
      },
      stackSetDefault: (provider: Provider) =>
        isProxy ? void onSwitch(provider) : void rememberDefault(provider),
    },
  };

  // 页头始终显示实际生效的连接状态
  const routeTarget = effectiveFailoverOn
    ? t("mode.status.byQueue")
    : nameOf(routeId);
  const otherMembers = (stack?.members ?? []).filter(
    (member) => member.providerId !== routeId,
  );
  const otherModels = otherMembers.reduce(
    (sum, member) => sum + member.modelIds.length,
    0,
  );
  const status = !isProxy
    ? { lead: t("mode.status.directLead"), value: nameOf(directId) }
    : stackActive
      ? {
          lead: t("mode.status.stackLead"),
          value: t("mode.status.stackValue", {
            name: nameOf(routeId),
            count: otherMembers.length,
            models: otherModels,
          }),
        }
      : {
          lead: t("mode.status.routeLead"),
          value: routeTarget,
        };

  const applyFailover = async (enabled: boolean) => {
    setCapabilityBusy(true);
    try {
      // 开启自动故障转移时若聚合正开着，先平滑关闭聚合（保留成员名单），再开故障转移
      if (enabled && stackActive) {
        try {
          await modeActions.enter("route", routeId, nameOf(routeId));
        } catch (error) {
          toast.error(
            t("mode.toast.failed", {
              detail: extractErrorMessage(error) || t("common.unknown"),
            }),
          );
          return;
        }
      }
      try {
        await setFailover.mutateAsync({ appType: app, enabled });
      } catch {
        // setFailover 的 onError 已展示提示
      }
    } finally {
      setCapabilityBusy(false);
    }
  };

  const handleFailoverChange = (enabled: boolean) => {
    if (enabled && !settings?.failoverConfirmed) {
      setConfirmFailover(true);
      return;
    }
    void applyFailover(enabled);
  };

  const confirmFailoverOn = async () => {
    setConfirmFailover(false);
    try {
      const current = await settingsApi.get();
      await settingsApi.save({
        ...current,
        failoverConfirmed: true,
      });
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
    } catch (error) {
      console.error(
        "[SwitchModePanel] Failed to save failover confirmation",
        error,
      );
    }
    await applyFailover(true);
  };

  const handleToggleStack = async (enabled: boolean) => {
    setCapabilityBusy(true);
    try {
      if (enabled && hasFailover && failoverOn) {
        try {
          await setFailover.mutateAsync({ appType: app, enabled: false });
        } catch {
          // setFailover 的 onError 已提示用户
          return;
        }
      }
      try {
        await modeActions.enter(
          enabled ? "stack" : "route",
          routeId,
          nameOf(routeId),
        );
      } catch (error) {
        toast.error(
          t("mode.toast.failed", {
            detail: extractErrorMessage(error) || t("common.unknown"),
          }),
        );
      }
    } finally {
      setCapabilityBusy(false);
    }
  };

  const handleToggleStackMember = async (
    provider: Provider,
    enabled: boolean,
  ) => {
    setCapabilityBusy(true);
    try {
      try {
        await setStackMember.mutateAsync({
          appType: app,
          providerId: provider.id,
          enabled,
        });
      } catch {
        // setStackMember 的 onError 已提示用户
        return;
      }
      // 勾选任意额外供应商时若聚合未开启，顺手启用聚合让 /model 立刻生效
      if (enabled && !stackActive) {
        if (hasFailover && failoverOn) {
          try {
            await setFailover.mutateAsync({ appType: app, enabled: false });
          } catch {
            // setFailover 的 onError 已提示用户
            return;
          }
        }
        try {
          await modeActions.enter("stack", routeId, nameOf(routeId));
        } catch (error) {
          toast.error(
            t("mode.toast.failed", {
              detail: extractErrorMessage(error) || t("common.unknown"),
            }),
          );
        }
      }
    } finally {
      setCapabilityBusy(false);
    }
  };

  const enterLocalProxy = async (pick: string) => {
    await modeActions.enter("route", pick, providers[pick]?.name);
  };

  const eligibleIds = providerList
    .filter((provider) => !blockedFromRouting(app, provider))
    .map((provider) => provider.id);

  const eligibleNotInQueue = useMemo(() => {
    if (!hasFailover) return [];
    const inQueue = new Set(queueIds);
    return providerList.filter(
      (provider) =>
        !inQueue.has(provider.id) &&
        !blockedFromRouting(app, provider) &&
        supportsFailover(app, provider),
    );
  }, [app, hasFailover, providerList, queueIds]);

  const handleAddAllEligibleToQueue = async () => {
    if (eligibleNotInQueue.length === 0) return;
    setCapabilityBusy(true);
    let added = 0;
    try {
      for (const provider of eligibleNotInQueue) {
        await failoverApi.addToFailoverQueue(app, provider.id);
        added += 1;
      }
      toast.success(t("mode.localProxy.addedAllToQueue", { count: added }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(
        t("failover.queueAddFailed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    } finally {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["failoverQueue", app] }),
        queryClient.invalidateQueries({
          queryKey: ["availableProvidersForFailover", app],
        }),
        queryClient.invalidateQueries({ queryKey: ["providers", app] }),
      ]);
      setCapabilityBusy(false);
    }
  };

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

  const cpaInstall = {
    status: cpaStatusQuery.data,
    installing: cpaInstallMutation.isPending,
    error: cpaInstallMutation.error,
    onInstall: () => cpaInstallMutation.mutateAsync(),
  };

  const notices: React.ReactNode[] = [];
  if (isProxy && cpaStatusQuery.data?.installed === false) {
    notices.push(
      <CpaInstallBanner
        key="cpaMissing"
        status={cpaStatusQuery.data}
        installing={cpaInstallMutation.isPending}
        error={cpaInstallMutation.error}
        onInstall={() => cpaInstallMutation.mutate()}
      />,
    );
  }
  const unhealthyCredentials = cpaHealth.filter(
    (item) => item.status === "cooling" || item.status === "error",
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
            const label = nameOf(cred.providerId);
            const remainSec = cred.nextRetryAfter
              ? Math.max(
                  0,
                  Math.ceil(
                    (Date.parse(cred.nextRetryAfter) - Date.now()) / 1000,
                  ),
                )
              : null;
            return (
              <div
                key={`${cred.providerId}:${cred.authIndex}`}
                className="flex flex-wrap items-center justify-between gap-2 text-caption"
              >
                <span className="truncate">
                  <strong>{label}</strong>
                  {cred.isOauth ? " (OAuth)" : ""}
                  {" · "}
                  {cred.status === "cooling" && remainSec !== null
                    ? t("cpaHealth.coolingSeconds", { seconds: remainSec })
                    : cred.statusMessage || t("cpaHealth.errorStatus")}
                </span>
                <Button
                  variant="neutral"
                  size="compact"
                  disabled={resetCooldown.isPending}
                  onClick={() =>
                    void resetCooldown
                      .mutateAsync({
                        namespace: app,
                        providerId: cred.providerId,
                      })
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
                .enter(
                  startupFailure.stack ? "stack" : "route",
                  routeId,
                  nameOf(routeId),
                )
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
  if (
    app === "codex" &&
    stack?.staleClients &&
    (stack.staleClients.daemon || stack.staleClients.others) &&
    staleDismissed !== staleRevision
  ) {
    notices.push(
      <CodexStaleClientsNotice
        key="stale"
        staleClients={stack.staleClients}
        onDismiss={() => setStaleDismissed(staleRevision)}
      />,
    );
  }
  // 暂停使用官方登录只在本地代理下生效；开着就一直提示，免得额度恢复后忘了关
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

  const controlsBusy =
    capabilityBusy ||
    modeActions.pending ||
    setFailover.isPending ||
    setStackMember.isPending;

  return (
    <>
      {statusSlot &&
        createPortal(
          <HoverTip content={`${status.lead} ${status.value}`}>
            <span
              tabIndex={0}
              aria-label={`${status.lead} ${status.value}`}
              className={cn(
                badgeVariants({ variant: "outline" }),
                "max-w-full gap-1 border-border bg-surface px-2.5 py-1 text-body font-normal",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "me-1 h-1.5 w-1.5 shrink-0 rounded-full",
                  (
                    !isProxy
                      ? Boolean(directId && providers[directId])
                      : serviceRunning &&
                        modeView?.attached &&
                        Boolean(routeId && providers[routeId])
                  )
                    ? MODE_TONE[active].dot
                    : "bg-fg-3",
                )}
              />
              <span className="shrink-0 text-fg-2">
                {t(`mode.names.${connectionMode}`)}
              </span>
              <span aria-hidden="true" className="text-fg-3">
                ·
              </span>
              <span className="min-w-0 truncate font-medium text-fg-1">
                {stackActive ? nameOf(routeId) : status.value}
              </span>
            </span>
          </HoverTip>,
          statusSlot,
        )}
      <ModeTabs
        active={connectionMode}
        supportsStack={supportsStack}
        pending={modeActions.pending}
        onSelect={(next) =>
          setDialog(next === "proxy" ? { kind: "enter" } : { kind: "exit" })
        }
        searchSlotRef={setSearchSlot}
      />
      <div
        ref={scrollRef}
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable overflow-x-hidden px-6 pb-12 pt-3"
      >
        {notices.length > 0 && (
          <div role="status" className="mb-3 flex flex-col gap-2">
            {notices}
          </div>
        )}

        {isProxy && (
          <div className="mb-3 flex flex-wrap items-center justify-between gap-3 rounded-panel border border-border bg-surface px-4 py-3">
            <div className="min-w-0 flex-1 space-y-0.5">
              <div className="flex items-center gap-2">
                <Route
                  className="h-4 w-4 shrink-0 text-route-text"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
                <h2 className="m-0 text-body font-semibold text-fg-1">
                  {hasFailover
                    ? t("mode.localProxy.routeTitle")
                    : t("mode.localProxy.defaultRouteTitle")}
                </h2>
              </div>
              <p className="m-0 text-caption text-fg-2">
                {effectiveFailoverOn
                  ? t("mode.localProxy.failoverActiveDesc")
                  : t("mode.localProxy.routeDesc")}
              </p>
            </div>
            {hasFailover && (
              <div className="flex flex-wrap shrink-0 items-center gap-2.5">
                {effectiveFailoverOn && eligibleNotInQueue.length > 0 && (
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    disabled={controlsBusy}
                    onClick={() => void handleAddAllEligibleToQueue()}
                  >
                    <ListPlus className="h-3.5 w-3.5" strokeWidth={1.75} />
                    {t("mode.localProxy.addAllToQueue", {
                      count: eligibleNotInQueue.length,
                    })}
                  </Button>
                )}
                <label className="flex cursor-pointer items-center gap-2 text-caption font-medium text-fg-1">
                  <span>{t("mode.failover")}</span>
                  <Switch
                    checked={effectiveFailoverOn}
                    disabled={controlsBusy}
                    onCheckedChange={handleFailoverChange}
                    aria-label={t("mode.failover")}
                  />
                </label>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  onClick={() => setRouteSettingsOpen(true)}
                  aria-label={t("mode.routeSettings")}
                >
                  <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
                  {t("mode.routeSettings")}
                </Button>
              </div>
            )}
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

        {isProxy && supportsStack && (
          <LocalProxyStackSection
            app={app}
            providers={providerList}
            routeId={routeId}
            stack={stack}
            stackActive={stackActive}
            failoverOn={effectiveFailoverOn}
            busy={controlsBusy}
            onToggleStack={(enabled) => void handleToggleStack(enabled)}
            onToggleMember={(provider, enabled) =>
              void handleToggleStackMember(provider, enabled)
            }
            onOpenStackSettings={
              app === "codex" ? () => setStackSettingsOpen(true) : undefined
            }
            onAdoptCatalog={() => adoptCatalog.mutate()}
            adoptCatalogPending={adoptCatalog.isPending}
          />
        )}
      </div>

      <ModeDialog
        app={app}
        state={dialog}
        active={active}
        providers={providerList}
        directId={directId}
        eligibleIds={eligibleIds}
        defaultPick={routeId ?? directId}
        cpaInstall={cpaInstall}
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

      {hasFailover && (
        <RouteSettingsSheet
          app={app}
          open={routeSettingsOpen}
          onOpenChange={setRouteSettingsOpen}
          onOpenSettings={onOpenRoutingSettings}
        />
      )}

      {app === "codex" && (
        <StackSettingsSheet
          open={stackSettingsOpen}
          onOpenChange={setStackSettingsOpen}
          // 默认那家不发布 `ccs-*` 模型
          models={(stack?.subagentModels ?? []).filter(
            (model) => model.providerId !== routeId,
          )}
          // 官方做默认那家时，合并目录里有官方的 codex-auto-review，自动审批默认用它
          routeOfficial={
            !!routeId &&
            (routeId === CODEX_OFFICIAL_PROVIDER_ID ||
              providers[routeId]?.category === "official")
          }
        />
      )}

      <ConfirmDialog
        isOpen={confirmFailover}
        variant="info"
        title={t("confirm.failover.title")}
        message={t("confirm.failover.message")}
        confirmText={t("confirm.failover.confirm")}
        onConfirm={() => void confirmFailoverOn()}
        onCancel={() => setConfirmFailover(false)}
      />
    </>
  );
}
