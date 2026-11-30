import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { ChevronDown, ChevronRight } from "lucide-react";
import { FullUrlToggle } from "./shared";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { ClaudeStackModelsField } from "./ClaudeStackModelsField";
import {
  claudeFieldValues,
  type ClaudeFormFieldsProps,
} from "./claude/claudeFieldValues";
import { useClaudeModelFetch } from "./claude/useClaudeModelFetch";
import {
  ClaudeOAuthFields,
  ClaudeApiKeyField,
  ClaudeTemplateFields,
  ClaudeEndpointField,
  ClaudeSpeedTest,
} from "./claude/ClaudeConnectionFields";
import {
  ClaudeApiFormatField,
  ClaudeAuthField,
  ClaudeRequestOverrides,
} from "./claude/ClaudeProtocolFields";
import { ClaudeRoleModels } from "./claude/ClaudeRoleModels";
export function ClaudeFormFields(props: ClaudeFormFieldsProps) {
  const { t } = useTranslation();
  const fields = claudeFieldValues(props);
  const {
    shouldShowApiKey,
    category,
    isCopilotPreset,
    usesOAuth,
    isCodexOauthPreset,
    isXaiOauthPreset,
    shouldShowSpeedTest,
    baseUrl,
    showEndpointTools,
    shouldShowModelSelector,
    claudeModel,
    defaultHaikuModel,
    defaultSonnetModel,
    defaultOpusModel,
    defaultFableModel,
    subagentModel,
    apiFormat,
    reasoningEffort,
    apiKeyField,
    isFullUrl,
    onFullUrlChange,
    customUserAgent,
    billingMultiplier,
    localProxyHeadersOverride,
    localProxyBodyOverride,
    variant,
    stackModelRows,
    onStackModelRowsChange,
  } = fields;
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
  );
  const hasAnyAdvancedValue = !!(
    claudeModel ||
    defaultHaikuModel ||
    defaultSonnetModel ||
    defaultOpusModel ||
    defaultFableModel ||
    subagentModel ||
    (!isXaiOauthPreset && !isCodexOauthPreset && apiFormat !== "anthropic") ||
    reasoningEffort !== "auto" ||
    apiKeyField !== "ANTHROPIC_AUTH_TOKEN" ||
    isFullUrl ||
    customUserAgent ||
    billingMultiplier ||
    hasRequestOverrides
  );
  const [advancedExpanded, setAdvancedExpanded] = useState(
    variant === "models" || (!isXaiOauthPreset && hasAnyAdvancedValue),
  );

  // 预设填充高级值后自动展开（仅从折叠→展开，不会自动折叠）
  useEffect(() => {
    if (variant === "models") return;
    if (isXaiOauthPreset) {
      setAdvancedExpanded(false);
    } else if (hasAnyAdvancedValue) {
      setAdvancedExpanded(true);
    }
  }, [hasAnyAdvancedValue, isXaiOauthPreset, variant]);

  // Stack 布局的高级区只有完整 URL、User-Agent 和请求覆盖，开了或填了才展开。
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(
    isFullUrl ||
      !!customUserAgent ||
      !!billingMultiplier ||
      hasRequestOverrides,
  );

  const modelFetch = useClaudeModelFetch(fields);
  const {
    copilotModels,
    codexOauthModels,
    xaiOauthModels,
    fetchedModels,
    modelFetchLoading,
    handleModelFetchClick,
  } = modelFetch;
  const copilotRoutingNotice = isCopilotPreset && (
    <p className="text-xs leading-relaxed text-fg-2">
      {t("copilot.automaticFormatHint")}
    </p>
  );
  // 完整 URL 跟着地址框：托管账号卡的地址由后端固定，没有这个开关。
  const fullUrlToggle = shouldShowSpeedTest &&
    showEndpointTools &&
    !isCodexOauthPreset &&
    !isXaiOauthPreset && (
      <FullUrlToggle
        checked={isFullUrl}
        onCheckedChange={onFullUrlChange}
        geminiNative={apiFormat === "gemini_native"}
      />
    );

  const oauthSections = <ClaudeOAuthFields {...fields} />;
  const apiKeySection = <ClaudeApiKeyField {...fields} />;
  const templateSection = <ClaudeTemplateFields {...fields} />;
  const endpointSection = <ClaudeEndpointField {...fields} />;
  const speedTestModal = <ClaudeSpeedTest {...fields} />;
  const apiFormatField = <ClaudeApiFormatField {...fields} />;
  const authFieldSelect = <ClaudeAuthField {...fields} />;
  const userAgentAndOverrides = <ClaudeRequestOverrides {...fields} />;
  if (variant === "connections") {
    return (
      <>
        {oauthSections}
        {copilotRoutingNotice}
        {apiFormatField}
        {apiKeySection}
        {shouldShowApiKey &&
          !usesOAuth &&
          apiFormat === "anthropic" &&
          authFieldSelect}
        {templateSection}
        {endpointSection}
        {fullUrlToggle}
        {category !== "official" && userAgentAndOverrides}
        {speedTestModal}
      </>
    );
  }

  if (variant === "stack") {
    // 批量勾选模型用当前预设对应的那份上游列表。
    const stackFetchedModels: FetchedModel[] = isCopilotPreset
      ? copilotModels.map((m) => ({ id: m.id, ownedBy: m.vendor || null }))
      : isCodexOauthPreset
        ? codexOauthModels
        : isXaiOauthPreset
          ? xaiOauthModels
          : fetchedModels;
    // 认证字段只对 Anthropic 格式、自己填 Key 的供应商有意义，放在 Key 旁边。
    const showAuthField =
      shouldShowApiKey &&
      !usesOAuth &&
      !isCodexOauthPreset &&
      !isXaiOauthPreset &&
      apiFormat === "anthropic";

    return (
      <>
        {oauthSections}
        {copilotRoutingNotice}
        {apiFormatField}
        {apiKeySection}
        {showAuthField && authFieldSelect}
        {templateSection}
        {endpointSection}
        {speedTestModal}

        {onStackModelRowsChange && (
          <ClaudeStackModelsField
            rows={stackModelRows}
            onRowsChange={onStackModelRowsChange}
            fetchedModels={stackFetchedModels}
            onFetchModels={handleModelFetchClick}
            isFetchingModels={modelFetchLoading}
            baseUrl={baseUrl}
          />
        )}

        {/* 高级区只有 UA 和请求覆盖；Copilot 的转发会跳过这两项，整块不显示 */}
        {!isCopilotPreset && (
          <Collapsible
            open={stackAdvancedExpanded}
            onOpenChange={setStackAdvancedExpanded}
            className="rounded-lg border border-border p-4"
          >
            <CollapsibleTrigger asChild>
              <Button
                type="button"
                variant={null}
                size="sm"
                className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
              >
                {stackAdvancedExpanded ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronRight className="h-4 w-4" />
                )}
                {t("providerForm.advancedOptionsToggle")}
              </Button>
            </CollapsibleTrigger>
            <CollapsibleContent className="space-y-4 pt-2">
              {fullUrlToggle && (
                <div className="border-b border-border pb-3">
                  {fullUrlToggle}
                </div>
              )}
              {userAgentAndOverrides}
            </CollapsibleContent>
          </Collapsible>
        )}
      </>
    );
  }

  return (
    <>
      {variant !== "models" && (
        <>
          {oauthSections}
          {copilotRoutingNotice}
          {apiKeySection}
          {templateSection}
          {endpointSection}
          {speedTestModal}
        </>
      )}

      {shouldShowModelSelector && (
        <Collapsible
          open={advancedExpanded}
          onOpenChange={setAdvancedExpanded}
          className="rounded-lg border border-border p-4"
        >
          <CollapsibleTrigger asChild>
            <Button
              type="button"
              variant={null}
              size="sm"
              className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
            >
              {advancedExpanded ? (
                <ChevronDown className="h-4 w-4" />
              ) : (
                <ChevronRight className="h-4 w-4" />
              )}
              {t(
                variant === "models"
                  ? "providerForm.modelMappingLabel"
                  : "providerForm.advancedOptionsToggle",
              )}
            </Button>
          </CollapsibleTrigger>
          <CollapsibleContent className="space-y-4 pt-2">
            {variant !== "models" && apiFormatField}

            {variant !== "models" && fullUrlToggle}

            {/* 认证字段只决定 Anthropic 格式上游的认证头（OpenAI 格式一律 Bearer）；Copilot
                靠它决定占位符写在哪个变量；Codex / xAI 托管账号卡的认证由后端注入。 */}
            {variant !== "models" &&
              !isCodexOauthPreset &&
              !isXaiOauthPreset &&
              (apiFormat === "anthropic" || isCopilotPreset) &&
              authFieldSelect}

            <ClaudeRoleModels fields={fields} modelFetch={modelFetch} />

            {/* Copilot 的请求由转发层按 Copilot 客户端的样子发，UA 和请求覆盖都会被跳过 */}
            {variant !== "models" && !isCopilotPreset && (
              <div className="space-y-4 border-t border-border pt-4">
                {userAgentAndOverrides}
              </div>
            )}
          </CollapsibleContent>
        </Collapsible>
      )}
    </>
  );
}
