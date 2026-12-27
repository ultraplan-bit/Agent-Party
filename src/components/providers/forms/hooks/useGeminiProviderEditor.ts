import { useEffect, useCallback, useRef } from "react";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { usesGeminiStyleForm } from "@/config/appConfig";
import { useDraftEditorProjection, useGeminiConfigState } from "../hooks";

import type { ProviderFormProps } from "../providerFormTypes";
import type { UseFormReturn } from "react-hook-form";
import { asRecord } from "../helpers/providerFormNormalization";

function equivalentValue(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (Array.isArray(left) || Array.isArray(right)) {
    return (
      Array.isArray(left) &&
      Array.isArray(right) &&
      left.length === right.length &&
      left.every((value, index) => equivalentValue(value, right[index]))
    );
  }
  if (
    typeof left !== "object" ||
    left === null ||
    typeof right !== "object" ||
    right === null
  ) {
    return false;
  }
  const leftRecord = left as Record<string, unknown>;
  const rightRecord = right as Record<string, unknown>;
  const leftKeys = Object.keys(leftRecord);
  const rightKeys = Object.keys(rightRecord);
  return (
    leftKeys.length === rightKeys.length &&
    leftKeys.every(
      (key) =>
        Object.prototype.hasOwnProperty.call(rightRecord, key) &&
        equivalentValue(leftRecord[key], rightRecord[key]),
    )
  );
}

function mergeEditedRecord(
  base: Record<string, unknown>,
  current: Record<string, unknown>,
  projected: Record<string, unknown>,
): Record<string, unknown> {
  const merged = { ...projected };
  const keys = new Set([...Object.keys(base), ...Object.keys(current)]);
  for (const key of keys) {
    const wasPresent = Object.prototype.hasOwnProperty.call(base, key);
    const isPresent = Object.prototype.hasOwnProperty.call(current, key);
    if (
      wasPresent === isPresent &&
      (!wasPresent || equivalentValue(base[key], current[key]))
    ) {
      continue;
    }
    if (!isPresent) {
      delete merged[key];
      continue;
    }
    if (
      wasPresent &&
      isPresent &&
      Object.prototype.hasOwnProperty.call(projected, key) &&
      typeof base[key] === "object" &&
      base[key] !== null &&
      typeof current[key] === "object" &&
      current[key] !== null &&
      typeof projected[key] === "object" &&
      projected[key] !== null &&
      !Array.isArray(base[key]) &&
      !Array.isArray(current[key]) &&
      !Array.isArray(projected[key])
    ) {
      merged[key] = mergeEditedRecord(
        base[key] as Record<string, unknown>,
        current[key] as Record<string, unknown>,
        projected[key] as Record<string, unknown>,
      );
    } else {
      merged[key] = current[key];
    }
  }
  return merged;
}

interface Options extends Pick<ProviderFormProps, "appId" | "initialData"> {
  selectedPresetId: string | null;
  projectDraft: ReturnType<typeof useDraftEditorProjection>["projectDraft"];
  form: UseFormReturn<ProviderFormData>;
  handleSettingsConfigChange: (config: string) => void;
}
export function useGeminiProviderEditor({
  appId,
  initialData,
  selectedPresetId,
  projectDraft,
  form,
  handleSettingsConfigChange,
}: Options) {
  const {
    geminiEnv,
    geminiConfig,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    envError,
    configError: geminiConfigError,
    handleGeminiApiKeyChange: originalHandleGeminiApiKeyChange,
    handleGeminiBaseUrlChange: originalHandleGeminiBaseUrlChange,
    handleGeminiModelChange: originalHandleGeminiModelChange,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    resetGeminiConfig,
    envStringToObj,
  } = useGeminiConfigState({
    initialData: usesGeminiStyleForm(appId) ? initialData : undefined,
    preferConfigModel: appId === "agy",
  });

  const projectGeminiDraft = useCallback(
    (
      env: Record<string, unknown>,
      config: Record<string, unknown>,
      category?: string,
    ) => {
      const source = { env, config };
      projectDraft(source, category, (shown) => {
        // The projection is async. Preserve edits made after it started, such
        // as credentials copied by smart-fill while projecting a custom draft.
        let latest: Record<string, unknown> = {};
        try {
          latest = asRecord(
            JSON.parse(form.getValues("settingsConfig") || "{}"),
          );
        } catch {
          // Keep the projected draft if the raw JSON is currently invalid.
        }
        resetGeminiConfig(
          mergeEditedRecord(env, asRecord(latest.env), asRecord(shown.env)),
          mergeEditedRecord(
            config,
            asRecord(latest.config),
            asRecord(shown.config),
          ),
        );
      });
    },
    [form, projectDraft, resetGeminiConfig],
  );
  // resetGeminiConfig 随编辑内容变，不能放进下面的依赖，否则每次编辑都会重新投影、冲掉
  // 输入；只在打开和切回「自定义」时投影。
  const projectGeminiDraftRef = useRef(projectGeminiDraft);
  projectGeminiDraftRef.current = projectGeminiDraft;

  useEffect(() => {
    if (
      usesGeminiStyleForm(appId) &&
      !initialData &&
      selectedPresetId === "custom"
    ) {
      projectGeminiDraftRef.current({}, {});
    }
  }, [appId, initialData, selectedPresetId]);

  const updateGeminiEnvField = useCallback(
    (
      key: "GEMINI_API_KEY" | "GOOGLE_GEMINI_BASE_URL" | "GEMINI_MODEL",
      value: string,
    ) => {
      try {
        const config = JSON.parse(form.getValues("settingsConfig") || "{}") as {
          env?: Record<string, unknown>;
        };
        if (!config.env || typeof config.env !== "object") {
          config.env = {};
        }
        config.env[key] = value;
        handleSettingsConfigChange(JSON.stringify(config, null, 2));
      } catch {}
    },
    [form, handleSettingsConfigChange],
  );

  const handleGeminiApiKeyChange = useCallback(
    (key: string) => {
      originalHandleGeminiApiKeyChange(key);
      updateGeminiEnvField("GEMINI_API_KEY", key.trim());
    },
    [originalHandleGeminiApiKeyChange, updateGeminiEnvField],
  );

  const handleGeminiBaseUrlChange = useCallback(
    (url: string) => {
      originalHandleGeminiBaseUrlChange(url);
      updateGeminiEnvField(
        "GOOGLE_GEMINI_BASE_URL",
        url.trim().replace(/\/+$/, ""),
      );
    },
    [originalHandleGeminiBaseUrlChange, updateGeminiEnvField],
  );

  const handleGeminiModelChange = useCallback(
    (model: string) => {
      originalHandleGeminiModelChange(model);
      updateGeminiEnvField("GEMINI_MODEL", model.trim());
    },
    [originalHandleGeminiModelChange, updateGeminiEnvField],
  );

  return {
    geminiEnv,
    geminiConfig,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    envError,
    geminiConfigError,
    handleGeminiApiKeyChange,
    handleGeminiBaseUrlChange,
    handleGeminiModelChange,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    resetGeminiConfig,
    envStringToObj,
    projectGeminiDraft,
  };
}
