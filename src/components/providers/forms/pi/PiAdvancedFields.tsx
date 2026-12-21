import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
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
import { OMP_DISCOVERY_TYPES, OMP_DISCOVERY_OFF } from "./piFormData";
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
  | "providerCompat"
  | "handleProviderCompatChange"
>) {
  const { t } = useTranslation();
  return (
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
          className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
        >
          {advancedExpanded ? (
            <ChevronDown className="h-4 w-4" />
          ) : (
            <ChevronRight className="h-4 w-4" />
          )}
          {t("providerForm.advancedOptionsToggle")}
        </Button>
      </CollapsibleTrigger>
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
            <p className="text-xs text-muted-foreground">
              {t("omp.form.discoveryHint")}
            </p>
          </Field>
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
