import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import EndpointSpeedTest from "../EndpointSpeedTest";
import { ApiKeySection, EndpointField } from "../shared";
import { CopilotAuthSection } from "../CopilotAuthSection";
import { CodexOAuthSection } from "../CodexOAuthSection";
import { XaiOAuthSection } from "../XaiOAuthSection";
import type { ClaudeFieldValues } from "./claudeFieldValues";
export function ClaudeOAuthFields({
  isCopilotPreset,
  selectedGitHubAccountId,
  onGitHubAccountSelect,
  onManageAuthAccounts,
  isCodexOauthPreset,
  selectedCodexAccountId,
  onCodexAccountSelect,
  codexFastMode,
  onCodexFastModeChange,
  isXaiOauthPreset,
  selectedXaiAccountId,
  onXaiAccountSelect,
}: Pick<
  ClaudeFieldValues,
  | "isCopilotPreset"
  | "selectedGitHubAccountId"
  | "onGitHubAccountSelect"
  | "onManageAuthAccounts"
  | "isCodexOauthPreset"
  | "selectedCodexAccountId"
  | "onCodexAccountSelect"
  | "codexFastMode"
  | "onCodexFastModeChange"
  | "isXaiOauthPreset"
  | "selectedXaiAccountId"
  | "onXaiAccountSelect"
>) {
  return (
    <>
      {/* GitHub Copilot OAuth 认证 */}
      {isCopilotPreset && (
        <CopilotAuthSection
          mode="select"
          selectedAccountId={selectedGitHubAccountId}
          onAccountSelect={onGitHubAccountSelect}
          onManageAccounts={
            onManageAuthAccounts
              ? () => onManageAuthAccounts("github_copilot")
              : undefined
          }
        />
      )}

      {/* Codex OAuth 认证 (ChatGPT Plus/Pro) */}
      {isCodexOauthPreset && (
        <CodexOAuthSection
          mode="select"
          selectedAccountId={selectedCodexAccountId}
          onAccountSelect={onCodexAccountSelect}
          onManageAccounts={
            onManageAuthAccounts
              ? () => onManageAuthAccounts("codex_oauth")
              : undefined
          }
          fastModeEnabled={codexFastMode}
          onFastModeChange={onCodexFastModeChange}
        />
      )}

      {isXaiOauthPreset && (
        <XaiOAuthSection
          selectedAccountId={selectedXaiAccountId}
          onAccountSelect={onXaiAccountSelect}
        />
      )}
    </>
  );
}
export function ClaudeApiKeyField({
  shouldShowApiKey,
  apiKey,
  onApiKeyChange,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  usesOAuth,
}: Pick<
  ClaudeFieldValues,
  | "shouldShowApiKey"
  | "apiKey"
  | "onApiKeyChange"
  | "category"
  | "shouldShowApiKeyLink"
  | "websiteUrl"
  | "isPartner"
  | "partnerPromotionKey"
  | "usesOAuth"
>) {
  return (
    <>
      {/* API Key 输入框（非 OAuth 预设时显示） */}
      {shouldShowApiKey && !usesOAuth && (
        <ApiKeySection
          value={apiKey}
          onChange={onApiKeyChange}
          category={category}
          required
          shouldShowLink={shouldShowApiKeyLink}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
        />
      )}
    </>
  );
}
export function ClaudeTemplateFields({
  templateValueEntries,
  templateValues,
  templatePresetName,
  onTemplateValueChange,
}: Pick<
  ClaudeFieldValues,
  | "templateValueEntries"
  | "templateValues"
  | "templatePresetName"
  | "onTemplateValueChange"
>) {
  const { t } = useTranslation();
  return (
    <>
      {/* 模板变量输入 */}
      {templateValueEntries.length > 0 && (
        <div className="space-y-3">
          <FormLabel>
            {t("providerForm.parameterConfig", {
              name: templatePresetName,
              defaultValue: `${templatePresetName} 参数配置`,
            })}
          </FormLabel>
          <div className="space-y-4">
            {templateValueEntries.map(([key, config]) => (
              <div key={key} className="space-y-2">
                <FormLabel htmlFor={`template-${key}`}>
                  {config.label}
                </FormLabel>
                <Input
                  id={`template-${key}`}
                  type="text"
                  required
                  value={
                    templateValues[key]?.editorValue ??
                    config.editorValue ??
                    config.defaultValue ??
                    ""
                  }
                  onChange={(e) => onTemplateValueChange(key, e.target.value)}
                  placeholder={config.placeholder || config.label}
                  autoComplete="off"
                />
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
export function ClaudeEndpointField({
  isCodexOauthPreset,
  isXaiOauthPreset,
  shouldShowSpeedTest,
  baseUrl,
  onBaseUrlChange,
  onEndpointModalToggle,
  showEndpointTools,
  apiFormat,
}: Pick<
  ClaudeFieldValues,
  | "isCodexOauthPreset"
  | "isXaiOauthPreset"
  | "shouldShowSpeedTest"
  | "baseUrl"
  | "onBaseUrlChange"
  | "onEndpointModalToggle"
  | "showEndpointTools"
  | "apiFormat"
>) {
  const { t } = useTranslation();
  const endpointHint =
    apiFormat === "openai_responses"
      ? t("providerForm.apiHintResponses")
      : apiFormat === "openai_chat"
        ? t("providerForm.apiHintOAI")
        : apiFormat === "gemini_native"
          ? t("providerForm.apiHintGeminiNative")
          : t("providerForm.apiHint");
  return (
    <>
      {/* Base URL 输入框；Codex / xAI 托管账号卡的上游地址由后端固定，不显示 */}
      {shouldShowSpeedTest && !isCodexOauthPreset && !isXaiOauthPreset && (
        <EndpointField
          id="baseUrl"
          label={t("providerForm.apiEndpoint")}
          value={baseUrl}
          onChange={onBaseUrlChange}
          placeholder={t("providerForm.apiEndpointPlaceholder")}
          help={endpointHint}
          showManageButton={showEndpointTools}
          onManageClick={
            showEndpointTools ? () => onEndpointModalToggle(true) : undefined
          }
        />
      )}
    </>
  );
}
export function ClaudeSpeedTest({
  providerId,
  shouldShowSpeedTest,
  baseUrl,
  onBaseUrlChange,
  isEndpointModalOpen,
  onEndpointModalToggle,
  onCustomEndpointsChange,
  autoSelect,
  onAutoSelectChange,
  showEndpointTools,
  speedTestEndpoints,
}: Pick<
  ClaudeFieldValues,
  | "providerId"
  | "shouldShowSpeedTest"
  | "baseUrl"
  | "onBaseUrlChange"
  | "isEndpointModalOpen"
  | "onEndpointModalToggle"
  | "onCustomEndpointsChange"
  | "autoSelect"
  | "onAutoSelectChange"
  | "showEndpointTools"
  | "speedTestEndpoints"
>) {
  return (
    <>
      {/* 端点测速弹窗 */}
      {shouldShowSpeedTest && showEndpointTools && isEndpointModalOpen && (
        <EndpointSpeedTest
          appId="claude"
          providerId={providerId}
          value={baseUrl}
          onChange={onBaseUrlChange}
          initialEndpoints={speedTestEndpoints}
          visible={isEndpointModalOpen}
          onClose={() => onEndpointModalToggle(false)}
          autoSelect={autoSelect}
          onAutoSelectChange={onAutoSelectChange}
          onCustomEndpointsChange={onCustomEndpointsChange}
        />
      )}
    </>
  );
}
