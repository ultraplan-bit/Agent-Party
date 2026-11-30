import { useState } from "react";
import { toast } from "@/lib/toast";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { UsageScript, createUsageScript } from "@/types";
import { settingsApi } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { useDarkMode } from "@/hooks/useDarkMode";
import {
  TEMPLATE_TYPES,
  PROVIDER_TYPES,
  type TemplateType,
} from "@/config/constants";
import { detectCodingPlanProvider } from "@/config/codingPlanProviders";
import { detectBalanceProvider } from "@/config/balanceProviders";
import {
  UsageScriptModalProps,
  generatePresetTemplates,
  NATIVE_USAGE_TEMPLATES,
} from "./usageScriptTemplates";
import { usageProviderIdentity } from "./usageProviderIdentity";
export function useUsageScriptDraft({
  provider,
  appId,
  onClose,
  onSave,
}: Pick<UsageScriptModalProps, "provider" | "appId" | "onClose" | "onSave">) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const [showUsageConfirm, setShowUsageConfirm] = useState(false);
  const isDarkMode = useDarkMode();

  // 生成带国际化的预设模板
  const PRESET_TEMPLATES = generatePresetTemplates(t);
  const {
    providerCredentials,
    balanceProvider,
    isBoundCodexOfficial,
    isOfficialSubscription,
    isCopilotCliOfficial,
    copilotBoundAccountId,
    claudeBoundAccountId,
    defaultsToEnabled,
  } = usageProviderIdentity(provider, appId);
  const [script, setScript] = useState<UsageScript>(() => {
    const savedScript = provider.meta?.usage_script;
    if (isCopilotCliOfficial) {
      return createUsageScript({
        ...(savedScript ? createUsageScript(savedScript) : {}),
        templateType: TEMPLATE_TYPES.GITHUB_COPILOT,
        enabled: savedScript?.enabled ?? Boolean(copilotBoundAccountId),
      });
    }
    if (savedScript) {
      const normalizedScript = createUsageScript(savedScript);
      if (
        isOfficialSubscription &&
        normalizedScript.templateType !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION
      ) {
        return createUsageScript({
          enabled: defaultsToEnabled ? normalizedScript.enabled : false,
        });
      }
      // 已有配置：如果是 coding_plan 但没有 codingPlanProvider，自动检测填充
      if (
        normalizedScript.templateType === TEMPLATE_TYPES.TOKEN_PLAN &&
        !normalizedScript.codingPlanProvider
      ) {
        return {
          ...normalizedScript,
          codingPlanProvider:
            detectCodingPlanProvider(providerCredentials.baseUrl) || "kimi",
        };
      }
      return normalizedScript;
    }

    const autoDetected = detectCodingPlanProvider(providerCredentials.baseUrl);
    if (autoDetected) {
      return createUsageScript({ codingPlanProvider: autoDetected });
    }

    if (detectBalanceProvider(providerCredentials.baseUrl)) {
      return createUsageScript();
    }

    if (isOfficialSubscription) {
      return createUsageScript({ enabled: defaultsToEnabled });
    }

    return createUsageScript({
      code: PRESET_TEMPLATES[TEMPLATE_TYPES.GENERAL],
    });
  });

  const [testing, setTesting] = useState(false);

  // {{apiKey}}/{{baseUrl}} 实际注入值，镜像后端 resolve_script_credentials 的
  // 优先级：脚本配置中的显式非空值优先（旧配置可能携带），否则回退供应商凭据。
  const effectiveScriptCredentials = {
    apiKey: script.apiKey?.trim() || providerCredentials.apiKey,
    baseUrl:
      script.baseUrl?.trim().replace(/\/+$/, "") || providerCredentials.baseUrl,
  };

  // 🔧 失焦时的验证（严格）- 仅确保有效整数
  const validateTimeout = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") {
      return 10;
    }
    if (!Number.isInteger(num)) {
      toast.warning(
        t("usageScript.timeoutMustBeInteger") || "超时时间必须为整数",
      );
    }
    if (num < 0) {
      toast.error(
        t("usageScript.timeoutCannotBeNegative") || "超时时间不能为负数",
      );
      return 10;
    }
    return Math.floor(num);
  };

  // 🔧 失焦时的验证（严格）- 自动查询间隔
  const validateAndClampInterval = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") {
      return 0;
    }
    if (!Number.isInteger(num)) {
      toast.warning(
        t("usageScript.intervalMustBeInteger") || "自动查询间隔必须为整数",
      );
    }
    if (num < 0) {
      toast.error(
        t("usageScript.intervalCannotBeNegative") || "自动查询间隔不能为负数",
      );
      return 0;
    }
    const clamped = Math.max(0, Math.min(1440, Math.floor(num)));
    if (clamped !== num && num > 0) {
      toast.info(
        t("usageScript.intervalAdjusted", { value: clamped }) ||
          `自动查询间隔已调整为 ${clamped} 分钟`,
      );
    }
    return clamped;
  };

  const [selectedTemplate, setSelectedTemplate] = useState<string | null>(
    () => {
      const existingScript = provider.meta?.usage_script;
      // Copilot 供应商默认使用 Copilot 模板
      if (
        isCopilotCliOfficial ||
        provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT
      ) {
        return TEMPLATE_TYPES.GITHUB_COPILOT;
      }
      // 优先使用保存的 templateType
      if (
        existingScript?.templateType &&
        (!isOfficialSubscription ||
          existingScript.templateType === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION)
      ) {
        return existingScript.templateType as string;
      }
      // 官方 CLI/OAuth 供应商默认使用官方订阅额度模板；开关默认关，绑了账号的默认开
      if (isOfficialSubscription) {
        return TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
      }
      // 向后兼容：根据字段推断模板类型
      // 检测 NEW_API 模板（有 accessToken 或 userId）
      if (existingScript?.accessToken || existingScript?.userId) {
        return TEMPLATE_TYPES.NEW_API;
      }
      // 检测 GENERAL 模板（有 apiKey 或 baseUrl）
      if (existingScript?.apiKey || existingScript?.baseUrl) {
        return TEMPLATE_TYPES.GENERAL;
      }
      // 新配置：如果 URL 匹配 Coding Plan 供应商，自动选择 Coding Plan 模板
      if (detectCodingPlanProvider(providerCredentials.baseUrl)) {
        return TEMPLATE_TYPES.TOKEN_PLAN;
      }
      // 新配置：如果 URL 匹配官方余额查询供应商，自动选择 Balance 模板
      if (detectBalanceProvider(providerCredentials.baseUrl)) {
        return TEMPLATE_TYPES.BALANCE;
      }
      // 默认使用 GENERAL（与默认代码模板一致）
      return TEMPLATE_TYPES.GENERAL;
    },
  );

  const [showApiKey, setShowApiKey] = useState(false);
  const [showAccessToken, setShowAccessToken] = useState(false);

  const handleEnableToggle = (checked: boolean) => {
    if (checked && !settingsData?.usageConfirmed) {
      setShowUsageConfirm(true);
    } else {
      setScript({ ...script, enabled: checked });
    }
  };

  const handleUsageConfirm = async () => {
    setShowUsageConfirm(false);
    try {
      if (settingsData) {
        const { webdavSync: _, ...rest } = settingsData;
        await settingsApi.save({ ...rest, usageConfirmed: true });
        await queryClient.invalidateQueries({ queryKey: ["settings"] });
      }
    } catch (error) {
      console.error("Failed to save usage confirmed:", error);
    }
    setScript({ ...script, enabled: true });
  };

  const handleSave = () => {
    // 专用模板不需要脚本验证
    if (!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "")) {
      if (script.enabled && !script.code.trim()) {
        toast.error(t("usageScript.scriptEmpty"));
        return;
      }
      if (script.enabled && !script.code.includes("return")) {
        toast.error(t("usageScript.mustHaveReturn"), { duration: 5000 });
        return;
      }
    }
    // 保存时记录当前选择的模板类型
    const scriptWithTemplate = {
      ...script,
      templateType: (selectedTemplate ?? undefined) as TemplateType | undefined,
    };
    onSave(scriptWithTemplate);
    onClose();
  };
  const handleUsePreset = (presetName: string) => {
    const preset = PRESET_TEMPLATES[presetName];
    if (preset !== undefined) {
      if (presetName === TEMPLATE_TYPES.CUSTOM) {
        // 自定义模板没有凭证输入框：清空显式覆盖值后，测试与真实查询
        // 都会在后端回退到供应商配置（Provider::resolve_usage_credentials），
        // 与下方“支持的变量”区域展示的 {{apiKey}}/{{baseUrl}} 取值一致。
        setScript({
          ...script,
          code: preset,
          apiKey: undefined,
          baseUrl: undefined,
          accessToken: undefined,
          userId: undefined,
        });
      } else if (
        presetName === TEMPLATE_TYPES.GENERAL ||
        presetName === TEMPLATE_TYPES.SUB2API
      ) {
        setScript({
          ...script,
          code: preset,
          accessToken: undefined,
          userId: undefined,
        });
      } else if (presetName === TEMPLATE_TYPES.NEW_API) {
        setScript({
          ...script,
          code: preset,
          apiKey: undefined,
        });
      } else if (presetName === TEMPLATE_TYPES.GITHUB_COPILOT) {
        // Copilot 模板不需要脚本和凭证，使用专用 API
        setScript({
          ...script,
          code: "",
          apiKey: undefined,
          baseUrl: undefined,
          accessToken: undefined,
          userId: undefined,
        });
      } else if (presetName === TEMPLATE_TYPES.TOKEN_PLAN) {
        // Coding Plan 模板不需要脚本，使用 Rust 原生查询
        const autoDetected = detectCodingPlanProvider(
          providerCredentials.baseUrl,
        );
        const provider = script.codingPlanProvider || autoDetected || "kimi";
        // ZenMux 保留手填 baseUrl/apiKey；火山保留账号 AK/SK；智谱团队保留组织/项目 ID；其余清除。
        const isZenMux = provider === "zenmux";
        const isVolcengine = provider === "volcengine";
        const isZhipuTeam = provider === "zhipu_team";
        setScript({
          ...script,
          code: "",
          apiKey: isZenMux ? script.apiKey : undefined,
          baseUrl: isZenMux ? script.baseUrl : undefined,
          accessToken: undefined,
          userId: undefined,
          accessKeyId: isVolcengine ? script.accessKeyId : undefined,
          secretAccessKey: isVolcengine ? script.secretAccessKey : undefined,
          teamOrganizationId: isZhipuTeam
            ? script.teamOrganizationId
            : undefined,
          teamProjectId: isZhipuTeam ? script.teamProjectId : undefined,
          codingPlanProvider: provider,
        });
      } else if (presetName === TEMPLATE_TYPES.BALANCE) {
        // 官方余额查询模板不需要脚本，使用 Rust 原生查询
        setScript({
          ...script,
          code: "",
          apiKey: undefined,
          baseUrl: undefined,
          accessToken: undefined,
          userId: undefined,
        });
      } else if (presetName === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION) {
        // 官方订阅额度查询不需要脚本，使用 CLI/OAuth 凭据
        setScript({
          ...script,
          code: "",
          apiKey: undefined,
          baseUrl: undefined,
          accessToken: undefined,
          userId: undefined,
        });
      }
      setSelectedTemplate(presetName);
    }
  };

  const shouldShowCredentialsConfig =
    selectedTemplate === TEMPLATE_TYPES.GENERAL ||
    selectedTemplate === TEMPLATE_TYPES.SUB2API ||
    selectedTemplate === TEMPLATE_TYPES.NEW_API ||
    (selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
      script.codingPlanProvider === "zenmux");
  return {
    showUsageConfirm,
    setShowUsageConfirm,
    isDarkMode,
    PRESET_TEMPLATES,
    providerCredentials,
    balanceProvider,
    isBoundCodexOfficial,
    isOfficialSubscription,
    isCopilotCliOfficial,
    copilotBoundAccountId,
    claudeBoundAccountId,
    defaultsToEnabled,
    script,
    setScript,
    testing,
    setTesting,
    effectiveScriptCredentials,
    validateTimeout,
    validateAndClampInterval,
    selectedTemplate,
    setSelectedTemplate,
    showApiKey,
    setShowApiKey,
    showAccessToken,
    setShowAccessToken,
    handleEnableToggle,
    handleUsageConfirm,
    handleSave,
    handleUsePreset,
    shouldShowCredentialsConfig,
  };
}
export type UsageScriptDraft = ReturnType<typeof useUsageScriptDraft>;
