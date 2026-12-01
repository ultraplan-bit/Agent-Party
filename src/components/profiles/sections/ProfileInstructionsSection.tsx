import type { Dispatch, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import type { ProfileConfig } from "@/lib/api/profiles";
import type { Prompt } from "@/lib/api/prompts";

interface ProfileInstructionsSectionProps {
  hidden: boolean;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
  prompts: Record<string, Prompt>;
  selectedPrompt?: Prompt;
  missingPromptId?: string | null;
  missingPromptName?: string;
  selectClass: string;
  onOpenResources: () => void;
}

/** 「指令」页签：选择提示词并预览其内容；跟随全局资源时只显示跳转提示。 */
export function ProfileInstructionsSection({
  hidden,
  config,
  setConfig,
  prompts,
  selectedPrompt,
  missingPromptId,
  missingPromptName,
  selectClass,
  onOpenResources,
}: ProfileInstructionsSectionProps) {
  const { t } = useTranslation();
  return (
    <div hidden={hidden} className="space-y-4">
      {config.followGlobalResources && (
        <p className="flex flex-wrap items-center gap-2 text-sm text-fg-2">
          <span>{t("profiles.editor.instructionsFollowHint")}</span>
          <Button
            type="button"
            variant="link"
            size="sm"
            onClick={onOpenResources}
          >
            {t("profiles.editor.resourcesTab")}
          </Button>
        </p>
      )}
      <label
        className="block space-y-2 text-sm"
        hidden={config.followGlobalResources}
      >
        <span>{t("profiles.editor.prompt")}</span>
        <select
          className={selectClass}
          value={config.promptId ?? ""}
          onChange={(event) =>
            setConfig((current) => ({
              ...current,
              promptId: event.target.value || null,
            }))
          }
        >
          <option value="">{t("profiles.editor.noPrompt")}</option>
          {missingPromptId && (
            <option value={missingPromptId}>
              {missingPromptName
                ? `${missingPromptName} (${missingPromptId}) · ${t("profiles.editor.unavailable")}`
                : t("profiles.editor.missing", { id: missingPromptId })}
            </option>
          )}
          {Object.values(prompts).map((prompt) => (
            <option key={prompt.id} value={prompt.id}>
              {prompt.name}
            </option>
          ))}
        </select>
      </label>
      <p className="text-sm text-fg-2" hidden={config.followGlobalResources}>
        {t("profiles.editor.instructionHint")}
      </p>
      {selectedPrompt && !config.followGlobalResources && (
        <pre className="max-h-[50vh] overflow-auto whitespace-pre-wrap break-words rounded-panel border border-border bg-surface p-4 font-mono text-xs leading-relaxed">
          {selectedPrompt.content}
        </pre>
      )}
    </div>
  );
}
