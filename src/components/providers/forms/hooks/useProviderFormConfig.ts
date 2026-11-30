import { useMemo, useCallback } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import {
  overlayClaudeProviderFields,
  withClaudeGatewayDefaults,
} from "@/utils/claudeEditorOverlay";
import { usesGeminiStyleForm } from "@/config/appConfig";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
  GEMINI_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
  OPENCLAW_DEFAULT_CONFIG,
} from "../helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";
import type { ProviderFormProps } from "../providerFormTypes";

export function useProviderFormConfig({
  appId,
  initialData,
  claudeLiveBase,
}: Pick<ProviderFormProps, "appId" | "initialData" | "claudeLiveBase">) {
  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : appId === "claude"
          ? JSON.stringify(
              overlayClaudeProviderFields(
                claudeLiveBase ?? {},
                withClaudeGatewayDefaults(
                  JSON.parse(CLAUDE_DEFAULT_CONFIG) as Record<string, unknown>,
                  "custom",
                ),
              ),
              null,
              2,
            )
          : appId === "codex"
            ? CODEX_DEFAULT_CONFIG
            : usesGeminiStyleForm(appId)
              ? GEMINI_DEFAULT_CONFIG
              : appId === "opencode"
                ? OPENCODE_DEFAULT_CONFIG
                : appId === "openclaw"
                  ? OPENCLAW_DEFAULT_CONFIG
                  : appId === "hermes"
                    ? HERMES_DEFAULT_CONFIG
                    : CLAUDE_DEFAULT_CONFIG,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, appId, claudeLiveBase],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      if (form.getValues("settingsConfig") === config) {
        return;
      }
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  // Event handlers must read the current settingsConfig instead of rebuilding
  // JSON from a render-time snapshot: the JSON editor writes through
  // form.setValue, and a snapshot taken during render can predate those edits.
  const getSettingsConfig = useCallback(
    () => form.getValues("settingsConfig"),
    [form],
  );

  return {
    form,
    defaultValues,
    isSubmitting,
    handleSettingsConfigChange,
    getSettingsConfig,
  };
}
