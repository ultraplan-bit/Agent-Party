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
import { FormSectionCard } from "./shared";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { ClaudeStackModelsField } from "./ClaudeStackModelsField";
import { CLAUDE_COMPAT_TOGGLES } from "./CommonConfigEditor";
import { ClaudeSettingsControls } from "./ClaudeSettingsControls";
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
  ClaudeAuthField,
  ClaudeBillingField,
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
    baseUrl,
    shouldShowModelSelector,
    claudeModel,
    defaultHaikuModel,
    defaultSonnetModel,
    defaultOpusModel,
    defaultFableModel,
    billingMultiplier,
    onBillingMultiplierChange,
    variant,
    stackModelRows,
    onStackModelRowsChange,
    compatToggles,
    onCompatToggleChange,
    settingsConfigText,
    onSettingsConfigTextChange,
    moveModelOverridesToRawConfig,
  } = fields;
  const advancedOptionsHelpTitle = t(
    variant === "models"
      ? "providerForm.modelMappingLabel"
      : "providerForm.advancedOptionsHelpTitle",
  );
  const advancedOptionsHint = t(
    variant === "models"
      ? "providerForm.modelMappingHint"
      : "providerForm.advancedOptionsHint",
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
  if (billingMultiplier) advancedSummaryParts.push(`×${billingMultiplier}`);
  if (enabledCompatCount > 0) {
    advancedSummaryParts.push(
      t("providerForm.summaryCompatCount", { count: enabledCompatCount }),
    );
  }
  const advancedSummary = advancedSummaryParts.slice(0, 3).join(" · ");

  const stackSummaryParts: string[] = [];
  if (billingMultiplier) stackSummaryParts.push(`×${billingMultiplier}`);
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
  const providerPreferencesBlock =
    settingsConfigText && onSettingsConfigTextChange ? (
      <div className="space-y-2 border-t border-border pt-3">
        <div className="text-caption font-medium text-fg-2">
          {t("claudeSettings.providerTitle", {
            defaultValue: "供应商行为设置",
          })}
        </div>
        <p className="text-xs leading-relaxed text-fg-2">
          {t("claudeSettings.providerHint", {
            defaultValue:
              "保存到这张供应商卡。供应商启用时覆盖用户级默认，项目配置仍按 Claude Code 优先级生效。",
          })}
        </p>
        <ClaudeSettingsControls
          scope="provider"
          value={(() => {
            try {
              return JSON.parse(settingsConfigText) as Record<string, unknown>;
            } catch {
              return {};
            }
          })()}
          onChange={(next) =>
            onSettingsConfigTextChange(JSON.stringify(next, null, 2))
          }
        />
      </div>
    ) : null;

  const modelFetch = useClaudeModelFetch(fields);
  const { fetchedModels, modelFetchLoading, handleModelFetchClick } =
    modelFetch;
  const copilotRoutingNotice = isCopilotPreset && (
    <p className="text-xs leading-relaxed text-fg-2">
      {t("copilot.automaticFormatHint")}
    </p>
  );

  const oauthSections = <ClaudeOAuthFields {...fields} />;
  const apiKeySection = <ClaudeApiKeyField {...fields} />;
  const templateSection = <ClaudeTemplateFields {...fields} />;
  const endpointSection = <ClaudeEndpointField {...fields} />;
  const speedTestModal = <ClaudeSpeedTest {...fields} />;
  const authFieldSelect = <ClaudeAuthField {...fields} />;
  const billingSection =
    category !== "official" && !isCopilotPreset && onBillingMultiplierChange ? (
      <ClaudeBillingField {...fields} />
    ) : null;
  const showAuthField =
    shouldShowApiKey && !usesOAuth && !isCodexOauthPreset && !isXaiOauthPreset;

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
            {showAuthField && authFieldSelect}
            {templateSection}
            {billingSection}
            {compatTogglesBlock}
            {providerPreferencesBlock}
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
        {apiKeySection}
        {showAuthField && authFieldSelect}
        {templateSection}
        {endpointSection}
        {billingSection}
        {compatTogglesBlock}
        {providerPreferencesBlock}
        {shouldShowModelSelector && !moveModelOverridesToRawConfig && (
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
    const hasStackAdvancedContent = Boolean(
      billingSection || compatTogglesBlock || providerPreferencesBlock,
    );

    return (
      <>
        <FormSectionCard>
          {oauthSections}
          {copilotRoutingNotice}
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

        {!isCopilotPreset && hasStackAdvancedContent && (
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
                    {t("providerForm.advancedOptionsToggle")}
                  </span>
                  {!stackAdvancedExpanded && stackSummary && (
                    <span className="max-w-[60%] truncate font-normal text-caption text-fg-3">
                      {stackSummary}
                    </span>
                  )}
                </Button>
              </CollapsibleTrigger>
              <HelpTip title={advancedOptionsHelpTitle}>
                {advancedOptionsHint}
              </HelpTip>
            </div>
            <CollapsibleContent className="space-y-4 pt-2">
              {billingSection}
              {compatTogglesBlock}
              {providerPreferencesBlock}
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
            <HelpTip title={advancedOptionsHelpTitle}>
              {advancedOptionsHint}
            </HelpTip>
          </div>
          <CollapsibleContent className="space-y-4 pt-2">
            {variant !== "models" &&
              !isCodexOauthPreset &&
              !isXaiOauthPreset &&
              (shouldShowApiKey || isCopilotPreset) &&
              authFieldSelect}

            {(variant === "models" || !moveModelOverridesToRawConfig) && (
              <ClaudeRoleModels fields={fields} modelFetch={modelFetch} />
            )}

            {variant !== "models" && billingSection && (
              <div className="space-y-4 border-t border-border pt-4">
                {billingSection}
              </div>
            )}
            {variant !== "models" && compatTogglesBlock}
            {variant !== "models" && providerPreferencesBlock}
          </CollapsibleContent>
        </Collapsible>
      )}
    </>
  );
}
