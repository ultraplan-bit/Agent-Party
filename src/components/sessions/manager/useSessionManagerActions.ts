import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { copyText as writeClipboardText } from "@/lib/clipboard";
import { useQueryClient } from "@tanstack/react-query";
import { sessionsApi } from "@/lib/api";
import type { SessionMeta } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { sessionKeys } from "@/lib/query/sessions";
import { canDeleteSession, getSessionKey, isSessionAppId } from "../utils";
import { DeleteSource, openButtonId, focusSoon } from "./sessionManagerState";
import type { SessionManagerState } from "./useSessionManagerState";
import type { SessionListVirtualizer } from "./useSessionListVirtualizer";
export function useSessionManagerActions(
  state: Pick<
    SessionManagerState,
    | "refetch"
    | "availableApps"
    | "setExpanded"
    | "readerKey"
    | "setReaderKey"
    | "setReaderJump"
    | "selectionMode"
    | "setSelectionMode"
    | "setSelectedKeys"
    | "deleteTargets"
    | "setDeleteTargets"
    | "deleteSourceRef"
    | "setIsBatchDeleting"
    | "availableDeleteTargets"
    | "readerSession"
    | "transcript"
    | "deleteSessionMutation"
    | "isDeleting"
    | "terminalName"
  >,
  virtual: Pick<SessionListVirtualizer, "listRows" | "listVirtualizer">,
  onOpenTerminalSettings: (() => void) | undefined,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const {
    refetch,
    availableApps,
    setExpanded,
    readerKey,
    setReaderKey,
    setReaderJump,
    selectionMode,
    setSelectionMode,
    setSelectedKeys,
    deleteTargets,
    setDeleteTargets,
    deleteSourceRef,
    setIsBatchDeleting,
    availableDeleteTargets,
    readerSession,
    transcript,
    deleteSessionMutation,
    isDeleting,
    terminalName,
  } = state;
  const { listRows, listVirtualizer } = virtual;
  const copyText = useCallback(
    async (text: string, message: string) => {
      try {
        await writeClipboardText(text);
        toast.success(message);
      } catch (error) {
        toast.error(
          extractErrorMessage(error) ||
            t("common.error", { defaultValue: "Copy failed" }),
        );
      }
    },
    [t],
  );
  const handleCopy = useCallback(
    (text: string, message: string) => void copyText(text, message),
    [copyText],
  );

  const handleLaunch = async (session: SessionMeta) => {
    if (
      !isSessionAppId(session.providerId) ||
      !availableApps.includes(session.providerId)
    )
      return;
    const command = session.resumeCommand;
    if (!command) return;
    if (!terminalName) {
      handleCopy(
        command,
        t("sessionManager.resumeCopiedNoLaunch", {
          defaultValue:
            "已复制恢复命令。这个平台暂不支持一键恢复，请在项目目录下粘贴到终端运行",
        }),
      );
      return;
    }
    try {
      await sessionsApi.launchTerminal({
        command,
        cwd: session.projectDir ?? undefined,
      });
      toast.success(
        t("sessionManager.launchedIn", {
          defaultValue: "已在 {{terminal}} 中运行恢复命令",
          terminal: terminalName,
        }),
      );
    } catch (error) {
      try {
        await writeClipboardText(command);
      } catch {
        // 复制失败时错误信息里照样给出原因
      }
      toast.error(
        t("sessionManager.launchFailed", {
          defaultValue:
            "无法打开 {{terminal}}：{{error}}。恢复命令已复制，可以粘贴到任意终端运行。",
          terminal: terminalName,
          error:
            extractErrorMessage(error) ||
            t("common.unknown", { defaultValue: "未知" }),
        }),
        onOpenTerminalSettings
          ? {
              action: {
                label: t("sessionManager.changeTerminalAction", {
                  defaultValue: "更换终端",
                }),
                onClick: onOpenTerminalSettings,
              },
            }
          : undefined,
      );
    }
  };

  const openReader = (session: SessionMeta, messageIndex?: number) => {
    const key = getSessionKey(session);
    setReaderJump(messageIndex === undefined ? null : { key, messageIndex });
    setReaderKey(key);
    focusSoon(["session-reader-back"]);
  };

  const backToList = () => {
    const key = readerKey;
    setReaderKey(null);
    // 阅读页里翻过上一个 / 下一个时，原来那行可能已经滚出虚拟列表：先滚回去再把焦点放回去
    window.setTimeout(() => {
      const index = key
        ? listRows.findIndex((row) => row.kind === "session" && row.key === key)
        : -1;
      if (index >= 0) listVirtualizer.scrollToIndex(index, { align: "auto" });
      requestAnimationFrame(() =>
        focusSoon([key ? openButtonId(key) : "", "session-search"]),
      );
    }, 0);
  };

  const enterSelection = (session?: SessionMeta) => {
    setSelectionMode(true);
    setSelectedKeys(
      session && canDeleteSession(session)
        ? new Set([getSessionKey(session)])
        : new Set(),
    );
    setReaderKey(null);
  };

  const exitSelection = () => {
    setSelectionMode(false);
    setSelectedKeys(new Set());
  };

  const toggleSelected = (session: SessionMeta, checked: boolean) => {
    if (!canDeleteSession(session)) return;
    const key = getSessionKey(session);
    setSelectedKeys((current) => {
      const next = new Set(current);
      if (checked) next.add(key);
      else next.delete(key);
      return next;
    });
  };

  const openDelete = (targets: SessionMeta[], source: DeleteSource) => {
    const deletable = targets.filter(canDeleteSession);
    if (deletable.length === 0) return;
    deleteSourceRef.current = source;
    setDeleteTargets(deletable);
  };

  const cancelDelete = () => {
    if (isDeleting) return;
    setDeleteTargets(null);
  };

  const handleDeleteConfirm = async () => {
    if (!deleteTargets || deleteTargets.length === 0 || isDeleting) return;
    const targets = (availableDeleteTargets ?? []).filter(canDeleteSession);
    const source = deleteSourceRef.current;
    setDeleteTargets(null);
    if (targets.length === 0) return;

    if (targets.length === 1) {
      const [target] = targets;
      try {
        await deleteSessionMutation.mutateAsync({
          providerId: target.providerId,
          sessionId: target.sessionId,
          sourcePath: target.sourcePath!,
        });
      } catch {
        // 失败的 toast 由 mutation 统一给
        return;
      }
      setSelectedKeys((current) => {
        const next = new Set(current);
        next.delete(getSessionKey(target));
        return next;
      });
      if (source === "bar") exitSelection();
      if (readerKey === getSessionKey(target)) {
        setReaderKey(null);
        focusSoon(["session-search"]);
      }
      return;
    }

    setIsBatchDeleting(true);
    try {
      const results = await sessionsApi.deleteMany(
        targets.map((session) => ({
          providerId: session.providerId,
          sessionId: session.sessionId,
          sourcePath: session.sourcePath!,
        })),
      );

      const deletedKeys = results
        .filter((result) => result.success)
        .map(
          (result) =>
            `${result.providerId}:${result.sessionId}:${result.sourcePath ?? ""}`,
        );
      const failedErrors = results
        .filter((result) => !result.success)
        .map((result) => result.error || t("common.unknown"));

      if (deletedKeys.length > 0) {
        const deletedKeySet = new Set(deletedKeys);
        queryClient.setQueryData<SessionMeta[]>(["sessions"], (current) =>
          (current ?? []).filter(
            (session) => !deletedKeySet.has(getSessionKey(session)),
          ),
        );
      }
      results
        .filter((result) => result.success)
        .forEach((result) => {
          queryClient.removeQueries({
            queryKey: sessionKeys.messages(
              result.providerId,
              result.sourcePath,
            ),
          });
          queryClient.removeQueries({
            queryKey: sessionKeys.transcript(
              result.providerId,
              result.sourcePath,
            ),
          });
        });

      setSelectedKeys((current) => {
        const next = new Set(current);
        deletedKeys.forEach((key) => next.delete(key));
        return next;
      });

      await queryClient.invalidateQueries({ queryKey: ["sessions"] });

      if (deletedKeys.length > 0) {
        toast.success(
          t("sessionManager.batchDeleteSuccess", {
            defaultValue: "已删除 {{count}} 个会话",
            count: deletedKeys.length,
          }),
        );
      }
      if (failedErrors.length > 0) {
        toast.error(
          t("sessionManager.batchDeleteFailed", {
            defaultValue: "{{failed}} 个会话删除失败",
            failed: failedErrors.length,
          }),
          { description: failedErrors[0] },
        );
      } else if (source === "bar") {
        exitSelection();
        focusSoon(["session-search"]);
      }
    } catch (error) {
      toast.error(
        extractErrorMessage(error) ||
          t("sessionManager.batchDeleteRequestFailed", {
            defaultValue: "批量删除失败，请稍后重试",
          }),
      );
    } finally {
      setIsBatchDeleting(false);
    }
  };

  const toggleGroup = (key: string) => {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const refreshList = async () => {
    await refetch();
    toast.success(
      t("sessionManager.listRefreshed", { defaultValue: "已刷新会话列表" }),
    );
  };

  const reloadMessages = async () => {
    const result = (await transcript.refetch()) as { error?: unknown };
    if (!result.error) {
      toast.success(
        t("sessionManager.reloaded", { defaultValue: "已重新读取这个会话" }),
      );
    }
  };

  const handleRootKeyDown = (event: React.KeyboardEvent) => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    const target = event.target as HTMLElement | null;
    if (
      target?.closest(
        '[role="menu"],[role="dialog"],[role="alertdialog"],[role="search"]',
      )
    ) {
      return;
    }
    if (readerSession) {
      backToList();
    } else if (selectionMode) {
      exitSelection();
    }
  };
  return {
    handleCopy,
    handleLaunch,
    openReader,
    backToList,
    enterSelection,
    exitSelection,
    toggleSelected,
    openDelete,
    cancelDelete,
    handleDeleteConfirm,
    toggleGroup,
    refreshList,
    reloadMessages,
    handleRootKeyDown,
  };
}
export type SessionManagerActions = ReturnType<typeof useSessionManagerActions>;
