import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { type ProviderFormData } from "@/lib/schemas/provider";
import type { ClaudeDesktopModelRoute, ProviderMeta } from "@/types";
import {
  fetchCodexOauthModels,
  claudeModelFetchApiFormat,
  fetchModelsForConfig,
  fetchXaiOauthModels,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
} from "@/lib/api/copilot";
import { isOAuthProviderType } from "@/config/constants";
import {
  ClaudeDesktopProviderFormProps,
  clonePlainRecord,
  isClaudeSafeRoute,
} from "./desktopFormState";
import type { DesktopProviderDraft } from "./useDesktopProviderDraft";
export function useDesktopProviderActions(
  initialData: ClaudeDesktopProviderFormProps["initialData"],
  onSubmit: ClaudeDesktopProviderFormProps["onSubmit"],
  draft: Pick<
    DesktopProviderDraft,
    | "apiFormat"
    | "reasoningEffort"
    | "baseUrl"
    | "apiKey"
    | "apiKeyField"
    | "selectedGitHubAccountId"
    | "selectedCodexAccountId"
    | "selectedXaiAccountId"
    | "codexFastMode"
    | "activePreset"
    | "setFetchedModels"
    | "setIsFetchingModels"
    | "activeProviderType"
    | "usesAutomaticCopilotFormat"
    | "isCopilotAuthenticated"
    | "copilotAccounts"
    | "isCodexOauthAuthenticated"
    | "codexOauthDefaultAccountId"
    | "codexOauthAccounts"
    | "isXaiOauthAuthenticated"
    | "xaiOauthAccounts"
    | "isOfficial"
    | "usesManagedOAuth"
    | "effectiveMode"
    | "routes"
    | "managedModelsRequestRef"
  >,
) {
  const { t } = useTranslation();
  const {
    apiFormat,
    reasoningEffort,
    baseUrl,
    apiKey,
    apiKeyField,
    selectedGitHubAccountId,
    selectedCodexAccountId,
    selectedXaiAccountId,
    codexFastMode,
    activePreset,
    setFetchedModels,
    setIsFetchingModels,
    activeProviderType,
    usesAutomaticCopilotFormat,
    isCopilotAuthenticated,
    copilotAccounts,
    isCodexOauthAuthenticated,
    codexOauthDefaultAccountId,
    codexOauthAccounts,
    isXaiOauthAuthenticated,
    xaiOauthAccounts,
    isOfficial,
    usesManagedOAuth,
    effectiveMode,
    routes,
    managedModelsRequestRef,
  } = draft;
  const handleFetchManagedModels = async () => {
    let request: Promise<FetchedModel[]>;
    if (activeProviderType === "github_copilot") {
      if (!isCopilotAuthenticated) {
        toast.error(
          t("copilot.loginRequired", {
            defaultValue: "请先登录 GitHub Copilot",
          }),
        );
        return;
      }
      request = (
        selectedGitHubAccountId
          ? copilotGetModelsForAccount(selectedGitHubAccountId)
          : copilotGetModels()
      ).then((models) =>
        models.map((m) => ({ id: m.id, ownedBy: m.vendor || null })),
      );
    } else if (activeProviderType === "codex_oauth") {
      if (!isCodexOauthAuthenticated) {
        toast.error(
          t("codexOauth.loginRequired", {
            defaultValue: "请先登录 ChatGPT 账号",
          }),
        );
        return;
      }
      request = fetchCodexOauthModels(selectedCodexAccountId);
    } else if (activeProviderType === "xai_oauth") {
      if (!isXaiOauthAuthenticated) {
        toast.error(
          t("xaiOauth.loginRequired", {
            defaultValue: "请先登录 xAI 账号",
          }),
        );
        return;
      }
      request = fetchXaiOauthModels(selectedXaiAccountId);
    } else {
      return;
    }

    const requestId = managedModelsRequestRef.current + 1;
    managedModelsRequestRef.current = requestId;
    setIsFetchingModels(true);
    try {
      const models = await request;
      if (managedModelsRequestRef.current !== requestId) return;
      setFetchedModels(models);
      if (models.length === 0 && activeProviderType === "github_copilot") {
        // Copilot Free 账号的模型都不允许在模型选择器中使用，会被后端过滤成空
        toast.info(t("copilot.noPickerModelsClaude"));
        return;
      }
      toast.success(
        t("providerForm.fetchModelsSuccess", {
          count: models.length,
          defaultValue: `已获取 ${models.length} 个模型`,
        }),
      );
    } catch (error) {
      if (managedModelsRequestRef.current !== requestId) return;
      console.warn("[ClaudeDesktop] Failed to fetch managed models:", error);
      if (activeProviderType === "github_copilot") {
        toast.error(
          t("copilot.loadModelsFailed", {
            defaultValue: "加载 Copilot 模型列表失败",
          }),
        );
      } else {
        showFetchModelsError(error, t);
      }
    } finally {
      if (managedModelsRequestRef.current === requestId) {
        setIsFetchingModels(false);
      }
    }
  };

  const handleFetchModels = async () => {
    if (usesManagedOAuth) {
      await handleFetchManagedModels();
      return;
    }
    if (!baseUrl.trim() || !apiKey.trim()) {
      showFetchModelsError(null, t, {
        hasBaseUrl: Boolean(baseUrl.trim()),
        hasApiKey: Boolean(apiKey.trim()),
      });
      return;
    }

    setIsFetchingModels(true);
    try {
      const models = await fetchModelsForConfig(
        baseUrl.trim(),
        apiKey.trim(),
        undefined,
        undefined,
        undefined,
        { apiFormat: claudeModelFetchApiFormat(apiFormat) },
      );
      setFetchedModels(models);
      toast.success(
        t("providerForm.fetchModelsSuccess", {
          count: models.length,
          defaultValue: `已获取 ${models.length} 个模型`,
        }),
      );
    } catch (error) {
      showFetchModelsError(error, t, {
        hasBaseUrl: Boolean(baseUrl.trim()),
        hasApiKey: Boolean(apiKey.trim()),
      });
    } finally {
      setIsFetchingModels(false);
    }
  };

  const handleSubmit = async (values: ProviderFormData) => {
    if (!values.name.trim()) {
      toast.error(
        t("providerForm.fillSupplierName", {
          defaultValue: "请填写供应商名称",
        }),
      );
      return;
    }
    if (isOfficial) {
      // 官方供应商使用 Claude Desktop 内置 1P 模式，保持空 env 占位；
      // 不写 claudeDesktopMode / claudeDesktopModelRoutes / apiFormat，
      // 与启动 seed 的 OFFICIAL_SEEDS 占位语义一致。
      const settingsConfig = clonePlainRecord(initialData?.settingsConfig);
      settingsConfig.env = {};
      const meta: ProviderMeta = { ...(initialData?.meta ?? {}) };
      delete meta.claudeDesktopMode;
      delete meta.claudeDesktopModelRoutes;
      delete meta.apiFormat;
      delete meta.claudeReasoningEffort;
      delete meta.endpointAutoSelect;
      delete meta.isFullUrl;
      await onSubmit({
        ...values,
        name: values.name.trim(),
        websiteUrl: values.websiteUrl?.trim() ?? "",
        notes: values.notes?.trim() ?? "",
        settingsConfig: JSON.stringify(settingsConfig, null, 2),
        meta,
        presetId: activePreset?.id,
        presetCategory: "official",
      });
      return;
    }
    if (!baseUrl.trim() && !usesManagedOAuth) {
      toast.error(
        t("providerForm.fetchModelsNeedEndpoint", {
          defaultValue: "请先填写接口地址",
        }),
      );
      return;
    }
    const selectedAccountExists = (
      accountId: string | null,
      accounts: Array<{ id: string }>,
    ) =>
      accountId === null ||
      accounts.some((account) => account.id === accountId);
    const selectedCodexAccountIsUsable = (accountId: string | null) => {
      const effectiveAccountId =
        accountId ??
        codexOauthDefaultAccountId ??
        codexOauthAccounts.find((account) => account.is_default)?.id ??
        codexOauthAccounts[0]?.id;
      return (
        !!effectiveAccountId &&
        codexOauthAccounts.some(
          (account) =>
            account.id === effectiveAccountId && !account.reauth_required,
        )
      );
    };
    const selectedXaiAccountIsUsable = (accountId: string | null) =>
      accountId === null ||
      xaiOauthAccounts.some(
        (account) => account.id === accountId && !account.requires_reauth,
      );
    const managedAuthState =
      activeProviderType === "github_copilot"
        ? {
            authenticated: isCopilotAuthenticated,
            accountId: selectedGitHubAccountId,
            accounts: copilotAccounts,
            loginMessage: t("copilot.loginRequired", {
              defaultValue: "请先登录 GitHub Copilot",
            }),
          }
        : activeProviderType === "codex_oauth"
          ? {
              authenticated: isCodexOauthAuthenticated,
              accountId: selectedCodexAccountId,
              accounts: codexOauthAccounts,
              loginMessage: t("codexOauth.loginRequired", {
                defaultValue: "请先登录 ChatGPT 账号",
              }),
            }
          : activeProviderType === "xai_oauth"
            ? {
                authenticated: isXaiOauthAuthenticated,
                accountId: selectedXaiAccountId,
                accounts: xaiOauthAccounts,
                loginMessage: t("xaiOauth.loginRequired", {
                  defaultValue: "请先登录 xAI 账号",
                }),
              }
            : null;
    if (managedAuthState && !managedAuthState.authenticated) {
      toast.error(managedAuthState.loginMessage);
      return;
    }
    const selectedManagedAccountIsUsable =
      activeProviderType === "codex_oauth"
        ? selectedCodexAccountIsUsable(selectedCodexAccountId)
        : activeProviderType === "xai_oauth"
          ? selectedXaiAccountIsUsable(selectedXaiAccountId)
          : managedAuthState
            ? selectedAccountExists(
                managedAuthState.accountId,
                managedAuthState.accounts,
              )
            : true;
    if (managedAuthState && !selectedManagedAccountIsUsable) {
      toast.error(
        t("managedAuth.selectedAccountUnavailable", {
          defaultValue: "已绑定账号不存在或需要重新登录，请重新选择账号",
        }),
      );
      return;
    }
    if (!usesManagedOAuth && !apiKey.trim()) {
      toast.error(
        t("providerForm.fetchModelsNeedApiKey", {
          defaultValue: "请先填写 API Key",
        }),
      );
      return;
    }

    const routeEntries = routes
      .map((route) => ({
        ...route,
        route: route.route.trim(),
        model: route.model.trim(),
        labelOverride: route.labelOverride.trim(),
      }))
      .filter((route) => route.route || route.model);

    if (effectiveMode === "proxy") {
      // 固定四档（Sonnet / Opus / Fable / Haiku），route_id 由 UI 生成、恒合法，
      // 因此只要求至少填一个实际请求模型；留空档继承第一个已填档（Sonnet 优先），
      // 对齐 Claude Code 的兜底，保证落库四档齐全、子 agent 不会找不到模型。
      const primary = routeEntries.find((route) => route.model);
      if (!primary) {
        toast.error(
          t("claudeDesktop.routesRequired", {
            defaultValue: "至少填写一个模型映射",
          }),
        );
        return;
      }
      for (const route of routeEntries) {
        if (!route.model) {
          route.model = primary.model;
          if (!route.labelOverride) {
            route.labelOverride = primary.labelOverride || primary.model;
          }
          // 回填的是同一个上游模型，1M 能力声明应与 primary 一致，
          // 避免同模型在不同档声明不同 1M（除非该档用户已显式勾选）。
          if (!route.supports1m) {
            route.supports1m = primary.supports1m;
          }
        }
      }
    } else {
      const invalid = routeEntries.find(
        (route) => !route.route || !isClaudeSafeRoute(route.route),
      );
      if (invalid) {
        toast.error(
          t("claudeDesktop.directModelInvalid", {
            defaultValue:
              "直连模型必须使用 Claude Desktop 可识别的 Sonnet / Opus / Haiku 模型名",
          }),
        );
        return;
      }
    }

    const settingsConfig = clonePlainRecord(initialData?.settingsConfig);
    const env = clonePlainRecord(settingsConfig.env);
    delete env.ANTHROPIC_AUTH_TOKEN;
    delete env.ANTHROPIC_API_KEY;
    settingsConfig.env = usesManagedOAuth
      ? {
          ...env,
          ANTHROPIC_BASE_URL: baseUrl.trim().replace(/\/+$/, ""),
        }
      : {
          ...env,
          ANTHROPIC_BASE_URL: baseUrl.trim().replace(/\/+$/, ""),
          [apiKeyField]: apiKey.trim(),
        };

    const routeMap = routeEntries.reduce<
      Record<string, ClaudeDesktopModelRoute>
    >((acc, route) => {
      acc[route.route] = {
        model:
          effectiveMode === "direct" ? route.route : route.model || route.route,
        labelOverride:
          route.labelOverride ||
          (effectiveMode === "proxy" ? route.model : undefined),
        supports1m: route.supports1m || undefined,
      };
      return acc;
    }, {});

    // Gemini format takes precedence in backend auth detection. Clear it only
    // when saving Copilot, keeping the local selection if the URL changes back.
    const savedApiFormat =
      usesAutomaticCopilotFormat && apiFormat === "gemini_native"
        ? "anthropic"
        : apiFormat;
    const meta: ProviderMeta = {
      ...(initialData?.meta ?? {}),
      claudeDesktopMode: effectiveMode,
      apiFormat:
        activeProviderType === "xai_oauth"
          ? "openai_responses"
          : effectiveMode === "proxy"
            ? savedApiFormat
            : "anthropic",
    };

    meta.claudeDesktopModelRoutes = routeMap;
    if (
      effectiveMode === "proxy" &&
      (meta.apiFormat === "openai_chat" ||
        meta.apiFormat === "openai_responses") &&
      !isOAuthProviderType(activeProviderType) &&
      !usesAutomaticCopilotFormat &&
      reasoningEffort !== "auto"
    ) {
      meta.claudeReasoningEffort = reasoningEffort;
    } else {
      delete meta.claudeReasoningEffort;
    }
    meta.providerType = activeProviderType;
    meta.authBinding =
      activeProviderType === "github_copilot"
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: selectedGitHubAccountId ?? undefined,
          }
        : activeProviderType === "codex_oauth"
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: selectedCodexAccountId ?? undefined,
            }
          : activeProviderType === "xai_oauth"
            ? {
                source: "managed_account",
                authProvider: "xai_oauth",
                accountId: selectedXaiAccountId ?? undefined,
              }
            : undefined;
    meta.codexFastMode =
      activeProviderType === "codex_oauth" ? codexFastMode : undefined;

    delete meta.endpointAutoSelect;
    delete meta.isFullUrl;

    await onSubmit({
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      notes: values.notes?.trim() ?? "",
      settingsConfig: JSON.stringify(settingsConfig, null, 2),
      meta,
      presetId: activePreset?.id,
      presetCategory: activePreset?.category,
      isPartner: activePreset?.isPartner,
      partnerPromotionKey: activePreset?.partnerPromotionKey,
    });
  };
  return { handleFetchModels, handleSubmit };
}
export type DesktopProviderActions = ReturnType<
  typeof useDesktopProviderActions
>;
