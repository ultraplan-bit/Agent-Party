import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { FullUrlToggle } from "./shared";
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

export {
  isCopilotModelSupportedByCodex,
  resolveCopilotReportedPromptLimit,
} from "./codex/useCodexModelFetch";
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
    promptCacheRouting,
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

  // 高级区在有任何可见配置时自动展开（仅折叠→展开，不会自动折叠）：自定义 UA /
  // 请求覆盖 / 非默认的上游格式 / 已配置思考能力。模型列表在高级区外面，不算。
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
  );
  const hasAnyAdvancedValue =
    isCopilotPreset ||
    !!customUserAgent ||
    !!billingMultiplier ||
    hasRequestOverrides ||
    isAnthropicFormat ||
    supportsThinking ||
    supportsEffort ||
    promptCacheRouting !== "auto" ||
    !!maxOutputTokens ||
    isFullUrl;
  const [advancedExpanded, setAdvancedExpanded] = useState(
    isXaiOauthPreset ? false : hasAnyAdvancedValue,
  );

  // 预设/编辑加载填充高级值后自动展开（仅从折叠→展开，不会自动折叠）；
  // xAI OAuth 托管预设的高级值都是预设自带的，无需展示，保持折叠
  useEffect(() => {
    if (isXaiOauthPreset) {
      return;
    }
    if (hasAnyAdvancedValue) {
      setAdvancedExpanded(true);
    }
  }, [hasAnyAdvancedValue, isXaiOauthPreset]);

  // Stack 布局的高级区（思考能力、Anthropic 专有项、User-Agent、请求覆盖）：填了 UA 或请求
  // 覆盖才展开，其余多是预设自带的。
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(
    isFullUrl ||
      !!customUserAgent ||
      !!billingMultiplier ||
      hasRequestOverrides,
  );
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
        {oauthSections}
        {showFormatFields && upstreamFormatSelect}
        {apiKeySection}
        {showFormatFields && isAnthropicFormat && anthropicAuthFieldSelect}
        {endpointSection}

        {canEditCatalog && catalogSection}
        {defaultModelField}

        {hasStackAdvancedContent && (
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
                {t("providerForm.advancedOptionsToggle", {
                  defaultValue: "高级选项",
                })}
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
        <>
          {oauthSections}
          {apiKeySection}
          {endpointSection}
        </>
      )}

      {/* 模型列表 —— 生成 Codex 的模型目录（model_catalog_json）：/model 菜单列哪些模型，
          各自的窗口和思考等级。留空不生成。第一行是默认模型，子代理也从这里选。 */}
      {firstRowIsDefault && catalogSection}

      {/* 默认模型：列表为空（或没有列表）时才显示 */}
      {defaultModelField}

      <CodexSecondaryModelFields {...fields} catalog={catalog} />

      {/* 高级选项 —— 上游格式/思考能力/自定义 UA；预设供应商通常无需展开 */}
      {variant === "models" && officialSpeedTiersToggle}
      {category !== "official" && variant !== "models" && (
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
              {t("providerForm.advancedOptionsToggle", {
                defaultValue: "高级选项",
              })}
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
