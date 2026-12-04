import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { CpaCoreStatus } from "@/lib/api/cpa";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { extractErrorMessage } from "@/utils/errorUtils";
import { logFrontendInfo } from "@/lib/frontendLogger";
import { isOfficialAccount } from "@/utils/providerCapabilities";
import { CpaInstallBanner } from "./CpaInstallBanner";

/** 本地代理改写的客户端文件（确认框里写明，用默认位置）。 */
const CLIENT_FILE: Partial<Record<AppId, string>> = {
  claude: "~/.claude/settings.json",
  codex: "~/.codex/config.toml",
  gemini: "~/.gemini/.env",
  grokbuild: "~/.grok/config.toml",
};

export type ModeDialogState =
  | { kind: "enter" }
  /** 回到直连；`useProviderId` 不为空时回到直连后改用这家 */
  | { kind: "exit"; useProviderId?: string }
  | { kind: "needsRoute"; providerId: string; reason: string };

export interface ModeDialogCpaInstall {
  status?: CpaCoreStatus;
  installing: boolean;
  error: unknown;
  onInstall: () => Promise<CpaCoreStatus>;
}

/** 框里的选择写进日志：取消、仍然直连切换、启用本地代理在日志里分得清。 */
function logDialog(app: AppId, state: ModeDialogState, choice: string) {
  const subject =
    state.kind === "enter"
      ? "启用本地代理确认框"
      : state.kind === "exit"
        ? "回到直连确认框"
        : `「${state.providerId} 需要本地代理」确认框`;
  logFrontendInfo(`[MODE] ${app} ${subject}：${choice}`);
}

interface ModeDialogProps {
  app: AppId;
  state: ModeDialogState | null;
  active: AppMode;
  providers: Provider[];
  /** 直连那家：回到直连后默认落到它 */
  directId: string | null;
  /** 能做本地代理默认线路的供应商 */
  eligibleIds: string[];
  /** 默认选中：上次的路由目标，没有就用直连那家 */
  defaultPick: string | null;
  /** 未安装 CPA 内核时，提供就地安装引导 */
  cpaInstall?: ModeDialogCpaInstall;
  onClose: () => void;
  /** 启用本地代理（选中默认线路） */
  onEnter: (pick: string) => Promise<void>;
  /** 回到直连（`useProviderId` 见 `exit` 状态） */
  onExit: (useProviderId?: string) => Promise<void>;
  /** 对话框：仍然直连切换 */
  onSwitchDirect: (providerId: string) => void;
}

/**
 * 二态连接模式切换确认框（启用本地代理 / 回到直连 / 需要本地代理）。
 * 出错时就地显示，不关框；未安装 CPA 内核时就地提供一键安装。
 */
export function ModeDialog(props: ModeDialogProps) {
  const { app, state, onClose } = props;

  useEffect(() => {
    if (state) logDialog(app, state, "弹出");
  }, [app, state]);

  const cancel = () => {
    if (state) logDialog(app, state, "取消");
    onClose();
  };

  return (
    <Dialog open={state !== null} onOpenChange={(open) => !open && cancel()}>
      {state && (
        <DialogContent
          zIndex="alert"
          className="max-w-[480px] gap-0 overflow-y-auto rounded-dialog border-border bg-surface p-6 shadow-v7-lg sm:rounded-dialog"
        >
          {state.kind === "enter" ? (
            <EnterBody {...props} state={state} onCancel={cancel} />
          ) : state.kind === "exit" ? (
            <ExitBody {...props} state={state} onCancel={cancel} />
          ) : (
            <NeedsRouteBody {...props} state={state} onCancel={cancel} />
          )}
        </DialogContent>
      )}
    </Dialog>
  );
}

function EnterBody({
  app,
  state,
  providers,
  eligibleIds,
  defaultPick,
  cpaInstall,
  onClose,
  onCancel,
  onEnter,
}: ModeDialogProps & {
  state: Extract<ModeDialogState, { kind: "enter" }>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const appName = APP_DISPLAY_NAME[app];
  const eligible = providers.filter((p) => eligibleIds.includes(p.id));
  const hasEligible = eligible.length > 0;
  const initialPick =
    defaultPick && eligibleIds.includes(defaultPick)
      ? defaultPick
      : (eligible[0]?.id ?? "");
  const [pick, setPick] = useState(initialPick);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [installedInDialog, setInstalledInDialog] = useState(false);

  useEffect(() => {
    setPick(initialPick);
    setError(null);
    setInstalledInDialog(false);
    // 每次打开按传进来的预选重置
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  const pickValid = eligible.some((provider) => provider.id === pick);
  useEffect(() => {
    if (pickValid) return;
    if (initialPick !== pick) {
      setPick(initialPick);
    }
  }, [pickValid, initialPick, pick]);

  const cpaMissing =
    cpaInstall?.status?.installed === false && !installedInDialog;
  const cpaSupported = Boolean(cpaInstall?.status?.platformSupported);
  const canInstallAndEnable = cpaMissing && cpaSupported && hasEligible;
  const canInstallOnly = cpaMissing && cpaSupported && !hasEligible;
  const cpaBlocked = cpaMissing && !cpaSupported;
  const working = busy || Boolean(cpaInstall?.installing);
  const notes =
    app === "claude-desktop"
      ? [
          t("mode.dialog.desktopRouteNoteModels"),
          t("mode.dialog.desktopRouteNoteRestart", { app: appName }),
          t("mode.dialog.desktopRouteNoteKeepRunning", { app: appName }),
        ]
      : [
          t("mode.dialog.routeNoteFile", {
            file: CLIENT_FILE[app] ?? "",
          }),
          t("mode.dialog.proxyNoteSwitch"),
          t("mode.dialog.routeNoteKeepRunning"),
        ];

  const installCoreOnly = async () => {
    if (!canInstallOnly || !cpaInstall || working) return;
    logDialog(app, state, "无可用供应商时仅安装 CPA 内核");
    setBusy(true);
    setError(null);
    try {
      const installedStatus = await cpaInstall.onInstall();
      if (!installedStatus?.installed) {
        setError(t("cpaCore.failed"));
        return;
      }
      setInstalledInDialog(true);
    } catch (err) {
      setError(extractErrorMessage(err) || t("common.unknown"));
    } finally {
      setBusy(false);
    }
  };

  const confirm = async () => {
    if (!pick || working || cpaBlocked) return;
    logDialog(
      app,
      state,
      canInstallAndEnable
        ? `一键安装内核并开启，选 ${pick}`
        : `确认，选 ${pick}`,
    );
    setBusy(true);
    setError(null);
    try {
      if (canInstallAndEnable && cpaInstall) {
        const installedStatus = await cpaInstall.onInstall();
        if (!installedStatus?.installed) {
          setError(t("cpaCore.failed"));
          return;
        }
      }
      await onEnter(pick);
      onClose();
    } catch (err) {
      setError(extractErrorMessage(err) || t("common.unknown"));
    } finally {
      setBusy(false);
    }
  };

  const pickLabel = t("mode.dialog.proxyDefaultProvider");
  const optionLabel = (provider: Provider) =>
    isOfficialAccount(app, provider)
      ? t("mode.dialog.officialOption", { name: provider.name })
      : provider.name;

  return (
    <div className="space-y-4">
      <div className="space-y-1">
        <DialogTitle className="text-title">
          {t("mode.dialog.proxyTitle", { app: appName })}
        </DialogTitle>
        <DialogDescription className="text-body text-fg-2">
          {t("mode.dialog.proxyLead")}
        </DialogDescription>
      </div>

      {cpaMissing && cpaInstall?.status && (
        <CpaInstallBanner
          status={cpaInstall.status}
          installing={Boolean(cpaInstall.installing) || (busy && cpaMissing)}
          error={null}
          showAction={canInstallOnly}
          body={
            canInstallOnly ? t("mode.cpaMissing.bodyInstallOnly") : undefined
          }
          onInstall={canInstallOnly ? () => void installCoreOnly() : undefined}
        />
      )}

      {!cpaMissing && installedInDialog && !hasEligible && (
        <Notice tone="route" title={t("mode.dialog.cpaInstalledTitle")}>
          {t("mode.dialog.cpaInstalledBody")}
        </Notice>
      )}

      <div className="space-y-1.5">
        <label className="text-caption font-semibold text-fg-2">
          {pickLabel}
        </label>
        {hasEligible ? (
          <Select value={pick} onValueChange={setPick} disabled={working}>
            <SelectTrigger className="h-9" aria-label={pickLabel}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent className="z-[70]">
              {eligible.map((provider) => (
                <SelectItem key={provider.id} value={provider.id}>
                  {optionLabel(provider)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        ) : (
          <p className="m-0 rounded-control border border-border bg-subtle px-3 py-2 text-caption text-fg-2">
            {providers.length === 0
              ? t("mode.dialog.noEligibleEmpty")
              : t("mode.dialog.noEligibleAllBlocked")}
          </p>
        )}
      </div>

      <ul className="space-y-1.5 rounded-panel bg-subtle px-4 py-3 text-caption text-fg-2">
        {notes.map((note) => (
          <li key={note} className="flex gap-2">
            <span aria-hidden="true">·</span>
            <span>{note}</span>
          </li>
        ))}
      </ul>

      {error && (
        <p
          role="alert"
          className="rounded-control bg-danger-soft px-3 py-2 text-caption text-danger-text"
        >
          {error}
        </p>
      )}

      <div className="flex flex-wrap justify-end gap-2 pt-1">
        <Button
          variant="neutral"
          size="regular"
          autoFocus
          disabled={working}
          onClick={onCancel}
        >
          {t("common.cancel")}
        </Button>
        <Button
          variant="route"
          size="regular"
          disabled={working || !pick || cpaBlocked}
          onClick={() => void confirm()}
        >
          {hasEligible && working && (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          )}
          {hasEligible && cpaInstall?.installing
            ? t("cpaCore.installing")
            : canInstallAndEnable
              ? t("mode.dialog.installAndEnableProxy")
              : t("mode.dialog.confirmProxy")}
        </Button>
      </div>
    </div>
  );
}

function ExitBody({
  app,
  state,
  active,
  providers,
  directId,
  onClose,
  onCancel,
  onExit,
}: ModeDialogProps & {
  state: Extract<ModeDialogState, { kind: "exit" }>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const appName = APP_DISPLAY_NAME[app];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const targetId = state.useProviderId ?? directId;
  const provider =
    providers.find((p) => p.id === targetId)?.name ?? t("mode.noProvider");

  // Claude Desktop 没有单个配置文件可指，也没有故障转移队列和路由设置
  const notes =
    app === "claude-desktop"
      ? [
          t("mode.dialog.desktopRouteNoteRestart", { app: appName }),
          active === "stack"
            ? t("mode.dialog.desktopLeaveStackNote")
            : t("mode.dialog.desktopExitNoteRouteKept"),
        ]
      : [
          t("mode.dialog.exitNoteFile", {
            file: CLIENT_FILE[app] ?? "",
            provider,
          }),
          active === "stack"
            ? t("mode.dialog.leaveStackNote")
            : t("mode.dialog.exitNoteRouteKept"),
        ];

  const confirm = async () => {
    if (busy) return;
    logDialog(app, state, `确认，落到 ${targetId ?? "（无）"}`);
    setBusy(true);
    setError(null);
    try {
      await onExit(state.useProviderId);
      onClose();
    } catch (err) {
      setError(extractErrorMessage(err) || t("common.unknown"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="space-y-1">
        <DialogTitle className="text-title">
          {t("mode.dialog.exitTitle", {
            app: appName,
            from: t("mode.names.proxy"),
          })}
        </DialogTitle>
        <DialogDescription className="text-body text-fg-2">
          {t("mode.dialog.exitLead", { app: appName, provider })}
        </DialogDescription>
      </div>

      <ul className="space-y-1.5 rounded-panel bg-subtle px-4 py-3 text-caption text-fg-2">
        {notes.map((note) => (
          <li key={note} className="flex gap-2">
            <span aria-hidden="true">·</span>
            <span>{note}</span>
          </li>
        ))}
      </ul>

      {error && (
        <p
          role="alert"
          className="rounded-control bg-danger-soft px-3 py-2 text-caption text-danger-text"
        >
          {error}
        </p>
      )}

      <div className="flex flex-wrap justify-end gap-2 pt-1">
        <Button
          variant="neutral"
          size="regular"
          autoFocus
          disabled={busy}
          onClick={onCancel}
        >
          {t("common.cancel")}
        </Button>
        <Button
          variant="direct"
          size="regular"
          disabled={busy}
          onClick={() => void confirm()}
        >
          {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          {t("mode.dialog.confirmDirect")}
        </Button>
      </div>
    </div>
  );
}

function NeedsRouteBody({
  app,
  state,
  providers,
  cpaInstall,
  onClose,
  onCancel,
  onEnter,
  onSwitchDirect,
}: ModeDialogProps & {
  state: Extract<ModeDialogState, { kind: "needsRoute" }>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const provider = providers.find((p) => p.id === state.providerId);
  const name = provider?.name ?? state.providerId;
  const cpaMissing = cpaInstall?.status?.installed === false;
  const canInstallAndEnable =
    cpaMissing && Boolean(cpaInstall?.status?.platformSupported);
  const cpaBlocked = cpaMissing && !canInstallAndEnable;
  const working = busy || Boolean(cpaInstall?.installing);

  const route = async () => {
    if (cpaBlocked || working) return;
    logDialog(
      app,
      state,
      canInstallAndEnable ? "安装内核并启用本地代理" : "启用本地代理并使用",
    );
    setBusy(true);
    setError(null);
    try {
      if (canInstallAndEnable && cpaInstall) {
        const installedStatus = await cpaInstall.onInstall();
        if (!installedStatus?.installed) {
          setError(t("cpaCore.failed"));
          return;
        }
      }
      await onEnter(state.providerId);
      onClose();
    } catch (err) {
      setError(extractErrorMessage(err) || t("common.unknown"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="space-y-1">
        <DialogTitle className="text-title">
          {t("mode.dialog.needsRouteTitle", { provider: name })}
        </DialogTitle>
        <DialogDescription className="text-body text-fg-2">
          {t("mode.dialog.needsRouteLead", {
            provider: name,
            reason: state.reason,
            app: APP_DISPLAY_NAME[app],
          })}
        </DialogDescription>
      </div>

      {cpaMissing && cpaInstall?.status && (
        <CpaInstallBanner
          status={cpaInstall.status}
          installing={cpaInstall.installing}
          error={null}
          showAction={false}
        />
      )}

      {error && (
        <p
          role="alert"
          className="rounded-control bg-danger-soft px-3 py-2 text-caption text-danger-text"
        >
          {error}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2 pt-1">
        <Button
          variant="neutral"
          size="regular"
          autoFocus
          disabled={working}
          onClick={onCancel}
        >
          {t("common.cancel")}
        </Button>
        {/* Claude Desktop 直连写不进要经代理的卡，后端会拒绝 */}
        {app !== "claude-desktop" && (
          <Button
            variant="neutral"
            size="regular"
            disabled={working}
            onClick={() => {
              logDialog(app, state, "仍然直连切换");
              onClose();
              onSwitchDirect(state.providerId);
            }}
          >
            {t("mode.dialog.switchAnyway")}
          </Button>
        )}
        <Button
          variant="route"
          size="regular"
          disabled={working || cpaBlocked}
          onClick={() => void route()}
        >
          {working && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          {cpaInstall?.installing
            ? t("cpaCore.installing")
            : canInstallAndEnable
              ? t("mode.dialog.installAndRouteUse")
              : t("mode.dialog.routeAndUse")}
        </Button>
      </div>
    </div>
  );
}
