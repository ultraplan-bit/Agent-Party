import type { Dispatch, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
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
}

/** 「指令」页签：选择提示词并预览其内容。 */
export function ProfileInstructionsSection({
  hidden,
  config,
  setConfig,
  prompts,
  selectedPrompt,
  missingPromptId,
  missingPromptName,
  selectClass,
}: ProfileInstructionsSectionProps) {
  const { t } = useTranslation();
  return (
    <div hidden={hidden} className="space-y-4">
      <label className="block space-y-2 text-sm">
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
      <p className="text-sm text-fg-2">
        {t("profiles.editor.instructionHint")}
      </p>
      {selectedPrompt && (
        <pre className="max-h-[50vh] overflow-auto whitespace-pre-wrap break-words rounded-panel border border-border bg-surface p-4 font-mono text-xs leading-relaxed">
          {selectedPrompt.content}
        </pre>
      )}
    </div>
  );
}
