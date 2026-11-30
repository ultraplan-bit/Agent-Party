import { useQuery } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { promptsApi, type PiPromptFileKind } from "@/lib/api/prompts";
import { extractErrorMessage } from "@/utils/errorUtils";

export type EditablePiPromptFileKind = PiPromptFileKind;

export const EDITABLE_FILES: Array<{
  kind: EditablePiPromptFileKind;
  filename: "APPEND_SYSTEM.md" | "SYSTEM.md";
  titleKey: string;
  descriptionKey: string;
  recommended?: boolean;
}> = [
  {
    kind: "system_append",
    filename: "APPEND_SYSTEM.md",
    titleKey: "pi.prompts.systemAppend",
    descriptionKey: "pi.prompts.systemAppendDescription",
    recommended: true,
  },
  {
    kind: "system_override",
    filename: "SYSTEM.md",
    titleKey: "pi.prompts.systemOverride",
    descriptionKey: "pi.prompts.systemOverrideDescription",
  },
];

export const promptFileKey = (kind: EditablePiPromptFileKind) =>
  ["pi", "promptFile", kind] as const;

export const promptTemplatesKey = ["pi", "promptTemplates"] as const;

/** 编辑页保存用的 mutation key：页面据此在保存进行中锁住导航 */
export const PI_PROMPT_SAVE_MUTATION_KEY = ["pi", "promptSave"] as const;

export function usePiPromptTemplatesQuery() {
  return useQuery({
    queryKey: promptTemplatesKey,
    queryFn: () => promptsApi.listPiPromptTemplates(),
  });
}

export function showMutationError(error: unknown, fallback: string) {
  toast.error(extractErrorMessage(error) || fallback);
}

export interface PiResourceAvailabilityProps {
  available?: boolean;
  onEditingChange?: (editing: boolean) => void;
}
