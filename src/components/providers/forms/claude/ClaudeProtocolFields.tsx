import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { FormLabel } from "@/components/ui/form";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { DirectModeFormatWarning } from "../shared";
import { CustomUserAgentField } from "../CustomUserAgentField";
import { LocalProxyRequestOverridesField } from "../LocalProxyRequestOverridesField";
import { BillingMultiplierField } from "../BillingMultiplierField";
import { ClaudeReasoningEffortField } from "../ClaudeReasoningEffortField";
import type { ClaudeApiKeyField } from "@/types";
import type { ClaudeFieldValues } from "./claudeFieldValues";
export function ClaudeApiFormatField({
  category,
  isCopilotPreset,
  isCodexOauthPreset,
  isXaiOauthPreset,
  apiFormat,
  onApiFormatChange,
  reasoningEffort,
  onReasoningEffortChange,
  directModeFormatNotice,
}: Pick<
  ClaudeFieldValues,
  | "category"
  | "isCopilotPreset"
  | "isCodexOauthPreset"
  | "isXaiOauthPreset"
  | "apiFormat"
  | "onApiFormatChange"
  | "reasoningEffort"
  | "onReasoningEffortChange"
  | "directModeFormatNotice"
>) {
  const { t } = useTranslation();
  const apiFormatLabel = t("providerForm.apiFormat", {
    defaultValue: "上游格式",
  });
  return (
    <>
      {/* 上游格式选择（仅非云服务商显示；xAI、Codex 托管账号卡的格式由后端固定） */}
      {category !== "cloud_provider" &&
        !isXaiOauthPreset &&
        !isCodexOauthPreset && (
          <div className="space-y-2">
            <div className="flex items-center gap-0.5">
              <FormLabel htmlFor="apiFormat">{apiFormatLabel}</FormLabel>
              <HelpTip title={apiFormatLabel}>
                {t("providerForm.apiFormatHelp", {
                  defaultValue:
                    "看供应商原生支持哪种协议：Anthropic Messages 原样转发、不转换格式；其余三种由路由转成 Anthropic Messages。",
                })}
              </HelpTip>
            </div>
            <Select
              value={apiFormat}
              onValueChange={onApiFormatChange}
              disabled={isCopilotPreset}
            >
              <SelectTrigger id="apiFormat" className="w-full">
                <SelectValue>
                  {isCopilotPreset ? t("copilot.automaticFormat") : undefined}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="anthropic">
                  {t("providerForm.apiFormatAnthropic", {
                    defaultValue: "Anthropic Messages (原生)",
                  })}
                </SelectItem>
                <SelectItem value="openai_chat">
                  {t("providerForm.apiFormatOpenAIChat", {
                    defaultValue: "OpenAI Chat Completions (需转换)",
                  })}
                </SelectItem>
                <SelectItem value="openai_responses">
                  {t("providerForm.apiFormatOpenAIResponses", {
                    defaultValue: "OpenAI Responses API (需转换)",
                  })}
                </SelectItem>
                <SelectItem value="gemini_native">
                  {t("providerForm.apiFormatGeminiNative", {
                    defaultValue: "Gemini Native generateContent (需转换)",
                  })}
                </SelectItem>
              </SelectContent>
            </Select>
            {directModeFormatNotice && apiFormat !== "anthropic" && (
              <DirectModeFormatWarning notice={directModeFormatNotice} />
            )}
          </div>
        )}
      {category !== "cloud_provider" &&
        !isXaiOauthPreset &&
        !isCodexOauthPreset &&
        !isCopilotPreset &&
        (apiFormat === "openai_chat" || apiFormat === "openai_responses") && (
          <ClaudeReasoningEffortField
            id="claudeReasoningEffort"
            value={reasoningEffort}
            onChange={onReasoningEffortChange}
          />
        )}
    </>
  );
}
export function ClaudeAuthField({
  apiKeyField,
  onApiKeyFieldChange,
}: Pick<ClaudeFieldValues, "apiKeyField" | "onApiKeyFieldChange">) {
  const { t } = useTranslation();
  const authFieldLabel = t("providerForm.authField", {
    defaultValue: "认证字段",
  });
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-0.5">
        <FormLabel>{authFieldLabel}</FormLabel>
        <HelpTip title={authFieldLabel}>
          {t("providerForm.authFieldHint", {
            defaultValue:
              "直连时是写进 settings.json 的变量名；经过路由时，AUTH_TOKEN 以 Bearer、API_KEY 以 x-api-key 发给上游。",
          })}
        </HelpTip>
      </div>
      <Select
        value={apiKeyField}
        onValueChange={(v) => onApiKeyFieldChange(v as ClaudeApiKeyField)}
      >
        <SelectTrigger>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="ANTHROPIC_AUTH_TOKEN">
            {t("providerForm.authFieldAuthToken", {
              defaultValue: "ANTHROPIC_AUTH_TOKEN（默认）",
            })}
          </SelectItem>
          <SelectItem value="ANTHROPIC_API_KEY">
            {t("providerForm.authFieldApiKey", {
              defaultValue: "ANTHROPIC_API_KEY",
            })}
          </SelectItem>
        </SelectContent>
      </Select>
    </div>
  );
}
export function ClaudeRequestOverrides({
  customUserAgent,
  onCustomUserAgentChange,
  billingMultiplier,
  onBillingMultiplierChange,
  localProxyHeadersOverride,
  onLocalProxyHeadersOverrideChange,
  localProxyBodyOverride,
  onLocalProxyBodyOverrideChange,
}: Pick<
  ClaudeFieldValues,
  | "customUserAgent"
  | "onCustomUserAgentChange"
  | "billingMultiplier"
  | "onBillingMultiplierChange"
  | "localProxyHeadersOverride"
  | "onLocalProxyHeadersOverrideChange"
  | "localProxyBodyOverride"
  | "onLocalProxyBodyOverrideChange"
>) {
  const { t } = useTranslation();
  return (
    <>
      <p className="text-xs leading-relaxed text-fg-2">
        {t("codexConfig.routeOnlySettingsHint", {
          defaultValue: "以下设置只在路由、聚合模式下生效。",
        })}
      </p>
      {onBillingMultiplierChange && (
        <BillingMultiplierField
          id="claude-billing-multiplier"
          value={billingMultiplier}
          onChange={onBillingMultiplierChange}
        />
      )}
      <CustomUserAgentField
        id="claude-custom-user-agent"
        value={customUserAgent}
        onChange={onCustomUserAgentChange}
        help={t("providerForm.customUserAgentHelp", {
          defaultValue: "替换转发到供应商的请求里的 User-Agent。",
        })}
      />
      <div className="border-t border-border pt-3">
        <LocalProxyRequestOverridesField
          headersJson={localProxyHeadersOverride}
          bodyJson={localProxyBodyOverride}
          onHeadersJsonChange={onLocalProxyHeadersOverrideChange}
          onBodyJsonChange={onLocalProxyBodyOverrideChange}
          help={t("providerForm.localProxyRequestOverridesHelp", {
            defaultValue: "作用于格式转换后发给上游的请求。",
          })}
        />
      </div>
    </>
  );
}
