import { useTranslation } from "react-i18next";
import { CodexOAuthSection } from "../CodexOAuthSection";
import { CopilotAuthSection } from "../CopilotAuthSection";
import { XaiOAuthSection } from "../XaiOAuthSection";
import { ApiKeySection } from "../shared/ApiKeySection";
import { EndpointField } from "../shared/EndpointField";
import { ClaudeDesktopProviderFormProps } from "./desktopFormState";
import type { DesktopProviderDraft } from "./useDesktopProviderDraft";
export function DesktopConnectionFields({
  draft,
  onManageAuthAccounts,
}: {
  draft: Pick<
    DesktopProviderDraft,
    | "apiFormat"
    | "baseUrl"
    | "setBaseUrl"
    | "apiKey"
    | "setApiKey"
    | "selectedGitHubAccountId"
    | "setSelectedGitHubAccountId"
    | "selectedCodexAccountId"
    | "setSelectedCodexAccountId"
    | "selectedXaiAccountId"
    | "setSelectedXaiAccountId"
    | "codexFastMode"
    | "setCodexFastMode"
    | "activeProviderType"
    | "usesManagedOAuth"
    | "needsModelMapping"
    | "apiKeyLinkCategory"
    | "shouldShowApiKeyLink"
    | "apiKeyLinkWebsiteUrl"
    | "apiKeyLinkIsPartner"
    | "apiKeyLinkPromotionKey"
  >;
  onManageAuthAccounts: ClaudeDesktopProviderFormProps["onManageAuthAccounts"];
}) {
  const { t } = useTranslation();
  const {
    apiFormat,
    baseUrl,
    setBaseUrl,
    apiKey,
    setApiKey,
    selectedGitHubAccountId,
    setSelectedGitHubAccountId,
    selectedCodexAccountId,
    setSelectedCodexAccountId,
    selectedXaiAccountId,
    setSelectedXaiAccountId,
    codexFastMode,
    setCodexFastMode,
    activeProviderType,
    usesManagedOAuth,
    needsModelMapping,
    apiKeyLinkCategory,
    shouldShowApiKeyLink,
    apiKeyLinkWebsiteUrl,
    apiKeyLinkIsPartner,
    apiKeyLinkPromotionKey,
  } = draft;
  return (
    <>
      {usesManagedOAuth ? (
        <div className="rounded-lg border border-border bg-subtle p-3">
          {activeProviderType === "github_copilot" ? (
            <CopilotAuthSection
              mode="select"
              selectedAccountId={selectedGitHubAccountId}
              onAccountSelect={setSelectedGitHubAccountId}
              onManageAccounts={
                onManageAuthAccounts
                  ? () => onManageAuthAccounts("github_copilot")
                  : undefined
              }
            />
          ) : activeProviderType === "codex_oauth" ? (
            <CodexOAuthSection
              mode="select"
              selectedAccountId={selectedCodexAccountId}
              onAccountSelect={setSelectedCodexAccountId}
              onManageAccounts={
                onManageAuthAccounts
                  ? () => onManageAuthAccounts("codex_oauth")
                  : undefined
              }
              fastModeEnabled={codexFastMode}
              onFastModeChange={setCodexFastMode}
            />
          ) : (
            <XaiOAuthSection
              selectedAccountId={selectedXaiAccountId}
              onAccountSelect={setSelectedXaiAccountId}
            />
          )}
        </div>
      ) : (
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
      )}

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
