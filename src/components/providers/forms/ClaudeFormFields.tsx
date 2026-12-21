import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { HelpTip } from "@/components/ui/help-tip";
import { ChevronDown, ChevronRight } from "lucide-react";
import { FormSectionCard, FullUrlToggle } from "./shared";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { ClaudeStackModelsField } from "./ClaudeStackModelsField";
import { CLAUDE_COMPAT_TOGGLES } from "./CommonConfigEditor";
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
    apiFormat,
    isFullUrl,
    onFullUrlChange,
    customUserAgent,
    billingMultiplier,
    localProxyHeadersOverride,
    localProxyBodyOverride,
    variant,
    stackModelRows,
    onStackModelRowsChange,
    compatToggles,
    onCompatToggleChange,
  } = fields;
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
  );
  const enabledCompatCount = compatToggles
    ? CLAUDE_COMPAT_TOGGLES.filter((key) => compatToggles[key]).length
    : 0;
  // 取消预设自动展开高级区：默认折叠（仅 Profile 的 models 变体默认展开），折叠条展示已预填摘要。
  const [advancedExpanded, setAdvancedExpanded] = useState(
    variant === "models",
  );
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(false);

  const advancedSummaryParts: string[] = [];
  const primaryModelSummary =
    claudeModel ||
    defaultSonnetModel ||
    defaultOpusModel ||
    defaultHaikuModel ||
    defaultFableModel;
  if (primaryModelSummary) advancedSummaryParts.push(primaryModelSummary);
  if (!isXaiOauthPreset && !isCodexOauthPreset && apiFormat !== "anthropic") {
    advancedSummaryParts.push(apiFormat);
  }
  if (isFullUrl) advancedSummaryParts.push(t("providerForm.summaryFullUrl"));
  if (customUserAgent) advancedSummaryParts.push("UA");
  if (hasRequestOverrides) {
    advancedSummaryParts.push(t("providerForm.summaryOverrides"));
  }
  if (enabledCompatCount > 0) {
    advancedSummaryParts.push(
      t("providerForm.summaryCompatCount", { count: enabledCompatCount }),
    );
  }
  const advancedSummary = advancedSummaryParts.slice(0, 3).join(" · ");

  const stackSummaryParts: string[] = [];
  if (isFullUrl) stackSummaryParts.push(t("providerForm.summaryFullUrl"));
  if (customUserAgent) stackSummaryParts.push("UA");
  if (billingMultiplier) stackSummaryParts.push(`×${billingMultiplier}`);
  if (hasRequestOverrides) {
    stackSummaryParts.push(t("providerForm.summaryOverrides"));
  }
  if (enabledCompatCount > 0) {
    stackSummaryParts.push(
      t("providerForm.summaryCompatCount", { count: enabledCompatCount }),
    );
  }
  const stackSummary = stackSummaryParts.slice(0, 3).join(" · ");

  const compatTogglesBlock =
    category !== "official" && compatToggles && onCompatToggleChange ? (
      <div className="space-y-2 border-t border-border pt-3">
        <div className="text-caption font-medium text-fg-2">
          {t("providerForm.claudeCompatTitle")}
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          {CLAUDE_COMPAT_TOGGLES.map((key) => (
            <span key={key} className="inline-flex items-center gap-1">
              <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-fg-2">
                <input
                  type="checkbox"
                  checked={compatToggles[key]}
                  onChange={(e) => onCompatToggleChange(key, e.target.checked)}
                  className="ui-checkbox"
                />
                <span>{t(`claudeConfig.${key}`)}</span>
              </label>
              <HelpTip title={t(`claudeConfig.${key}`)}>
                {t(`claudeConfig.${key}Help`)}
              </HelpTip>
            </span>
          ))}
        </div>
      </div>
    ) : null;

  const modelFetch = useClaudeModelFetch(fields);
  const {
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
  if (fields.inlineDetailsOpen !== undefined) {
    return (
      <>
        {oauthSections}
        {copilotRoutingNotice}
        <div className="grid gap-3 sm:grid-cols-2">
          <ClaudeEndpointField {...fields} showEndpointTools={false} />
          {apiKeySection}
        </div>
        {fields.inlineDetailsOpen && (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              {apiFormatField}
              {shouldShowApiKey &&
                !usesOAuth &&
                apiFormat === "anthropic" &&
                authFieldSelect}
            </div>
            {templateSection}
            {fullUrlToggle}
            {category !== "official" && userAgentAndOverrides}
            {compatTogglesBlock}
          </>
        )}
      </>
    );
  }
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
        {compatTogglesBlock}
        {shouldShowModelSelector && (
          <div className="space-y-4 border-t border-border pt-4">
            <ClaudeRoleModels fields={fields} modelFetch={modelFetch} />
          </div>
        )}
        {speedTestModal}
      </>
    );
  }

  if (variant === "stack") {
    const stackFetchedModels: FetchedModel[] = fetchedModels;
    // 认证字段只对 Anthropic 格式、自己填 Key 的供应商有意义，放在 Key 旁边。
    const showAuthField =
      shouldShowApiKey &&
      !usesOAuth &&
      !isCodexOauthPreset &&
      !isXaiOauthPreset &&
      apiFormat === "anthropic";

    return (
      <>
        <FormSectionCard>
          {oauthSections}
          {copilotRoutingNotice}
          {apiFormatField}
          {apiKeySection}
          {showAuthField && authFieldSelect}
          {templateSection}
          {endpointSection}
        </FormSectionCard>
        {speedTestModal}

        {onStackModelRowsChange && (
          <FormSectionCard>
            <ClaudeStackModelsField
              rows={stackModelRows}
              onRowsChange={onStackModelRowsChange}
              fetchedModels={stackFetchedModels}
              onFetchModels={handleModelFetchClick}
              isFetchingModels={modelFetchLoading}
              fetchUnavailable={
                modelFetch.fetchUnavailable && stackFetchedModels.length === 0
              }
              baseUrl={baseUrl}
            />
          </FormSectionCard>
        )}

        {/* 高级区只有 UA 和请求覆盖；Copilot 的转发会跳过这两项，整块不显示 */}
        {!isCopilotPreset && (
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
                  {t("providerForm.advancedOptionsToggle")}
                </span>
                {!stackAdvancedExpanded && stackSummary && (
                  <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                    {stackSummary}
                  </span>
                )}
              </Button>
            </CollapsibleTrigger>
            <CollapsibleContent className="space-y-4 pt-2">
              {fullUrlToggle && (
                <div className="border-b border-border pb-3">
                  {fullUrlToggle}
                </div>
              )}
              {userAgentAndOverrides}
              {compatTogglesBlock}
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
          <FormSectionCard>
            {oauthSections}
            {copilotRoutingNotice}
            {apiKeySection}
            {templateSection}
            {endpointSection}
          </FormSectionCard>
          {speedTestModal}
        </>
      )}

      {shouldShowModelSelector && (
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
                {t(
                  variant === "models"
                    ? "providerForm.modelMappingLabel"
                    : "providerForm.advancedOptionsToggle",
                )}
              </span>
              {!advancedExpanded && advancedSummary && (
                <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                  {advancedSummary}
                </span>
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
            {variant !== "models" && compatTogglesBlock}
          </CollapsibleContent>
        </Collapsible>
      )}
    </>
  );
}
