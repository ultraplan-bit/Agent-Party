import { useMemo, useCallback } from "react";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { type AppId } from "@/lib/api";
import type { ProviderCategory, ClaudeApiKeyField } from "@/types";
import { getApiKeyFromConfig } from "@/utils/providerConfigUtils";
import {
  claudeStackModelsFromEnv,
  createClaudeStackModelRow,
  type ClaudeStackModelRow,
} from "../ClaudeStackModelsField";
import { useApiKeyState, useBaseUrlState, useModelState } from "../hooks";

import type { UseFormReturn } from "react-hook-form";
import {
  asRecord,
  claudeStackDefaultModel,
} from "../helpers/providerFormNormalization";

interface Options {
  appId: AppId;
  category: ProviderCategory | undefined;
  form: UseFormReturn<ProviderFormData>;
  handleSettingsConfigChange: (value: string) => void;
  getSettingsConfig: () => string;
  selectedPresetId: string | null;
  localApiKeyField: ClaudeApiKeyField;
  setLocalApiKeyField: (field: ClaudeApiKeyField) => void;
  claudeStackRows: ClaudeStackModelRow[] | null;
  setClaudeStackRows: (rows: ClaudeStackModelRow[]) => void;
}
export function useClaudeProviderEditor({
  appId,
  category,
  form,
  handleSettingsConfigChange,
  getSettingsConfig,
  selectedPresetId,
  localApiKeyField,
  setLocalApiKeyField,
  claudeStackRows,
  setClaudeStackRows,
}: Options) {
  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    getConfig: getSettingsConfig,
    selectedPresetId,
    category,
    appType: appId,
    apiKeyField: appId === "claude" ? localApiKeyField : undefined,
  });

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: appId,
    category,
    settingsConfig: form.getValues("settingsConfig"),
    codexConfig: "",
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
    getSettingsConfig,
  });

  const {
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    handleModelChange,
  } = useModelState({
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    getSettingsConfig,
  });

  // Values used for submit-time validation/identity detection must come from
  // the current JSON editor contents, not stale hook state from the last render.
  const readSubmitTimeCredentials = useCallback(() => {
    const raw = getSettingsConfig() || "{}";
    let parsedBaseUrl: string | null = null;
    try {
      const parsed = JSON.parse(raw) as { env?: Record<string, unknown> };
      const candidate = parsed.env?.ANTHROPIC_BASE_URL;
      parsedBaseUrl = typeof candidate === "string" ? candidate.trim() : "";
    } catch {
      // The JSON validator will report malformed input; retain hook state for
      // the auxiliary checks until the user fixes it.
      parsedBaseUrl = null;
    }
    return {
      baseUrl: parsedBaseUrl ?? baseUrl,
      apiKey: parsedBaseUrl === null ? apiKey : getApiKeyFromConfig(raw, appId),
    };
  }, [apiKey, appId, baseUrl, getSettingsConfig]);

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev = localApiKeyField;
      setLocalApiKeyField(field);

      // Swap the env key name in settingsConfig
      try {
        const raw = form.getValues("settingsConfig");
        const config = JSON.parse(raw || "{}");
        if (config?.env && prev in config.env) {
          const value = config.env[prev];
          delete config.env[prev];
          config.env[field] = value;
          const updated = JSON.stringify(config, null, 2);
          handleSettingsConfigChange(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [localApiKeyField, form, handleSettingsConfigChange],
  );

  // 按行里实际写的映射算（和后端一样），不用 useModelState 回填过的值。
  const claudeSettingsConfig =
    appId === "claude" ? form.watch("settingsConfig") : "";
  const mappedClaudeStackRows = useMemo(() => {
    let env: Record<string, unknown> | undefined;
    try {
      env = asRecord(JSON.parse(claudeSettingsConfig || "{}").env);
    } catch {
      env = undefined;
    }
    return claudeStackModelsFromEnv(env).map((model) =>
      createClaudeStackModelRow(model),
    );
  }, [claudeSettingsConfig]);
  const shownClaudeStackRows = claudeStackRows ?? mappedClaudeStackRows;
  // 列表的第一个就是默认模型：它一变（设为默认、删掉、改名），`ANTHROPIC_MODEL` 当场跟着变；
  // 没动第一个就不碰。删光了也不碰。
  const handleClaudeStackRowsChange = (rows: ClaudeStackModelRow[]) => {
    setClaudeStackRows(rows);
    const next = claudeStackDefaultModel(rows);
    if (next && next !== claudeStackDefaultModel(shownClaudeStackRows)) {
      handleModelChange("ANTHROPIC_MODEL", next);
    }
  };

  return {
    apiKey,
    handleApiKeyChange,
    shouldShowApiKey,
    baseUrl,
    handleClaudeBaseUrlChange,
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    handleModelChange,
    readSubmitTimeCredentials,
    handleApiKeyFieldChange,
    shownClaudeStackRows,
    handleClaudeStackRowsChange,
  };
}
