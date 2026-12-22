import { memo } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  ExternalLink,
  Loader2,
  SlidersHorizontal,
  Square,
  Terminal,
  X,
} from "lucide-react";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { isSessionAppId } from "../utils";
import type { HandoffRunState } from "./useSessionHandoff";

export interface SessionHandoffBannerProps {
  state: HandoffRunState;
  onDismiss: () => void;
  onCancel: () => void;
  onCopy: (text: string, message: string) => void;
  onLaunchTerminal: (resumeCommand: string) => void;
  onOpenNewSession: (providerId: string, sessionId: string) => void;
  onOpenPreview: () => void;
}

export const SessionHandoffBanner = memo(function SessionHandoffBanner({
  state,
  onDismiss,
  onCancel,
  onCopy,
  onLaunchTerminal,
  onOpenNewSession,
  onOpenPreview,
}: SessionHandoffBannerProps) {
  const { t } = useTranslation();

  if (state.phase === "idle") return null;

  const targetName = (id: string) =>
    isSessionAppId(id) ? APP_DISPLAY_NAME[id] : id;

  if (state.phase === "running") {
    return (
      <div
        role="status"
        className="flex shrink-0 flex-col gap-2 border-b border-border bg-subtle/70 px-6 py-2.5 text-caption"
      >
        <div className="flex flex-wrap items-center justify-between gap-2 text-fg-1">
          <div className="flex min-w-0 items-center gap-2">
            <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-fg-2" />
            <span className="font-medium">
              {t("sessionManager.handoff.runningTitle", {
                defaultValue: "正在交接至 {{target}}",
                target: targetName(state.targetProvider),
              })}
            </span>
            <span className="truncate text-fg-2">{state.statusText}</span>
          </div>
          {state.handoffId && (
            <Button
              variant="neutral"
              size="compact"
              disabled={state.cancelling}
              onClick={onCancel}
            >
              <Square className="h-3 w-3" />
              {t("common.cancel", { defaultValue: "取消" })}
            </Button>
          )}
        </div>
        {state.streamedReply && (
          <pre className="m-0 max-h-24 overflow-y-auto whitespace-pre-wrap rounded-[6px] bg-surface px-3 py-2 font-sans text-caption text-fg-2">
            {state.streamedReply}
          </pre>
        )}
      </div>
    );
  }

  if (state.phase === "completed") {
    const { result } = state;
    const label = targetName(result.targetProvider);
    return (
      <div
        role="status"
        className="flex shrink-0 flex-col gap-2 border-b border-border bg-subtle/60 px-6 py-2.5 text-caption"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 flex-wrap items-center gap-2 text-fg-1">
            <CheckCircle2 className="h-4 w-4 shrink-0 text-success-text" />
            <span className="font-medium">
              {result.usedSwitchBack
                ? t("sessionManager.handoff.switchBackCompletedTitle", {
                    defaultValue: "已增量续接原 {{target}} 会话",
                    target: label,
                  })
                : t("sessionManager.handoff.completedTitle", {
                    defaultValue: "已交接至 {{target}} 新会话",
                    target: label,
                  })}
            </span>
            <span className="text-fg-2">
              {t("sessionManager.handoff.statsInline", {
                defaultValue: "{{included}}/{{total}} 轮 · 约 {{tokens}} tokens",
                included: result.stats.includedTurns,
                total: result.stats.totalTurns,
                tokens: result.stats.estimatedTokens,
              })}
            </span>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">
            {result.resumeCommand && (
              <Button
                variant="solid"
                size="compact"
                onClick={() => onLaunchTerminal(result.resumeCommand!)}
              >
                <Terminal className="h-3.5 w-3.5" />
                {t("sessionManager.handoff.openInTerminal", {
                  defaultValue: "在终端接管",
                })}
              </Button>
            )}
            {result.targetSessionId && (
              <Button
                variant="neutral"
                size="compact"
                onClick={() =>
                  onOpenNewSession(
                    result.targetProvider,
                    result.targetSessionId!,
                  )
                }
              >
                <ExternalLink className="h-3.5 w-3.5" />
                {t("sessionManager.handoff.openSession", {
                  defaultValue: "查看新会话",
                })}
              </Button>
            )}
            {result.resumeCommand && (
              <Button
                variant="neutral"
                size="compact"
                onClick={() =>
                  onCopy(
                    result.resumeCommand!,
                    t("sessionManager.resumeCommandCopied", {
                      defaultValue: "已复制恢复命令",
                    }),
                  )
                }
              >
                <Copy className="h-3.5 w-3.5" />
                {t("sessionManager.copyResumeCommand", {
                  defaultValue: "复制恢复命令",
                })}
              </Button>
            )}
            <button
              type="button"
              onClick={onDismiss}
              aria-label={t("common.close", { defaultValue: "关闭" })}
              className="rounded-control p-1 text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
        {result.replyPreview && (
          <pre className="m-0 max-h-28 overflow-y-auto whitespace-pre-wrap rounded-control border border-border bg-surface px-3 py-2 font-sans text-caption text-fg-1">
            {result.replyPreview}
          </pre>
        )}
      </div>
    );
  }

  // failed / cancelled state — 始终保留交接上下文，提供一键复制回退
  return (
    <div
      role="alert"
      className="flex shrink-0 flex-col gap-2 border-b border-border bg-warning-soft/50 px-6 py-2.5 text-caption"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2 text-fg-1">
          <AlertTriangle className="h-4 w-4 shrink-0 text-warning-text" />
          <span className="font-medium">
            {state.cancelled
              ? t("sessionManager.handoff.cancelledTitle", {
                  defaultValue: "已取消交接至 {{target}}（上下文已保留）",
                  target: targetName(state.targetProvider),
                })
              : t("sessionManager.handoff.failedTitle", {
                  defaultValue: "无法直接交付至 {{target}}（上下文已保留）",
                  target: targetName(state.targetProvider),
                })}
          </span>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {state.promptText && (
            <Button
              variant="solid"
              size="compact"
              onClick={() =>
                onCopy(
                  state.promptText,
                  t("sessionManager.handoff.copiedFallback", {
                    defaultValue: "已复制交接上下文，请粘贴到目标 Agent 继续",
                  }),
                )
              }
            >
              <Copy className="h-3.5 w-3.5" />
              {t("sessionManager.handoff.copyFallbackBtn", {
                defaultValue: "复制交接上下文",
              })}
            </Button>
          )}
          <Button variant="neutral" size="compact" onClick={onOpenPreview}>
            <SlidersHorizontal className="h-3.5 w-3.5" />
            {t("sessionManager.handoff.editAndRetry", {
              defaultValue: "预览/编辑",
            })}
          </Button>
          <button
            type="button"
            onClick={onDismiss}
            aria-label={t("common.close", { defaultValue: "关闭" })}
            className="rounded-control p-1 text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
      <p className="m-0 text-fg-2 [overflow-wrap:anywhere]">{state.error}</p>
    </div>
  );
});
