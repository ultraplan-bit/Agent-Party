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
import { FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ApiKeySection, FormSectionCard } from "./shared";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import { opencodeNpmPackages } from "@/config/opencodeProviderPresets";
import { RequestHeadersEditor } from "./RequestHeadersEditor";
import { opencodePresetModelSources } from "@/config/presetModelMetadata";
import type { OpenCodeFormFieldsProps } from "./opencode/openCodeFieldTypes";
import { useOpenCodeModels } from "./opencode/useOpenCodeModels";
import { OpenCodeExtraOptions } from "./opencode/OpenCodeExtraOptions";
import { OpenCodeModelList } from "./opencode/OpenCodeModelList";
export function OpenCodeFormFields({
  allowBuiltinDefaults = false,
  modelDialect = "opencode",
  presetModelSources = opencodePresetModelSources,
  apiFormats = opencodeNpmPackages,
  npm,
  onNpmChange,
  apiKey,
  onApiKeyChange,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  baseUrl,
  onBaseUrlChange,
  headers,
  onHeadersChange,
  models,
  onModelsChange,
  extraOptions,
  onExtraOptionsChange,
}: OpenCodeFormFieldsProps) {
  const { t } = useTranslation();
  const fields = {
    allowBuiltinDefaults,
    modelDialect,
    presetModelSources,
    apiFormats,
    npm,
    onNpmChange,
    apiKey,
    onApiKeyChange,
    category,
    shouldShowApiKeyLink,
    websiteUrl,
    isPartner,
    partnerPromotionKey,
    baseUrl,
    onBaseUrlChange,
    headers,
    onHeadersChange,
    models,
    onModelsChange,
    extraOptions,
    onExtraOptionsChange,
  };
  const editor = useOpenCodeModels(fields);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const headerCount = Object.keys(headers ?? {}).length;
  const extraCount = Object.keys(extraOptions ?? {}).length;
  const advancedSummary = [
    headerCount > 0
      ? t("providerForm.summaryHeadersCount", { count: headerCount })
      : "",
    extraCount > 0
      ? t("providerForm.summaryExtraOptionsCount", { count: extraCount })
      : "",
  ]
    .filter(Boolean)
    .join(" · ");
  const advancedOptionsHelpTitle = t(
    "providerForm.advancedOptionsHelpTitle",
  );
  const advancedOptionsHint = t("providerForm.advancedOptionsHint");

  return (
    <>
      <FormSectionCard>
        {/* NPM Package Selector */}
        <div className="space-y-2">
          <FormLabel htmlFor="opencode-npm">
            {t("opencode.npmPackage", {
              defaultValue: "接口格式",
            })}
          </FormLabel>
          <Select value={npm} onValueChange={onNpmChange}>
            <SelectTrigger id="opencode-npm">
              <SelectValue
                placeholder={
                  allowBuiltinDefaults
                    ? t("opencode.builtinDefaults")
                    : t("opencode.selectPackage", {
                        defaultValue: "Select a package",
                      })
                }
              />
            </SelectTrigger>
            <SelectContent>
              {apiFormats.map((pkg) => (
                <SelectItem key={pkg.value} value={pkg.value}>
                  {pkg.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {/* API Key */}
        <ApiKeySection
          value={apiKey}
          onChange={onApiKeyChange}
          category={category}
          shouldShowLink={shouldShowApiKeyLink}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
        />

        {/* Base URL */}
        <div className="space-y-2">
          <FormLabel htmlFor="opencode-baseurl">
            {t("opencode.baseUrl", { defaultValue: "Base URL" })}
          </FormLabel>
          <ImeSafeInput
            id="opencode-baseurl"
            value={baseUrl}
            onValueChange={onBaseUrlChange}
            placeholder="https://api.example.com/v1"
          />
        </div>
      </FormSectionCard>

      <OpenCodeModelList fields={fields} editor={editor} />

      <Collapsible
        open={advancedOpen}
        onOpenChange={setAdvancedOpen}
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
                {advancedOpen ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronRight className="h-4 w-4" />
                )}
                {t("providerForm.advancedOptionsToggle")}
              </span>
              {!advancedOpen && advancedSummary && (
                <span className="font-normal text-caption text-fg-3">
                  {advancedSummary}
                </span>
              )}
            </Button>
          </CollapsibleTrigger>
          <HelpTip title={advancedOptionsHelpTitle}>
            {advancedOptionsHint}
          </HelpTip>
        </div>
        <CollapsibleContent className="space-y-4 pt-3">
          <RequestHeadersEditor
            headers={headers}
            onHeadersChange={onHeadersChange}
          />
          <OpenCodeExtraOptions fields={fields} editor={editor} />
        </CollapsibleContent>
      </Collapsible>
    </>
  );
}
