import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { RequestHeadersEditor } from "../RequestHeadersEditor";
import { StructuredOptionsEditor } from "../StructuredOptionsEditor";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import { OMP_DISCOVERY_TYPES, OMP_DISCOVERY_OFF, asObject } from "./piFormData";
import type { PiProviderDraft } from "./usePiProviderDraft";
import { PiField as Field } from "./PiField";
export function PiAdvancedFields({
  advancedExpanded,
  setAdvancedExpanded,
  providerHeaders,
  handleProviderHeadersChange,
  isOmp,
  ompDiscoveryType,
  handleOmpDiscoveryChange,
  providerPassthrough,
  handleAdvancedMapChange,
  providerCompat,
  handleProviderCompatChange,
}: Pick<
  PiProviderDraft,
  | "advancedExpanded"
  | "setAdvancedExpanded"
  | "providerHeaders"
  | "handleProviderHeadersChange"
  | "isOmp"
  | "ompDiscoveryType"
  | "handleOmpDiscoveryChange"
  | "providerPassthrough"
  | "handleAdvancedMapChange"
  | "providerCompat"
  | "handleProviderCompatChange"
>) {
  const { t } = useTranslation();
  const advancedOptionsHelpTitle = t(
    "providerForm.advancedOptionsHelpTitle",
  );
  const advancedOptionsHint = t("providerForm.advancedOptionsHint");
  return (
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
            className="h-8 min-w-0 flex-1 justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
          >
            {advancedExpanded ? (
              <ChevronDown className="h-4 w-4" />
            ) : (
              <ChevronRight className="h-4 w-4" />
            )}
            {t("providerForm.advancedOptionsToggle")}
          </Button>
        </CollapsibleTrigger>
        <HelpTip title={advancedOptionsHelpTitle}>
          {advancedOptionsHint}
        </HelpTip>
      </div>
      <CollapsibleContent className="space-y-6 pt-3">
        <RequestHeadersEditor
          headers={providerHeaders}
          onHeadersChange={handleProviderHeadersChange}
        />

        {isOmp && (
          <Field
            label={t("omp.form.discoveryType")}
            htmlFor="omp-discovery-type"
          >
            <Select
              value={ompDiscoveryType || OMP_DISCOVERY_OFF}
              onValueChange={handleOmpDiscoveryChange}
            >
              <SelectTrigger id="omp-discovery-type" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OMP_DISCOVERY_OFF}>
                  {t("omp.form.discoveryOff")}
                </SelectItem>
                {OMP_DISCOVERY_TYPES.map(({ value, labelKey }) => (
                  <SelectItem key={value} value={value}>
                    {t(`omp.form.discoveryTypes.${labelKey}`)}
                  </SelectItem>
                ))}
                {ompDiscoveryType &&
                  !OMP_DISCOVERY_TYPES.some(
                    ({ value }) => value === ompDiscoveryType,
                  ) && (
                    <SelectItem value={ompDiscoveryType}>
                      {ompDiscoveryType}
                    </SelectItem>
                  )}
              </SelectContent>
            </Select>
            <p className="text-caption text-fg-2">
              {t("omp.form.discoveryHint")}
            </p>
          </Field>
        )}

        {isOmp && (
          <>
            <StructuredOptionsEditor
              id="omp-request-metadata"
              title={t("omp.form.requestMetadata")}
              hint={t("omp.form.requestMetadataHint")}
              addLabel={t("omp.form.addMetadata")}
              emptyLabel={t("omp.form.noMetadata")}
              keyLabel={t("omp.form.metadataKey")}
              valueLabel={t("omp.form.metadataValue")}
              keyPlaceholder="team"
              valuePlaceholder="platform"
              removeLabel={t("omp.form.removeMetadata")}
              options={asObject(providerPassthrough.requestMetadata)}
              onOptionsChange={(value) =>
                handleAdvancedMapChange("requestMetadata", value)
              }
            />
            <StructuredOptionsEditor
              id="omp-remote-compaction"
              title={t("omp.form.remoteCompaction")}
              hint={t("omp.form.remoteCompactionHint")}
              addLabel={t("omp.form.addCompactionOption")}
              emptyLabel={t("omp.form.noCompactionOptions")}
              keyLabel={t("omp.form.compactionOption")}
              valueLabel={t("omp.form.compactionValue")}
              keyPlaceholder="enabled"
              valuePlaceholder="true"
              removeLabel={t("omp.form.removeCompactionOption")}
              options={asObject(providerPassthrough.remoteCompaction)}
              onOptionsChange={(value) =>
                handleAdvancedMapChange("remoteCompaction", value)
              }
            />
          </>
        )}

        {!isOmp && (
          <>
            <StructuredOptionsEditor
              id="pi-model-overrides"
              title={t("pi.form.modelOverrides")}
              hint={t("pi.form.modelOverridesHint")}
              addLabel={t("pi.form.addModelOverride")}
              emptyLabel={t("pi.form.noModelOverrides")}
              keyLabel={t("pi.form.modelOverrideId")}
              valueLabel={t("pi.form.modelOverrideValue")}
              keyPlaceholder="model-id"
              valuePlaceholder='{"reasoning":true}'
              removeLabel={t("pi.form.removeModelOverride")}
              options={asObject(providerPassthrough.modelOverrides)}
              onOptionsChange={(value) =>
                handleAdvancedMapChange("modelOverrides", value)
              }
            />
            <StructuredOptionsEditor
              id="pi-image-model-overrides"
              title={t("pi.form.imageModelOverrides")}
              hint={t("pi.form.auxiliaryModelOverridesHint")}
              addLabel={t("pi.form.addModelOverride")}
              emptyLabel={t("pi.form.noModelOverrides")}
              keyLabel={t("pi.form.modelOverrideId")}
              valueLabel={t("pi.form.modelOverrideValue")}
              keyPlaceholder="image-model-id"
              valuePlaceholder='{"output":["image"]}'
              removeLabel={t("pi.form.removeModelOverride")}
              options={asObject(providerPassthrough.imageModelOverrides)}
              onOptionsChange={(value) =>
                handleAdvancedMapChange("imageModelOverrides", value)
              }
            />
            <StructuredOptionsEditor
              id="pi-classifier-model-overrides"
              title={t("pi.form.classifierModelOverrides")}
              hint={t("pi.form.auxiliaryModelOverridesHint")}
              addLabel={t("pi.form.addModelOverride")}
              emptyLabel={t("pi.form.noModelOverrides")}
              keyLabel={t("pi.form.modelOverrideId")}
              valueLabel={t("pi.form.modelOverrideValue")}
              keyPlaceholder="classifier-model-id"
              valuePlaceholder='{"contextWindow":32768}'
              removeLabel={t("pi.form.removeModelOverride")}
              options={asObject(providerPassthrough.classifierModelOverrides)}
              onOptionsChange={(value) =>
                handleAdvancedMapChange("classifierModelOverrides", value)
              }
            />
          </>
        )}

        <StructuredOptionsEditor
          id="pi-provider-compat"
          title={t("pi.form.compatibility")}
          hint={t("pi.form.compatibilityHint")}
          addLabel={t("pi.form.addCompatibilityOption")}
          emptyLabel={t("pi.form.noCompatibilityOptions")}
          keyLabel={t("pi.form.optionKey")}
          valueLabel={t("pi.form.optionValue")}
          keyPlaceholder="supportsDeveloperRole"
          valuePlaceholder="false"
          removeLabel={t("pi.form.removeCompatibilityOption")}
          options={providerCompat}
          onOptionsChange={handleProviderCompatChange}
        />
      </CollapsibleContent>
    </Collapsible>
  );
}
