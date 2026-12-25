import {
  workbuddyProviderPresets,
  type WorkBuddyProviderPreset,
} from "./workbuddyProviderPresets";

/** CodeBuddy uses the WorkBuddy custom-model fields with its own preset list. */
export type CodeBuddyProviderPreset = WorkBuddyProviderPreset;

export const codebuddyProviderPresets: CodeBuddyProviderPreset[] =
  workbuddyProviderPresets.map((preset) => ({ ...preset }));
