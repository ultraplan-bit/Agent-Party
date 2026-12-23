import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { type InstalledSkill } from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { showUndoToast } from "@/components/mcp/AppMatrix";
import {
  applyBatchTagOperation,
  type BatchTagMode,
} from "@/components/resources/BatchResourceTagsDialog";
import { BACKUP_DIR, failKey } from "./types";
import type { SkillsPanelState } from "./useSkillsPanelState";
export function useSkillWriteActions(
  state: Pick<
    SkillsPanelState,
    | "appIds"
    | "selected"
    | "setSelected"
    | "setFails"
    | "setConfirm"
    | "setDismissedRepoFailAt"
    | "setIsUpdatingMany"
    | "setUpdateProgress"
    | "writeLockRef"
    | "checkUpdatesLockRef"
    | "toggleAppMutation"
    | "bulkToggleAppMutation"
    | "uninstallMutation"
    | "removeMissingMutation"
    | "missingIdSet"
    | "checkUpdates"
    | "updateSkillMutation"
    | "updateTagsMutation"
    | "setEditingTagsSkillId"
    | "setBatchTagsOpen"
    | "activeTags"
    | "filteredSkills"
    | "resyncToApps"
    | "resyncPending"
    | "interactionBlocked"
    | "beginWrite"
    | "endWrite"
    | "noun"
    | "installedSkills"
  >,
) {
  const { t } = useTranslation();
  const {
    appIds,
    selected,
    setSelected,
    setFails,
    setConfirm,
    setDismissedRepoFailAt,
    setIsUpdatingMany,
    setUpdateProgress,
    writeLockRef,
    checkUpdatesLockRef,
    toggleAppMutation,
    bulkToggleAppMutation,
    uninstallMutation,
    removeMissingMutation,
    missingIdSet,
    checkUpdates,
    updateSkillMutation,
    updateTagsMutation,
    setEditingTagsSkillId,
    setBatchTagsOpen,
    activeTags,
    filteredSkills,
    resyncToApps,
    resyncPending,
    interactionBlocked,
    beginWrite,
    endWrite,
    noun,
    installedSkills,
  } = state;
  const recordResult = (
    id: string,
    app: AppId,
    desired: boolean,
    error?: unknown,
  ) =>
    setFails((prev) => {
      const next = { ...prev };
      const key = failKey(id, app);
      if (error === undefined) delete next[key];
      else next[key] = { desired, error: extractErrorMessage(error) };
      return next;
    });

  const recordEnableFailures = (
    failures: Array<{ id: string; app: AppId; error: unknown }>,
  ) => {
    for (const failure of failures) {
      recordResult(failure.id, failure.app, true, failure.error);
    }
  };

  const writeOne = async (id: string, app: AppId, enabled: boolean) => {
    if (!appIds.includes(app as (typeof appIds)[number]) || !beginWrite())
      return;
    try {
      await toggleAppMutation.mutateAsync({ id, app, enabled });
      recordResult(id, app, enabled);
    } catch (error) {
      recordResult(id, app, enabled, error);
    } finally {
      endWrite();
    }
  };

  const writeMany = async (ids: string[], app: AppId, enabled: boolean) => {
    if (ids.length === 0) return { succeeded: [] as string[], failed: 0 };
    try {
      const result = await bulkToggleAppMutation.mutateAsync({
        ids,
        app,
        enabled,
      });
      for (const id of result.succeeded) recordResult(id, app, enabled);
      for (const failure of result.failed) {
        recordResult(failure.item, app, enabled, failure.error);
      }
      return { succeeded: result.succeeded, failed: result.failed.length };
    } catch (error) {
      for (const id of ids) recordResult(id, app, enabled, error);
      return { succeeded: [] as string[], failed: ids.length };
    }
  };

  const bulkToggle = async (
    ids: string[],
    app: AppId,
    enabled: boolean,
    toastKey: { on: string; off: string },
  ) => {
    if (!beginWrite()) return;
    try {
      const { succeeded, failed } = await writeMany(ids, app, enabled);
      let text = t(enabled ? toastKey.on : toastKey.off, {
        app: APP_DISPLAY_NAME[app],
        count: succeeded.length,
        noun,
      });
      if (failed) text += t("appMatrix.toast.partialFail", { count: failed });
      showUndoToast(
        text,
        t("appMatrix.undo"),
        succeeded.length
          ? () => {
              void (async () => {
                if (!beginWrite()) return;
                try {
                  const result = await writeMany(succeeded, app, !enabled);
                  if (result.failed) {
                    toast[result.succeeded.length ? "warning" : "error"](
                      t("common.bulkToggleFailed", { count: result.failed }),
                      { closeButton: true },
                    );
                  } else {
                    toast.success(t("appMatrix.toast.undone"), {
                      closeButton: true,
                    });
                  }
                } finally {
                  endWrite();
                }
              })();
            }
          : undefined,
        failed ? (succeeded.length ? "warning" : "error") : "success",
      );
    } finally {
      endWrite();
    }
  };

  const handleSelectionToggle = (app: AppId, enabled: boolean) => {
    const chosen = installedSkills.filter((skill) => selected.has(skill.id));
    const ids = chosen
      .filter((skill) => Boolean(skill.apps[app]) !== enabled)
      .map((skill) => skill.id);
    if (ids.length === 0) {
      toast.info(
        enabled
          ? t("skillsPage.toast.selectionAlreadyOn", {
              count: chosen.length,
              app: APP_DISPLAY_NAME[app],
            })
          : t("skillsPage.toast.selectionAlreadyOff", {
              count: chosen.length,
              app: APP_DISPLAY_NAME[app],
            }),
        { closeButton: true },
      );
      return;
    }
    void bulkToggle(ids, app, enabled, {
      on: "appMatrix.toast.enabled",
      off: "skillsPage.toast.disabledSelection",
    });
  };

  const handleTagToggle = (app: AppId, enabled: boolean) => {
    if (activeTags.length === 0) return;
    const ids = filteredSkills
      .filter((skill) => Boolean(skill.apps[app]) !== enabled)
      .map((skill) => skill.id);
    if (ids.length === 0) return;
    void bulkToggle(ids, app, enabled, {
      on: "appMatrix.toast.enabled",
      off: "skillsPage.toast.disabledSelection",
    });
  };

  const handleSaveSkillTags = async (id: string, tags: string[]) => {
    if (!beginWrite(true)) return;
    try {
      await updateTagsMutation.mutateAsync({ id, tags });
      setEditingTagsSkillId(null);
      toast.success(t("resourceTags.saved"), { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleBatchUpdateSkillTags = async (
    mode: BatchTagMode,
    tags: string[],
  ) => {
    const chosen = installedSkills.filter((skill) => selected.has(skill.id));
    if (chosen.length === 0 || !beginWrite(true)) return;
    let updated = 0;
    let failed = 0;
    try {
      for (const skill of chosen) {
        const { nextTags, changed } = applyBatchTagOperation(
          skill.tags,
          mode,
          tags,
        );
        if (!changed) continue;
        try {
          await updateTagsMutation.mutateAsync({
            id: skill.id,
            tags: nextTags,
          });
          updated += 1;
        } catch {
          failed += 1;
        }
      }
      setBatchTagsOpen(false);
      if (failed > 0) {
        toast.warning(
          t("resourceTags.batchPartialFailed", {
            updated,
            failed,
          }),
          { closeButton: true },
        );
      } else if (updated === 0) {
        toast.info(t("resourceTags.batchNoChange"), { closeButton: true });
      } else {
        toast.success(t("resourceTags.batchSaved", { count: updated }), {
          closeButton: true,
        });
      }
    } finally {
      endWrite();
    }
  };

  // ─── 卸载 / 更新 ────────────────────────────────────────────────────
  const askUninstall = (ids: string[]) =>
    setConfirm({
      kind: ids.every((id) => missingIdSet.has(id))
        ? "removeMissing"
        : "uninstall",
      ids,
    });

  const removeMissing = async (ids: string[]) => {
    if (!beginWrite(true)) return false;
    try {
      const removed = await removeMissingMutation.mutateAsync(ids);
      setSelected((prev) => {
        const next = new Set(prev);
        for (const id of removed) next.delete(id);
        return next;
      });
      if (removed.length > 0) {
        toast.success(
          t("skillsPage.toast.missingRemoved", { count: removed.length }),
          { closeButton: true },
        );
      }
      return true;
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
      return false;
    } finally {
      setConfirm(null);
      endWrite();
    }
  };

  const uninstallIds = async (allIds: string[]) => {
    const recordOnly = allIds.filter((id) => missingIdSet.has(id));
    if (recordOnly.length > 0 && !(await removeMissing(recordOnly))) return;
    const ids = allIds.filter((id) => !missingIdSet.has(id));
    if (ids.length === 0) return;
    if (!beginWrite(true)) return;
    const done: InstalledSkill[] = [];
    let piWarning: string | undefined;
    let backupPath: string | undefined;
    try {
      for (const id of ids) {
        const skill = installedSkills.find((item) => item.id === id);
        try {
          const result = await uninstallMutation.mutateAsync(id);
          if (skill) done.push(skill);
          if (result.preservedPiPath) {
            piWarning = t("skills.uninstallPiPreserved", {
              path: result.preservedPiPath,
            });
          } else if (result.piCleanupIncomplete) {
            piWarning = t("skills.uninstallPiCleanupIncomplete");
          }
          if (result.backupPath) backupPath = result.backupPath;
        } catch (error) {
          toast.error(t("common.error"), {
            description: `${skill?.name ?? id}: ${String(error)}`,
          });
        }
      }
      setConfirm(null);
      setSelected((prev) => {
        const next = new Set(prev);
        for (const id of ids) next.delete(id);
        return next;
      });
    } finally {
      endWrite();
    }
    if (done.length === 0) return;
    const text =
      done.length === 1
        ? t("skills.uninstallSuccess", { name: done[0].name })
        : t("skillsPage.toast.uninstalledMany", { count: done.length });
    const options = {
      description:
        piWarning ??
        (done.length === 1 && backupPath
          ? t("skills.backup.location", { path: backupPath })
          : t("skillsPage.toast.backupAt", { path: BACKUP_DIR })),
      closeButton: true,
    };
    if (piWarning) toast.warning(text, options);
    else toast.success(text, options);
  };

  const updateIds = async (ids: string[], allowOpenDialog = false) => {
    if (ids.length === 0 || !beginWrite(allowOpenDialog)) return;
    // 不让确认框等着整批更新跑完：点了确认就关，每行的 ⋯ 和页头按钮显示进度
    setConfirm(null);
    setIsUpdatingMany(ids.length > 1);
    setUpdateProgress({ done: 0, total: ids.length });
    const updated: string[] = [];
    try {
      for (const [index, id] of ids.entries()) {
        try {
          const result = await updateSkillMutation.mutateAsync(id);
          updated.push(result.name);
        } catch (error) {
          const name = installedSkills.find((skill) => skill.id === id)?.name;
          toast.error(t("skills.updateFailed"), {
            description: `${name ?? id}: ${String(error)}`,
          });
        }
        setUpdateProgress({ done: index + 1, total: ids.length });
      }
    } finally {
      setIsUpdatingMany(false);
      setUpdateProgress(null);
      endWrite();
    }
    if (updated.length === 1) {
      toast.success(t("skills.updateSuccess", { name: updated[0] }), {
        closeButton: true,
      });
    } else if (updated.length > 1) {
      toast.success(t("skills.updateAllSuccess", { count: updated.length }), {
        closeButton: true,
      });
    }
  };

  const handleCheckUpdates = async () => {
    if (
      checkUpdatesLockRef.current ||
      writeLockRef.current ||
      interactionBlocked
    ) {
      return;
    }
    checkUpdatesLockRef.current = true;
    try {
      const result = await checkUpdates();
      const installedIds = new Set(installedSkills.map((skill) => skill.id));
      const updates = (result.data?.updates ?? []).filter((update) =>
        installedIds.has(update.id),
      );
      const failures = result.data?.failures ?? [];
      setDismissedRepoFailAt(null);
      if (updates.length === 0 && failures.length > 0) {
        // 有仓库没读到时不能说「全部最新」；哪些仓库、为什么写在横幅里
        toast.warning(
          t("skills.updatesIncomplete", { count: failures.length }),
          { closeButton: true },
        );
      } else if (updates.length === 0) {
        toast.success(t("skills.noUpdates"), { closeButton: true });
      } else {
        // 查到就直接问要不要全部更新，不用再去筛选里找「全部更新」
        setConfirm({ kind: "updateAll" });
      }
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      checkUpdatesLockRef.current = false;
    }
  };

  // 「立即重新同步」也放在 ⋯ 菜单（#9417）：不用每次打开「存储与同步」对话框
  const handleResyncToApps = async () => {
    if (resyncPending || !beginWrite()) return;
    try {
      await resyncToApps();
    } finally {
      endWrite();
    }
  };

  return {
    recordEnableFailures,
    writeOne,
    handleSelectionToggle,
    handleTagToggle,
    handleSaveSkillTags,
    handleBatchUpdateSkillTags,
    askUninstall,
    removeMissing,
    uninstallIds,
    updateIds,
    handleCheckUpdates,
    handleResyncToApps,
  };
}
export type SkillWriteActions = ReturnType<typeof useSkillWriteActions>;
