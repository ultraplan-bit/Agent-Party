import React, { useRef, useState } from "react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Sheet,
  SheetBody,
  SheetDescription,
  SheetPageContent,
  SheetFooter,
} from "@/components/ui/sheet";
import { APP_IDS_WITH } from "@/config/appSpecs";
import { McpFormModalProps } from "./editor/mcpEditorTypes";
import { useMcpEditor } from "./editor/useMcpEditor";
import { McpTemplatePicker } from "./editor/McpTemplatePicker";
import { McpBatchPreview } from "./editor/McpBatchPreview";
import { McpNameField } from "./editor/McpNameField";
import { McpConnectionFields } from "./editor/McpConnectionFields";
import { McpDeploymentFields } from "./editor/McpDeploymentFields";

/**
 * MCP 添加 / 编辑抽屉（宽 560）：模板、粘贴识别、表单 ⇄ JSON、写入到、说明与链接。
 * 旧版的「配置向导」并进了表单。
 */
const McpFormModal: React.FC<McpFormModalProps> = ({
  editingId,
  initialData,
  initialPreset,
  initialPasteText,
  existingServers = {},
  agentApp,
  visibleAppIds = APP_IDS_WITH.mcp,
  defaultEnabledApps,
  hideDeployment = false,
  libraryOnly = false,
  presentation = "page",
  onSavedIds,
  onSave,
  onClose,
}) => {
  const { t } = useTranslation();
  const editor = useMcpEditor({
    editingId,
    initialData,
    initialPreset,
    initialPasteText,
    existingServers,
    agentApp,
    visibleAppIds,
    defaultEnabledApps,
    hideDeployment,
    libraryOnly,
    onSavedIds,
    onSave,
  });
  const { batch, saving, savingRef, handleSubmit, title, submitLabel } = editor;
  const draft = JSON.stringify([editor.name, editor.conn, editor.meta, editor.apps, editor.jsonText, editor.pasteText, batch]);
  const initialDraft = useRef(draft);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const handleClose = () => {
    if (savingRef.current) return;
    if (presentation === "dialog" && draft !== initialDraft.current) setConfirmDiscard(true);
    else onClose();
  };
  return (
    <Sheet
      open
      modal={presentation === "dialog"}
      onOpenChange={(open) => {
        if (!open) handleClose();
      }}
    >
      <SheetPageContent
        presentation={presentation}
        title={title}
        closeLabel={t("common.back")}
        onEscapeKeyDown={(event) => { if (savingRef.current) event.preventDefault(); }}
        aria-describedby={undefined}
      >
        {libraryOnly && <SheetDescription className="px-6 pt-3 text-sm text-fg-2">{t("profiles.resources.libraryDraftHint", {
          defaultValue: "Resources are saved to the shared library and selected only in this profile draft. They take effect when the profile is applied. Cancelling the profile keeps library resources.",
        })}</SheetDescription>}
        <SheetBody className="flex flex-col gap-5 px-6 pb-6 pt-5">
          <McpTemplatePicker editor={editor} />
          {batch ? (
            <McpBatchPreview editor={editor} />
          ) : (
            <>
              <McpNameField editor={editor} />
              <McpConnectionFields editor={editor} />
            </>
          )}
          <McpDeploymentFields
            editor={editor}
            agentApp={agentApp}
            visibleAppIds={visibleAppIds}
            hideDeployment={hideDeployment || libraryOnly}
          />
        </SheetBody>

        <SheetFooter className="h-14 px-6 py-0">
          <Button
            type="button"
            variant="neutral"
            size="regular"
            disabled={saving}
            onClick={handleClose}
          >
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="solid"
            size="regular"
            disabled={saving}
            onClick={handleSubmit}
          >
            {saving ? t("common.saving") : submitLabel}
          </Button>
        </SheetFooter>
        <ConfirmDialog
          isOpen={confirmDiscard}
          title={t("prompts.library.discardTitle")}
          message={t("prompts.library.discardHint")}
          confirmText={t("prompts.library.discard")}
          cancelText={t("prompts.library.keepEditing")}
          onConfirm={onClose}
          onCancel={() => setConfirmDiscard(false)}
        />
      </SheetPageContent>
    </Sheet>
  );
};

export default McpFormModal;
