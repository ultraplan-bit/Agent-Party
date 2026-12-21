import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { FormSectionCard, FullUrlToggle } from "./shared";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import {
  codexFieldValues,
  type CodexFormFieldsProps,
} from "./codex/codexFieldValues";
import { useCodexModelFetch } from "./codex/useCodexModelFetch";
import { useCodexCatalog } from "./codex/useCodexCatalog";
import {
  CodexOAuthFields,
  CodexApiKeyField,
  CodexEndpointField,
  CodexSpeedTest,
} from "./codex/CodexConnectionFields";
import {
  CodexUpstreamFormat,
  CodexAnthropicAuthField,
  CodexImpersonationField,
  CodexOutputTokensField,
} from "./codex/CodexProtocolFields";
import {
  CodexReasoningFields,
  CodexRequestOverrides,
  CodexOfficialSpeedTiers,
} from "./codex/CodexAdvancedFields";
import { CodexCatalogSection } from "./codex/CodexCatalogSection";
import {
  CodexDefaultModelField,
  CodexSecondaryModelFields,
} from "./codex/CodexModelFields";

export { reorderCatalogRows } from "./codex/catalogRows";
export { formatReasoningLevelsLabel } from "./codex/ReasoningLevelsEditor";

export function CodexFormFields(props: CodexFormFieldsProps) {
  const { t } = useTranslation();
  const fields = codexFieldValues(props);
  const {
    isCopilotPreset,
    isXaiOauthPreset,
    category,
    shouldShowSpeedTest,
    codexBaseUrl,
    isFullUrl,
    onFullUrlChange,
    apiFormat,
    copilotApiFormat,
    maxOutputTokens,
    codexChatReasoning,
    onCodexChatReasoningChange,
    onCatalogModelsChange,
    customUserAgent,
    billingMultiplier,
    localProxyHeadersOverride,
    localProxyBodyOverride,
    variant,
  } = fields;
  // 思考能力随 Chat 格式显示（仅 Chat Completions 转换路径用得上）；模型映射常驻
  //（填了才生成 catalog）。两者都已与「路由接管」概念解耦。
  const effectiveApiFormat = isCopilotPreset
    ? copilotApiFormat === "auto"
      ? "openai_chat"
      : copilotApiFormat
    : apiFormat;
  const isChatFormat = effectiveApiFormat === "openai_chat";
  const isAnthropicFormat = effectiveApiFormat === "anthropic";
  const canEditCatalog = Boolean(onCatalogModelsChange);
  // 有模型列表的卡（两种布局）：列表第一行就是默认模型，没有单独的默认模型框；列表为空时
  // 直连布局才显示默认模型框。Grok Build 没有列表，官方卡不显示列表。
  const firstRowIsDefault =
    canEditCatalog && (category !== "official" || variant === "models");
  const canEditReasoning = Boolean(onCodexChatReasoningChange);
  const supportsThinking =
    codexChatReasoning.supportsThinking === true ||
    codexChatReasoning.supportsEffort === true;
  const supportsEffort = codexChatReasoning.supportsEffort === true;

  // 取消预设自动展开高级区：默认折叠并在折叠条展示已预填摘要。
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
  );
  const [advancedExpanded, setAdvancedExpanded] = useState(false);
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(false);

  const codexAdvancedSummaryParts: string[] = [];
  if (!isXaiOauthPreset && effectiveApiFormat !== "openai_responses") {
    codexAdvancedSummaryParts.push(effectiveApiFormat);
  }
  if (supportsThinking || supportsEffort) {
    codexAdvancedSummaryParts.push(t("providerForm.summaryThinking"));
  }
  if (isFullUrl)
    codexAdvancedSummaryParts.push(t("providerForm.summaryFullUrl"));
  if (customUserAgent) codexAdvancedSummaryParts.push("UA");
  if (billingMultiplier)
    codexAdvancedSummaryParts.push(`×${billingMultiplier}`);
  if (maxOutputTokens) codexAdvancedSummaryParts.push(`${maxOutputTokens} tok`);
  if (hasRequestOverrides) {
    codexAdvancedSummaryParts.push(t("providerForm.summaryOverrides"));
  }
  const codexAdvancedSummary = codexAdvancedSummaryParts
    .slice(0, 3)
    .join(" · ");

  const codexStackSummaryParts: string[] = [];
  if (isFullUrl) codexStackSummaryParts.push(t("providerForm.summaryFullUrl"));
  if (supportsThinking || supportsEffort) {
    codexStackSummaryParts.push(t("providerForm.summaryThinking"));
  }
  if (customUserAgent) codexStackSummaryParts.push("UA");
  if (billingMultiplier) codexStackSummaryParts.push(`×${billingMultiplier}`);
  if (hasRequestOverrides) {
    codexStackSummaryParts.push(t("providerForm.summaryOverrides"));
  }
  const codexStackSummary = codexStackSummaryParts.slice(0, 3).join(" · ");
  const modelFetch = useCodexModelFetch(fields);
  const catalog = useCodexCatalog(
    fields,
    modelFetch,
    firstRowIsDefault,
    isChatFormat,
    isAnthropicFormat,
  );
  const { catalogRows, defaultModelSuggestions } = catalog;
  const { handleFetchModels, isFetchingModels } = modelFetch;
  const oauthSections = <CodexOAuthFields {...fields} />;
  const apiKeySection = <CodexApiKeyField {...fields} />;
  const endpointSection = <CodexEndpointField {...fields} />;
  const upstreamFormatSelect = <CodexUpstreamFormat {...fields} />;
  const anthropicAuthFieldSelect = <CodexAnthropicAuthField {...fields} />;
  const impersonateClaudeCodeToggle = <CodexImpersonationField {...fields} />;
  const maxOutputTokensField = <CodexOutputTokensField {...fields} />;
  const reasoningFields = <CodexReasoningFields {...fields} />;
  const officialSpeedTiersToggle = <CodexOfficialSpeedTiers {...fields} />;
  const userAgentAndOverrides = isCopilotPreset ? null : (
    <CodexRequestOverrides {...fields} />
  );
  const speedTestModal = <CodexSpeedTest {...fields} />;
  const catalogSection = (
    <CodexCatalogSection
      variant={variant}
      codexBaseUrl={codexBaseUrl}
      catalog={catalog}
      modelFetch={modelFetch}
    />
  );
  const defaultModelField = (
    <CodexDefaultModelField
      {...fields}
      canEditCatalog={canEditCatalog}
      firstRowIsDefault={firstRowIsDefault}
      catalogRows={catalogRows}
      defaultModelSuggestions={defaultModelSuggestions}
      handleFetchModels={handleFetchModels}
      isFetchingModels={isFetchingModels}
      fetchUnavailable={modelFetch.fetchUnavailable}
    />
  );
  // 完整 URL 跟着地址框（托管 OAuth 端点由 adapter 硬定向，没有这个开关）。
  const showFullUrlToggle =
    shouldShowSpeedTest && !isCopilotPreset && !isXaiOauthPreset;
  const fullUrlToggle = (
    <FullUrlToggle
      checked={isFullUrl}
      onCheckedChange={onFullUrlChange}
      className="border-t border-border pt-3"
    />
  );
  if (variant === "connections") {
    const showFormatFields =
      (shouldShowSpeedTest || isCopilotPreset) && !isXaiOauthPreset;
    if (fields.inlineDetailsOpen !== undefined) {
      return (
        <>
          {oauthSections}
          <div className="grid gap-3 sm:grid-cols-2">
            {endpointSection}
            {apiKeySection}
          </div>
          {fields.inlineDetailsOpen && (
            <>
              <div className="grid gap-3 sm:grid-cols-2">
                {showFormatFields && upstreamFormatSelect}
                {showFormatFields &&
                  isAnthropicFormat &&
                  anthropicAuthFieldSelect}
              </div>
              {showFullUrlToggle && fullUrlToggle}
              {showFormatFields &&
                isAnthropicFormat &&
                impersonateClaudeCodeToggle}
              {showFormatFields && isAnthropicFormat && maxOutputTokensField}
              {isChatFormat && canEditReasoning && reasoningFields}
              {userAgentAndOverrides}
            </>
          )}
        </>
      );
    }
    return (
      <>
        {oauthSections}
        {showFormatFields && upstreamFormatSelect}
        {apiKeySection}
        {showFormatFields && isAnthropicFormat && anthropicAuthFieldSelect}
        {endpointSection}
        {showFullUrlToggle && fullUrlToggle}
        {showFormatFields && isAnthropicFormat && impersonateClaudeCodeToggle}
        {showFormatFields && isAnthropicFormat && maxOutputTokensField}
        {isChatFormat && canEditReasoning && reasoningFields}
        {userAgentAndOverrides}
        {(canEditCatalog || fields.onModelChange) && (
          <div className="space-y-4 border-t border-border pt-4">
            {canEditCatalog && catalogSection}
            {defaultModelField}
            <CodexSecondaryModelFields
              {...fields}
              agentMaxThreads=""
              onAgentMaxThreadsChange={undefined}
              subagentReasoningEffort=""
              onSubagentReasoningEffortChange={undefined}
              catalog={catalog}
            />
          </div>
        )}
        {speedTestModal}
      </>
    );
  }

  if (variant === "stack") {
    const showFormatFields = shouldShowSpeedTest && !isXaiOauthPreset;
    const showReasoning = isChatFormat && canEditReasoning;
    // Copilot 不显示 UA 和请求覆盖，Responses 格式下高级区就空了。
    const hasStackAdvancedContent =
      showFullUrlToggle ||
      (showFormatFields && isAnthropicFormat) ||
      showReasoning ||
      userAgentAndOverrides !== null;
    return (
      <>
        <FormSectionCard>
          {oauthSections}
          {showFormatFields && upstreamFormatSelect}
          {apiKeySection}
          {showFormatFields && isAnthropicFormat && anthropicAuthFieldSelect}
          {endpointSection}
        </FormSectionCard>

        {(canEditCatalog || defaultModelField) && (
          <FormSectionCard>
            {canEditCatalog && catalogSection}
            {defaultModelField}
          </FormSectionCard>
        )}

        {hasStackAdvancedContent && (
          <Collapsible
            open={stackAdvancedExpanded}
            onOpenChange={setStackAdvancedExpanded}
            className={cn(SURFACE_CARD_CLASS, "px-4 py-3")}
          >
            <CollapsibleTrigger asChild>
              <Button
                type="button"
                variant={null}
                size="sm"
                className="h-8 w-full justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
              >
                <span className="flex items-center gap-1.5">
                  {stackAdvancedExpanded ? (
                    <ChevronDown className="h-4 w-4" />
                  ) : (
                    <ChevronRight className="h-4 w-4" />
                  )}
                  {t("providerForm.advancedOptionsToggle", {
                    defaultValue: "高级选项",
                  })}
                </span>
                {!stackAdvancedExpanded && codexStackSummary && (
                  <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                    {codexStackSummary}
                  </span>
                )}
              </Button>
            </CollapsibleTrigger>
            <CollapsibleContent className="space-y-3 pt-3">
              {showFullUrlToggle && (
                <FullUrlToggle
                  checked={isFullUrl}
                  onCheckedChange={onFullUrlChange}
                />
              )}
              {showFormatFields &&
                isAnthropicFormat &&
                impersonateClaudeCodeToggle}
              {showFormatFields && isAnthropicFormat && maxOutputTokensField}
              {showReasoning && (
                <div
                  className={cn(
                    "space-y-3",
                    showFormatFields &&
                      isAnthropicFormat &&
                      "border-t border-border pt-3",
                  )}
                >
                  {reasoningFields}
                </div>
              )}
              {userAgentAndOverrides && (
                <div
                  className={cn(
                    "space-y-3",
                    (showFullUrlToggle ||
                      (showFormatFields && isAnthropicFormat) ||
                      showReasoning) &&
                      "border-t border-border pt-3",
                  )}
                >
                  {userAgentAndOverrides}
                </div>
              )}
            </CollapsibleContent>
          </Collapsible>
        )}

        {speedTestModal}
      </>
    );
  }

  return (
    <>
      {variant !== "models" && (
        <FormSectionCard>
          {oauthSections}
          {apiKeySection}
          {endpointSection}
        </FormSectionCard>
      )}

      {/* 模型列表 —— 生成 Codex 的模型目录（model_catalog_json）：/model 菜单列哪些模型，
          各自的窗口和思考等级。留空不生成。第一行是默认模型，子代理也从这里选。 */}
      {(firstRowIsDefault || defaultModelField) && (
        <FormSectionCard>
          {firstRowIsDefault && catalogSection}

          {/* 默认模型：列表为空（或没有列表）时才显示 */}
          {defaultModelField}

          <CodexSecondaryModelFields {...fields} catalog={catalog} />
        </FormSectionCard>
      )}
      {!firstRowIsDefault && !defaultModelField && (
        <CodexSecondaryModelFields {...fields} catalog={catalog} />
      )}

      {/* 高级选项 —— 上游格式/思考能力/自定义 UA；预设供应商通常无需展开 */}
      {variant === "models" && officialSpeedTiersToggle}
      {category !== "official" && variant !== "models" && (
        <Collapsible
          open={advancedExpanded}
          onOpenChange={setAdvancedExpanded}
          className={cn(SURFACE_CARD_CLASS, "px-4 py-3")}
        >
          <CollapsibleTrigger asChild>
            <Button
              type="button"
              variant={null}
              size="sm"
              className="h-8 w-full justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
            >
              <span className="flex items-center gap-1.5">
                {advancedExpanded ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronRight className="h-4 w-4" />
                )}
                {t("providerForm.advancedOptionsToggle", {
                  defaultValue: "高级选项",
                })}
              </span>
              {!advancedExpanded && codexAdvancedSummary && (
                <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                  {codexAdvancedSummary}
                </span>
              )}
            </Button>
          </CollapsibleTrigger>
          <CollapsibleContent className="space-y-3 pt-3">
            {/* Copilot supports automatic capability routing or an explicit protocol;
                other providers retain their existing format controls. */}
            {(shouldShowSpeedTest || isCopilotPreset) && !isXaiOauthPreset && (
              <div className="space-y-3">
                {upstreamFormatSelect}
                {officialSpeedTiersToggle}
                {isAnthropicFormat && anthropicAuthFieldSelect}
                {isAnthropicFormat && impersonateClaudeCodeToggle}
                {isAnthropicFormat && maxOutputTokensField}
                {showFullUrlToggle && fullUrlToggle}
              </div>
            )}

            {isChatFormat && canEditReasoning && (
              <div
                className={cn(
                  "space-y-3",
                  shouldShowSpeedTest && "border-t border-border pt-3",
                )}
              >
                {reasoningFields}
              </div>
            )}

            {userAgentAndOverrides && (
              <div
                className={cn(
                  "space-y-3",
                  (shouldShowSpeedTest || (isChatFormat && canEditReasoning)) &&
                    "border-t border-border pt-3",
                )}
              >
                {userAgentAndOverrides}
              </div>
            )}
          </CollapsibleContent>
        </Collapsible>
      )}

      {variant !== "models" && speedTestModal}
    </>
  );
}
