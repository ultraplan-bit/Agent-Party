import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import type { ClaudeDesktopModelRoute, ProviderMeta } from "@/types";
import type { ProviderFormData } from "@/lib/schemas/provider";
import {
  claudeModelFetchApiFormat,
  fetchModelsForConfig,
  showFetchModelsError,
} from "@/lib/api/model-fetch";
import {
  ClaudeDesktopProviderFormProps,
  clonePlainRecord,
  isClaudeSafeRoute,
} from "./desktopFormState";
import type { DesktopProviderDraft } from "./useDesktopProviderDraft";

export function useDesktopProviderActions(
  {
    initialData,
    onSubmit,
  }: Pick<ClaudeDesktopProviderFormProps, "initialData" | "onSubmit">,
  draft: Pick<
    DesktopProviderDraft,
    | "apiFormat"
    | "reasoningEffort"
    | "baseUrl"
    | "apiKey"
    | "apiKeyField"
    | "activePreset"
    | "setFetchedModels"
    | "setIsFetchingModels"
    | "isOfficial"
    | "effectiveMode"
    | "routes"
  >,
) {
  const { t } = useTranslation();
  const {
    apiFormat,
    reasoningEffort,
    baseUrl,
    apiKey,
    apiKeyField,
    activePreset,
    setFetchedModels,
    setIsFetchingModels,
    isOfficial,
    effectiveMode,
    routes,
  } = draft;

  const handleFetchModels = async () => {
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
        false,
        undefined,
        undefined,
        {
          apiFormat: claudeModelFetchApiFormat(
            effectiveMode === "proxy" ? apiFormat : "anthropic",
            apiKeyField,
          ),
        },
      );
      setFetchedModels(models);
      if (models.length === 0) {
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else {
        toast.success(
          t("providerForm.fetchModelsSuccess", {
            count: models.length,
            defaultValue: `已获取 ${models.length} 个模型`,
          }),
        );
      }
    } catch (error) {
      console.warn("[ClaudeDesktop] Failed to fetch models:", error);
      showFetchModelsError(error, t);
    } finally {
      setIsFetchingModels(false);
    }
  };

  const handleSubmit = async (values: ProviderFormData) => {
    if (isOfficial) {
      const meta: ProviderMeta = {
        ...(initialData?.meta ?? {}),
        claudeDesktopMode: "direct",
      };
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
        settingsConfig: "{}",
        meta,
        presetId: activePreset?.id,
        presetCategory: "official",
      });
      return;
    }

    if (!baseUrl.trim()) {
      toast.error(
        t("providerForm.fetchModelsNeedEndpoint", {
          defaultValue: "请先填写接口地址",
        }),
      );
      return;
    }
    if (!apiKey.trim()) {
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
    settingsConfig.env = {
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

    const meta: ProviderMeta = {
      ...(initialData?.meta ?? {}),
      claudeDesktopMode: effectiveMode,
      apiFormat: effectiveMode === "proxy" ? apiFormat : "anthropic",
    };

    meta.claudeDesktopModelRoutes = routeMap;
    if (
      effectiveMode === "proxy" &&
      (meta.apiFormat === "openai_chat" ||
        meta.apiFormat === "openai_responses") &&
      reasoningEffort !== "auto"
    ) {
      meta.claudeReasoningEffort = reasoningEffort;
    } else {
      delete meta.claudeReasoningEffort;
    }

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
