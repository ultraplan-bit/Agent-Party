import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowLeftRight,
  ArrowUpCircle,
  ChevronDown,
  Download,
  Loader2,
  MoreHorizontal,
  Trash2,
} from "lucide-react";
import type {
  CodexDesktopCliStatus,
  ToolInstallMethod,
  ToolInstallationReport,
} from "@/lib/api/settings";
import type {
  BaseRuntimeId,
  BaseRuntimeStatus,
} from "@/lib/api/baseRuntimes";
import { toast } from "@/lib/toast";
import { isUpdateAvailable } from "@/lib/version";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { CancellableActionButton } from "@/components/ui/cancellable-action-button";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ToolInstallRow } from "@/components/settings/ToolInstallRow";
import { ToolErrorMessage } from "@/components/settings/ToolErrorMessage";
import {
  ENV_BADGE_CONFIG,
  TOOL_APP_IDS,
  toolDisplayName,
  useToolManagement,
  WSL_SHELL_FLAG_OPTIONS,
  WSL_SHELL_OPTIONS,
  type ToolLifecycleAction,
  type ToolName,
} from "../useToolManagement";
import { SOURCE_LABEL, isToolPresent } from "./appRows";
import { AppRow, Pill } from "./AppRow";
import { ToolVersionSelect } from "./ToolVersionSelect";
import type { BaseRuntimesController } from "../runtimes/useBaseRuntimes";

const NPM_ONLY_TOOLS = new Set<ToolName>([
  "codex",
  "gemini",
  "openclaw",
  "pi",
  "dsh",
  "copilot",
  "codebuddy",
]);

function installMethodLabel(
  method: ToolInstallMethod,
  t: (key: string) => string,
): string {
  switch (method) {
    case "official":
      return t("appsPage.installMethod.official");
    case "npm":
      return "npm";
    case "pnpm":
      return "pnpm";
    case "bun":
      return "bun";
    case "volta":
      return "Volta";
  }
}

export function ToolRow({
  tool,
  tools,
  baseRuntimes,
  onFocusBaseRuntime,
  onUninstall,
  expanded,
  onToggleExpanded,
  visibility,
  codexDesktopStatus,
}: {
  tool: ToolName;
  tools: ReturnType<typeof useToolManagement>;
  baseRuntimes?: BaseRuntimesController;
  onFocusBaseRuntime?: (id: BaseRuntimeId) => void;
  onUninstall?: () => void;
  expanded: boolean;
  onToggleExpanded: () => void;
  visibility: React.ReactNode;
  codexDesktopStatus?: CodexDesktopCliStatus;
}) {
  const { t } = useTranslation();
  const info = tools.toolVersionByName.get(tool);
  const report: ToolInstallationReport | undefined =
    tools.installReports?.[tool];
  const defaultInstall =
    report?.installs.find((install) => install.is_path_default) ??
    report?.installs[0];
  const otherInstalls = (report?.installs.length ?? 0) - 1;
  // 「诊断安装冲突」的结果优先（升级后会重新诊断），否则用打开页面时探测到的安装分布
  const installs = tools.toolDiagnostics[tool] ?? report?.installs;

  const availableMethods = report?.install_methods ?? [];
  const currentMethod = report?.current_method ?? null;
  const [selectedMethod, setSelectedMethod] =
    useState<ToolInstallMethod | null>(null);
  const [selectedVersion, setSelectedVersion] = useState<string | null>(null);

  // 安装 / 升级 / 切换完成后，随实际版本或当前安装方式更新自动复位行内待执行选择。
  useEffect(() => {
    setSelectedVersion(null);
    setSelectedMethod(null);
  }, [info?.version, currentMethod]);

  const isVersionLoading =
    Boolean(tools.loadingTools[tool]) ||
    (tools.isLoadingTools && !tools.toolVersionByName.has(tool));
  const isOutdated = isUpdateAvailable(info?.version, info?.latest_version);
  const nodeGap = isOutdated ? info?.update_blocked_by_node : null;
  const broken = Boolean(info?.installed_but_broken);
  const checkError = tools.toolCheckErrors[tool] || info?.error;
  const isBusy = tools.busyTools.has(tool);
  const busyAction = tools.busyTools.get(tool);
  const isCancelling = tools.cancellingTools.has(tool);
  const progress = isBusy ? tools.toolProgress.get(tool) : undefined;
  const canUninstall = isToolPresent(info, report);

  const currentMethodInList = Boolean(
    currentMethod && availableMethods.some((m) => m.id === currentMethod),
  );
  const defaultMethodOption =
    (currentMethodInList
      ? availableMethods.find((m) => m.id === currentMethod)
      : undefined) ?? availableMethods[0];
  const effectiveMethod =
    (selectedMethod
      ? availableMethods.find((m) => m.id === selectedMethod)
      : undefined) ?? defaultMethodOption;
  const methodChanged = Boolean(
    selectedMethod &&
      effectiveMethod &&
      (!info?.version
        ? selectedMethod !== availableMethods[0]?.id
        : selectedMethod !== currentMethod),
  );
  const hasCustomVersion = selectedVersion !== null;

  const canConfigureRow =
    !isVersionLoading && !broken && !checkError && availableMethods.length > 0;
  const canSwitchInstalledMethod = !info?.version || currentMethodInList;
  const showMethodSelect =
    canConfigureRow && canSwitchInstalledMethod && availableMethods.length > 1;
  const canSelectVersion = Boolean(
    canConfigureRow &&
      canSwitchInstalledMethod &&
      effectiveMethod?.supports_version,
  );
  const showOnlyLatestHint = Boolean(
    !info?.version &&
      canConfigureRow &&
      effectiveMethod &&
      !effectiveMethod.supports_version &&
      availableMethods.some((m) => m.supports_version),
  );

  const actionKind: "install" | "update" | "switch" | null =
    busyAction === "install"
      ? "install"
      : busyAction === "update"
        ? "update"
        : isVersionLoading || broken || checkError
          ? null
          : !info?.version
            ? "install"
            : methodChanged
              ? "install"
              : hasCustomVersion
                ? selectedVersion === "latest" && isOutdated
                  ? "update"
                  : "switch"
                : isOutdated && !nodeGap
                  ? "update"
                  : null;

  const handleMethodChange = (value: string) => {
    const nextId = value as ToolInstallMethod;
    const nextOption = availableMethods.find((m) => m.id === nextId);
    const isDefault = info?.version
      ? nextId === currentMethod
      : nextId === availableMethods[0]?.id;
    setSelectedMethod(isDefault ? null : nextId);
    if (!nextOption?.supports_version) {
      setSelectedVersion(null);
    }
  };

  const nodeRuntime = baseRuntimes?.runtimeById.get("node");
  const gitRuntime = baseRuntimes?.runtimeById.get("git");
  const pnpmRuntime = baseRuntimes?.runtimeById.get("pnpm");
  const bunRuntime = baseRuntimes?.runtimeById.get("bun");

  type PrereqPrompt = {
    id: BaseRuntimeId;
    runtime: BaseRuntimeStatus;
    message: string;
    installLabel: string;
    blocking: boolean;
  };

  const resolvePrereqPrompt = (): PrereqPrompt | null => {
    if (isVersionLoading || info?.env_type === "wsl" || !baseRuntimes) {
      return null;
    }
    const installingOrSwitching =
      !info?.version || methodChanged || actionKind === "install";

    if (
      tool === "claude" &&
      gitRuntime &&
      gitRuntime.platform === "windows" &&
      (!gitRuntime.installed || gitRuntime.warning_code === "git_bash_missing")
    ) {
      return {
        id: "git",
        runtime: gitRuntime,
        message: t("appsPage.baseRuntimes.claudeNeedsGitBash"),
        installLabel: t("appsPage.baseRuntimes.installGit"),
        blocking: !info?.version,
      };
    }

    if (installingOrSwitching) {
      const methodId = effectiveMethod?.id;
      if (methodId === "pnpm" && pnpmRuntime?.installed === false) {
        return {
          id: "pnpm",
          runtime: pnpmRuntime,
          message: t("appsPage.baseRuntimes.toolNeedsPnpm"),
          installLabel: t("appsPage.baseRuntimes.installPnpm"),
          blocking: true,
        };
      }
      if (methodId === "bun" && bunRuntime?.installed === false) {
        return {
          id: "bun",
          runtime: bunRuntime,
          message: t("appsPage.baseRuntimes.toolNeedsBun"),
          installLabel: t("appsPage.baseRuntimes.installBun"),
          blocking: true,
        };
      }
      const usesNpm =
        methodId === "npm" ||
        (!methodId &&
          (NPM_ONLY_TOOLS.has(tool) ||
            (tool === "opencode" && nodeRuntime?.platform === "windows")));
      if (
        usesNpm &&
        nodeRuntime &&
        (!nodeRuntime.installed || nodeRuntime.warning_code === "npm_missing")
      ) {
        return {
          id: "node",
          runtime: nodeRuntime,
          message: t("appsPage.baseRuntimes.toolNeedsNode"),
          installLabel: t("appsPage.baseRuntimes.installNode"),
          blocking: true,
        };
      }
    }

    if (tool === "dsh" && info?.version && pnpmRuntime?.installed === false) {
      return {
        id: "pnpm",
        runtime: pnpmRuntime,
        message: t("appsPage.baseRuntimes.dshNeedsPnpm"),
        installLabel: t("appsPage.baseRuntimes.installPnpm"),
        blocking: false,
      };
    }

    return null;
  };

  const prereqPrompt = resolvePrereqPrompt();

  const handleTriggerAction = () => {
    if (!actionKind) return;
    if (actionKind === "install" && prereqPrompt?.blocking) {
      toast.warning(
        t("appsPage.baseRuntimes.installBlockedTitle", {
          tool: toolDisplayName(tool),
          runtime: prereqPrompt.runtime.display_name,
        }),
        {
          description: prereqPrompt.message,
          closeButton: true,
        },
      );
      onFocusBaseRuntime?.(prereqPrompt.id);
      return;
    }
    const lifecycleAction: Exclude<ToolLifecycleAction, "uninstall"> =
      actionKind === "install" ? "install" : "update";
    const explicitMethod = methodChanged ? effectiveMethod?.id ?? null : null;
    const explicitVersion =
      hasCustomVersion && effectiveMethod?.supports_version
        ? selectedVersion
        : null;
    if (explicitMethod || explicitVersion) {
      void tools.handleRunToolAction([tool], lifecycleAction, {
        ...(explicitMethod ? { installMethod: explicitMethod } : {}),
        ...(explicitVersion ? { targetVersion: explicitVersion } : {}),
      });
    } else {
      void tools.handleRunToolAction([tool], lifecycleAction);
    }
  };

  const sourceLabel =
    defaultInstall && !(showMethodSelect && currentMethod)
      ? SOURCE_LABEL[defaultInstall.source]
      : undefined;
  const envBadge =
    info?.env_type === "wsl" && ENV_BADGE_CONFIG.wsl
      ? `${t(ENV_BADGE_CONFIG.wsl.labelKey)}${info.wsl_distro ? ` · ${info.wsl_distro}` : ""}`
      : null;

  const methodSelect = showMethodSelect && effectiveMethod ? (
    <Select
      value={effectiveMethod.id}
      onValueChange={handleMethodChange}
      disabled={isVersionLoading || isBusy}
    >
      <SelectTrigger
        size="sm"
        aria-label={t("appsPage.installMethod.label", {
          name: toolDisplayName(tool),
        })}
        className={cn(
          "h-7 w-auto min-w-[76px] text-caption",
          methodChanged && "border-action-text/50 text-action-text",
        )}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent align="end">
        {availableMethods.map((option) => (
          <SelectItem key={option.id} value={option.id}>
            {installMethodLabel(option.id, t)}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  ) : null;

  const versionSelect = canSelectVersion ? (
    <ToolVersionSelect
      toolLabel={toolDisplayName(tool)}
      currentVersion={info?.version ?? null}
      latestVersion={info?.latest_version ?? null}
      selectedVersion={selectedVersion}
      onSelectVersion={setSelectedVersion}
      versionList={tools.availableVersions[tool]}
      isLoading={Boolean(tools.loadingAvailableVersions[tool])}
      error={tools.availableVersionsErrors[tool]}
      onLoadVersions={(force) =>
        void tools.loadToolAvailableVersions(tool, { force })
      }
      disabled={isVersionLoading || isBusy}
    />
  ) : showOnlyLatestHint ? (
    <HoverTip content={t("appsPage.versionOnlyLatestHint")}>
      <span className="inline-flex h-7 items-center rounded-control border border-border/80 bg-subtle/50 px-2 text-caption text-fg-3">
        {t("appsPage.versionLatest")}
      </span>
    </HoverTip>
  ) : null;

  const version = isVersionLoading ? (
    <span
      role="status"
      aria-label={t("common.loading")}
      className="inline-flex justify-end"
    >
      <Loader2 className="h-4 w-4 animate-spin text-fg-3" />
    </span>
  ) : info?.version ? (
    <div className="flex flex-col items-end">
      <div className="flex items-center gap-1.5">
        {methodSelect}
        {versionSelect ?? (
          <div className="font-mono text-body font-medium tabular-nums text-fg-1">
            {info.version}
          </div>
        )}
      </div>
      {hasCustomVersion ? (
        <div className="mt-0.5 text-caption text-fg-3">
          {t("appsPage.versionCurrentHint", { version: info.version })}
        </div>
      ) : (
        isOutdated &&
        info.latest_version && (
          <div className="mt-0.5 text-caption font-medium text-action-text">
            {t("appsPage.newVersion", { version: info.latest_version })}
          </div>
        )
      )}
    </div>
  ) : broken ? (
    <span className="inline-flex items-center gap-1 text-caption font-medium text-warning-text">
      <AlertTriangle className="h-3.5 w-3.5" />
      {t("appsPage.notRunnable")}
    </span>
  ) : methodSelect || versionSelect ? (
    <div className="flex items-center gap-1.5">
      {methodSelect}
      {versionSelect}
    </div>
  ) : (
    <span className="text-caption text-fg-3">
      {t(checkError ? "common.unknown" : "common.notInstalled")}
    </span>
  );

  const actionButton = actionKind ? (
    isBusy && busyAction !== "uninstall" ? (
      <CancellableActionButton
        busyLabel={
          progress?.stage === "queued"
            ? t("appsPage.toolQueuedShort", { defaultValue: "Queued" })
            : busyAction === "install"
              ? t("appsPage.baseRuntimes.installing")
              : t("appsPage.baseRuntimes.upgrading")
        }
        cancelling={isCancelling}
        onCancel={() => void tools.handleCancelToolAction(tool)}
      />
    ) : (
      <Button
        variant={actionKind === "update" || actionKind === "switch" ? "solid" : "neutral"}
        size="compact"
        onClick={handleTriggerAction}
        disabled={isVersionLoading || isBusy}
        aria-busy={isBusy}
      >
        {actionKind === "install" ? (
          <Download className="h-3.5 w-3.5" />
        ) : actionKind === "switch" ? (
          <ArrowLeftRight className="h-3.5 w-3.5" />
        ) : (
          <ArrowUpCircle className="h-3.5 w-3.5" />
        )}
        {actionKind === "install"
          ? t("settings.toolInstall")
          : actionKind === "switch"
            ? t("appsPage.switchVersion")
            : t("settings.toolUpdate")}
      </Button>
    )
  ) : null;

  const installHint = t(`appsPage.installHint.${tool}`, { defaultValue: "" });
  // 执行期间副行换成进度：排队中，或已用时间 + 命令最新一行输出
  const progressMeta =
    progress?.stage === "queued" ? (
      <span className="truncate">{t("appsPage.toolQueued")}</span>
    ) : progress?.stage === "running" ? (
      <>
        <ElapsedTime since={progress.startedAt} />
        {progress.line && (
          <span className="min-w-0 truncate font-mono" title={progress.line}>
            {progress.line}
          </span>
        )}
      </>
    ) : null;
  const meta = progressMeta ? (
    progressMeta
  ) : defaultInstall ? (
    <>
      <span className="min-w-0 truncate font-mono" title={defaultInstall.path}>
        {defaultInstall.path}
      </span>
      {otherInstalls > 0 && (
        <button
          type="button"
          onClick={onToggleExpanded}
          aria-expanded={expanded}
          className="inline-flex shrink-0 items-center gap-0.5 font-medium text-warning-text hover:underline"
        >
          {t("appsPage.otherInstalls", { count: otherInstalls })}
          <ChevronDown
            className={cn(
              "h-3 w-3 transition-transform",
              expanded && "rotate-180",
            )}
          />
        </button>
      )}
    </>
  ) : !info?.version && !isVersionLoading ? (
    <span className="truncate" title={installHint}>
      {installHint}
    </span>
  ) : null;
  const rowMeta =
    tool === "codex" && codexDesktopStatus?.installed ? (
      <div className="flex flex-col items-start gap-0.5">
        {meta}
        <span className="text-caption text-fg-2">
          {t("appsPage.codexDesktopBundledCli")}
          {codexDesktopStatus.version && (
            <span className="ms-1 font-mono tabular-nums">
              {codexDesktopStatus.version}
            </span>
          )}
        </span>
      </div>
    ) : (
      meta
    );

  const wslControls =
    info?.env_type === "wsl" ? (
      <div className="flex items-center gap-2 text-caption text-fg-2">
        <span>Shell</span>
        <Select
          value={tools.wslShellByTool[tool]?.wslShell || "auto"}
          onValueChange={(value) =>
            void tools.handleToolShellChange(tool, value)
          }
          disabled={isVersionLoading || isBusy}
        >
          <SelectTrigger className="h-7 w-[82px] text-caption">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">{t("common.auto")}</SelectItem>
            {WSL_SHELL_OPTIONS.map((shell) => (
              <SelectItem key={shell} value={shell}>
                {shell}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <span>{t("appsPage.wslFlag")}</span>
        <Select
          value={tools.wslShellByTool[tool]?.wslShellFlag || "auto"}
          onValueChange={(value) =>
            void tools.handleToolShellFlagChange(tool, value)
          }
          disabled={isVersionLoading || isBusy}
        >
          <SelectTrigger className="h-7 w-[82px] text-caption">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">{t("common.auto")}</SelectItem>
            {WSL_SHELL_FLAG_OPTIONS.map((flag) => (
              <SelectItem key={flag} value={flag}>
                {flag}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
    ) : null;

  const errorLine =
    !isVersionLoading && checkError ? (
      <ToolErrorMessage message={checkError} />
    ) : null;

  const isNodeBusy = Boolean(baseRuntimes?.busyRuntimes.has("node"));
  const isPrereqBusy = Boolean(
    prereqPrompt && baseRuntimes?.busyRuntimes.has(prereqPrompt.id),
  );

  const nodeLine =
    !isVersionLoading && nodeGap ? (
      <div className="flex flex-wrap items-center gap-2 text-caption text-warning-text">
        <span className="flex min-w-0 flex-1 items-start gap-1">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>
            {t("appsPage.updateNeedsNode", {
              version: info?.latest_version,
              required: nodeGap.required,
              current: nodeGap.current,
            })}
          </span>
        </span>
        {baseRuntimes && nodeRuntime && (
          <Button
            variant="neutral"
            size="compact"
            disabled={isNodeBusy}
            onClick={() => {
              if (nodeRuntime.upgrade.supported) {
                void baseRuntimes.runAction("node", "upgrade");
              } else {
                onFocusBaseRuntime?.("node");
              }
            }}
          >
            {isNodeBusy ? (
              <Loader2 className="h-3 w-3 animate-spin" />
            ) : (
              <ArrowUpCircle className="h-3 w-3" />
            )}
            {nodeRuntime.upgrade.supported
              ? t("appsPage.baseRuntimes.upgradeNode")
              : t("appsPage.baseRuntimes.upgradeGuide")}
          </Button>
        )}
      </div>
    ) : null;

  const prereqLine =
    prereqPrompt && baseRuntimes ? (
      <div className="flex flex-wrap items-center gap-2 text-caption text-warning-text">
        <span className="flex min-w-0 flex-1 items-start gap-1">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>{prereqPrompt.message}</span>
        </span>
        <Button
          variant="neutral"
          size="compact"
          disabled={isPrereqBusy}
          onClick={() => {
            if (prereqPrompt.runtime.install.supported) {
              void baseRuntimes.runAction(prereqPrompt.id, "install");
            } else {
              onFocusBaseRuntime?.(prereqPrompt.id);
            }
          }}
        >
          {isPrereqBusy ? (
            <Loader2 className="h-3 w-3 animate-spin" />
          ) : (
            <Download className="h-3 w-3" />
          )}
          {prereqPrompt.runtime.install.supported
            ? prereqPrompt.installLabel
            : t("appsPage.baseRuntimes.manualGuide")}
        </Button>
      </div>
    ) : null;

  const conflictList =
    expanded && installs && installs.length > 1 ? (
      <div className="space-y-1.5 rounded-control bg-warning-soft p-2.5">
        <div className="text-caption font-medium text-warning-text">
          {t("appsPage.installsFound", { count: installs.length })}
        </div>
        <ul className="space-y-1">
          {installs.map((install) => (
            <li key={install.path}>
              <ToolInstallRow inst={install} />
            </li>
          ))}
        </ul>
      </div>
    ) : null;

  const footer =
    wslControls || errorLine || nodeLine || prereqLine || conflictList ? (
      <div className="space-y-2">
        {errorLine}
        {nodeLine}
        {prereqLine}
        {wslControls}
        {conflictList}
      </div>
    ) : undefined;

  return (
    <AppRow
      app={TOOL_APP_IDS[tool]}
      name={
        <>
          <span className="truncate">{toolDisplayName(tool)}</span>
          {sourceLabel && <Pill>{sourceLabel}</Pill>}
          {envBadge && <Pill>{envBadge}</Pill>}
        </>
      }
      meta={rowMeta}
      version={version}
      action={actionButton}
      visibility={visibility}
      menu={
        onUninstall &&
        (canUninstall || busyAction === "uninstall") && (
          <DropdownMenu>
            <HoverTip content={t("common.more")}>
              <DropdownMenuTrigger asChild>
                <Button
                  variant="quiet"
                  size="icon-compact"
                  aria-label={t("appPage.moreActions", {
                    name: toolDisplayName(tool),
                  })}
                  disabled={isVersionLoading || isBusy}
                  aria-busy={busyAction === "uninstall"}
                >
                  {busyAction === "uninstall" ? (
                    <Loader2 className="h-4 w-4 animate-spin" />
                  ) : (
                    <MoreHorizontal className="h-4 w-4" strokeWidth={1.5} />
                  )}
                </Button>
              </DropdownMenuTrigger>
            </HoverTip>
            <DropdownMenuContent align="end" className="min-w-[160px]">
              <DropdownMenuItem
                onSelect={onUninstall}
                className="text-danger-text focus:text-danger-text"
              >
                <Trash2 className="h-3.5 w-3.5" />
                {t("settings.toolUninstall")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )
      }
      footer={footer}
    />
  );
}

function formatElapsed(ms: number) {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}`
    : `${minutes}:${seconds}`;
}

function ElapsedTime({ since }: { since: number }) {
  const { t } = useTranslation();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <span className="shrink-0 tabular-nums">
      {t("appsPage.toolElapsed", { time: formatElapsed(now - since) })}
    </span>
  );
}
