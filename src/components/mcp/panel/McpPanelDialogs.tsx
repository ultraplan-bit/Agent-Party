import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  ResourceGlobalToggle,
  ResourceUsageSheet,
} from "@/components/resources/ResourceUsageSheet";
import { DialogTitle } from "@/components/ui/dialog";
import { ResourceTagsDialog } from "@/components/resources/ResourceTagsDialog";
import { BatchResourceTagsDialog } from "@/components/resources/BatchResourceTagsDialog";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { settingsApi } from "@/lib/api";
import McpFormModal from "../McpFormModal";
import { McpLocalImportDialog } from "../McpLocalImportDialog";
import { McpSmartPasteDialog } from "../McpSmartPasteDialog";
import { ompDiscoveryColumnNote } from "../AppMatrix";
import { DisclosureButton, V7ConfirmDialog, V7Dialog } from "../formBits";
import { IMPORT_SOURCE_FILES, failKey } from "./mcpPanelState";
import type { McpPanelState } from "./useMcpPanelState";
import type { McpPanelActions } from "./useMcpPanelActions";
export function McpPanelDialogs({
  state,
  actions,
}: {
  state: Pick<
    McpPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "drawer"
    | "setDrawer"
    | "smartPaste"
    | "setSmartPaste"
    | "deleteId"
    | "setDeleteId"
    | "importReport"
    | "setImportReport"
    | "importFilesOpen"
    | "setImportFilesOpen"
    | "localImport"
    | "setLocalImport"
    | "importLocalMutation"
    | "usageId"
    | "setUsageId"
    | "editingTagsServer"
    | "setEditingTagsId"
    | "batchTagsOpen"
    | "setBatchTagsOpen"
    | "selectedEntries"
    | "tagOptions"
    | "fails"
    | "writePending"
    | "writeLockRef"
    | "serversMap"
    | "mutationPending"
    | "usageTarget"
    | "deleteTarget"
    | "deleteApps"
    | "listSeparator"
  >;
  actions: Pick<
    McpPanelActions,
    | "writeOne"
    | "confirmDelete"
    | "handleSaveMcpTags"
    | "handleBatchUpdateMcpTags"
    | "handleConfirmLocalImport"
    | "handleApplySmartPaste"
  >;
}) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    drawer,
    setDrawer,
    smartPaste,
    setSmartPaste,
    deleteId,
    setDeleteId,
    importReport,
    setImportReport,
    importFilesOpen,
    setImportFilesOpen,
    localImport,
    setLocalImport,
    importLocalMutation,
    usageId,
    setUsageId,
    editingTagsServer,
    setEditingTagsId,
    batchTagsOpen,
    setBatchTagsOpen,
    selectedEntries,
    tagOptions,
    fails,
    writePending,
    writeLockRef,
    serversMap,
    mutationPending,
    usageTarget,
    deleteTarget,
    deleteApps,
    listSeparator,
  } = state;
  const {
    writeOne,
    confirmDelete,
    handleSaveMcpTags,
    handleBatchUpdateMcpTags,
    handleConfirmLocalImport,
    handleApplySmartPaste,
  } = actions;
  return (
    <>
      {usageId && usageTarget && (
        <ResourceUsageSheet
          resourceName={usageTarget.name?.trim() || usageId}
          apps={appIds}
          open
          onOpenChange={(open) => {
            if (!open && !writeLockRef.current && !mutationPending)
              setUsageId(null);
          }}
          busy={writePending || mutationPending}
        >
          {appIds.map((app) => {
            const failure = fails[failKey(usageId, app)];
            const discovery = ompDiscoveryColumnNote(app, t);
            return (
              <ResourceGlobalToggle
                key={app}
                app={app}
                enabled={Boolean(usageTarget.apps[app])}
                disabled={writePending || mutationPending}
                error={failure?.error}
                onRetry={
                  failure
                    ? () => void writeOne(usageId, app, failure.desired)
                    : undefined
                }
                onToggle={(enabled) => void writeOne(usageId, app, enabled)}
                note={
                  discovery.help && (
                    <div className="space-y-1">
                      <p>{discovery.help.body}</p>
                      {discovery.docsLink && (
                        <button
                          type="button"
                          className="underline underline-offset-2"
                          onClick={() =>
                            void settingsApi
                              .openExternal(discovery.docsLink!.url)
                              .catch(() => undefined)
                          }
                        >
                          {discovery.docsLink.label}
                        </button>
                      )}
                    </div>
                  )
                }
              />
            );
          })}
        </ResourceUsageSheet>
      )}

      {editingTagsServer && (
        <ResourceTagsDialog
          key={editingTagsServer.id}
          open
          resourceName={editingTagsServer.name?.trim() || editingTagsServer.id}
          initialTags={editingTagsServer.tags ?? []}
          suggestedTags={tagOptions.map((item) => item.tag)}
          saving={writePending}
          onSave={(tags) => void handleSaveMcpTags(editingTagsServer.id, tags)}
          onClose={() => setEditingTagsId(null)}
        />
      )}

      {batchTagsOpen && (
        <BatchResourceTagsDialog
          open
          selectedCount={selectedEntries.length}
          selectedItemsTags={selectedEntries.map(([, server]) => server.tags)}
          suggestedTags={tagOptions.map((item) => item.tag)}
          saving={writePending}
          onApply={(mode, tags) => void handleBatchUpdateMcpTags(mode, tags)}
          onClose={() => setBatchTagsOpen(false)}
        />
      )}

      {drawer && (
        <McpFormModal
          key={
            drawer.mode === "edit"
              ? `edit:${drawer.id}`
              : drawer.preset
                ? `add:${drawer.preset.id}`
                : drawer.initialPasteText
                  ? `add:paste:${drawer.initialPasteText.length}`
                  : "add"
          }
          editingId={drawer.mode === "edit" ? drawer.id : undefined}
          initialData={
            drawer.mode === "edit" ? serversMap?.[drawer.id] : undefined
          }
          initialPreset={drawer.mode === "add" ? drawer.preset : undefined}
          initialPasteText={
            drawer.mode === "add" ? drawer.initialPasteText : undefined
          }
          existingServers={serversMap ?? {}}
          agentApp={agentApp}
          visibleAppIds={appIds}
          defaultEnabledApps={
            agentApp ? [agentApp] : libraryOnly ? [] : undefined
          }
          hideDeployment={libraryOnly}
          onSave={() => setDrawer(null)}
          onClose={() => setDrawer(null)}
        />
      )}

      <McpSmartPasteDialog
        open={smartPaste.open}
        initialText={smartPaste.initialText}
        onApply={handleApplySmartPaste}
        onClose={() => setSmartPaste({ open: false, initialText: "" })}
      />

      <V7ConfirmDialog
        open={deleteId !== null}
        title={t("mcpPage.deleteTitle", {
          id: deleteTarget?.name?.trim() || deleteId || "",
        })}
        body={
          deleteApps.length
            ? t("mcpPage.deleteBodyApps", {
                apps: deleteApps.join(listSeparator),
              })
            : t("mcpPage.deleteBody")
        }
        confirmLabel={t("common.delete")}
        pending={writePending}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setDeleteId(null)}
      />

      {localImport && (
        <McpLocalImportDialog
          origin={localImport.origin}
          scan={localImport.scan}
          sourcePath={localImport.sourcePath}
          visibleAppIds={appIds}
          defaultEnabledApps={agentApp ? [agentApp] : []}
          libraryOnly={libraryOnly}
          isImporting={importLocalMutation.isPending}
          onImport={(items, apps) => void handleConfirmLocalImport(items, apps)}
          onClose={() => setLocalImport(null)}
        />
      )}

      <V7Dialog
        open={importReport !== null}
        onOpenChange={(open) => {
          if (!open) setImportReport(null);
        }}
        describedBy="mcp-import-lead"
      >
        {importReport && (
          <>
            <div className="flex shrink-0 flex-col gap-1.5">
              <DialogTitle className="text-section">
                {t("mcpPage.import.title")}
              </DialogTitle>
              <p id="mcp-import-lead" className="m-0 text-body">
                {importReport.added.length
                  ? t("mcpPage.import.added", {
                      count: importReport.added.length,
                      names: importReport.added.join(listSeparator),
                    })
                  : t("mcpPage.import.none")}
              </p>
              {importReport.hadExisting && (
                <p className="m-0 text-body text-fg-2">
                  {t("mcpPage.import.sameName")}
                </p>
              )}
            </div>
            <div className="flex min-h-0 flex-col gap-4 overflow-y-auto scroll-stable overscroll-contain">
              {importReport.error && (
                <section className="flex flex-col gap-2">
                  <h3 className="m-0 text-body font-semibold">
                    {t("mcpPage.import.failedTitle")}
                  </h3>
                  <code className="rounded-[8px] bg-subtle px-3 py-2 font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
                    {importReport.error}
                  </code>
                </section>
              )}
              <div className="flex flex-col gap-2">
                <DisclosureButton
                  open={importFilesOpen}
                  controls="mcp-import-files"
                  onToggle={() => setImportFilesOpen((value) => !value)}
                >
                  {t("mcpPage.import.filesTitle")}
                </DisclosureButton>
                {importFilesOpen && (
                  <ul
                    id="mcp-import-files"
                    className="m-0 flex list-none flex-col gap-1 rounded-panel bg-subtle px-3.5 py-2.5"
                  >
                    {appIds.map((app) => (
                      <li
                        key={app}
                        className="flex min-w-0 items-baseline gap-3 text-caption"
                      >
                        <span className="w-[84px] shrink-0 text-fg-2">
                          {APP_DISPLAY_NAME[app]}
                        </span>
                        <span className="min-w-0">
                          <code className="whitespace-nowrap font-mono">
                            {IMPORT_SOURCE_FILES[app].file}
                          </code>
                          {IMPORT_SOURCE_FILES[app].noteKey && (
                            <span className="text-fg-2">
                              {t(IMPORT_SOURCE_FILES[app].noteKey as string)}
                            </span>
                          )}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
            <div className="flex shrink-0 justify-end pt-1">
              <Button
                type="button"
                variant="solid"
                size="regular"
                autoFocus
                onClick={() => setImportReport(null)}
              >
                {t("mcpPage.import.ok")}
              </Button>
            </div>
          </>
        )}
      </V7Dialog>
    </>
  );
}
