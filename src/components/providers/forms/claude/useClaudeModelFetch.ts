import { useCallback, useEffect, useRef, useState } from "react";
import { useCachedModelList } from "@/hooks/useCachedModelList";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
} from "@/lib/api/copilot";
import type { CopilotModel } from "@/lib/api/copilot";
import {
  fetchCodexOauthModels,
  fetchXaiOauthModels,
  claudeModelFetchApiFormat,
  fetchModelsForConfig,
  modelFetchRequestHeaders,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { providerPresets } from "@/config/claudeProviderPresets";
import type { ClaudeFieldValues } from "./claudeFieldValues";
function isFetchedModel(value: unknown): value is FetchedModel {
  if (!value || typeof value !== "object") return false;
  const model = value as FetchedModel;
  return (
    typeof model.id === "string" &&
    (model.ownedBy === null || typeof model.ownedBy === "string")
  );
}

function isCopilotModel(value: unknown): value is CopilotModel {
  if (!value || typeof value !== "object") return false;
  const model = value as CopilotModel;
  return (
    typeof model.id === "string" &&
    typeof model.name === "string" &&
    typeof model.vendor === "string" &&
    typeof model.model_picker_enabled === "boolean" &&
    (model.context_window === undefined ||
      typeof model.context_window === "number")
  );
}

export function useClaudeModelFetch({
  providerId,
  apiKey,
  isCopilotPreset,
  isCopilotAuthenticated,
  selectedGitHubAccountId,
  isCodexOauthPreset,
  isCodexOauthAuthenticated,
  selectedCodexAccountId,
  isXaiOauthPreset,
  isXaiOauthAuthenticated,
  selectedXaiAccountId,
  baseUrl,
  apiFormat,
  isFullUrl,
  customUserAgent,
  localProxyHeadersOverride,
  variant,
  modelSuggestions,
  onStackModelRowsChange,
}: Pick<
  ClaudeFieldValues,
  | "providerId"
  | "apiKey"
  | "isCopilotPreset"
  | "isCopilotAuthenticated"
  | "selectedGitHubAccountId"
  | "isCodexOauthPreset"
  | "isCodexOauthAuthenticated"
  | "selectedCodexAccountId"
  | "isXaiOauthPreset"
  | "isXaiOauthAuthenticated"
  | "selectedXaiAccountId"
  | "baseUrl"
  | "apiFormat"
  | "isFullUrl"
  | "customUserAgent"
  | "localProxyHeadersOverride"
  | "variant"
  | "modelSuggestions"
  | "onStackModelRowsChange"
>) {
  const { t } = useTranslation();
  const copilotCacheIdentity =
    isCopilotPreset && isCopilotAuthenticated && selectedGitHubAccountId
      ? JSON.stringify(["claude", "copilot", selectedGitHubAccountId])
      : null;
  const [copilotModels, setCopilotModels] = useCachedModelList(
    copilotCacheIdentity,
    isCopilotModel,
  );
  const [modelsLoading, setModelsLoading] = useState(false);
  const copilotModelsRequestRef = useRef(0);

  // Codex OAuth 可用模型列表
  const codexCacheIdentity =
    isCodexOauthPreset && isCodexOauthAuthenticated && selectedCodexAccountId
      ? JSON.stringify(["claude", "codex-oauth", selectedCodexAccountId])
      : null;
  const [codexOauthModels, setCodexOauthModels] = useCachedModelList(
    codexCacheIdentity,
    isFetchedModel,
  );
  const [codexOauthModelsLoading, setCodexOauthModelsLoading] = useState(false);
  const codexOauthModelsRequestRef = useRef(0);

  const xaiCacheIdentity =
    isXaiOauthPreset && isXaiOauthAuthenticated && selectedXaiAccountId
      ? JSON.stringify(["claude", "xai-oauth", selectedXaiAccountId])
      : null;
  const [xaiOauthModels, setXaiOauthModels] = useCachedModelList(
    xaiCacheIdentity,
    isFetchedModel,
  );
  const [xaiOauthModelsLoading, setXaiOauthModelsLoading] = useState(false);
  const xaiOauthModelsRequestRef = useRef(0);

  // 通用模型获取（非 Copilot 供应商）
  // Include the effective request identity so endpoints, credentials and headers
  // never borrow another connection's candidates. The cache stores only a digest.
  const matchedPreset = providerPresets.find((preset) => {
    const env = (preset.settingsConfig as { env?: Record<string, string> })
      ?.env;
    return env?.ANTHROPIC_BASE_URL === baseUrl;
  });
  const modelsUrl = matchedPreset?.modelsUrl;
  const requestHeaders = modelFetchRequestHeaders(localProxyHeadersOverride);
  const requestIdentity = JSON.stringify([
    "claude",
    "api",
    baseUrl,
    apiKey,
    isFullUrl,
    modelsUrl,
    apiFormat,
    customUserAgent,
    Object.entries(requestHeaders ?? {}).sort(([a], [b]) => a.localeCompare(b)),
  ]);
  const [fetchedModels, setFetchedModels] = useCachedModelList(
    requestIdentity,
    isFetchedModel,
  );
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [fetchUnavailable, setFetchUnavailable] = useState(false);
  const modelsRequestRef = useRef(0);
  useEffect(() => {
    modelsRequestRef.current += 1;
    setFetchUnavailable(false);
    setIsFetchingModels(false);
    return () => {
      modelsRequestRef.current += 1;
    };
  }, [providerId, requestIdentity]);

  const withSuggestions = (models: FetchedModel[]) => {
    if (modelSuggestions.length === 0) return models;
    const byId = new Map(modelSuggestions.map((model) => [model.id, model]));
    for (const model of models) byId.set(model.id, model);
    return [...byId.values()];
  };

  // 聚合布局的模型列表拉取成功后直接打开选择弹窗，不再提示成功。
  const opensModelPicker = variant === "stack" && !!onStackModelRowsChange;
  const showModelFetchResult = useCallback(
    (count: number) => {
      if (count === 0) {
        setFetchUnavailable(true);
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else if (!opensModelPicker) {
        toast.success(t("providerForm.fetchModelsSuccess", { count }));
      }
    },
    [opensModelPicker, t],
  );

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    const request = ++modelsRequestRef.current;
    setFetchUnavailable(false);
    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      isFullUrl,
      modelsUrl,
      customUserAgent,
      {
        apiFormat: claudeModelFetchApiFormat(apiFormat),
        requestHeaders: modelFetchRequestHeaders(localProxyHeadersOverride),
      },
    )
      .then((models) => {
        if (request !== modelsRequestRef.current) return;
        setFetchedModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (request !== modelsRequestRef.current) return;
        console.warn("[ModelFetch] Failed:", err);
        setFetchUnavailable(true);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (request === modelsRequestRef.current) setIsFetchingModels(false);
      });
  }, [
    baseUrl,
    apiKey,
    isFullUrl,
    customUserAgent,
    apiFormat,
    localProxyHeadersOverride,
    modelsUrl,
    setFetchedModels,
    showModelFetchResult,
    t,
  ]);

  const handleFetchCopilotModels = useCallback(() => {
    if (!isCopilotAuthenticated) {
      toast.error(
        t("copilot.loginRequired", {
          defaultValue: "请先登录 GitHub Copilot",
        }),
      );
      return;
    }

    const requestId = copilotModelsRequestRef.current + 1;
    copilotModelsRequestRef.current = requestId;
    setFetchUnavailable(false);
    setModelsLoading(true);
    const fetchModels = selectedGitHubAccountId
      ? copilotGetModelsForAccount(selectedGitHubAccountId)
      : copilotGetModels();

    fetchModels
      .then((models) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        setCopilotModels(models);
        if (models.length === 0) {
          // Copilot Free 账号的模型都不允许在模型选择器中使用，会被后端过滤成空
          toast.info(t("copilot.noPickerModelsClaude"));
          setFetchUnavailable(true);
        } else {
          showModelFetchResult(models.length);
        }
      })
      .catch((err) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        console.warn("[Copilot] Failed to fetch models:", err);
        setFetchUnavailable(true);
        toast.error(
          t("copilot.loadModelsFailed", {
            defaultValue: "加载 Copilot 模型列表失败",
          }),
        );
      })
      .finally(() => {
        if (copilotModelsRequestRef.current === requestId) {
          setModelsLoading(false);
        }
      });
  }, [
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    setCopilotModels,
    showModelFetchResult,
    t,
  ]);

  const handleFetchCodexOauthModels = useCallback(() => {
    if (!isCodexOauthAuthenticated) {
      toast.error(
        t("codexOauth.loginRequired", {
          defaultValue: "请先登录 ChatGPT 账号",
        }),
      );
      return;
    }

    const requestId = codexOauthModelsRequestRef.current + 1;
    codexOauthModelsRequestRef.current = requestId;
    setFetchUnavailable(false);
    setCodexOauthModelsLoading(true);
    fetchCodexOauthModels(selectedCodexAccountId)
      .then((models) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        setCodexOauthModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        console.warn("[CodexOAuth] Failed to fetch models:", err);
        setFetchUnavailable(true);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (codexOauthModelsRequestRef.current === requestId) {
          setCodexOauthModelsLoading(false);
        }
      });
  }, [
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
    setCodexOauthModels,
    showModelFetchResult,
    t,
  ]);

  const handleFetchXaiOauthModels = useCallback(() => {
    if (!isXaiOauthAuthenticated) {
      toast.error(
        t("xaiOauth.loginRequired", {
          defaultValue: "请先登录 xAI 账号",
        }),
      );
      return;
    }

    const requestId = xaiOauthModelsRequestRef.current + 1;
    xaiOauthModelsRequestRef.current = requestId;
    setFetchUnavailable(false);
    setXaiOauthModelsLoading(true);
    fetchXaiOauthModels(selectedXaiAccountId)
      .then((models) => {
        if (xaiOauthModelsRequestRef.current !== requestId) return;
        setXaiOauthModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (xaiOauthModelsRequestRef.current !== requestId) return;
        console.warn("[XaiOAuth] Failed to fetch models:", err);
        setFetchUnavailable(true);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (xaiOauthModelsRequestRef.current === requestId) {
          setXaiOauthModelsLoading(false);
        }
      });
  }, [
    isXaiOauthAuthenticated,
    selectedXaiAccountId,
    setXaiOauthModels,
    showModelFetchResult,
    t,
  ]);

  // Without an explicit authenticated account, keep results session-only.
  useEffect(() => {
    copilotModelsRequestRef.current += 1;
    setFetchUnavailable(false);
    if (!copilotCacheIdentity) setCopilotModels([]);
    setModelsLoading(false);
    return () => {
      copilotModelsRequestRef.current += 1;
    };
  }, [
    providerId,
    isCopilotPreset,
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    copilotCacheIdentity,
    setCopilotModels,
  ]);

  useEffect(() => {
    codexOauthModelsRequestRef.current += 1;
    setFetchUnavailable(false);
    if (!codexCacheIdentity) setCodexOauthModels([]);
    setCodexOauthModelsLoading(false);
    return () => {
      codexOauthModelsRequestRef.current += 1;
    };
  }, [
    providerId,
    isCodexOauthPreset,
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
    codexCacheIdentity,
    setCodexOauthModels,
  ]);

  useEffect(() => {
    xaiOauthModelsRequestRef.current += 1;
    setFetchUnavailable(false);
    if (!xaiCacheIdentity) setXaiOauthModels([]);
    setXaiOauthModelsLoading(false);
    return () => {
      xaiOauthModelsRequestRef.current += 1;
    };
  }, [
    providerId,
    isXaiOauthPreset,
    isXaiOauthAuthenticated,
    selectedXaiAccountId,
    xaiCacheIdentity,
    setXaiOauthModels,
  ]);

  const modelFetchLoading = isCopilotPreset
    ? modelsLoading
    : isCodexOauthPreset
      ? codexOauthModelsLoading
      : isXaiOauthPreset
        ? xaiOauthModelsLoading
        : isFetchingModels;
  const handleModelFetchClick = isCopilotPreset
    ? handleFetchCopilotModels
    : isCodexOauthPreset
      ? handleFetchCodexOauthModels
      : isXaiOauthPreset
        ? handleFetchXaiOauthModels
        : handleFetchModels;

  return {
    copilotModels,
    modelsLoading,
    codexOauthModels,
    codexOauthModelsLoading,
    xaiOauthModels,
    xaiOauthModelsLoading,
    fetchedModels,
    isFetchingModels,
    withSuggestions,
    modelFetchLoading,
    fetchUnavailable,
    handleModelFetchClick,
  };
}
export type ClaudeModelFetch = ReturnType<typeof useClaudeModelFetch>;
