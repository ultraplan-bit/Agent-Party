import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
  type CopilotModel,
} from "@/lib/api/copilot";
import {
  fetchModelsForConfig,
  fetchCodexOauthModels,
  fetchXaiOauthModels,
  modelFetchRequestHeaders,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import type { CodexCopilotApiFormat, CodexCatalogModel } from "@/types";
import type { CodexFieldValues } from "./codexFieldValues";
export function isCopilotModelSupportedByCodex(
  model: CopilotModel,
  format: CodexCopilotApiFormat = "auto",
): boolean {
  const endpoints =
    format === "openai_responses"
      ? ["/responses", "/v1/responses"]
      : format === "openai_chat"
        ? ["/chat/completions", "/v1/chat/completions"]
        : [
            "/responses",
            "/v1/responses",
            "/chat/completions",
            "/v1/chat/completions",
          ];
  return (model.supported_endpoints ?? []).some((endpoint) =>
    endpoints.includes(
      endpoint.split("?")[0].replace(/\/+$/, "").toLowerCase(),
    ),
  );
}

export function resolveCopilotReportedPromptLimit(
  current: CodexCatalogModel["contextWindow"],
  reported: number | undefined,
): CodexCatalogModel["contextWindow"] {
  return reported ?? current;
}

export function useCodexModelFetch({
  providerId,
  codexBaseUrl,
  isFullUrl,
  codexApiKey,
  customUserAgent,
  isCopilotPreset,
  copilotApiFormat,
  isCopilotAuthenticated,
  selectedGitHubAccountId,
  localProxyHeadersOverride,
  isXaiOauthPreset,
  isXaiOauthAuthenticated,
  selectedXaiAccountId,
  isCodexOauthPreset,
  selectedCodexAccountId,
  onCatalogModelsChange,
  catalogModels,
  variant,
  onModelChange,
  codexModel,
}: Pick<
  CodexFieldValues,
  | "providerId"
  | "codexBaseUrl"
  | "isFullUrl"
  | "codexApiKey"
  | "customUserAgent"
  | "isCopilotPreset"
  | "copilotApiFormat"
  | "isCopilotAuthenticated"
  | "selectedGitHubAccountId"
  | "localProxyHeadersOverride"
  | "isXaiOauthPreset"
  | "isXaiOauthAuthenticated"
  | "selectedXaiAccountId"
  | "isCodexOauthPreset"
  | "selectedCodexAccountId"
  | "onCatalogModelsChange"
  | "catalogModels"
  | "variant"
  | "onModelChange"
  | "codexModel"
>) {
  const { t } = useTranslation();
  const canEditCatalog = Boolean(onCatalogModelsChange);
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [fetchUnavailable, setFetchUnavailable] = useState(false);
  // 拉取请求序号：请求身份（Base URL / 完整地址开关 / API Key / 自定义 UA /
  // Header 覆盖）一变即自增，清空旧列表并作废在途响应——/models 结果可能按
  // Key 的模型授权或请求头身份返回，换号/换 Header 后残留旧列表会误导选择
  const fetchModelsSeqRef = useRef(0);
  const fetchedCatalogMetadataRef = useRef(
    new Map<string, Partial<CodexCatalogModel>>(),
  );

  useEffect(() => {
    fetchModelsSeqRef.current += 1;
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetchingModels(false);
    setFetchUnavailable(false);
    fetchedCatalogMetadataRef.current.clear();
  }, [
    providerId,
    codexBaseUrl,
    isFullUrl,
    codexApiKey,
    customUserAgent,
    isCopilotPreset,
    copilotApiFormat,
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    localProxyHeadersOverride,
    isXaiOauthPreset,
    isXaiOauthAuthenticated,
    selectedXaiAccountId,
    isCodexOauthPreset,
    selectedCodexAccountId,
  ]);
  const receiveFetchedModels = useCallback((models: FetchedModel[]) => {
    setFetchedModels(models);
    return models.length;
  }, []);

  const runModelFetch = useCallback(
    <T>(
      fetchModels: () => Promise<T>,
      receiveModels: (models: T) => number,
      errorLogMessage: string,
      getEmptyMessage?: (models: T) => string,
    ) => {
      const seq = ++fetchModelsSeqRef.current;
      setIsFetchingModels(true);
      setFetchUnavailable(false);
      fetchModels()
        .then((models) => {
          if (seq !== fetchModelsSeqRef.current) return;
          const count = receiveModels(models);
          if (count === 0) {
            setFetchUnavailable(true);
            toast.info(
              getEmptyMessage?.(models) ?? t("providerForm.fetchModelsEmpty"),
            );
          } else if (!canEditCatalog) {
            // 有模型列表时拉取成功会直接打开选择弹窗，不再提示成功。
            toast.success(t("providerForm.fetchModelsSuccess", { count }));
          }
        })
        .catch((err) => {
          if (seq !== fetchModelsSeqRef.current) return;
          console.warn(errorLogMessage, err);
          setFetchUnavailable(true);
          showFetchModelsError(err, t);
        })
        .finally(() => {
          if (seq === fetchModelsSeqRef.current) setIsFetchingModels(false);
        });
    },
    [canEditCatalog, t],
  );

  const handleFetchModels = useCallback(() => {
    if (variant === "models" && isCodexOauthPreset) {
      runModelFetch(
        () => fetchCodexOauthModels(selectedCodexAccountId ?? null),
        receiveFetchedModels,
        "[CodexOAuth] Failed to fetch models:",
      );
      return;
    }
    if (isCopilotPreset) {
      if (!isCopilotAuthenticated) {
        toast.error(
          t("copilot.loginRequired", {
            defaultValue: "请先登录 GitHub Copilot",
          }),
        );
        return;
      }
      runModelFetch(
        () =>
          selectedGitHubAccountId
            ? copilotGetModelsForAccount(selectedGitHubAccountId)
            : copilotGetModels(),
        (models) => {
          const usableModels = models.filter((model) =>
            isCopilotModelSupportedByCodex(model, copilotApiFormat),
          );
          const fetched = usableModels.map((model) => ({
            id: model.id,
            ownedBy: model.vendor || null,
          }));
          setFetchedModels(fetched);

          if (onCatalogModelsChange) {
            const existing = new Map(
              catalogModels.map((model) => [model.model, model]),
            );
            const catalog = usableModels.map((model) => ({
              ...(existing.get(model.id) ?? {}),
              model: model.id,
              displayName: model.name || model.id,
              contextWindow: resolveCopilotReportedPromptLimit(
                existing.get(model.id)?.contextWindow,
                model.context_window,
              ),
              supportsParallelToolCalls:
                model.supports_parallel_tool_calls ??
                existing.get(model.id)?.supportsParallelToolCalls ??
                false,
              ...(model.supports_vision !== undefined
                ? {
                    inputModalities: model.supports_vision
                      ? ["text", "image"]
                      : ["text"],
                  }
                : {}),
              ...(model.reasoning_effort !== undefined
                ? { reasoningLevels: model.reasoning_effort }
                : {}),
            }));
            if (variant === "models") {
              fetchedCatalogMetadataRef.current = new Map(
                catalog.map((row) => [row.model, row]),
              );
            } else if (catalog.length > 0) {
              // 空结果只表示本次没取到可选模型，保留用户手填的列表。
              onCatalogModelsChange(catalog);
            }
          }
          if (
            usableModels.length > 0 &&
            variant !== "models" &&
            onModelChange &&
            !usableModels.some((model) => model.id === codexModel)
          ) {
            const defaultModel =
              usableModels.find((model) =>
                model.id.toLowerCase().startsWith("gpt-"),
              ) ?? usableModels[0];
            onModelChange(defaultModel.id);
          }
          return usableModels.length;
        },
        "[Copilot] Failed to fetch models:",
        // 后端返回 0 个＝账号本身无可选模型（Copilot Free 通常如此）；
        // 否则是有模型但都不支持当前上游格式
        (models) =>
          models.length === 0
            ? t("copilot.noPickerModels")
            : t("copilot.noModelsForApiFormat"),
      );
      return;
    }

    // xAI OAuth 托管预设：不走 base_url + key 的 /models 探测，
    // 直接用托管账号 token 拉取（与 Claude 表单同一后端命令）
    if (isXaiOauthPreset) {
      if (!isXaiOauthAuthenticated) {
        toast.error(
          t("xaiOauth.loginRequired", {
            defaultValue: "请先登录 xAI 账号",
          }),
        );
        return;
      }
      runModelFetch(
        () => fetchXaiOauthModels(selectedXaiAccountId ?? null),
        receiveFetchedModels,
        "[XaiOAuth] Failed to fetch models:",
      );
      return;
    }

    if (!codexBaseUrl || !codexApiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!codexApiKey,
        hasBaseUrl: !!codexBaseUrl,
      });
      return;
    }
    runModelFetch(
      () =>
        fetchModelsForConfig(
          codexBaseUrl,
          codexApiKey,
          isFullUrl,
          undefined,
          customUserAgent,
          {
            requestHeaders: modelFetchRequestHeaders(localProxyHeadersOverride),
          },
        ),
      receiveFetchedModels,
      "[ModelFetch] Failed:",
    );
  }, [
    runModelFetch,
    receiveFetchedModels,
    codexBaseUrl,
    codexApiKey,
    codexModel,
    catalogModels,
    isFullUrl,
    customUserAgent,
    isCopilotPreset,
    copilotApiFormat,
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    onCatalogModelsChange,
    onModelChange,
    localProxyHeadersOverride,
    isXaiOauthPreset,
    isXaiOauthAuthenticated,
    selectedXaiAccountId,
    variant,
    isCodexOauthPreset,
    selectedCodexAccountId,
    t,
  ]);

  return {
    fetchedModels,
    fetchUnavailable: fetchUnavailable && fetchedModels.length === 0,
    isFetchingModels,
    fetchedCatalogMetadataRef,
    handleFetchModels,
  };
}
export type CodexModelFetch = ReturnType<typeof useCodexModelFetch>;
