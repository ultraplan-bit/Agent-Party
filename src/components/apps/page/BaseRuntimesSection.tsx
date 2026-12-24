import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowUpCircle,
  Box,
  CheckCircle2,
  ChevronDown,
  Copy,
  Download,
  ExternalLink,
  GitBranch,
  Loader2,
  MoreHorizontal,
  Package,
  RefreshCw,
  Terminal,
  Trash2,
  X,
  Zap,
} from "lucide-react";
import { settingsApi } from "@/lib/api";
import type {
  BaseRuntimeAction,
  BaseRuntimeId,
  BaseRuntimeStatus,
} from "@/lib/api/baseRuntimes";
import { copyText } from "@/lib/clipboard";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { isUpdateAvailable } from "@/lib/version";
import { Button } from "@/components/ui/button";
import { CancellableActionButton } from "@/components/ui/cancellable-action-button";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { BaseRuntimesController } from "../runtimes/useBaseRuntimes";
import { Pill, SectionTitle } from "./AppRow";

const SOURCE_LABELS: Record<string, string> = {
  winget: "winget",
  scoop: "Scoop",
  homebrew: "Homebrew",
  fnm: "fnm",
  volta: "Volta",
  nvm: "nvm",
  mise: "mise",
  npm: "npm",
  corepack: "Corepack",
  official: "Official",
  system: "System",
};

function runtimeIcon(id: BaseRuntimeId) {
  switch (id) {
    case "node":
      return <Box className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />;
    case "git":
      return (
        <GitBranch className="h-4 w-4 text-orange-600 dark:text-orange-400" />
      );
    case "uv":
      return <Zap className="h-4 w-4 text-violet-600 dark:text-violet-400" />;
    case "pnpm":
      return (
        <Package className="h-4 w-4 text-amber-600 dark:text-amber-400" />
      );
    case "bun":
      return (
        <Terminal className="h-4 w-4 text-rose-600 dark:text-rose-400" />
      );
  }
}

function ElapsedTime({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const secs = Math.max(0, Math.floor((now - since) / 1000));
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return (
    <span className="shrink-0 font-mono tabular-nums text-fg-3">
      {m}:{s.toString().padStart(2, "0")}
    </span>
  );
}

function BaseRuntimeRow({
  runtime,
  controller,
  defaultDetailsOpen,
}: {
  runtime: BaseRuntimeStatus;
  controller: BaseRuntimesController;
  defaultDetailsOpen?: boolean;
}) {
  const { t } = useTranslation();
  const [confirmingUninstall, setConfirmingUninstall] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(Boolean(defaultDetailsOpen));
  const [lastAttemptedAction, setLastAttemptedAction] =
    useState<BaseRuntimeAction | null>(null);

  useEffect(() => {
    if (defaultDetailsOpen) {
      setDetailsOpen(true);
    }
  }, [defaultDetailsOpen]);

  const busyAction = controller.busyRuntimes.get(runtime.id);
  const isBusy = Boolean(busyAction);
  const isCancelling = controller.cancellingRuntimes.has(runtime.id);
  const progress = isBusy ? controller.runtimeProgress.get(runtime.id) : undefined;
  const actionError = controller.runtimeErrors[runtime.id];
  const hasUpdate = isUpdateAvailable(runtime.version, runtime.latest_version);
  const needsUpgrade =
    runtime.installed &&
    (hasUpdate ||
      runtime.warning_code === "node_below_recommended" ||
      runtime.broken);
  const needsGitBashFix =
    runtime.id === "git" &&
    runtime.installed &&
    runtime.warning_code === "git_bash_missing";

  const triggerAction = (action: BaseRuntimeAction) => {
    setLastAttemptedAction(action);
    setConfirmingUninstall(false);
    void controller.runAction(runtime.id, action);
  };

  const handleCopyCommand = async (command: string) => {
    if (!command) return;
    try {
      await copyText(command);
      toast.success(t("appsPage.baseRuntimes.commandCopied"), {
        closeButton: true,
      });
    } catch {
      toast.error(t("appsPage.baseRuntimes.commandCopyFailed"));
    }
  };

  const handleOpenOfficial = () => {
    void settingsApi.openExternal(runtime.official_url).catch(() => {
      toast.error(t("notifications.openLinkFailed"));
    });
  };

  const sourceLabel =
    runtime.installed && runtime.source && runtime.source !== "unknown"
      ? (SOURCE_LABELS[runtime.source] ?? runtime.source)
      : null;

  const roleHint = t(`appsPage.baseRuntimes.role.${runtime.id}`, {
    defaultValue: "",
  });

  const progressMeta =
    progress?.stage === "queued" ? (
      <span className="truncate">{t("appsPage.toolQueued")}</span>
    ) : progress?.stage === "running" ? (
      <>
        <ElapsedTime since={progress.startedAt} />
        <span
          className="min-w-0 truncate font-mono"
          title={progress.line ?? ""}
        >
          {progress.line ||
            t(
              progress.action === "install"
                ? "appsPage.baseRuntimes.statusInstalling"
                : progress.action === "upgrade"
                  ? "appsPage.baseRuntimes.statusUpgrading"
                  : "appsPage.baseRuntimes.statusUninstalling",
            )}
        </span>
      </>
    ) : null;

  const meta = progressMeta ? (
    progressMeta
  ) : runtime.installed && runtime.path ? (
    <span className="min-w-0 truncate font-mono" title={runtime.path}>
      {runtime.path}
    </span>
  ) : (
    <span className="truncate" title={roleHint}>
      {roleHint}
    </span>
  );

  const warningText = runtime.warning_code
    ? t(`appsPage.baseRuntimes.warning.${runtime.warning_code}`, {
        defaultValue: runtime.warning_code,
      })
    : null;

  const unavailableReasonText = (reason: string | null) =>
    reason
      ? t(`appsPage.baseRuntimes.reason.${reason}`, { defaultValue: reason })
      : null;

  const primaryAction = (() => {
    if (isBusy) {
      if (busyAction === "uninstall") {
        return (
          <Button variant="neutral" size="compact" disabled aria-busy>
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            {t("appsPage.baseRuntimes.uninstalling")}
          </Button>
        );
      }
      return (
        <CancellableActionButton
          busyLabel={
            progress?.stage === "queued"
              ? t("appsPage.toolQueuedShort", { defaultValue: "Queued" })
              : busyAction === "install"
                ? t("appsPage.baseRuntimes.installing")
                : t("appsPage.baseRuntimes.upgrading")
          }
          cancelling={isCancelling}
          onCancel={() => void controller.cancelAction(runtime.id)}
        />
      );
    }

    if (!runtime.installed) {
      if (runtime.install.supported) {
        return (
          <Button
            variant={runtime.tier === "core" ? "solid" : "neutral"}
            size="compact"
            onClick={() => triggerAction("install")}
          >
            <Download className="h-3.5 w-3.5" />
            {t("settings.toolInstall")}
          </Button>
        );
      }
      return (
        <Button
          variant="neutral"
          size="compact"
          onClick={() => setDetailsOpen((open) => !open)}
        >
          <Terminal className="h-3.5 w-3.5" />
          {t("appsPage.baseRuntimes.manualGuide")}
        </Button>
      );
    }

    if (needsGitBashFix && runtime.install.supported) {
      return (
        <Button
          variant="solid"
          size="compact"
          onClick={() => triggerAction("install")}
        >
          <Download className="h-3.5 w-3.5" />
          {t("appsPage.baseRuntimes.installGitBash")}
        </Button>
      );
    }

    if (needsUpgrade) {
      if (runtime.upgrade.supported) {
        return (
          <Button
            variant="solid"
            size="compact"
            onClick={() => triggerAction("upgrade")}
          >
            <ArrowUpCircle className="h-3.5 w-3.5" />
            {t("settings.toolUpdate")}
          </Button>
        );
      }
      return (
        <Button
          variant="neutral"
          size="compact"
          onClick={() => setDetailsOpen((open) => !open)}
        >
          <Terminal className="h-3.5 w-3.5" />
          {t("appsPage.baseRuntimes.upgradeGuide")}
        </Button>
      );
    }

    return null;
  })();

  const showWarningStrip =
    Boolean(warningText) &&
    !(
      runtime.id === "git" &&
      !runtime.installed &&
      runtime.warning_code === "git_bash_missing"
    );

  const hasFooter =
    confirmingUninstall ||
    Boolean(actionError) ||
    showWarningStrip ||
    detailsOpen;

  return (
    <div
      data-base-runtime-row={runtime.id}
      className="group relative px-4 py-3 transition-colors hover:bg-subtle/40"
    >
      <div className="flex min-h-10 items-center gap-4">
        <div className="flex min-w-0 flex-1 items-center gap-3.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border/70 bg-subtle/60">
            {runtimeIcon(runtime.id)}
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5 text-strong text-fg-1">
              <span className="truncate">{runtime.display_name}</span>
              <Pill>
                {runtime.tier === "core"
                  ? t("appsPage.baseRuntimes.tierCore")
                  : t("appsPage.baseRuntimes.tierOptional")}
              </Pill>
              {sourceLabel && <Pill>{sourceLabel}</Pill>}
            </div>
            <div className="mt-0.5 flex min-w-0 items-center gap-1.5 text-caption text-fg-2">
              {meta}
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-3">
          <div className="text-end">
            {runtime.installed && runtime.version ? (
              <div className="flex flex-col items-end">
                <span className="font-mono text-body font-medium tabular-nums text-fg-1">
                  {runtime.version}
                </span>
                {hasUpdate && runtime.latest_version && (
                  <span className="mt-0.5 text-caption font-medium text-action-text">
                    {t("appsPage.newVersion", {
                      version: runtime.latest_version,
                    })}
                  </span>
                )}
              </div>
            ) : runtime.broken ? (
              <span className="inline-flex items-center gap-1 text-caption font-medium text-warning-text">
                <AlertTriangle className="h-3.5 w-3.5" />
                {t("appsPage.notRunnable")}
              </span>
            ) : (
              <span className="text-caption text-fg-3">
                {t("common.notInstalled")}
              </span>
            )}
          </div>

          {primaryAction && (
            <div className="flex items-center gap-2 [&>button]:shrink-0">
              {primaryAction}
            </div>
          )}

          <div className="flex w-7 justify-end">
            <DropdownMenu>
              <HoverTip content={t("common.more")}>
                <DropdownMenuTrigger asChild>
                  <Button
                    variant="quiet"
                    size="icon-compact"
                    className="h-7 w-7 opacity-65 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100"
                    aria-label={t("appsPage.baseRuntimes.rowActions", {
                      name: runtime.display_name,
                    })}
                    disabled={isBusy}
                  >
                    <MoreHorizontal className="h-4 w-4" />
                  </Button>
                </DropdownMenuTrigger>
              </HoverTip>
              <DropdownMenuContent align="end">
                {runtime.installed && runtime.upgrade.supported && (
                  <DropdownMenuItem onSelect={() => triggerAction("upgrade")}>
                    <ArrowUpCircle className="mr-2 h-3.5 w-3.5" />
                    {t("settings.toolUpdate")}
                  </DropdownMenuItem>
                )}
                {!runtime.installed && runtime.install.supported && (
                  <DropdownMenuItem onSelect={() => triggerAction("install")}>
                    <Download className="mr-2 h-3.5 w-3.5" />
                    {t("settings.toolInstall")}
                  </DropdownMenuItem>
                )}
                <DropdownMenuItem
                  onSelect={() => setDetailsOpen((open) => !open)}
                >
                  <Terminal className="mr-2 h-3.5 w-3.5" />
                  {detailsOpen
                    ? t("appsPage.baseRuntimes.hideDetails")
                    : t("appsPage.baseRuntimes.showDetails")}
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={handleOpenOfficial}>
                  <ExternalLink className="mr-2 h-3.5 w-3.5" />
                  {t("appsPage.officialDownload")}
                </DropdownMenuItem>
                {runtime.installed && (
                  <>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      className="text-danger-text focus:text-danger-text"
                      onSelect={() => setConfirmingUninstall(true)}
                    >
                      <Trash2 className="mr-2 h-3.5 w-3.5" />
                      {t("settings.toolUninstall")}
                    </DropdownMenuItem>
                  </>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </div>
      </div>

      {hasFooter && (
        <div className="ms-11 mt-2 space-y-2">
          {confirmingUninstall && (
            <div
              role="region"
              aria-label={t("appsPage.baseRuntimes.uninstallConfirmLabel", {
                name: runtime.display_name,
              })}
              className="rounded-control border border-danger/30 bg-danger-soft/70 p-2.5 text-caption"
            >
              {runtime.uninstall.supported ? (
                <div className="space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-medium text-danger-text">
                      {t("appsPage.baseRuntimes.uninstallConfirmText", {
                        name: runtime.display_name,
                      })}
                    </span>
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="neutral"
                        size="compact"
                        onClick={() => setConfirmingUninstall(false)}
                      >
                        {t("common.cancel")}
                      </Button>
                      <Button
                        variant="destructive"
                        size="compact"
                        disabled={isBusy}
                        onClick={() => triggerAction("uninstall")}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        {t("appsPage.baseRuntimes.confirmUninstall")}
                      </Button>
                    </div>
                  </div>
                  {runtime.uninstall.command && (
                    <code className="block overflow-x-auto rounded bg-surface/80 px-2 py-1 font-mono text-[11px] text-fg-2">
                      {runtime.uninstall.command}
                    </code>
                  )}
                </div>
              ) : (
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-medium text-fg-1">
                      {unavailableReasonText(
                        runtime.uninstall.unavailable_reason,
                      ) ?? t("appsPage.baseRuntimes.uninstallManualOnly")}
                    </span>
                    <Button
                      variant="quiet"
                      size="compact"
                      onClick={() => setConfirmingUninstall(false)}
                    >
                      {t("common.close")}
                    </Button>
                  </div>
                  {runtime.uninstall.command && (
                    <div className="flex items-center gap-2">
                      <code className="min-w-0 flex-1 overflow-x-auto rounded bg-surface/80 px-2 py-1 font-mono text-[11px] text-fg-2">
                        {runtime.uninstall.command}
                      </code>
                      <Button
                        variant="neutral"
                        size="compact"
                        onClick={() =>
                          void handleCopyCommand(runtime.uninstall.command)
                        }
                      >
                        <Copy className="h-3 w-3" />
                        {t("common.copy")}
                      </Button>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {actionError && (
            <div className="rounded-control border border-danger/30 bg-danger-soft/70 p-2.5 text-caption">
              <div className="flex items-start justify-between gap-2">
                <p className="min-w-0 flex-1 whitespace-pre-wrap break-words text-danger-text">
                  {actionError}
                </p>
                <div className="flex shrink-0 items-center gap-1">
                  {lastAttemptedAction && (
                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={isBusy}
                      onClick={() => triggerAction(lastAttemptedAction)}
                    >
                      {t("common.retry")}
                    </Button>
                  )}
                  <Button
                    variant="quiet"
                    size="compact"
                    onClick={() => setDetailsOpen(true)}
                  >
                    {t("appsPage.baseRuntimes.manualGuide")}
                  </Button>
                  <Button
                    variant="quiet"
                    size="icon-compact"
                    className="h-6 w-6"
                    aria-label={t("common.close")}
                    onClick={() => controller.clearError(runtime.id)}
                  >
                    <X className="h-3.5 w-3.5" />
                  </Button>
                </div>
              </div>
            </div>
          )}

          {showWarningStrip && (
            <div className="flex flex-wrap items-center gap-2 rounded-control bg-warning-soft px-2.5 py-1.5 text-caption text-warning-text">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              <span className="min-w-0 flex-1">{warningText}</span>
            </div>
          )}

          {detailsOpen && (
            <div className="space-y-2 rounded-control border border-border/70 bg-subtle/50 p-2.5 text-caption">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium text-fg-1">
                  {t("appsPage.baseRuntimes.detailsTitle")}
                </span>
                <div className="flex items-center gap-1.5">
                  <Button
                    variant="neutral"
                    size="compact"
                    onClick={handleOpenOfficial}
                  >
                    <ExternalLink className="h-3 w-3" />
                    {t("appsPage.officialDownload")}
                  </Button>
                  <Button
                    variant="quiet"
                    size="icon-compact"
                    className="h-6 w-6"
                    aria-label={t("appsPage.baseRuntimes.hideDetails")}
                    onClick={() => setDetailsOpen(false)}
                  >
                    <X className="h-3.5 w-3.5" />
                  </Button>
                </div>
              </div>

              {runtime.real_path && runtime.real_path !== runtime.path && (
                <div className="text-fg-2">
                  <span className="text-fg-3">
                    {t("appsPage.baseRuntimes.realPath")}:{" "}
                  </span>
                  <code className="break-all font-mono text-[11px]">
                    {runtime.real_path}
                  </code>
                </div>
              )}

              {runtime.extra_path && (
                <div className="text-fg-2">
                  <span className="text-fg-3">Git Bash: </span>
                  <code className="break-all font-mono text-[11px]">
                    {runtime.extra_path}
                  </code>
                </div>
              )}

              {(
                [
                  {
                    key: "install" as const,
                    label: t("settings.toolInstall"),
                    cap: runtime.install,
                  },
                  {
                    key: "upgrade" as const,
                    label: t("settings.toolUpdate"),
                    cap: runtime.upgrade,
                  },
                  ...(runtime.installed
                    ? [
                        {
                          key: "uninstall" as const,
                          label: t("settings.toolUninstall"),
                          cap: runtime.uninstall,
                        },
                      ]
                    : []),
                ] as const
              ).map(({ key, label, cap }) => {
                const reason = !cap.supported
                  ? unavailableReasonText(cap.unavailable_reason)
                  : null;
                if (!cap.command && !reason) return null;
                return (
                  <div key={key} className="space-y-1">
                    <div className="flex items-center gap-1.5 text-fg-3">
                      <span className="font-medium text-fg-2">{label}</span>
                      {cap.supported ? (
                        <Pill>{cap.method}</Pill>
                      ) : (
                        reason && <span>· {reason}</span>
                      )}
                    </div>
                    {cap.command && (
                      <div className="flex items-center gap-2">
                        <code className="min-w-0 flex-1 overflow-x-auto rounded bg-surface px-2 py-1 font-mono text-[11px] text-fg-1">
                          {cap.command}
                        </code>
                        <Button
                          variant="neutral"
                          size="compact"
                          onClick={() => void handleCopyCommand(cap.command)}
                        >
                          <Copy className="h-3 w-3" />
                          {t("common.copy")}
                        </Button>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function BaseRuntimesSection({
  controller,
  forceExpanded,
  focusedRuntimeId,
}: {
  controller: BaseRuntimesController;
  forceExpanded?: boolean;
  focusedRuntimeId?: BaseRuntimeId | null;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const [initialized, setInitialized] = useState(false);

  useEffect(() => {
    if (!initialized && controller.hasLoaded) {
      setInitialized(true);
      if (controller.hasCoreIssues || controller.isAnyBusy) {
        setExpanded(true);
      }
    }
  }, [initialized, controller.hasLoaded, controller.hasCoreIssues, controller.isAnyBusy]);

  useEffect(() => {
    if (forceExpanded) {
      setExpanded(true);
    }
  }, [forceExpanded]);

  // 首次尚未加载完时不渲染空壳；首次加载后若核心缺失/异常则自动展开，且操作完成后不会突然收起。
  if (!controller.hasLoaded && controller.runtimes.length === 0) {
    return null;
  }

  const missingCoreCount = controller.autoInstallableMissingCore.length;
  const installedCount = controller.runtimes.filter((r) => r.installed).length;

  return (
    <section
      id="base-runtimes-section"
      aria-label={t("appsPage.baseRuntimes.sectionTitle")}
    >
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2 px-1">
        <div className="flex items-center gap-2">
          <SectionTitle title={t("appsPage.baseRuntimes.sectionTitle")} />
          <HelpTip title={t("appsPage.baseRuntimes.sectionTitle")}>
            {t("appsPage.baseRuntimes.helpBody")}
          </HelpTip>
          {controller.coreTotalCount > 0 && (
            <span
              className={cn(
                "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-badge font-medium",
                controller.hasCoreIssues
                  ? "bg-warning-soft text-warning-text"
                  : "bg-emerald-500/10 text-emerald-700 dark:text-emerald-400",
              )}
            >
              {controller.hasCoreIssues ? (
                <AlertTriangle className="h-3 w-3" />
              ) : (
                <CheckCircle2 className="h-3 w-3" />
              )}
              {controller.hasCoreIssues
                ? t("appsPage.baseRuntimes.coreNeedsAttention", {
                    ready: controller.coreReadyCount,
                    total: controller.coreTotalCount,
                  })
                : t("appsPage.baseRuntimes.coreReady", {
                    installed: installedCount,
                    total: controller.runtimes.length,
                  })}
            </span>
          )}
        </div>

        <div className="flex items-center gap-2">
          {missingCoreCount > 0 && (
            <Button
              variant="solid"
              size="compact"
              disabled={controller.isAnyBusy || controller.isLoading}
              onClick={() => {
                setExpanded(true);
                void controller.runInstallMissingCore();
              }}
            >
              {controller.isAnyBusy ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {t("appsPage.baseRuntimes.installMissingCore", {
                count: missingCoreCount,
              })}
            </Button>
          )}
          <Button
            variant="quiet"
            size="compact"
            disabled={controller.isLoading || controller.isAnyBusy}
            onClick={() => void controller.refreshLocal()}
            aria-label={t("appsPage.baseRuntimes.recheck")}
          >
            <RefreshCw
              className={cn(
                "h-3.5 w-3.5",
                controller.isLoading && "animate-spin",
              )}
            />
          </Button>
          <Button
            variant="quiet"
            size="compact"
            aria-expanded={expanded}
            onClick={() => setExpanded((prev) => !prev)}
          >
            {expanded ? t("common.collapse") : t("common.expand")}
            <ChevronDown
              className={cn(
                "h-3.5 w-3.5 transition-transform",
                expanded && "rotate-180",
              )}
            />
          </Button>
        </div>
      </div>

      {controller.loadError && (
        <div className="mb-2 flex items-center justify-between gap-2 rounded-panel border border-danger/30 bg-danger-soft/70 px-3 py-2 text-caption text-danger-text">
          <span>{controller.loadError}</span>
          <Button
            variant="neutral"
            size="compact"
            onClick={() => void controller.refreshLocal()}
          >
            {t("common.retry")}
          </Button>
        </div>
      )}

      {!expanded ? (
        <button
          type="button"
          onClick={() => setExpanded(true)}
          className="flex w-full flex-wrap items-center gap-2 rounded-panel border border-black/[0.07] bg-surface px-4 py-2.5 text-left shadow-v7-card transition-colors hover:bg-subtle/40 dark:border-white/[0.08]"
        >
          {controller.runtimes.map((item) => {
            const hasVersion = Boolean(item.installed && item.version);
            return (
              <span
                key={item.id}
                className="inline-flex items-center gap-1.5 rounded-full border border-border/70 bg-subtle/50 px-2.5 py-1 text-caption text-fg-2"
              >
                <span
                  aria-hidden="true"
                  className={cn(
                    "h-1.5 w-1.5 shrink-0 rounded-full",
                    item.installed && !item.broken && !item.warning_code
                      ? "bg-emerald-500"
                      : item.warning_code || item.broken
                        ? "bg-amber-500"
                        : "bg-fg-3 opacity-45",
                  )}
                />
                <span className="inline-flex items-baseline gap-1.5">
                  <span className="font-medium text-fg-1">
                    {item.display_name}
                  </span>
                  <span
                    className={cn(
                      "text-fg-3",
                      hasVersion && "font-mono tabular-nums",
                    )}
                  >
                    {hasVersion ? item.version : t("common.notInstalled")}
                  </span>
                </span>
              </span>
            );
          })}
        </button>
      ) : (
        <div className="divide-y divide-border/80 overflow-hidden rounded-panel border border-black/[0.07] bg-surface shadow-v7-card dark:border-white/[0.08]">
          {controller.runtimes.map((runtime) => (
            <BaseRuntimeRow
              key={runtime.id}
              runtime={runtime}
              controller={controller}
              defaultDetailsOpen={focusedRuntimeId === runtime.id}
            />
          ))}
        </div>
      )}
    </section>
  );
}
