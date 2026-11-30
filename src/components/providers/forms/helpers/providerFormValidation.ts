import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { CodexCatalogModel, ProviderCategory } from "@/types";
import { usesGeminiStyleForm } from "@/config/appConfig";
import { toast } from "@/lib/toast";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import { extractCodexModelName } from "@/utils/codexConfigUtils";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import { isValidBillingMultiplier } from "../BillingMultiplierField";
import {
  normalizeClaudeStackModels,
  type ClaudeStackModelRow,
} from "../ClaudeStackModelsField";
import type { useTemplateValues } from "../hooks/useTemplateValues";
import type { useOpencodeFormState } from "../hooks/useOpencodeFormState";
import type { useOpenclawFormState } from "../hooks/useOpenclawFormState";
import type { useHermesFormState } from "../hooks/useHermesFormState";
import type { useOmoDraftState } from "../hooks/useOmoDraftState";
import type { useCopilotAuth } from "../hooks/useCopilotAuth";
import type { useCodexOauth } from "../hooks/useCodexOauth";
import type { useXaiOauth } from "../hooks/useXaiOauth";
import { hasNativeOpencodeDefinition } from "./opencodeFormUtils";
import { normalizeCodexCatalogModelsForSave } from "./providerFormNormalization";

export type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

export interface ProviderFormValidationOptions {
  t: TFunction;
  appId: AppId;
  category: ProviderCategory | undefined;
  connectionsOnly: boolean;
  connectionConfigValid: boolean;
  supportsBillingMultiplier: boolean;
  billingMultiplier: string;
  shouldApplyLocalProxyRequestOverrides: boolean;
  localProxyHeadersOverride: string;
  localProxyBodyOverride: string;
  templateValueEntries: ReturnType<
    typeof useTemplateValues
  >["templateValueEntries"];
  validateTemplateValues: ReturnType<
    typeof useTemplateValues
  >["validateTemplateValues"];
  isAnyOmoCategory: boolean;
  opencodeForm: Pick<
    ReturnType<typeof useOpencodeFormState>,
    "opencodeProviderKey" | "opencodeNpm" | "opencodeModels"
  >;
  openclawForm: Pick<
    ReturnType<typeof useOpenclawFormState>,
    "openclawProviderKey"
  >;
  hermesForm: Pick<ReturnType<typeof useHermesFormState>, "hermesProviderKey">;
  isOpencodeProviderKeyInvalid: boolean;
  isProviderKeyLockStateLoading: boolean;
  isProviderKeyLocked: boolean;
  additiveExistingProviderKeys: string[];
  canInheritOpencodeDefinition: boolean;
  isNativeOpencode: boolean;
  getSettingsConfig: () => string;
  readSubmitTimeCredentials: () => { baseUrl: string; apiKey: string };
  hasManagedCopilotIdentity: boolean;
  isCopilotStatusError: boolean;
  isCopilotStatusSuccess: boolean;
  isCopilotAuthenticated: boolean;
  requiresExplicitCodexOfficialSelection: boolean;
  requiresCodexOauthLogin: boolean;
  isCodexOauthStatusError: boolean;
  isCodexOauthStatusSuccess: boolean;
  isCodexOauthAuthenticated: boolean;
  isXaiOauthProvider: boolean;
  isXaiOauthAuthenticated: boolean;
  selectedGitHubAccountId: string | null;
  selectedCodexAccountId: string | null;
  selectedXaiAccountId: string | null;
  copilotAccounts: ReturnType<typeof useCopilotAuth>["accounts"];
  codexOauthAccounts: ReturnType<typeof useCodexOauth>["accounts"];
  codexOauthDefaultAccountId: ReturnType<
    typeof useCodexOauth
  >["defaultAccountId"];
  xaiOauthAccounts: ReturnType<typeof useXaiOauth>["accounts"];
  omoDraft: Pick<ReturnType<typeof useOmoDraftState>, "omoOtherFieldsStr">;
  isClaudeCodexOauthProvider: boolean;
  isCopilotProvider: boolean;
  codexBaseUrl: string;
  codexApiKey: string;
  useStackLayout: boolean;
  shownClaudeStackRows: ClaudeStackModelRow[];
  codexCatalogModels: CodexCatalogModel[];
  codexConfig: string;
  geminiBaseUrl: string;
  geminiApiKey: string;
}

/** Validate the current draft; soft issues are returned for the caller's confirmation flow. */
export function validateProviderForm(
  values: ProviderFormData,
  options: ProviderFormValidationOptions,
):
  | { issues: string[]; overridesResult: LocalProxyRequestOverridesBuildResult }
  | undefined {
  const {
    t,
    appId,
    category,
    connectionsOnly,
    connectionConfigValid,
    supportsBillingMultiplier,
    billingMultiplier,
    shouldApplyLocalProxyRequestOverrides,
    localProxyHeadersOverride,
    localProxyBodyOverride,
    templateValueEntries,
    validateTemplateValues,
    isAnyOmoCategory,
    opencodeForm,
    openclawForm,
    hermesForm,
    isOpencodeProviderKeyInvalid,
    isProviderKeyLockStateLoading,
    isProviderKeyLocked,
    additiveExistingProviderKeys,
    canInheritOpencodeDefinition,
    isNativeOpencode,
    getSettingsConfig,
    readSubmitTimeCredentials,
    hasManagedCopilotIdentity,
    isCopilotStatusError,
    isCopilotStatusSuccess,
    isCopilotAuthenticated,
    requiresExplicitCodexOfficialSelection,
    requiresCodexOauthLogin,
    isCodexOauthStatusError,
    isCodexOauthStatusSuccess,
    isCodexOauthAuthenticated,
    isXaiOauthProvider,
    isXaiOauthAuthenticated,
    selectedGitHubAccountId,
    selectedCodexAccountId,
    selectedXaiAccountId,
    copilotAccounts,
    codexOauthAccounts,
    codexOauthDefaultAccountId,
    xaiOauthAccounts,
    omoDraft,
    isClaudeCodexOauthProvider,
    isCopilotProvider,
    codexBaseUrl,
    codexApiKey,
    useStackLayout,
    shownClaudeStackRows,
    codexCatalogModels,
    codexConfig,
    geminiBaseUrl,
    geminiApiKey,
  } = options;

  if (connectionsOnly && !connectionConfigValid) {
    toast.error(
      t("provider.connectionConfigInvalid", {
        defaultValue: "请先修正高级连接配置。",
      }),
    );
    return;
  }
  if (
    supportsBillingMultiplier &&
    !isValidBillingMultiplier(billingMultiplier)
  ) {
    toast.error(
      t("providerForm.billingMultiplierInvalid", {
        defaultValue: "Enter a decimal from 0 to 1000, or leave blank for 1×.",
      }),
    );
    return;
  }
  const overridesResult = shouldApplyLocalProxyRequestOverrides
    ? buildLocalProxyRequestOverrides(
        localProxyHeadersOverride,
        localProxyBodyOverride,
      )
    : {};
  if (overridesResult.error) {
    toast.error(
      t("providerForm.localProxyRequestOverridesInvalid", {
        defaultValue: `本地代理请求覆盖格式错误：${overridesResult.error}`,
        error: overridesResult.error,
      }),
    );
    return;
  }

  // 软性问题（业务约束，用户可选择仍要保存）
  const issues: string[] = [];

  // 模板变量未填：A 类（空值）
  if (appId === "claude" && templateValueEntries.length > 0) {
    const validation = validateTemplateValues();
    if (!validation.isValid && validation.missingField) {
      issues.push(
        t("providerForm.fillParameter", {
          label: validation.missingField.label,
          defaultValue: `请填写 ${validation.missingField.label}`,
        }),
      );
    }
  }

  // 供应商名空：A 类
  if (!values.name.trim()) {
    issues.push(
      t("providerForm.fillSupplierName", {
        defaultValue: "请填写供应商名称",
      }),
    );
  }

  // opencode / openclaw / hermes: providerKey 相关
  // A 类（空）归到 issues；B 类（正则不合法 / 重复 / 状态加载中）仍硬拒绝
  const keyPattern = /^[a-z0-9]+(-[a-z0-9]+)*$/;

  if (appId === "opencode" && !isAnyOmoCategory) {
    // providerKey 是 opencode / openclaw / hermes 的主键 ID，空或格式不合法
    // 都属于完整性约束，保留硬拒绝（mutations 层也会 throw，软化只会让错误更晦涩）
    if (!opencodeForm.opencodeProviderKey.trim()) {
      toast.error(t("opencode.providerKeyRequired"));
      return;
    }
    if (isOpencodeProviderKeyInvalid) {
      toast.error(t("opencode.providerKeyInvalid"));
      return;
    }
    if (isProviderKeyLockStateLoading) {
      toast.error(
        t("providerForm.providerKeyStatusLoading", {
          defaultValue: "正在加载供应商标识状态，请稍后再试",
        }),
      );
      return;
    }
    if (
      !isProviderKeyLocked &&
      additiveExistingProviderKeys.includes(opencodeForm.opencodeProviderKey)
    ) {
      toast.error(t("opencode.providerKeyDuplicate"));
      return;
    }
    // Only an existing override keeping its ID may inherit defaults.
    // Native V2 declarations name their package in `package`, not `npm`.
    if (!canInheritOpencodeDefinition) {
      const hasDefinition = isNativeOpencode
        ? hasNativeOpencodeDefinition(
            getSettingsConfig(),
            opencodeForm.opencodeProviderKey,
          )
        : !!opencodeForm.opencodeNpm.trim() &&
          Object.keys(opencodeForm.opencodeModels).length > 0;
      if (!hasDefinition) {
        toast.error(
          t(
            isNativeOpencode
              ? "opencode.nativeCustomProviderRequired"
              : "opencode.customProviderRequired",
          ),
        );
        return;
      }
    }
  }

  if (appId === "openclaw") {
    if (!openclawForm.openclawProviderKey.trim()) {
      toast.error(t("openclaw.providerKeyRequired"));
      return;
    }
    if (!keyPattern.test(openclawForm.openclawProviderKey)) {
      toast.error(t("openclaw.providerKeyInvalid"));
      return;
    }
    if (isProviderKeyLockStateLoading) {
      toast.error(
        t("providerForm.providerKeyStatusLoading", {
          defaultValue: "正在加载供应商标识状态，请稍后再试",
        }),
      );
      return;
    }
    if (
      !isProviderKeyLocked &&
      additiveExistingProviderKeys.includes(openclawForm.openclawProviderKey)
    ) {
      toast.error(t("openclaw.providerKeyDuplicate"));
      return;
    }
  }

  if (appId === "hermes") {
    if (!hermesForm.hermesProviderKey.trim()) {
      toast.error(t("hermes.form.providerKeyRequired"));
      return;
    }
    if (!keyPattern.test(hermesForm.hermesProviderKey)) {
      toast.error(t("hermes.form.providerKeyInvalid"));
      return;
    }
    if (isProviderKeyLockStateLoading) {
      toast.error(
        t("providerForm.providerKeyStatusLoading", {
          defaultValue: "正在加载供应商标识状态，请稍后再试",
        }),
      );
      return;
    }
    if (
      !isProviderKeyLocked &&
      additiveExistingProviderKeys.includes(hermesForm.hermesProviderKey)
    ) {
      toast.error(t("hermes.form.providerKeyDuplicate"));
      return;
    }
  }

  const { baseUrl: submitBaseUrl, apiKey: submitApiKey } =
    readSubmitTimeCredentials();
  // Same rule as isCopilotProvider, but with the submit-time base URL.
  const isCopilotProviderAtSubmit =
    (appId === "codex" && hasManagedCopilotIdentity) ||
    (appId === "claude" &&
      (hasManagedCopilotIdentity ||
        submitBaseUrl.includes("githubcopilot.com")));

  // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
  if (isCopilotProviderAtSubmit && isCopilotStatusError) {
    toast.error(
      t("copilot.statusLoadFailed", {
        defaultValue: "无法加载 GitHub Copilot 账号状态，请重试。",
      }),
    );
    return;
  }
  if (isCopilotProviderAtSubmit && !isCopilotStatusSuccess) {
    toast.error(
      t("copilot.statusLoading", {
        defaultValue: "正在加载 GitHub Copilot 账号状态，请稍后再试。",
      }),
    );
    return;
  }
  if (isCopilotProviderAtSubmit && !isCopilotAuthenticated) {
    toast.error(
      t("copilot.loginRequired", {
        defaultValue: "请先登录 GitHub Copilot",
      }),
    );
    return;
  }
  if (requiresExplicitCodexOfficialSelection) {
    toast.error(
      t("codexOauth.explicitSelectionRequired", {
        defaultValue: "请先选择登录方式",
      }),
    );
    return;
  }
  if (requiresCodexOauthLogin && isCodexOauthStatusError) {
    toast.error(
      t("codexOauth.statusLoadFailed", {
        defaultValue: "无法加载 ChatGPT 账号状态，请重试。",
      }),
    );
    return;
  }
  if (requiresCodexOauthLogin && !isCodexOauthStatusSuccess) {
    toast.error(
      t("codexOauth.statusLoading", {
        defaultValue: "正在加载 ChatGPT 账号状态，请稍后再试。",
      }),
    );
    return;
  }
  if (requiresCodexOauthLogin && !isCodexOauthAuthenticated) {
    toast.error(
      t("codexOauth.loginRequired", {
        defaultValue: "请先登录 ChatGPT 账号",
      }),
    );
    return;
  }
  if (isXaiOauthProvider && !isXaiOauthAuthenticated) {
    toast.error(
      t("xaiOauth.loginRequired", {
        defaultValue: "请先登录 xAI 账号",
      }),
    );
    return;
  }

  const selectedAccountExists = (
    accountId: string | null,
    accounts: Array<{ id: string }>,
  ) =>
    accountId === null || accounts.some((account) => account.id === accountId);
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
  if (
    isCopilotProviderAtSubmit &&
    !selectedAccountExists(selectedGitHubAccountId, copilotAccounts)
  ) {
    toast.error(
      t("managedAuth.selectedAccountUnavailable", {
        defaultValue: "已绑定账号不存在，请重新选择账号",
      }),
    );
    return;
  }
  if (
    requiresCodexOauthLogin &&
    !selectedCodexAccountIsUsable(selectedCodexAccountId)
  ) {
    toast.error(
      t("managedAuth.selectedAccountNeedsReauth", {
        defaultValue: "已绑定账号不存在或需要重新登录",
      }),
    );
    return;
  }
  if (isXaiOauthProvider && !selectedXaiAccountIsUsable(selectedXaiAccountId)) {
    toast.error(
      t("managedAuth.selectedAccountNeedsReauth", {
        defaultValue: "已绑定 xAI 账号不存在或需要重新登录",
      }),
    );
    return;
  }

  // OMO Other Fields JSON：B 类（格式错了保存下去数据就坏了）
  if (
    appId === "opencode" &&
    isAnyOmoCategory &&
    omoDraft.omoOtherFieldsStr.trim()
  ) {
    try {
      const otherFields = parseOmoOtherFieldsObject(omoDraft.omoOtherFieldsStr);
      if (!otherFields) {
        toast.error(
          t("omo.jsonMustBeObject", {
            field: t("omo.otherFields", {
              defaultValue: "Other Config",
            }),
            defaultValue: "{{field}} must be a JSON object",
          }),
        );
        return;
      }
    } catch {
      toast.error(
        t("omo.invalidJson", {
          defaultValue: "Other Fields contains invalid JSON",
        }),
      );
      return;
    }
  }

  // 非官方供应商端点 / API Key 空：A 类
  // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
  if (category !== "official" && category !== "cloud_provider") {
    if (appId === "claude") {
      if (
        !isClaudeCodexOauthProvider &&
        !isXaiOauthProvider &&
        !submitBaseUrl.trim()
      ) {
        issues.push(
          t("providerForm.endpointRequired", {
            defaultValue: "非官方供应商请填写 API 端点",
          }),
        );
      }
      if (
        !isCopilotProviderAtSubmit &&
        !isClaudeCodexOauthProvider &&
        !isXaiOauthProvider &&
        !submitApiKey.trim()
      ) {
        issues.push(
          t("providerForm.apiKeyRequired", {
            defaultValue: "非官方供应商请填写 API Key",
          }),
        );
      }
    } else if (appId === "codex") {
      // 托管 OAuth 预设（Copilot/xAI）：端点由 adapter 硬定向、token 由代理注入，
      // 两项都不需要用户填写
      if (!isCopilotProvider && !isXaiOauthProvider && !codexBaseUrl.trim()) {
        issues.push(
          t("providerForm.endpointRequired", {
            defaultValue: "非官方供应商请填写 API 端点",
          }),
        );
      }
      if (!isCopilotProvider && !isXaiOauthProvider && !codexApiKey.trim()) {
        issues.push(
          t("providerForm.apiKeyRequired", {
            defaultValue: "非官方供应商请填写 API Key",
          }),
        );
      }
    }
    // Stack 布局：一个模型都没有的供应商加进 Stack 后不会出现在模型选择器里。
    if (useStackLayout) {
      const hasNoModels =
        appId === "claude"
          ? normalizeClaudeStackModels(shownClaudeStackRows).length === 0
          : normalizeCodexCatalogModelsForSave(codexCatalogModels).length ===
              0 && !extractCodexModelName(codexConfig ?? "");
      if (hasNoModels) {
        issues.push(
          t("providerForm.stackLayout.noModels", {
            defaultValue:
              "模型列表为空：把这家加入聚合后，模型选择器里不会多出它的模型",
          }),
        );
      }
    }
    if (usesGeminiStyleForm(appId)) {
      // agy 只填 Key 不填地址是合法用法（走 Google 默认 API）；不填 Key 的登录模式就是官方卡，
      // 不该再存一张非官方的。
      if (appId !== "agy" && !geminiBaseUrl.trim()) {
        issues.push(
          t("providerForm.endpointRequired", {
            defaultValue: "非官方供应商请填写 API 端点",
          }),
        );
      }
      if (!geminiApiKey.trim()) {
        issues.push(
          t("providerForm.apiKeyRequired", {
            defaultValue: "非官方供应商请填写 API Key",
          }),
        );
      }
    }
  }

  return { issues, overridesResult };
}
