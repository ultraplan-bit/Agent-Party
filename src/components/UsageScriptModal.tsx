import React from "react";
import { Play, Wand2, Save } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  UsageScriptModalProps,
  NATIVE_USAGE_TEMPLATES,
} from "./usage-script/usageScriptTemplates";
import { useUsageScriptDraft } from "./usage-script/useUsageScriptDraft";
import { useUsageScriptActions } from "./usage-script/useUsageScriptActions";
import { UsageTemplateSelector } from "./usage-script/UsageTemplateSelector";
import { UsageCredentialFields } from "./usage-script/UsageCredentialFields";
import { UsageTimingFields } from "./usage-script/UsageTimingFields";
import { UsageScriptEditor } from "./usage-script/UsageScriptEditor";
const UsageScriptModal: React.FC<UsageScriptModalProps> = ({
  provider,
  appId,
  isOpen,
  onClose,
  onSave,
}) => {
  const { t } = useTranslation();
  const draft = useUsageScriptDraft({ provider, appId, onClose, onSave });
  const { handleTest, handleFormat } = useUsageScriptActions(
    provider,
    appId,
    draft,
  );
  const {
    showUsageConfirm,
    setShowUsageConfirm,
    script,
    testing,
    selectedTemplate,
    handleEnableToggle,
    handleUsageConfirm,
    handleSave,
  } = draft;
  const footer = (
    <>
      <div className="flex gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={handleTest}
          disabled={!script.enabled || testing}
        >
          <Play size={14} className="mr-1" />
          {testing ? t("usageScript.testing") : t("usageScript.testScript")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={handleFormat}
          disabled={
            !script.enabled ||
            NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "")
          }
        >
          <Wand2 size={14} className="mr-1" />
          {t("usageScript.format")}
        </Button>
      </div>

      <div className="flex gap-2">
        <Button
          variant="outline"
          onClick={onClose}
          className="border-border/20 hover:bg-subtle hover:text-accent-foreground"
        >
          {t("common.cancel")}
        </Button>
        <Button onClick={handleSave}>
          <Save size={16} className="mr-2" />
          {t("usageScript.saveConfig")}
        </Button>
      </div>
    </>
  );

  return (
    <FullScreenPanel
      isOpen={isOpen}
      trackUnsavedChanges
      title={`${t("usageScript.title")} - ${provider.name}`}
      onClose={onClose}
      footer={footer}
    >
      <div className="glass rounded-xl border border-white/10 px-6 py-4 flex items-center justify-between gap-4">
        <p className="text-base font-medium leading-none text-fg-1">
          {t("usageScript.enableUsageQuery")}
        </p>
        <Switch
          checked={script.enabled}
          onCheckedChange={handleEnableToggle}
          aria-label={t("usageScript.enableUsageQuery")}
        />
      </div>

      {script.enabled && (
        <div className="space-y-6">
          <div className="space-y-4 glass rounded-xl border border-white/10 p-6">
            <UsageTemplateSelector
              appId={appId}
              provider={provider}
              draft={draft}
            />
            <UsageCredentialFields draft={draft} />
            <UsageTimingFields draft={draft} />
          </div>
          <UsageScriptEditor draft={draft} />
        </div>
      )}

      <ConfirmDialog
        isOpen={showUsageConfirm}
        variant="info"
        title={t("confirm.usage.title")}
        message={t("confirm.usage.message")}
        confirmText={t("confirm.usage.confirm")}
        onConfirm={() => void handleUsageConfirm()}
        onCancel={() => setShowUsageConfirm(false)}
      />
    </FullScreenPanel>
  );
};

export default UsageScriptModal;
