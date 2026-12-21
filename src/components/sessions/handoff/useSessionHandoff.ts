import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { sessionsApi } from "@/lib/api";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import type {
  HandoffBudgetPreset,
  HandoffExecuteResult,
  HandoffPreview,
  SessionLineage,
  SessionMeta,
  TargetHandoffCapability,
} from "@/types";

const LAST_HANDOFF_TARGET_KEY = "agent-party.sessionHandoff.lastTarget";

export const HANDOFF_PRIMARY_TARGETS = [
  "claude",
  "codex",
  "gemini",
  "opencode",
] as const;
export type HandoffTargetId = (typeof HANDOFF_PRIMARY_TARGETS)[number];

const NATIVE_FORK_PROVIDERS = new Set([
  "claude",
  "codex",
  "opencode",
  "pi",
  "grokbuild",
]);

export function supportsNativeFork(providerId: string): boolean {
  return NATIVE_FORK_PROVIDERS.has(providerId);
}

export function defaultHandoffTarget(sourceProvider: string): HandoffTargetId {
  try {
    const saved = window.localStorage.getItem(LAST_HANDOFF_TARGET_KEY);
    if (
      saved &&
      (HANDOFF_PRIMARY_TARGETS as readonly string[]).includes(saved) &&
      saved !== sourceProvider
    ) {
      return saved as HandoffTargetId;
    }
  } catch {
    // ignore storage failures
  }
  return sourceProvider === "claude" ? "codex" : "claude";
}

function saveLastTarget(target: string) {
  try {
    window.localStorage.setItem(LAST_HANDOFF_TARGET_KEY, target);
  } catch {
    // ignore storage failures
  }
}

export type HandoffRunState =
  | { phase: "idle" }
  | {
      phase: "running";
      handoffId?: string;
      targetProvider: string;
      statusText: string;
      streamedReply: string;
      sessionId?: string;
      resumeCommand?: string;
      cancelling?: boolean;
    }
  | {
      phase: "completed";
      result: HandoffExecuteResult;
    }
  | {
      phase: "failed";
      targetProvider: string;
      error: string;
      promptText: string;
      cancelled?: boolean;
    };

export interface UseSessionHandoffOptions {
  session: SessionMeta;
  title: string;
  onCopy: (text: string, message: string) => void;
  onRefreshSessions?: () => Promise<unknown> | void;
  onNavigateToSession?: (providerId: string, sessionId: string) => void;
}

export function useSessionHandoff({
  session,
  title,
  onCopy,
  onRefreshSessions,
  onNavigateToSession,
}: UseSessionHandoffOptions) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [targetProvider, setTargetProviderState] = useState<string>(() =>
    defaultHandoffTarget(session.providerId),
  );
  const [runState, setRunState] = useState<HandoffRunState>({ phase: "idle" });

  // 预览与编辑弹窗状态（次级入口，默认不弹出）
  const [dialogOpen, setDialogOpen] = useState(false);
  const [budgetPreset, setBudgetPreset] =
    useState<HandoffBudgetPreset>("standard");
  const [includeGitSnapshot, setIncludeGitSnapshot] = useState(true);
  const [redactSecrets, setRedactSecrets] = useState(true);
  const [preferSwitchBack, setPreferSwitchBack] = useState(true);
  const [openTerminalAfter, setOpenTerminalAfter] = useState(false);
  const [userInstruction, setUserInstruction] = useState("");
  const [preview, setPreview] = useState<HandoffPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [editedPrompt, setEditedPrompt] = useState<string | null>(null);

  const requestSeqRef = useRef(0);

  // 切换会话时重置目标默认推荐与单次运行态
  useEffect(() => {
    setTargetProviderState(defaultHandoffTarget(session.providerId));
    setRunState({ phase: "idle" });
    setDialogOpen(false);
    setEditedPrompt(null);
    setUserInstruction("");
    setPreferSwitchBack(true);
  }, [session.providerId, session.sessionId]);

  const setTargetProvider = useCallback((next: string) => {
    setTargetProviderState(next);
    saveLastTarget(next);
  }, []);

  const targetsQuery = useQuery<TargetHandoffCapability[]>({
    queryKey: ["session-handoff-targets"],
    queryFn: () => sessionsApi.getHandoffTargets(),
    staleTime: 60_000,
  });

  const lineageQuery = useQuery<SessionLineage>({
    queryKey: ["session-handoff-lineage", session.providerId, session.sessionId],
    queryFn: () =>
      sessionsApi.getHandoffLineage(session.providerId, session.sessionId),
    staleTime: 15_000,
  });

  const targets = targetsQuery.data ?? [];
  const currentTargetCapability = useMemo(
    () => targets.find((item) => item.providerId === targetProvider),
    [targets, targetProvider],
  );

  const canHandoff = Boolean(session.sourcePath);
  const canFork = supportsNativeFork(session.providerId);

  // 打开预览弹窗或修改选项时实时重新构建内存交接预览
  const loadPreview = useCallback(
    async (overrideTarget?: string) => {
      if (!session.sourcePath) return;
      const effectiveTarget = overrideTarget ?? targetProvider;
      const seq = ++requestSeqRef.current;
      setPreviewLoading(true);
      setPreviewError(null);
      try {
        const result = await sessionsApi.previewHandoff({
          sourceProvider: session.providerId,
          sourceSessionId: session.sessionId,
          sourcePath: session.sourcePath,
          targetProvider: effectiveTarget,
          title,
          projectDir: session.projectDir ?? undefined,
          budgetPreset,
          includeGitSnapshot,
          redactSecrets,
          preferSwitchBack,
          userInstruction: userInstruction.trim() || undefined,
        });
        if (seq !== requestSeqRef.current) return;
        setPreview(result);
        setEditedPrompt(null);
      } catch (error) {
        if (seq !== requestSeqRef.current) return;
        setPreviewError(
          extractErrorMessage(error) ||
            t("sessionManager.handoff.previewFailed", {
              defaultValue: "构建交接上下文失败",
            }),
        );
      } finally {
        if (seq === requestSeqRef.current) {
          setPreviewLoading(false);
        }
      }
    },
    [
      session.sourcePath,
      session.providerId,
      session.sessionId,
      session.projectDir,
      targetProvider,
      title,
      budgetPreset,
      includeGitSnapshot,
      redactSecrets,
      preferSwitchBack,
      userInstruction,
      t,
    ],
  );

  useEffect(() => {
    if (!dialogOpen) return;
    const timer = window.setTimeout(() => {
      void loadPreview();
    }, 150);
    return () => window.clearTimeout(timer);
  }, [dialogOpen, loadPreview]);

  const openPreviewDialog = useCallback(
    (overrideTarget?: string) => {
      if (overrideTarget) {
        setTargetProvider(overrideTarget);
      }
      setDialogOpen(true);
    },
    [setTargetProvider],
  );

  const copyHandoffOnly = useCallback(
    async (overrideTarget?: string) => {
      if (!session.sourcePath) return;
      const effectiveTarget = overrideTarget ?? targetProvider;
      try {
        const built = await sessionsApi.previewHandoff({
          sourceProvider: session.providerId,
          sourceSessionId: session.sessionId,
          sourcePath: session.sourcePath,
          targetProvider: effectiveTarget,
          title,
          projectDir: session.projectDir ?? undefined,
          budgetPreset,
          includeGitSnapshot,
          redactSecrets,
          preferSwitchBack,
          userInstruction: userInstruction.trim() || undefined,
        });
        onCopy(
          built.promptText,
          t("sessionManager.handoff.copiedContext", {
            defaultValue: "已复制交接上下文（约 {{tokens}} tokens）",
            tokens: built.stats.estimatedTokens,
          }),
        );
      } catch (error) {
        toast.error(
          extractErrorMessage(error) ||
            t("sessionManager.handoff.previewFailed", {
              defaultValue: "构建交接上下文失败",
            }),
        );
      }
    },
    [
      session.sourcePath,
      session.providerId,
      session.sessionId,
      session.projectDir,
      targetProvider,
      title,
      budgetPreset,
      includeGitSnapshot,
      redactSecrets,
      preferSwitchBack,
      userInstruction,
      onCopy,
      t,
    ],
  );

  const executeHandoff = useCallback(
    async (options?: {
      target?: string;
      edited?: string | null;
      openTerminal?: boolean;
    }) => {
      if (!session.sourcePath) return;
      const effectiveTarget = options?.target ?? targetProvider;
      setTargetProvider(effectiveTarget);
      setDialogOpen(false);
      setRunState({
        phase: "running",
        targetProvider: effectiveTarget,
        statusText: t("sessionManager.handoff.statusPreparing", {
          defaultValue: "正在构建上下文并连接目标 Agent…",
        }),
        streamedReply: "",
      });

      try {
        const result = await sessionsApi.executeHandoff(
          {
            sourceProvider: session.providerId,
            sourceSessionId: session.sessionId,
            sourcePath: session.sourcePath,
            targetProvider: effectiveTarget,
            title,
            projectDir: session.projectDir ?? undefined,
            budgetPreset,
            includeGitSnapshot,
            redactSecrets,
            preferSwitchBack,
            userInstruction: userInstruction.trim() || undefined,
            editedPrompt: options?.edited?.trim() || undefined,
            openTerminal: options?.openTerminal ?? openTerminalAfter,
          },
          (event) => {
            setRunState((prev) => {
              if (prev.phase !== "running") return prev;
              switch (event.type) {
                case "started":
                  return { ...prev, handoffId: event.handoffId };
                case "status":
                  return { ...prev, statusText: event.message };
                case "session_created":
                  return {
                    ...prev,
                    sessionId: event.sessionId,
                    resumeCommand: event.resumeCommand,
                    statusText: t("sessionManager.handoff.statusSeeding", {
                      defaultValue: "已连接目标会话，正在等待首轮确认…",
                    }),
                  };
                case "text_delta":
                  return {
                    ...prev,
                    streamedReply: prev.streamedReply + event.text,
                  };
                default:
                  return prev;
              }
            });
          },
        );

        if (result.success) {
          setRunState({ phase: "completed", result });
          void queryClient.invalidateQueries({
            queryKey: [
              "session-handoff-lineage",
              session.providerId,
              session.sessionId,
            ],
          });
          void queryClient.invalidateQueries({ queryKey: ["sessions"] });
          void onRefreshSessions?.();
          toast.success(
            result.usedSwitchBack
              ? t("sessionManager.handoff.switchBackToast", {
                  defaultValue: "已增量同步至原 {{target}} 会话",
                  target: effectiveTarget,
                })
              : t("sessionManager.handoff.completedToast", {
                  defaultValue: "已将上下文交接至 {{target}}",
                  target: effectiveTarget,
                }),
          );
        } else {
          setRunState({
            phase: "failed",
            targetProvider: effectiveTarget,
            error:
              result.error ||
              t("sessionManager.handoff.failedGeneric", {
                defaultValue: "交接启动失败，上下文已保留，可一键复制",
              }),
            promptText: result.promptText,
            cancelled: result.cancelled,
          });
        }
      } catch (error) {
        const message =
          extractErrorMessage(error) ||
          t("sessionManager.handoff.failedGeneric", {
            defaultValue: "交接失败",
          });
        setRunState({
          phase: "failed",
          targetProvider: effectiveTarget,
          error: message,
          promptText: editedPrompt ?? preview?.promptText ?? "",
        });
      }
    },
    [
      session.sourcePath,
      session.providerId,
      session.sessionId,
      session.projectDir,
      targetProvider,
      setTargetProvider,
      title,
      budgetPreset,
      includeGitSnapshot,
      redactSecrets,
      preferSwitchBack,
      openTerminalAfter,
      userInstruction,
      editedPrompt,
      preview?.promptText,
      queryClient,
      onRefreshSessions,
      t,
    ],
  );

  const cancelRunningHandoff = useCallback(async () => {
    if (runState.phase !== "running" || !runState.handoffId) return;
    setRunState((prev) =>
      prev.phase === "running"
        ? {
            ...prev,
            cancelling: true,
            statusText: t("sessionManager.handoff.statusCancelling", {
              defaultValue: "正在取消交接并终止子进程…",
            }),
          }
        : prev,
    );
    try {
      await sessionsApi.cancelHandoff(runState.handoffId);
    } catch {
      // ignore if already exited
    }
  }, [runState, t]);

  const forkCurrentSession = useCallback(async () => {
    if (!canFork) return;
    try {
      const result = await sessionsApi.forkInTerminal({
        providerId: session.providerId,
        sessionId: session.sessionId,
        sourcePath: session.sourcePath ?? null,
        cwd: session.projectDir ?? null,
      });
      if (result.terminalLaunched) {
        toast.success(
          t("sessionManager.handoff.forkLaunched", {
            defaultValue: "已在终端派生分支会话（Fork）",
          }),
        );
      } else {
        onCopy(
          result.command,
          t("sessionManager.handoff.forkCopiedFallback", {
            defaultValue: "无法自动打开终端，已复制 Fork 命令：{{error}}",
            error: result.terminalError ?? "",
          }),
        );
      }
    } catch (error) {
      toast.error(
        extractErrorMessage(error) ||
          t("sessionManager.handoff.forkFailed", {
            defaultValue: "派生分支会话失败",
          }),
      );
    }
  }, [canFork, session, onCopy, t]);

  const launchTargetTerminal = useCallback(
    async (resumeCommand: string) => {
      try {
        await sessionsApi.launchTerminal({
          command: resumeCommand,
          cwd: session.projectDir ?? undefined,
        });
        toast.success(
          t("sessionManager.handoff.terminalOpened", {
            defaultValue: "已在终端中接管新会话",
          }),
        );
      } catch (error) {
        onCopy(
          resumeCommand,
          t("sessionManager.handoff.terminalFailedCopied", {
            defaultValue: "无法自动打开终端，已复制恢复命令：{{error}}",
            error: extractErrorMessage(error) || "",
          }),
        );
      }
    },
    [session.projectDir, onCopy, t],
  );

  const openTargetSession = useCallback(
    async (providerId: string, sessionId: string) => {
      await onRefreshSessions?.();
      onNavigateToSession?.(providerId, sessionId);
    },
    [onRefreshSessions, onNavigateToSession],
  );

  const dismissRunState = useCallback(() => {
    setRunState({ phase: "idle" });
  }, []);

  return {
    canHandoff,
    canFork,
    targetProvider,
    setTargetProvider,
    targets,
    currentTargetCapability,
    lineage: lineageQuery.data ?? null,
    runState,
    dismissRunState,
    cancelRunningHandoff,
    forkCurrentSession,
    dialogOpen,
    setDialogOpen,
    openPreviewDialog,
    budgetPreset,
    setBudgetPreset,
    includeGitSnapshot,
    setIncludeGitSnapshot,
    redactSecrets,
    setRedactSecrets,
    preferSwitchBack,
    setPreferSwitchBack,
    openTerminalAfter,
    setOpenTerminalAfter,
    userInstruction,
    setUserInstruction,
    preview,
    previewLoading,
    previewError,
    editedPrompt,
    setEditedPrompt,
    copyHandoffOnly,
    executeHandoff,
    launchTargetTerminal,
    openTargetSession,
  };
}
