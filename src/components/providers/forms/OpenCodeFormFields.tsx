import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ApiKeySection } from "./shared";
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
  return (
    <>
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

      <RequestHeadersEditor
        headers={headers}
        onHeadersChange={onHeadersChange}
      />

      <OpenCodeExtraOptions fields={fields} editor={editor} />
      <OpenCodeModelList fields={fields} editor={editor} />
    </>
  );
}
