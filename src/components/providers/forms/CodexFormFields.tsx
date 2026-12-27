import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { FormSectionCard } from "./shared";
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
  CodexBillingField,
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
  const advancedOptionsHelpTitle = t(
    "providerForm.advancedOptionsHelpTitle",
  );
  const advancedOptionsHint = t("providerForm.advancedOptionsHint");
  const fields = codexFieldValues(props);
  const {
    isCopilotPreset,
    category,
    codexBaseUrl,
    apiFormat,
    copilotApiFormat,
    onCatalogModelsChange,
    billingMultiplier,
    onBillingMultiplierChange,
    onOfficialSpeedTiersChange,
    officialSpeedTiers,
    variant,
  } = fields;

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

  const [advancedExpanded, setAdvancedExpanded] = useState(false);
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(false);

  const codexAdvancedSummaryParts: string[] = [];
  if (officialSpeedTiers && onOfficialSpeedTiersChange && !isCopilotPreset) {
    codexAdvancedSummaryParts.push("Fast");
  }
  if (billingMultiplier) {
    codexAdvancedSummaryParts.push(`×${billingMultiplier}`);
  }
  const codexAdvancedSummary = codexAdvancedSummaryParts
    .slice(0, 3)
    .join(" · ");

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
  const officialSpeedTiersToggle = <CodexOfficialSpeedTiers {...fields} />;
  const hasOfficialSpeedTiers = Boolean(
    onOfficialSpeedTiersChange && !isCopilotPreset,
  );
  const hasBillingField = Boolean(
    !isCopilotPreset && onBillingMultiplierChange,
  );
  const billingSection = hasBillingField ? (
    <CodexBillingField {...fields} />
  ) : null;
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

  if (variant === "connections") {
    if (fields.inlineDetailsOpen !== undefined) {
      return (
        <>
          {oauthSections}
          <div className="grid gap-3 sm:grid-cols-2">
            {endpointSection}
            {apiKeySection}
          </div>
          {fields.inlineDetailsOpen && billingSection}
        </>
      );
    }
    return (
      <>
        {oauthSections}
        {apiKeySection}
        {endpointSection}
        {billingSection}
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
    return (
      <>
        <FormSectionCard>
          {oauthSections}
          {apiKeySection}
          {endpointSection}
        </FormSectionCard>

        {(canEditCatalog || defaultModelField) && (
          <FormSectionCard>
            {canEditCatalog && catalogSection}
            {defaultModelField}
          </FormSectionCard>
        )}

        {hasBillingField && (
          <Collapsible
            open={stackAdvancedExpanded}
            onOpenChange={setStackAdvancedExpanded}
            className={cn(SURFACE_CARD_CLASS, "px-4 py-3")}
          >
            <div className="flex items-center gap-1.5">
              <CollapsibleTrigger asChild>
                <Button
                  type="button"
                  variant={null}
                  size="sm"
                  className="h-8 min-w-0 flex-1 justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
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
                  {!stackAdvancedExpanded && codexAdvancedSummary && (
                    <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                      {codexAdvancedSummary}
                    </span>
                  )}
                </Button>
              </CollapsibleTrigger>
              <HelpTip title={advancedOptionsHelpTitle}>
                {advancedOptionsHint}
              </HelpTip>
            </div>
            <CollapsibleContent className="space-y-3 pt-3">
              {billingSection}
            </CollapsibleContent>
          </Collapsible>
        )}

        {speedTestModal}
      </>
    );
  }

  const hasClassicAdvanced = hasOfficialSpeedTiers || hasBillingField;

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

      {variant === "models" && officialSpeedTiersToggle}
      {category !== "official" &&
        variant !== "models" &&
        hasClassicAdvanced && (
          <Collapsible
            open={advancedExpanded}
            onOpenChange={setAdvancedExpanded}
            className={cn(SURFACE_CARD_CLASS, "px-4 py-3")}
          >
            <div className="flex items-center gap-1.5">
              <CollapsibleTrigger asChild>
                <Button
                  type="button"
                  variant={null}
                  size="sm"
                  className="h-8 min-w-0 flex-1 justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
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
              <HelpTip title={advancedOptionsHelpTitle}>
                {advancedOptionsHint}
              </HelpTip>
            </div>
            <CollapsibleContent className="space-y-3 pt-3">
              {hasOfficialSpeedTiers && officialSpeedTiersToggle}
              {billingSection && (
                <div
                  className={cn(
                    "space-y-3",
                    hasOfficialSpeedTiers && "border-t border-border pt-3",
                  )}
                >
                  {billingSection}
                </div>
              )}
            </CollapsibleContent>
          </Collapsible>
        )}

      {variant !== "models" && speedTestModal}
    </>
  );
}
