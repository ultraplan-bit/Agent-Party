export const CLAUDE_ROLE_NATIVE_DISPLAY_NAMES = {
  fable: "Claude Fable",
  opus: "Claude Opus",
  sonnet: "Claude Sonnet",
  haiku: "Claude Haiku",
} as const;

export const CLAUDE_MODEL_ROLE_FIELDS = [
  {
    role: "fable",
    labelKey: "providerForm.modelRoleFable",
    modelField: "ANTHROPIC_DEFAULT_FABLE_MODEL",
    displayNameField: "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    nativeDisplayName: CLAUDE_ROLE_NATIVE_DISPLAY_NAMES.fable,
    inputId: "claudeDefaultFableModel",
  },
  {
    role: "opus",
    labelKey: "providerForm.modelRoleOpus",
    modelField: "ANTHROPIC_DEFAULT_OPUS_MODEL",
    displayNameField: "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    nativeDisplayName: CLAUDE_ROLE_NATIVE_DISPLAY_NAMES.opus,
    inputId: "claudeDefaultOpusModel",
  },
  {
    role: "sonnet",
    labelKey: "providerForm.modelRoleSonnet",
    modelField: "ANTHROPIC_DEFAULT_SONNET_MODEL",
    displayNameField: "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    nativeDisplayName: CLAUDE_ROLE_NATIVE_DISPLAY_NAMES.sonnet,
    inputId: "claudeDefaultSonnetModel",
  },
  {
    role: "haiku",
    labelKey: "providerForm.modelRoleHaiku",
    modelField: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    displayNameField: "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    nativeDisplayName: CLAUDE_ROLE_NATIVE_DISPLAY_NAMES.haiku,
    inputId: "claudeDefaultHaikuModel",
  },
] as const;

export function hasNativeClaudeDisplayNames(
  env: Record<string, string | undefined>,
): boolean {
  return CLAUDE_MODEL_ROLE_FIELDS.every(
    (field) =>
      (env[field.displayNameField] ?? "").trim() === field.nativeDisplayName,
  );
}

export const CLAUDE_SUBAGENT_MODEL_FIELD =
  "CLAUDE_CODE_SUBAGENT_MODEL" as const;

export const CODEX_AGENT_MODEL_FIELDS = {
  subagentModel: "default_subagent_model",
  subagentReasoningEffort: "default_subagent_reasoning_effort",
  maxThreads: "max_threads",
} as const;
