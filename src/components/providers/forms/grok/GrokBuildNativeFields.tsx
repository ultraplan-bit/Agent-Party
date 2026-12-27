import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { StructuredOptionsEditor } from "../StructuredOptionsEditor";
import {
  GROK_BUILD_DEFAULT_API_BACKEND,
  parseGrokBuildConfig,
  updateGrokBuildConfig,
  type GrokBuildApiBackend,
  type GrokBuildConfigValues,
  type GrokBuildEnvKey,
} from "@/utils/grokBuildConfig";
import { GrokReasoningEffortsEditor } from "./GrokReasoningEffortsEditor";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";

interface GrokBuildNativeFieldsProps {
  configText: string;
  onConfigChange: (configText: string) => void;
  onApiBackendChange?: (apiBackend: GrokBuildApiBackend) => void;
}

function stringMap(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function normalizedStringMap(
  value: Record<string, unknown>,
): Record<string, string> {
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => [
      key,
      typeof item === "string" ? item : JSON.stringify(item),
    ]),
  );
}

export function GrokBuildNativeFields({
  configText,
  onConfigChange,
  onApiBackendChange,
}: GrokBuildNativeFieldsProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const title = t("grokBuild.nativeOptions", {
    defaultValue: "Grok Build model options",
  });
  const hint = t("grokBuild.nativeOptionsHint", {
    defaultValue:
      "These settings are written to the selected [model.<profile>] table. Empty optional fields are omitted.",
  });
  const fields = useMemo(() => parseGrokBuildConfig(configText), [configText]);

  const update = (values: Partial<GrokBuildConfigValues>) => {
    onConfigChange(
      updateGrokBuildConfig(configText, {
        ...fields,
        ...values,
      }),
    );
  };

  const updateNumber = (
    field:
      | "maxCompletionTokens"
      | "maxRetries"
      | "inferenceIdleTimeoutSecs"
      | "temperature"
      | "topP",
    raw: string,
  ) => {
    if (!raw) {
      update({ [field]: undefined });
      return;
    }
    const value = Number(raw);
    if (Number.isFinite(value) && value >= 0) update({ [field]: value });
  };

  const renderStringMap = (field: "extraHeaders" | "envHttpHeaders") => {
    const options =
      field === "extraHeaders" ? fields.extraHeaders : fields.envHttpHeaders;
    return (
      <StructuredOptionsEditor
        id={`grok-build-${field}`}
        title={t(`grokBuild.${field}`, {
          defaultValue:
            field === "extraHeaders"
              ? "Request headers"
              : "Headers from environment",
        })}
        hint={t("grokBuild.headersHint", {
          defaultValue:
            field === "envHttpHeaders"
              ? "Map each request header to the environment variable that supplies its value."
              : "Static string headers sent with requests for this model.",
        })}
        addLabel={t("grokBuild.addHeader", { defaultValue: "Add header" })}
        emptyLabel={t("grokBuild.noHeaders", {
          defaultValue: "No headers configured",
        })}
        keyLabel={t("grokBuild.headerName", { defaultValue: "Header" })}
        valueLabel={t("grokBuild.headerValue", { defaultValue: "Value" })}
        keyPlaceholder="X-Request-Tag"
        valuePlaceholder={field === "envHttpHeaders" ? "TENANT_TOKEN" : "value"}
        removeLabel={t("common.delete", { defaultValue: "Remove" })}
        options={stringMap(options)}
        onOptionsChange={(next) =>
          update({
            [field]:
              Object.keys(next).length === 0
                ? undefined
                : normalizedStringMap(next),
          })
        }
      />
    );
  };

  const fieldCount = [
    fields.apiBackend !== GROK_BUILD_DEFAULT_API_BACKEND,
    Boolean(fields.envKey),
    Boolean(fields.extraHeaders && Object.keys(fields.extraHeaders).length),
    Boolean(fields.envHttpHeaders && Object.keys(fields.envHttpHeaders).length),
    fields.maxCompletionTokens !== undefined,
    Boolean(fields.reasoningEfforts?.length),
    fields.maxRetries !== undefined,
    fields.inferenceIdleTimeoutSecs !== undefined,
    fields.temperature !== undefined,
    fields.topP !== undefined,
  ].filter(Boolean).length;

  return (
    <Collapsible
      open={open}
      onOpenChange={setOpen}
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
              {open ? (
                <ChevronDown className="h-4 w-4" />
              ) : (
                <ChevronRight className="h-4 w-4" />
              )}
              {title}
            </span>
            {!open && fieldCount > 0 && (
              <span className="font-normal text-caption text-fg-3">
                {t("grokBuild.nativeOptionsCount", {
                  count: fieldCount,
                  defaultValue: `${fieldCount} set`,
                })}
              </span>
            )}
          </Button>
        </CollapsibleTrigger>
        <HelpTip title={title}>{hint}</HelpTip>
      </div>
      <CollapsibleContent className="space-y-3 pt-3">
        <div className="grid gap-3 sm:grid-cols-2">
          <div className="space-y-2">
            <Label htmlFor="grok-build-api-backend">api_backend</Label>
            <Select
              value={fields.apiBackend}
              onValueChange={(value) => {
                const apiBackend = value as GrokBuildApiBackend;
                update({ apiBackend });
                onApiBackendChange?.(apiBackend);
              }}
            >
              <SelectTrigger id="grok-build-api-backend">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="chat_completions">
                  chat_completions
                </SelectItem>
                <SelectItem value="responses">responses</SelectItem>
                <SelectItem value="messages">messages</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-2">
            <Label htmlFor="grok-build-env-key">env_key</Label>
            <Input
              id="grok-build-env-key"
              value={
                Array.isArray(fields.envKey)
                  ? fields.envKey.join(", ")
                  : (fields.envKey ?? "")
              }
              onChange={(event) => {
                const keys = event.target.value
                  .split(",")
                  .map((key) => key.trim())
                  .filter(Boolean);
                const envKey: GrokBuildEnvKey | undefined =
                  keys.length === 0
                    ? undefined
                    : keys.length === 1
                      ? keys[0]
                      : keys;
                update({ envKey });
              }}
              placeholder="OPENAI_API_KEY"
            />
            <p className="text-xs text-fg-2">
              {t("grokBuild.envKeyHint", {
                defaultValue:
                  "Use one environment variable, or separate fallback names with commas.",
              })}
            </p>
          </div>

          <NumberField
            id="grok-build-max-completion-tokens"
            label="max_completion_tokens"
            value={fields.maxCompletionTokens}
            min={1}
            step={1}
            onChange={(raw) => updateNumber("maxCompletionTokens", raw)}
          />
          <NumberField
            id="grok-build-max-retries"
            label="max_retries"
            value={fields.maxRetries}
            min={0}
            step={1}
            onChange={(raw) => updateNumber("maxRetries", raw)}
          />
          <NumberField
            id="grok-build-inference-idle-timeout"
            label="inference_idle_timeout_secs"
            value={fields.inferenceIdleTimeoutSecs}
            min={0}
            step="any"
            onChange={(raw) => updateNumber("inferenceIdleTimeoutSecs", raw)}
          />
          <NumberField
            id="grok-build-temperature"
            label="temperature"
            value={fields.temperature}
            min={0}
            step="any"
            onChange={(raw) => updateNumber("temperature", raw)}
          />
          <NumberField
            id="grok-build-top-p"
            label="top_p"
            value={fields.topP}
            min={0}
            step="any"
            onChange={(raw) => updateNumber("topP", raw)}
          />
        </div>

        {renderStringMap("extraHeaders")}
        {renderStringMap("envHttpHeaders")}
        <GrokReasoningEffortsEditor
          options={fields.reasoningEfforts ?? []}
          onChange={(reasoningEfforts) => update({ reasoningEfforts })}
        />
      </CollapsibleContent>
    </Collapsible>
  );
}

function NumberField({
  id,
  label,
  value,
  min,
  step,
  onChange,
}: {
  id: string;
  label: string;
  value: number | undefined;
  min: number;
  step: number | "any";
  onChange: (raw: string) => void;
}) {
  return (
    <div className="space-y-2">
      <Label htmlFor={id}>{label}</Label>
      <Input
        id={id}
        type="number"
        min={min}
        step={step}
        inputMode={step === 1 ? "numeric" : "decimal"}
        value={value === undefined ? "" : String(value)}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  );
}
