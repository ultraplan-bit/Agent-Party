import type { AppId } from "@/lib/api";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { CodexCatalogModel, ProviderCategory } from "@/types";
import { usesGeminiStyleForm } from "@/config/appConfig";
import {
  extractCodexModelName,
  setCodexWireApi,
  setCodexModelName as setCodexModelNameInConfig,
} from "@/utils/codexConfigUtils";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import type { useGeminiConfigState } from "../hooks/useGeminiConfigState";
import type { useOmoDraftState } from "../hooks/useOmoDraftState";
import { normalizeCodexCatalogModelsForSave } from "./providerFormNormalization";

export interface ProviderFormSerializationOptions {
  appId: AppId;
  category: ProviderCategory | undefined;
  isCodexOfficialManagedOauthBound: boolean;
  wasCodexOfficialManagedOauthBound: boolean;
  codexAuth: string;
  codexConfig: string;
  codexCatalogModels: CodexCatalogModel[];
  codexAutoReviewModel: string;
  codexOfficialSpeedTiers: boolean;
  envStringToObj: ReturnType<typeof useGeminiConfigState>["envStringToObj"];
  geminiEnv: string;
  geminiConfig: string;
  omoDraft: Pick<
    ReturnType<typeof useOmoDraftState>,
    "omoAgents" | "omoCategories" | "omoOtherFieldsStr"
  >;
}

/** Serialize the current Agent draft while preserving the editor's invalid-input fallback. */
export function serializeProviderFormConfig(
  values: ProviderFormData,
  options: ProviderFormSerializationOptions,
): string {
  const {
    appId,
    category,
    isCodexOfficialManagedOauthBound,
    wasCodexOfficialManagedOauthBound,
    codexAuth,
    codexConfig,
    codexCatalogModels,
    codexAutoReviewModel,
    codexOfficialSpeedTiers,
    envStringToObj,
    geminiEnv,
    geminiConfig,
    omoDraft,
  } = options;

  let settingsConfig: string;

  if (appId === "codex") {
    try {
      const shouldStripCodexOfficialAuth =
        isCodexOfficialManagedOauthBound || wasCodexOfficialManagedOauthBound;
      const authJson = shouldStripCodexOfficialAuth
        ? {}
        : JSON.parse(codexAuth);
      const codexConfigForSave = codexConfig ?? "";
      let normalizedCodexConfig =
        category !== "official" && codexConfigForSave.trim()
          ? setCodexWireApi(codexConfigForSave, "responses")
          : codexConfigForSave;
      // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
      //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
      // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
      const normalizedCatalogModels =
        category !== "official"
          ? normalizeCodexCatalogModelsForSave(codexCatalogModels)
          : [];
      // The default-model field writes the top-level `model` into the TOML
      // as the user types; only when it was left empty fall back to the
      // first catalog row so "fill mapping only" keeps its old behavior.
      // Stack 布局的 ★ 也是当场写 `model`，这里一样只补空的。
      if (
        normalizedCatalogModels.length > 0 &&
        !extractCodexModelName(normalizedCodexConfig)
      ) {
        normalizedCodexConfig = setCodexModelNameInConfig(
          normalizedCodexConfig,
          normalizedCatalogModels[0].model,
        );
      }
      const configObj = {
        auth: authJson,
        config: normalizedCodexConfig,
      } as {
        auth: unknown;
        config: string;
        modelCatalog?: {
          models: CodexCatalogModel[];
          autoReviewModel?: string;
          officialSpeedTiers?: boolean;
        };
      };
      if (normalizedCatalogModels.length > 0) {
        configObj.modelCatalog = { models: normalizedCatalogModels };
        // 自动审批模型只能是列表里的（列表里删掉了就不再存，后端也只认列表里的）
        const autoReviewModel = codexAutoReviewModel.trim();
        if (
          autoReviewModel &&
          normalizedCatalogModels.some(
            (model) => model.model === autoReviewModel,
          )
        ) {
          configObj.modelCatalog.autoReviewModel = autoReviewModel;
        }
        if (codexOfficialSpeedTiers) {
          configObj.modelCatalog.officialSpeedTiers = true;
        }
      }
      settingsConfig = JSON.stringify(configObj);
    } catch (err) {
      settingsConfig = values.settingsConfig.trim();
    }
  } else if (usesGeminiStyleForm(appId)) {
    try {
      const envObj = envStringToObj(geminiEnv);
      const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};
      const combined = {
        env: envObj,
        config: configObj,
      };
      settingsConfig = JSON.stringify(combined);
    } catch (err) {
      settingsConfig = values.settingsConfig.trim();
    }
  } else if (
    appId === "opencode" &&
    (category === "omo" || category === "omo-slim")
  ) {
    const omoConfig: Record<string, unknown> = {};
    if (Object.keys(omoDraft.omoAgents).length > 0) {
      omoConfig.agents = omoDraft.omoAgents;
    }
    if (category === "omo" && Object.keys(omoDraft.omoCategories).length > 0) {
      omoConfig.categories = omoDraft.omoCategories;
    }
    if (omoDraft.omoOtherFieldsStr.trim()) {
      // 格式已在 handleSubmit 前置校验中验证过，此处可以安全解析
      const otherFields = parseOmoOtherFieldsObject(omoDraft.omoOtherFieldsStr);
      if (otherFields) {
        omoConfig.otherFields = otherFields;
      }
    }
    settingsConfig = JSON.stringify(omoConfig);
  } else {
    settingsConfig = values.settingsConfig.trim();
  }

  return settingsConfig;
}
