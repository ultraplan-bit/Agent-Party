import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { CPA_MANAGED_ROUTE_ID } from "@/lib/api/cpa";
import { extractErrorMessage } from "@/utils/errorUtils";
import { logFrontendInfo } from "@/lib/frontendLogger";
import { isOfficialAccount } from "@/utils/providerCapabilities";

export const MODE_SKIP_CONFIRM_KEY = "agent-party-skip-mode-confirm";

export function readSkipModeConfirm(): boolean {
  try {
    return localStorage.getItem(MODE_SKIP_CONFIRM_KEY) === "true";
  } catch {
    return false;
  }
}

export function writeSkipModeConfirm(skip: boolean): void {
  try {
    if (skip) localStorage.setItem(MODE_SKIP_CONFIRM_KEY, "true");
    else localStorage.removeItem(MODE_SKIP_CONFIRM_KEY);
  } catch {
    // 忽略存储异常
  }
}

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
  /** 当前连接的 CPA 网关信息（本地或远程） */
  cpaTarget?: { isRemote: boolean; endpoint: string };
  /** 直连那家：回到直连后默认落到它 */
  directId: string | null;
  /** 能做本地代理默认线路的供应商 */
  eligibleIds: string[];
  /** 默认选中：上次的路由目标，没有就用直连那家 */
  defaultPick: string | null;
  onClose: () => void;
  /** 启用 CPA 网关（非 Desktop 默认传入 `__cpa_managed__`） */
  onEnter: (pick: string) => Promise<void>;
  /** 回到直连（`useProviderId` 见 `exit` 状态） */
  onExit: (useProviderId?: string) => Promise<void>;
  /** 对话框：仍然直连切换 */
  onSwitchDirect: (providerId: string) => void;
}

/**
 * 二态连接模式切换确认框（启用本地代理 / 回到直连 / 需要本地代理）。
 * 出错时就地显示，不关框。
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
  cpaTarget,
  eligibleIds,
  defaultPick,
  onClose,
  onCancel,
  onEnter,
}: ModeDialogProps & {
  state: Extract<ModeDialogState, { kind: "enter" }>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const appName = APP_DISPLAY_NAME[app];
  const isDesktop = app === "claude-desktop";
  const isRemote = cpaTarget?.isRemote === true;
  const endpoint = cpaTarget?.endpoint || "http://127.0.0.1:8317";
  const eligible = providers.filter((p) => eligibleIds.includes(p.id));
  const hasEligible = eligible.length > 0;
  const initialPick = !isDesktop
    ? CPA_MANAGED_ROUTE_ID
    : defaultPick && eligibleIds.includes(defaultPick)
      ? defaultPick
      : (eligible[0]?.id ?? "");
  const [pick, setPick] = useState(initialPick);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [skipNext, setSkipNext] = useState(false);

  useEffect(() => {
    setPick(initialPick);
    setError(null);
    // 每次打开按传进来的预选重置
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  const pickValid =
    !isDesktop || eligible.some((provider) => provider.id === pick);
  useEffect(() => {
    if (pickValid) return;
    if (initialPick !== pick) {
      setPick(initialPick);
    }
  }, [pickValid, initialPick, pick]);

  const notes = isDesktop
    ? [
        t("mode.dialog.desktopRouteNoteModels"),
        t("mode.dialog.desktopRouteNoteRestart", { app: appName }),
        t("mode.dialog.desktopRouteNoteKeepRunning", { app: appName }),
      ]
    : [
        t("cpaGateway.enterDialog.noteFile", {
          file: CLIENT_FILE[app] ?? "",
          endpoint,
          defaultValue: `将 ${CLIENT_FILE[app] ?? "客户端配置"} 指向 ${endpoint}，无需配置任何本地直连供应商。`,
        }),
        t("cpaGateway.enterDialog.noteModel", {
          defaultValue:
            "进入后可直接从 CPA /v1/models 选择默认模型，或按渠道 prefix/ 指定上游渠道；上游池统一在「CPA 渠道」与「认证中心」管理。",
        }),
        isRemote
          ? t("cpaGateway.enterDialog.noteRemote", {
              defaultValue:
                "当前连接远程 CPA，请确保本机网络可访问该远程推理地址；随时可一键切回直连模式。",
            })
          : t("mode.dialog.routeNoteKeepRunning"),
      ];

  const confirm = async () => {
    if (!pick || busy) return;
    logDialog(app, state, `确认，选 ${pick}`);
    setBusy(true);
    setError(null);
    try {
      await onEnter(pick);
      if (skipNext && !isDesktop) writeSkipModeConfirm(true);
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
          {isDesktop
            ? t("mode.dialog.proxyTitle", { app: appName })
            : isRemote
              ? t("cpaGateway.enterDialog.remoteTitle", {
                  app: appName,
                  defaultValue: `将 ${appName} 接入远程 CPA 网关？`,
                })
              : t("cpaGateway.enterDialog.localTitle", {
                  app: appName,
                  defaultValue: `将 ${appName} 接入 CPA 网关？`,
                })}
        </DialogTitle>
        <DialogDescription className="text-body text-fg-2">
          {isDesktop
            ? t("mode.dialog.proxyLead")
            : isRemote
              ? t("cpaGateway.enterDialog.remoteLead", {
                  defaultValue:
                    "请求将直接发往当前已连接的远程 CPA 网关，由远程 CPA 统一调度上游 API Key 渠道与 OAuth 账号池。",
                })
              : t("cpaGateway.enterDialog.localLead", {
                  defaultValue:
                    "请求将发往本机常驻 CPA 网关，由 CPA 统一调度多 Key 渠道、OAuth 账号池与自动故障冷却。",
                })}
        </DialogDescription>
      </div>

      {isDesktop ? (
        <div className="space-y-1.5">
          <label className="text-caption font-semibold text-fg-2">
            {pickLabel}
          </label>
          {hasEligible ? (
            <Select value={pick} onValueChange={setPick} disabled={busy}>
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
      ) : (
        <div className="rounded-control border border-border bg-subtle/60 px-3.5 py-2.5 text-caption">
          <div className="text-fg-3">
            {isRemote
              ? t("cpaGateway.enterDialog.remoteEndpointLabel", {
                  defaultValue: "目标远程 CPA 推理地址",
                })
              : t("cpaGateway.enterDialog.localEndpointLabel", {
                  defaultValue: "目标本地常驻 CPA 地址",
                })}
          </div>
          <div className="mt-0.5 break-all font-mono text-body font-medium text-fg-1">
            {endpoint}
          </div>
        </div>
      )}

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

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        {!isDesktop ? (
          <label className="inline-flex cursor-pointer items-center gap-2 text-caption text-fg-2">
            <input
              type="checkbox"
              className="ui-checkbox"
              checked={skipNext}
              disabled={busy}
              onChange={(event) => setSkipNext(event.target.checked)}
            />
            <span>{t("mode.dialog.skipConfirmNextTime")}</span>
          </label>
        ) : (
          <span />
        )}
        <div className="flex items-center gap-2">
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
            variant="route"
            size="regular"
            disabled={busy || !pick}
            onClick={() => void confirm()}
          >
            {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
            {isDesktop
              ? t("mode.dialog.confirmProxy")
              : isRemote
                ? t("cpaGateway.enterDialog.confirmRemote", {
                    defaultValue: "接入远程 CPA",
                  })
                : t("cpaGateway.enterDialog.confirmLocal", {
                    defaultValue: "接入 CPA 网关",
                  })}
          </Button>
        </div>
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
  const [skipNext, setSkipNext] = useState(false);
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
      if (skipNext && app !== "claude-desktop") writeSkipModeConfirm(true);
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

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        {app !== "claude-desktop" ? (
          <label className="inline-flex cursor-pointer items-center gap-2 text-caption text-fg-2">
            <input
              type="checkbox"
              className="ui-checkbox"
              checked={skipNext}
              disabled={busy}
              onChange={(event) => setSkipNext(event.target.checked)}
            />
            <span>{t("mode.dialog.skipConfirmNextTime")}</span>
          </label>
        ) : (
          <span />
        )}
        <div className="flex items-center gap-2">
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
    </div>
  );
}

function NeedsRouteBody({
  app,
  state,
  providers,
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

  const route = async () => {
    if (busy) return;
    logDialog(app, state, "启用本地代理并使用");
    setBusy(true);
    setError(null);
    try {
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
        {/* Claude Desktop 直连写不进要经代理的卡，后端会拒绝 */}
        {app !== "claude-desktop" && (
          <Button
            variant="neutral"
            size="regular"
            disabled={busy}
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
          disabled={busy}
          onClick={() => void route()}
        >
          {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          {t("mode.dialog.routeAndUse")}
        </Button>
      </div>
    </div>
  );
}
