import { useTranslation } from "react-i18next";
import {
  ResourceGlobalToggle,
  ResourceUsageSheet,
} from "@/components/resources/ResourceUsageSheet";
import { ResourceTagsDialog } from "@/components/resources/ResourceTagsDialog";
import { BatchResourceTagsDialog } from "@/components/resources/BatchResourceTagsDialog";
import { V7ConfirmDialog } from "@/components/mcp/formBits";
import { SkillImportDialog } from "../SkillImportDialog";
import { SkillLocalImportDialog } from "../SkillLocalImportDialog";
import { SkillRestoreDialog } from "../SkillRestoreDialog";
import { SkillsStorageSheet } from "../SkillsStorageSheet";
import { BACKUP_DIR, failKey } from "./types";
import type { SkillsPanelState } from "./useSkillsPanelState";
import type { SkillWriteActions } from "./useSkillWriteActions";
import type { SkillTransferActions } from "./useSkillTransferActions";
import { RepoManagerContainer } from "./SkillRepoManager";
export function SkillsPanelDialogs({
  state,
  writes,
  transfers,
}: {
  state: Pick<
    SkillsPanelState,
    | "appIds"
    | "libraryOnly"
    | "targets"
    | "setUsageId"
    | "tagOptions"
    | "editingTagsSkill"
    | "setEditingTagsSkillId"
    | "batchTagsOpen"
    | "setBatchTagsOpen"
    | "selected"
    | "updateTagsMutation"
    | "fails"
    | "confirm"
    | "setConfirm"
    | "importOpen"
    | "setImportOpen"
    | "localFolderImport"
    | "setLocalFolderImport"
    | "restoreOpen"
    | "setRestoreOpen"
    | "storageOpen"
    | "setStorageOpen"
    | "repoManagerOpen"
    | "setRepoManagerOpen"
    | "writePending"
    | "isUpdatingMany"
    | "writeLockRef"
    | "checkUpdatesLockRef"
    | "skillBackups"
    | "isFetchingSkillBackups"
    | "deleteBackupMutation"
    | "restoreBackupMutation"
    | "unmanagedSkills"
    | "importMutation"
    | "importLocalPathsMutation"
    | "isCheckingUpdates"
    | "mutationPending"
    | "names"
    | "installedSkills"
    | "usageSkill"
    | "applicableSkillUpdates"
    | "nUpdates"
    | "removeMissingTargets"
    | "uninstallTargets"
    | "nUninstallMissing"
  >;
  writes: Pick<
    SkillWriteActions,
    | "writeOne"
    | "removeMissing"
    | "uninstallIds"
    | "updateIds"
    | "handleSaveSkillTags"
    | "handleBatchUpdateSkillTags"
  >;
  transfers: Pick<
    SkillTransferActions,
    | "handleImport"
    | "handleImportFromFolder"
    | "handleConfirmLocalFolderImport"
    | "handleRestoreFromBackup"
    | "confirmDeleteBackup"
    | "openDocs"
  >;
}) {
  const { t } = useTranslation();
  const {
    appIds,
    libraryOnly,
    targets,
    setUsageId,
    tagOptions,
    editingTagsSkill,
    setEditingTagsSkillId,
    batchTagsOpen,
    setBatchTagsOpen,
    selected,
    updateTagsMutation,
    fails,
    confirm,
    setConfirm,
    importOpen,
    setImportOpen,
    localFolderImport,
    setLocalFolderImport,
    restoreOpen,
    setRestoreOpen,
    storageOpen,
    setStorageOpen,
    repoManagerOpen,
    setRepoManagerOpen,
    writePending,
    isUpdatingMany,
    writeLockRef,
    checkUpdatesLockRef,
    skillBackups,
    isFetchingSkillBackups,
    deleteBackupMutation,
    restoreBackupMutation,
    unmanagedSkills,
    importMutation,
    importLocalPathsMutation,
    isCheckingUpdates,
    mutationPending,
    names,
    installedSkills,
    usageSkill,
    applicableSkillUpdates,
    nUpdates,
    removeMissingTargets,
    uninstallTargets,
    nUninstallMissing,
  } = state;
  const {
    writeOne,
    removeMissing,
    uninstallIds,
    updateIds,
    handleSaveSkillTags,
    handleBatchUpdateSkillTags,
  } = writes;
  const {
    handleImport,
    handleImportFromFolder,
    handleConfirmLocalFolderImport,
    handleRestoreFromBackup,
    confirmDeleteBackup,
    openDocs,
  } = transfers;
  return (
    <>
      <V7ConfirmDialog
        open={confirm?.kind === "uninstall"}
        // 卸载前会备份、能从备份恢复：可恢复操作，不用红色确认键
        danger={false}
        title={
          uninstallTargets.length === 1
            ? t("skillsPage.confirm.uninstallOne", {
                name: uninstallTargets[0].name,
              })
            : t("skillsPage.confirm.uninstallMany", {
                count: uninstallTargets.length,
              })
        }
        body={
          <>
            {t("skillsPage.confirm.uninstallBody", { path: BACKUP_DIR })}
            {nUninstallMissing > 0 && (
              <>
                {" "}
                {t("skillsPage.missing.uninstallNote", {
                  count: nUninstallMissing,
                })}
              </>
            )}
          </>
        }
        confirmLabel={
          uninstallTargets.length === 1
            ? t("skills.uninstall")
            : t("skillsPage.confirm.uninstallManyButton", {
                count: uninstallTargets.length,
              })
        }
        pending={writePending}
        onConfirm={() =>
          confirm?.kind === "uninstall" && void uninstallIds(confirm.ids)
        }
        onCancel={() => setConfirm(null)}
      />

      <V7ConfirmDialog
        open={confirm?.kind === "removeMissing"}
        title={
          removeMissingTargets.length === 1
            ? t("skillsPage.missing.confirmTitleOne", {
                name: removeMissingTargets[0].name,
              })
            : t("skillsPage.missing.confirmTitle", {
                count: removeMissingTargets.length,
              })
        }
        body={t("skillsPage.missing.confirmBody")}
        details={
          <ul
            aria-label={t("skillsPage.missing.listAria")}
            className="max-h-60 divide-y divide-border overflow-y-auto rounded-control border border-border"
          >
            {removeMissingTargets.map((skill) => (
              <li
                key={skill.id}
                className="truncate px-3 py-2 text-body font-medium text-fg-1"
              >
                {skill.name}
              </li>
            ))}
          </ul>
        }
        confirmLabel={t("skillsPage.missing.confirmButton")}
        pending={writePending}
        onConfirm={() =>
          confirm?.kind === "removeMissing" && void removeMissing(confirm.ids)
        }
        onCancel={() => setConfirm(null)}
      />

      <V7ConfirmDialog
        open={confirm?.kind === "updateAll"}
        danger={false}
        title={t("skillsPage.confirm.updateAll", { count: nUpdates })}
        body={t("skillsPage.confirm.updateBody", { path: BACKUP_DIR })}
        details={
          <ul
            aria-label={t("skillsPage.confirm.updateListAria")}
            className="max-h-60 divide-y divide-border overflow-y-auto rounded-control border border-border"
          >
            {applicableSkillUpdates.map((update) => {
              const skill = installedSkills.find(
                (item) => item.id === update.id,
              );
              const repo =
                skill?.repoOwner && skill.repoName
                  ? `${skill.repoOwner}/${skill.repoName}`
                  : null;
              return (
                <li
                  key={update.id}
                  className="flex items-baseline gap-2 px-3 py-2 text-body"
                >
                  <span className="min-w-0 truncate font-medium text-fg-1">
                    {skill?.name ?? update.name}
                  </span>
                  {repo && skill && (
                    // 和列表行的来源链接一样：有 README 地址开 README，否则开仓库首页
                    <button
                      type="button"
                      onClick={() => void openDocs(skill)}
                      className="ms-auto shrink-0 rounded-sm font-mono text-caption text-fg-3 underline decoration-border-strong underline-offset-[3px] hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      {repo}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        }
        confirmLabel={t("skillsPage.confirm.updateAllButton", {
          count: nUpdates,
        })}
        pending={writePending || isUpdatingMany}
        onConfirm={() =>
          void updateIds(
            applicableSkillUpdates.map((update) => update.id),
            true,
          )
        }
        onCancel={() => setConfirm(null)}
      />

      {importOpen && unmanagedSkills && (
        <SkillImportDialog
          skills={unmanagedSkills}
          visibleAppIds={appIds}
          libraryOnly={libraryOnly}
          isImporting={importMutation.isPending}
          onImport={(imports) => void handleImport(imports)}
          onBrowseFolder={() => void handleImportFromFolder(true)}
          onClose={() => setImportOpen(false)}
        />
      )}

      {localFolderImport && (
        <SkillLocalImportDialog
          folderPath={localFolderImport.folderPath}
          skills={localFolderImport.skills}
          visibleAppIds={appIds}
          defaultApps={targets}
          libraryOnly={libraryOnly}
          isImporting={importLocalPathsMutation.isPending}
          onImport={(items) => void handleConfirmLocalFolderImport(items)}
          onClose={() => setLocalFolderImport(null)}
        />
      )}

      <SkillRestoreDialog
        open={restoreOpen}
        backups={skillBackups}
        isLoading={isFetchingSkillBackups}
        isRestoring={restoreBackupMutation.isPending}
        isDeleting={deleteBackupMutation.isPending}
        targetsLabel={names(targets)}
        libraryOnly={targets.length === 0}
        onRestore={(backupId) => void handleRestoreFromBackup(backupId)}
        onDelete={(backup) => {
          if (checkUpdatesLockRef.current || writeLockRef.current) return;
          setConfirm({ kind: "deleteBackup", backup });
        }}
        onClose={() => setRestoreOpen(false)}
      />

      <V7ConfirmDialog
        open={confirm?.kind === "deleteBackup"}
        title={t("skills.restoreFromBackup.deleteConfirmTitle")}
        body={
          confirm?.kind === "deleteBackup"
            ? t("skills.restoreFromBackup.deleteConfirmMessage", {
                name: confirm.backup.skill.name,
              })
            : ""
        }
        confirmLabel={t("skills.restoreFromBackup.delete")}
        pending={writePending}
        onConfirm={() =>
          confirm?.kind === "deleteBackup" &&
          void confirmDeleteBackup(confirm.backup)
        }
        onCancel={() => setConfirm(null)}
      />

      <SkillsStorageSheet open={storageOpen} onOpenChange={setStorageOpen} />

      {usageSkill && (
        <ResourceUsageSheet
          resourceName={usageSkill.name}
          apps={appIds}
          open
          busy={writePending || mutationPending}
          onOpenChange={(open) => {
            if (!open) setUsageId(null);
          }}
        >
          {appIds.map((app) => {
            const failure = fails[failKey(usageSkill.id, app)];
            return (
              <ResourceGlobalToggle
                key={app}
                app={app}
                enabled={Boolean(usageSkill.apps[app])}
                disabled={writePending || mutationPending || isCheckingUpdates}
                error={failure?.error}
                onToggle={(enabled) =>
                  void writeOne(usageSkill.id, app, enabled)
                }
                onRetry={
                  failure
                    ? () => void writeOne(usageSkill.id, app, failure.desired)
                    : undefined
                }
                note={
                  app === "pi"
                    ? t("skillsPage.piHelp")
                    : app === "omp"
                      ? t("appMatrix.ompDiscovery.help")
                      : undefined
                }
              />
            );
          })}
        </ResourceUsageSheet>
      )}

      {editingTagsSkill && (
        <ResourceTagsDialog
          key={editingTagsSkill.id}
          open
          resourceName={editingTagsSkill.name}
          initialTags={editingTagsSkill.tags ?? []}
          suggestedTags={tagOptions.map((item) => item.tag)}
          saving={updateTagsMutation.isPending || writePending}
          onSave={(tags) => void handleSaveSkillTags(editingTagsSkill.id, tags)}
          onClose={() => setEditingTagsSkillId(null)}
        />
      )}

      {batchTagsOpen && (
        <BatchResourceTagsDialog
          open
          selectedCount={selected.size}
          selectedItemsTags={installedSkills
            .filter((skill) => selected.has(skill.id))
            .map((skill) => skill.tags)}
          suggestedTags={tagOptions.map((item) => item.tag)}
          saving={updateTagsMutation.isPending || writePending}
          onApply={(mode, tags) => void handleBatchUpdateSkillTags(mode, tags)}
          onClose={() => setBatchTagsOpen(false)}
        />
      )}

      {repoManagerOpen && (
        <RepoManagerContainer onClose={() => setRepoManagerOpen(false)} />
      )}
    </>
  );
}
