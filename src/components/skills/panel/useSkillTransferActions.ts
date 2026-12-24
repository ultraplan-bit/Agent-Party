import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  type ImportSkillSelection,
  type InstalledSkill,
  type SkillBackupEntry,
} from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import { settingsApi, skillsApi } from "@/lib/api";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";
import { repoWebUrl } from "../repoUrl";
import type {
  LocalSkillImportItem,
  ZipSkippedSkill,
} from "@/lib/api/skills";
import type { SkillsPanelState } from "./useSkillsPanelState";
import type { SkillWriteActions } from "./useSkillWriteActions";
export function useSkillTransferActions(
  state: Pick<
    SkillsPanelState,
    | "targets"
    | "installTo"
    | "setConfirm"
    | "setImportOpen"
    | "setLocalFolderImport"
    | "setRestoreOpen"
    | "refetchSkillBackups"
    | "deleteBackupMutation"
    | "restoreBackupMutation"
    | "scanUnmanaged"
    | "importMutation"
    | "importLocalPathsMutation"
    | "installFromZipMutation"
    | "installFromMdMutation"
    | "beginWrite"
    | "endWrite"
    | "listSeparator"
    | "names"
  >,
  writes: Pick<SkillWriteActions, "recordEnableFailures">,
) {
  const { t } = useTranslation();
  const {
    targets,
    installTo,
    setConfirm,
    setImportOpen,
    setLocalFolderImport,
    setRestoreOpen,
    refetchSkillBackups,
    deleteBackupMutation,
    restoreBackupMutation,
    scanUnmanaged,
    importMutation,
    importLocalPathsMutation,
    installFromZipMutation,
    installFromMdMutation,
    beginWrite,
    endWrite,
    listSeparator,
    names,
  } = state;
  const { recordEnableFailures } = writes;
  const handleOpenImport = async () => {
    if (!beginWrite()) return;
    try {
      const result = await scanUnmanaged();
      if (!result.data || result.data.length === 0) {
        toast.success(t("skills.noUnmanagedFound"), { closeButton: true });
        return;
      }
      setImportOpen(true);
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      endWrite();
    }
  };

  const handleImport = async (imports: ImportSkillSelection[]) => {
    if (!beginWrite(true)) return;
    try {
      const imported = await importMutation.mutateAsync(imports);
      setImportOpen(false);
      toast.success(t("skills.importSuccess", { count: imported.length }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      endWrite();
    }
  };

  const reportEnableFailures = (
    failures: Array<{ id: string; app: AppId; error: unknown }>,
  ) => {
    if (failures.length === 0) return;
    recordEnableFailures(failures);
    toast.warning(
      t("skillsPage.toast.enableFailed", {
        apps: names([...new Set(failures.map((failure) => failure.app))]),
      }),
      { closeButton: true },
    );
  };

  const reportArchiveOrFileInstall = (
    installed: InstalledSkill[],
    skipped: ZipSkippedSkill[],
    failures: Array<{ id: string; app: AppId; error: unknown }>,
  ) => {
    if (skipped.length > 0) {
      // #3749：同名被跳过要说清楚跳过了哪些、被谁占用，不能说成「ZIP 里没有技能」
      const list = skipped
        .map((item) =>
          t("skills.installFromZip.skippedItem", {
            directory: item.directory,
            name: item.existingName,
          }),
        )
        .join(listSeparator);
      toast.warning(
        installed.length === 0
          ? t("skills.installFromZip.allSkipped", { count: skipped.length })
          : t("skills.installFromZip.skippedTitle", {
              count: skipped.length,
            }),
        {
          description: t("skills.installFromZip.skippedBody", { list }),
          closeButton: true,
        },
      );
    }
    if (installed.length === 0) {
      if (skipped.length === 0) {
        toast.info(t("skills.installFromZip.noSkillsFound"), {
          closeButton: true,
        });
      }
    } else if (installed.length === 1) {
      toast.success(
        t(
          targets.length
            ? "skillsPage.toast.installed"
            : "skillsPage.toast.savedToLibrary",
          {
            name: installed[0].name,
            apps: names(targets),
          },
        ),
        { closeButton: true },
      );
    } else {
      toast.success(
        t(
          targets.length
            ? "skillsPage.toast.installedMany"
            : "skillsPage.toast.savedManyToLibrary",
          {
            count: installed.length,
            apps: names(targets),
          },
        ),
        { closeButton: true },
      );
    }
    reportEnableFailures(failures);
  };

  const installFromZipPath = async (filePath: string) => {
    if (!beginWrite()) return;
    try {
      let skipped: ZipSkippedSkill[] = [];
      const { installed, failures } = await installTo(async (firstApp) => {
        const result = await installFromZipMutation.mutateAsync({
          filePath,
          currentApp: firstApp,
        });
        skipped = result.skipped;
        return result.installed;
      });
      reportArchiveOrFileInstall(installed, skipped, failures);
    } catch (error) {
      toast.error(t("skills.installFailed"), { description: String(error) });
    } finally {
      endWrite();
    }
  };

  const handleInstallFromZip = async () => {
    if (!beginWrite()) return;
    let filePath: string | null = null;
    try {
      filePath = await skillsApi.openZipFileDialog();
    } catch (error) {
      toast.error(t("skills.installFailed"), { description: String(error) });
    } finally {
      endWrite();
    }
    if (filePath) await installFromZipPath(filePath);
  };

  const installFromMdPath = async (filePath: string) => {
    if (!beginWrite()) return;
    try {
      let skipped: ZipSkippedSkill[] = [];
      const { installed, failures } = await installTo(async (firstApp) => {
        const result = await installFromMdMutation.mutateAsync({
          filePath,
          currentApp: firstApp,
        });
        skipped = result.skipped;
        return result.installed;
      });
      reportArchiveOrFileInstall(installed, skipped, failures);
    } catch (error) {
      toast.error(t("skills.installFailed"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleInstallFromMdFile = async () => {
    if (!beginWrite()) return;
    let filePath: string | null = null;
    try {
      filePath = await skillsApi.openSkillMdFileDialog();
    } catch (error) {
      toast.error(t("skills.installFailed"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
    if (filePath) await installFromMdPath(filePath);
  };

  const importFromFolderPath = async (
    folderPath: string,
    fromOpenDialog = false,
  ) => {
    if (!beginWrite(fromOpenDialog)) return;
    try {
      const scanned = await skillsApi.scanLocalFolder(folderPath);
      if (scanned.length === 0) {
        toast.info(t("skillsPage.localImport.noneFound"), {
          closeButton: true,
        });
        return;
      }
      setImportOpen(false);
      setLocalFolderImport({ folderPath, skills: scanned });
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleImportFromFolder = async (fromOpenDialog = false) => {
    if (!beginWrite(fromOpenDialog)) return;
    let folderPath: string | null = null;
    try {
      folderPath = await settingsApi.selectConfigDirectory();
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
    if (folderPath) await importFromFolderPath(folderPath, fromOpenDialog);
  };

  const handleDropPaths = async (paths: string[]) => {
    const target = paths[0];
    if (!target) return;
    if (/\.zip$/i.test(target)) {
      await installFromZipPath(target);
      return;
    }
    if (/\.md$/i.test(target)) {
      await installFromMdPath(target);
      return;
    }
    await importFromFolderPath(target);
  };

  const handleConfirmLocalFolderImport = async (
    items: LocalSkillImportItem[],
  ) => {
    if (!beginWrite(true)) return;
    try {
      const result = await importLocalPathsMutation.mutateAsync(items);
      setLocalFolderImport(null);
      if (result.errors.length > 0) {
        toast.warning(
          t("skillsPage.localImport.partialFailed", {
            installed: result.installed.length,
            failed: result.errors.length,
          }),
          {
            description: result.errors.join("; "),
            closeButton: true,
          },
        );
      } else if (result.installed.length > 0) {
        toast.success(
          t("skills.importSuccess", { count: result.installed.length }),
          { closeButton: true },
        );
      } else if (result.skipped.length > 0) {
        toast.warning(
          t("skills.installFromZip.allSkipped", {
            count: result.skipped.length,
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleOpenRestoreFromBackup = async () => {
    if (!beginWrite()) return;
    setRestoreOpen(true);
    try {
      await refetchSkillBackups({ throwOnError: true });
    } catch (error) {
      setRestoreOpen(false);
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      endWrite();
    }
  };

  const handleRestoreFromBackup = async (backupId: string) => {
    if (!beginWrite(true)) return;
    try {
      const { installed, failures } = await installTo(async (firstApp) => [
        await restoreBackupMutation.mutateAsync({
          backupId,
          currentApp: firstApp,
        }),
      ]);
      setRestoreOpen(false);
      toast.success(
        t("skills.restoreFromBackup.success", { name: installed[0]?.name }),
        { closeButton: true },
      );
      reportEnableFailures(failures);
    } catch (error) {
      toast.error(t("skills.restoreFromBackup.failed"), {
        description: String(error),
      });
    } finally {
      endWrite();
    }
  };

  const confirmDeleteBackup = async (backup: SkillBackupEntry) => {
    if (!beginWrite(true)) return;
    try {
      let deleteSucceeded = false;
      let deleteError: unknown;
      try {
        await deleteBackupMutation.mutateAsync(backup.backupId);
        deleteSucceeded = true;
      } catch (error) {
        deleteError = error;
      }

      // The backups query is disabled by default, so invalidation alone
      // does not fetch authoritative data. Explicitly refresh after both
      // success and failure (remove_dir_all may have made partial progress).
      let refreshedBackups: SkillBackupEntry[] | undefined;
      try {
        const result = await refetchSkillBackups({ throwOnError: true });
        refreshedBackups = result.data;
      } catch (error) {
        // A refresh failure must not turn a completed deletion into a false
        // "delete failed" report, or replace the original deletion error.
        console.error("Failed to refresh Skill backups after deletion:", error);
      }

      if (!deleteSucceeded) {
        if (
          refreshedBackups &&
          !refreshedBackups.some((entry) => entry.backupId === backup.backupId)
        ) {
          setConfirm(null);
        }
        toast.error(t("skills.restoreFromBackup.deleteFailed"), {
          description: String(deleteError),
        });
      } else {
        setConfirm(null);
        toast.success(
          t("skills.restoreFromBackup.deleteSuccess", {
            name: backup.skill.name,
          }),
          { closeButton: true },
        );
      }
    } finally {
      endWrite();
    }
  };

  const openDocs = async (skill: InstalledSkill) => {
    const url =
      skill.readmeUrl ||
      (skill.repoOwner && skill.repoName
        ? repoWebUrl({
            host: skill.repoHost,
            owner: skill.repoOwner,
            name: skill.repoName,
          })
        : undefined);
    if (!url) return;
    try {
      await settingsApi.openExternal(url);
    } catch {
      // ignore
    }
  };

  const copyName = async (skill: InstalledSkill) => {
    try {
      await copyText(skill.name);
      toast.success(t("skillsPage.toast.copiedName", { name: skill.name }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const openDirectory = async (skill: InstalledSkill) => {
    try {
      await skillsApi.openSkillDir(skill.directory);
    } catch (error) {
      toast.error(t("skillsPage.toast.openDirFailed"), {
        description: extractErrorMessage(error),
      });
    }
  };
  return {
    handleOpenImport,
    handleImport,
    handleInstallFromZip,
    handleInstallFromMdFile,
    handleImportFromFolder,
    handleDropPaths,
    handleConfirmLocalFolderImport,
    handleOpenRestoreFromBackup,
    handleRestoreFromBackup,
    confirmDeleteBackup,
    openDocs,
    copyName,
    openDirectory,
  };
}
export type SkillTransferActions = ReturnType<typeof useSkillTransferActions>;
