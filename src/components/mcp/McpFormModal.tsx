import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Sheet,
  SheetBody,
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
  existingServers = {},
  agentApp,
  visibleAppIds = APP_IDS_WITH.mcp,
  defaultEnabledApps,
  hideDeployment = false,
  onSave,
  onClose,
}) => {
  const { t } = useTranslation();
  const editor = useMcpEditor({
    editingId,
    initialData,
    initialPreset,
    existingServers,
    agentApp,
    visibleAppIds,
    defaultEnabledApps,
    hideDeployment,
    onSave,
  });
  const { batch, saving, savingRef, handleSubmit, title, submitLabel } = editor;
  return (
    <Sheet
      open
      modal={false}
      onOpenChange={(open) => {
        if (!open && !savingRef.current) onClose();
      }}
    >
      <SheetPageContent
        title={title}
        closeLabel={t("common.back")}
        aria-describedby={undefined}
      >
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
            hideDeployment={hideDeployment}
          />
        </SheetBody>

        <SheetFooter className="h-14 px-6 py-0">
          <Button
            type="button"
            variant="neutral"
            size="regular"
            disabled={saving}
            onClick={onClose}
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
      </SheetPageContent>
    </Sheet>
  );
};

export default McpFormModal;
