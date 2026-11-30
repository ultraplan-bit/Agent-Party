import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { type AppId } from "@/lib/api";
import {
  overlayClaudeProviderFields,
  withClaudeGatewayDefaults,
} from "@/utils/claudeEditorOverlay";
import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "@/config/geminiProviderPresets";
import { usesGeminiStyleForm } from "@/config/appConfig";
import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "@/config/opencodeProviderPresets";
import {
  openclawProviderPresets,
  type OpenClawProviderPreset,
} from "@/config/openclawProviderPresets";
import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "@/config/hermesProviderPresets";
import { applyTemplateValues } from "@/utils/providerConfigUtils";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
} from "@/utils/codexConfigUtils";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import type { TFunction } from "i18next";
import type { UseFormReturn } from "react-hook-form";
import type { ProviderFormProps, PresetEntry } from "../providerFormTypes";
import type { useProviderFormMetadata } from "./useProviderFormMetadata";
import type { useCodexProviderEditor } from "./useCodexProviderEditor";
import type { useGeminiProviderEditor } from "./useGeminiProviderEditor";
import type { useAdditiveProviderForm } from "./useAdditiveProviderForm";

export function useProviderPresetEntries(
  appId: AppId,
  selectedPresetId: string | null,
) {
  const { t } = useTranslation();
  const presetCategoryLabels: Record<string, string> = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial", {
        defaultValue: "官方",
      }),
      cn_official: t("providerForm.categoryCnOfficial", {
        defaultValue: "国内官方",
      }),
      aggregator: t("providerForm.categoryAggregation", {
        defaultValue: "聚合服务",
      }),
      third_party: t("providerForm.categoryThirdParty", {
        defaultValue: "第三方",
      }),
      omo: "OMO",
    }),
    [t],
  );

  const presetEntries = useMemo(() => {
    // 先编号再过滤 hidden：id 里的序号是原数组下标，AddProviderDialog /
    // useProviderCategory 按它回查预设，先过滤会让隐藏项之后的预设全部错位
    if (appId === "codex") {
      return codexProviderPresets
        .map<PresetEntry>((preset, index) => ({
          id: `codex-${index}`,
          preset,
        }))
        .filter((entry) => !(entry.preset as CodexProviderPreset).hidden);
    } else if (usesGeminiStyleForm(appId)) {
      return geminiProviderPresets.map<PresetEntry>((preset, index) => ({
        id: `gemini-${index}`,
        preset,
      }));
    } else if (appId === "opencode") {
      return opencodeProviderPresets.map<PresetEntry>((preset, index) => ({
        id: `opencode-${index}`,
        preset,
      }));
    } else if (appId === "openclaw") {
      return openclawProviderPresets.map<PresetEntry>((preset, index) => ({
        id: `openclaw-${index}`,
        preset,
      }));
    } else if (appId === "hermes") {
      return hermesProviderPresets.map<PresetEntry>((preset, index) => ({
        id: `hermes-${index}`,
        preset,
      }));
    }
    return providerPresets
      .map<PresetEntry>((preset, index) => ({
        id: `claude-${index}`,
        preset,
      }))
      .filter((entry) => !(entry.preset as ProviderPreset).hidden);
  }, [appId]);

  const selectedPresetEntry = useMemo(
    () =>
      selectedPresetId && selectedPresetId !== "custom"
        ? (presetEntries.find((entry) => entry.id === selectedPresetId) ?? null)
        : null,
    [presetEntries, selectedPresetId],
  );
  return { presetCategoryLabels, presetEntries, selectedPresetEntry };
}
interface PresetSelectionOptions
  extends Pick<ProviderFormProps, "appId" | "claudeLiveBase"> {
  t: TFunction;
  form: UseFormReturn<ProviderFormData>;
  defaultValues: ProviderFormData;
  presetEntries: PresetEntry[];
  metadata: Pick<
    ReturnType<typeof useProviderFormMetadata>,
    | "setSelectedPresetId"
    | "setActivePreset"
    | "setClaudeStackRows"
    | "setCodexChatReasoning"
    | "setPromptCacheRouting"
    | "setLocalApiFormat"
    | "setClaudeReasoningEffort"
    | "setLocalApiKeyField"
    | "setLocalIsFullUrl"
  >;
  codexEditor: Pick<
    ReturnType<typeof useCodexProviderEditor>,
    | "resetCodexConfig"
    | "setCodexCopilotApiFormat"
    | "setLocalCodexApiFormat"
    | "projectCodexDraft"
  >;
  geminiEditor: Pick<
    ReturnType<typeof useGeminiProviderEditor>,
    "resetGeminiConfig" | "projectGeminiDraft"
  >;
  additive: Pick<
    ReturnType<typeof useAdditiveProviderForm>,
    "opencodeForm" | "omoDraft" | "openclawForm" | "hermesForm"
  >;
}
export function applyProviderPreset(
  value: string,
  {
    appId,
    claudeLiveBase,
    t,
    form,
    defaultValues,
    presetEntries,
    metadata,
    codexEditor,
    geminiEditor,
    additive,
  }: PresetSelectionOptions,
) {
  const {
    setSelectedPresetId,
    setActivePreset,
    setClaudeStackRows,
    setCodexChatReasoning,
    setPromptCacheRouting,
    setLocalApiFormat,
    setClaudeReasoningEffort,
    setLocalApiKeyField,
    setLocalIsFullUrl,
  } = metadata;
  const {
    resetCodexConfig,
    setCodexCopilotApiFormat,
    setLocalCodexApiFormat,
    projectCodexDraft,
  } = codexEditor;
  const { resetGeminiConfig, projectGeminiDraft } = geminiEditor;
  const { opencodeForm, omoDraft, openclawForm, hermesForm } = additive;

  setSelectedPresetId(value);
  // Stack 模型是这家自己的：换预设后回到跟着新预设的模型映射。
  setClaudeStackRows(null);
  if (value === "custom") {
    setActivePreset(null);
    form.reset(defaultValues);

    if (appId === "codex") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setCodexChatReasoning({});
      setPromptCacheRouting("auto");
      setCodexCopilotApiFormat("auto");
      setLocalCodexApiFormat(
        codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
          "openai_responses",
      );
      projectCodexDraft(template.auth, template.config);
    }
    if (usesGeminiStyleForm(appId)) {
      resetGeminiConfig({}, {});
      projectGeminiDraft({}, {});
    }
    if (appId === "opencode") {
      opencodeForm.resetOpencodeState();
      omoDraft.resetOmoDraftState();
    }
    // OpenClaw 自定义模式：重置为空配置
    if (appId === "openclaw") {
      openclawForm.resetOpenclawState();
    }
    if (appId === "hermes") {
      hermesForm.resetHermesState();
    }
    return;
  }

  const entry = presetEntries.find((item) => item.id === value);
  if (!entry) {
    return;
  }

  setActivePreset({
    id: value,
    category: entry.preset.category,
    isPartner: entry.preset.isPartner,
    partnerPromotionKey: entry.preset.partnerPromotionKey,
  });

  if (appId === "codex") {
    const preset = entry.preset as CodexProviderPreset;
    const auth = preset.auth ?? {};
    const config = preset.config ?? "";

    resetCodexConfig(auth, config, preset.modelCatalog ?? []);
    setCodexChatReasoning(preset.codexChatReasoning ?? {});
    setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
    setCodexCopilotApiFormat("auto");
    setLocalCodexApiFormat(
      preset.apiFormat ??
        codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
        "openai_responses",
    );

    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: JSON.stringify({ auth, config }, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    // Preset selection resets Copilot to auto; do not reuse the previous render's metadata.
    projectCodexDraft(
      auth,
      config,
      preset.category,
      preset.providerType === "github_copilot"
        ? { providerType: preset.providerType }
        : undefined,
    );
    return;
  }

  if (usesGeminiStyleForm(appId)) {
    const preset = entry.preset as GeminiProviderPreset;
    const env = (preset.settingsConfig as any)?.env ?? {};
    const config = (preset.settingsConfig as any)?.config ?? {};

    resetGeminiConfig(env, config);

    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: JSON.stringify(preset.settingsConfig, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    projectGeminiDraft(env, config, preset.category);
    return;
  }

  if (appId === "opencode") {
    const preset = entry.preset as OpenCodeProviderPreset;
    const config = preset.settingsConfig;

    if (preset.category === "omo" || preset.category === "omo-slim") {
      omoDraft.resetOmoDraftState();
      form.reset({
        name: preset.category === "omo" ? "OMO" : "OMO Slim",
        websiteUrl: preset.websiteUrl ?? "",
        settingsConfig: JSON.stringify({}, null, 2),
        icon: preset.icon ?? "",
        iconColor: preset.iconColor ?? "",
      });
      return;
    }

    opencodeForm.resetOpencodeState(config);

    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: JSON.stringify(config, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    return;
  }

  // OpenClaw preset handling
  if (appId === "openclaw") {
    const preset = entry.preset as OpenClawProviderPreset;
    const config = preset.settingsConfig;

    // Update activePreset with suggestedDefaults for OpenClaw
    setActivePreset({
      id: value,
      category: preset.category,
      isPartner: preset.isPartner,
      partnerPromotionKey: preset.partnerPromotionKey,
      suggestedDefaults: preset.suggestedDefaults,
    });

    openclawForm.resetOpenclawState(config);

    // Update form fields
    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: JSON.stringify(config, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    return;
  }

  // Hermes preset handling
  if (appId === "hermes") {
    const preset = entry.preset as HermesProviderPreset;
    const config = preset.settingsConfig;

    hermesForm.resetHermesState(config, preset.providerKey);

    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: JSON.stringify(config, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    return;
  }

  const preset = entry.preset as ProviderPreset;
  const templated = applyTemplateValues(
    preset.settingsConfig,
    preset.templateValues,
  );
  // 预设只带关键字段和独有字段，套在当前 live 上显示（和切换的结果一致）。
  const config =
    appId === "claude"
      ? overlayClaudeProviderFields(
          claudeLiveBase ?? {},
          withClaudeGatewayDefaults(
            templated as Record<string, unknown>,
            preset.category,
          ),
        )
      : templated;

  if (preset.apiFormat) {
    setLocalApiFormat(preset.apiFormat);
  } else {
    setLocalApiFormat("anthropic");
  }
  setClaudeReasoningEffort("auto");

  setLocalApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
  setLocalIsFullUrl(false);

  form.reset({
    name: preset.nameKey ? t(preset.nameKey) : preset.name,
    websiteUrl: preset.websiteUrl ?? "",
    settingsConfig: JSON.stringify(config, null, 2),
    icon: preset.icon ?? "",
    iconColor: preset.iconColor ?? "",
  });
}
