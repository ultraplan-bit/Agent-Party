import { useCallback, useEffect, useRef, useState } from "react";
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
/** 清空列表的 state 更新：已经是空的就原样返回，React 不会因此重渲染 */
function keepEmpty<T>(prev: T[]): T[] {
  return prev.length === 0 ? prev : [];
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
  const [copilotModels, setCopilotModels] = useState<CopilotModel[]>([]);
  const [modelsLoading, setModelsLoading] = useState(false);
  const copilotModelsRequestRef = useRef(0);

  // Codex OAuth 可用模型列表
  const [codexOauthModels, setCodexOauthModels] = useState<FetchedModel[]>([]);
  const [codexOauthModelsLoading, setCodexOauthModelsLoading] = useState(false);
  const codexOauthModelsRequestRef = useRef(0);

  const [xaiOauthModels, setXaiOauthModels] = useState<FetchedModel[]>([]);
  const [xaiOauthModelsLoading, setXaiOauthModelsLoading] = useState(false);
  const xaiOauthModelsRequestRef = useRef(0);

  // 通用模型获取（非 Copilot 供应商）
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const modelsRequestRef = useRef(0);
  useEffect(() => {
    modelsRequestRef.current += 1;
    setFetchedModels(keepEmpty);
    setIsFetchingModels(false);
  }, [
    providerId,
    baseUrl,
    apiKey,
    isFullUrl,
    customUserAgent,
    apiFormat,
    localProxyHeadersOverride,
  ]);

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
    // 当 baseURL 仍是某预设的默认值时，优先使用预设上的 modelsUrl 覆写
    // 避免多走一次失败的候选请求（如 DeepSeek 把 /models 挂在根，而不是 /anthropic 子路径下）
    const matchedPreset = providerPresets.find((p) => {
      const env = (p.settingsConfig as { env?: Record<string, string> })?.env;
      return env?.ANTHROPIC_BASE_URL === baseUrl;
    });
    const modelsUrl = matchedPreset?.modelsUrl;

    const request = ++modelsRequestRef.current;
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
        } else {
          showModelFetchResult(models.length);
        }
      })
      .catch((err) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        console.warn("[Copilot] Failed to fetch models:", err);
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
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (xaiOauthModelsRequestRef.current === requestId) {
          setXaiOauthModelsLoading(false);
        }
      });
  }, [isXaiOauthAuthenticated, selectedXaiAccountId, showModelFetchResult, t]);

  // 已经是空列表时保留原数组：挂载时新建的 [] 会让表单白白多渲染一轮
  useEffect(() => {
    copilotModelsRequestRef.current += 1;
    setCopilotModels(keepEmpty);
    setModelsLoading(false);
  }, [
    providerId,
    isCopilotPreset,
    isCopilotAuthenticated,
    selectedGitHubAccountId,
  ]);

  useEffect(() => {
    codexOauthModelsRequestRef.current += 1;
    setCodexOauthModels(keepEmpty);
    setCodexOauthModelsLoading(false);
  }, [
    providerId,
    isCodexOauthPreset,
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
  ]);

  useEffect(() => {
    xaiOauthModelsRequestRef.current += 1;
    setXaiOauthModels(keepEmpty);
    setXaiOauthModelsLoading(false);
  }, [
    providerId,
    isXaiOauthPreset,
    isXaiOauthAuthenticated,
    selectedXaiAccountId,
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
    handleModelFetchClick,
  };
}
export type ClaudeModelFetch = ReturnType<typeof useClaudeModelFetch>;
