import { ClaudeRoleModels } from "./ClaudeRoleModels";
import { useClaudeModelFetch } from "./useClaudeModelFetch";
import type { ClaudeFormFieldsProps } from "./claudeFieldValues";

export type ClaudeProviderModelOverridesProps = Pick<
  ClaudeFormFieldsProps,
  | "providerId"
  | "category"
  | "apiKey"
  | "baseUrl"
  | "apiFormat"
  | "apiKeyField"
  | "isFullUrl"
  | "customUserAgent"
  | "localProxyHeadersOverride"
  | "claudeModel"
  | "defaultHaikuModel"
  | "defaultHaikuModelName"
  | "defaultSonnetModel"
  | "defaultSonnetModelName"
  | "defaultOpusModel"
  | "defaultOpusModelName"
  | "defaultFableModel"
  | "defaultFableModelName"
  | "subagentModel"
  | "onModelChange"
  | "directModeFormatNotice"
>;

export function ClaudeProviderModelOverrides(
  props: ClaudeProviderModelOverridesProps,
) {
  const fields = {
    ...props,
    isCopilotPreset: false,
    isCodexOauthPreset: false,
    isXaiOauthPreset: false,
    variant: "connections" as const,
    modelSuggestions: [],
  };
  const modelFetch = useClaudeModelFetch(fields);

  return <ClaudeRoleModels fields={fields} modelFetch={modelFetch} />;
}
