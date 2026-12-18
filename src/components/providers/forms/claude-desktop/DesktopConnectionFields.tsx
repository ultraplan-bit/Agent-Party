import { useTranslation } from "react-i18next";
import { ApiKeySection } from "../shared/ApiKeySection";
import { EndpointField } from "../shared/EndpointField";
import type { DesktopProviderDraft } from "./useDesktopProviderDraft";

export function DesktopConnectionFields({
  draft,
}: {
  draft: Pick<
    DesktopProviderDraft,
    | "apiFormat"
    | "baseUrl"
    | "setBaseUrl"
    | "apiKey"
    | "setApiKey"
    | "needsModelMapping"
    | "apiKeyLinkCategory"
    | "shouldShowApiKeyLink"
    | "apiKeyLinkWebsiteUrl"
    | "apiKeyLinkIsPartner"
    | "apiKeyLinkPromotionKey"
  >;
}) {
  const { t } = useTranslation();
  const {
    apiFormat,
    baseUrl,
    setBaseUrl,
    apiKey,
    setApiKey,
    needsModelMapping,
    apiKeyLinkCategory,
    shouldShowApiKeyLink,
    apiKeyLinkWebsiteUrl,
    apiKeyLinkIsPartner,
    apiKeyLinkPromotionKey,
  } = draft;
  return (
    <>
      <ApiKeySection
        value={apiKey}
        onChange={setApiKey}
        category={apiKeyLinkCategory}
        required
        shouldShowLink={shouldShowApiKeyLink}
        websiteUrl={apiKeyLinkWebsiteUrl}
        isPartner={apiKeyLinkIsPartner}
        partnerPromotionKey={apiKeyLinkPromotionKey}
      />

      <EndpointField
        id="baseUrl"
        label={t("providerForm.apiEndpoint")}
        value={baseUrl}
        onChange={(v) => setBaseUrl(v)}
        placeholder={t("providerForm.apiEndpointPlaceholder")}
        hint={
          needsModelMapping && apiFormat === "openai_responses"
            ? t("providerForm.apiHintResponses")
            : needsModelMapping && apiFormat === "openai_chat"
              ? t("providerForm.apiHintOAI")
              : needsModelMapping && apiFormat === "gemini_native"
                ? t("providerForm.apiHintGeminiNative")
                : t("providerForm.apiHint")
        }
        showManageButton={false}
      />
    </>
  );
}
