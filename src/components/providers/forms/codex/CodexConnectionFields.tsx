import { useTranslation } from "react-i18next";
import EndpointSpeedTest from "../EndpointSpeedTest";
import { ApiKeySection, EndpointField } from "../shared";
import type { CodexFieldValues } from "./codexFieldValues";
export function CodexOAuthFields(_props: Partial<CodexFieldValues>) {
  return null;
}
export function CodexApiKeyField({
  isCopilotPreset,
  isXaiOauthPreset,
  codexApiKey,
  onApiKeyChange,
  hasCodexEnvKey,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  isCodexOauthPreset,
}: Pick<
  CodexFieldValues,
  | "isCopilotPreset"
  | "isXaiOauthPreset"
  | "codexApiKey"
  | "onApiKeyChange"
  | "hasCodexEnvKey"
  | "category"
  | "shouldShowApiKeyLink"
  | "websiteUrl"
  | "isPartner"
  | "partnerPromotionKey"
  | "isCodexOauthPreset"
>) {
  const { t } = useTranslation();
  return (
    <>
      {/* Codex API Key 输入框（托管 OAuth 预设无需 Key） */}
      {!isCopilotPreset && !isCodexOauthPreset && !isXaiOauthPreset && (
        <ApiKeySection
          id="codexApiKey"
          label="API Key"
          value={codexApiKey}
          onChange={onApiKeyChange}
          category={category}
          required={!hasCodexEnvKey}
          shouldShowLink={shouldShowApiKeyLink}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
          placeholder={{
            official: t("providerForm.codexOfficialNoApiKey", {
              defaultValue: "官方供应商无需 API Key",
            }),
            thirdParty: t("providerForm.codexApiKeyAutoFill", {
              defaultValue: "输入 API Key，将自动填充到配置",
            }),
          }}
        />
      )}
    </>
  );
}
export function CodexEndpointField({
  isCopilotPreset,
  isXaiOauthPreset,
  shouldShowSpeedTest,
  codexBaseUrl,
  inlineDetailsOpen,
  onBaseUrlChange,
  onEndpointModalToggle,
}: Pick<
  CodexFieldValues,
  | "isCopilotPreset"
  | "isXaiOauthPreset"
  | "shouldShowSpeedTest"
  | "codexBaseUrl"
  | "inlineDetailsOpen"
  | "onBaseUrlChange"
  | "onEndpointModalToggle"
>) {
  const { t } = useTranslation();
  return (
    <>
      {/* Codex Base URL 输入框（托管 OAuth 端点由 adapter 硬定向，不展示） */}
      {shouldShowSpeedTest && !isCopilotPreset && !isXaiOauthPreset && (
        <EndpointField
          id="codexBaseUrl"
          label={t("codexConfig.apiUrlLabel")}
          value={codexBaseUrl}
          onChange={onBaseUrlChange}
          placeholder={t("providerForm.codexApiEndpointPlaceholder")}
          help={t("providerForm.codexApiHint")}
          showManageButton={inlineDetailsOpen === undefined}
          onManageClick={() => onEndpointModalToggle(true)}
        />
      )}
    </>
  );
}
export function CodexSpeedTest({
  appId,
  providerId,
  shouldShowSpeedTest,
  codexBaseUrl,
  onBaseUrlChange,
  isEndpointModalOpen,
  onEndpointModalToggle,
  onCustomEndpointsChange,
  autoSelect,
  onAutoSelectChange,
  speedTestEndpoints,
}: Pick<
  CodexFieldValues,
  | "appId"
  | "providerId"
  | "shouldShowSpeedTest"
  | "codexBaseUrl"
  | "onBaseUrlChange"
  | "isEndpointModalOpen"
  | "onEndpointModalToggle"
  | "onCustomEndpointsChange"
  | "autoSelect"
  | "onAutoSelectChange"
  | "speedTestEndpoints"
>) {
  return (
    <>
      {/* 端点测速弹窗 - Codex */}
      {shouldShowSpeedTest && isEndpointModalOpen && (
        <EndpointSpeedTest
          appId={appId}
          providerId={providerId}
          value={codexBaseUrl}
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
