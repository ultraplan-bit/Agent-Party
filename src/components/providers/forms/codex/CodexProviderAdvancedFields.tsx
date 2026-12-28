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
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import {
  readCodexProviderConfigFields,
  setCodexProviderConfigField,
  type CodexProviderConfigField,
} from "@/utils/codexConfigUtils";
import { getCodexCustomProviderSectionName } from "@/utils/codex/providerRouting";

const DEFAULT_VALUE = "__codex_default__";

interface CodexProviderAdvancedFieldsProps {
  configText: string;
  onConfigChange: (value: string) => void;
}

function stringMap(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  return value as Record<string, unknown>;
}

export function CodexProviderAdvancedFields({
  configText,
  onConfigChange,
}: CodexProviderAdvancedFieldsProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const title = t("codexConfig.providerOptionsTitle", {
    defaultValue: "Provider request options",
  });
  const hint = t("codexConfig.providerOptionsHint", {
    defaultValue:
      "These fields are stored in the selected model_providers entry and follow this provider card. Empty values are omitted.",
  });
  const fieldHint = (field: CodexProviderConfigField) => {
    switch (field) {
      case "name":
        return t("codexConfig.providerFieldNameHint");
      case "wire_api":
        return t("codexConfig.providerFieldWireApiHint");
      case "env_key":
        return t("codexConfig.providerFieldEnvKeyHint");
      case "requires_openai_auth":
        return t("codexConfig.providerFieldRequiresAuthHint");
      case "supports_websockets":
        return t("codexConfig.providerFieldWebsocketsHint");
      case "supports_standalone_web_search":
        return t("codexConfig.providerFieldStandaloneSearchHint");
      case "request_max_retries":
        return t("codexConfig.providerFieldRequestRetriesHint");
      case "stream_max_retries":
        return t("codexConfig.providerFieldStreamRetriesHint");
      case "stream_idle_timeout_ms":
        return t("codexConfig.providerFieldStreamTimeoutHint");
      case "env_http_headers":
      case "http_headers":
      case "query_params":
        return "";
    }
  };
  const renderFieldLabel = (field: CodexProviderConfigField, id?: string) => (
    <div className="flex items-center gap-1">
      <Label htmlFor={id}>{field}</Label>
      <HelpTip title={field}>{fieldHint(field)}</HelpTip>
    </div>
  );
  const providerSection = getCodexCustomProviderSectionName(configText);
  const fields = useMemo(
    () => readCodexProviderConfigFields(configText),
    [configText],
  );

  if (!providerSection) return null;

  const configuredCount = Object.values(fields).filter((value) =>
    typeof value === "object"
      ? value !== null && Object.keys(value).length > 0
      : value !== "" && value !== undefined,
  ).length;

  const update = (field: CodexProviderConfigField, value: unknown) => {
    onConfigChange(
      setCodexProviderConfigField(
        configText,
        field,
        value as Parameters<typeof setCodexProviderConfigField>[2],
      ),
    );
  };

  const renderOptionalSelect = (
    field: CodexProviderConfigField,
    value: string | undefined,
    options: Array<{ value: string; label: string }>,
  ) => {
    const selectedValue = value ?? DEFAULT_VALUE;
    const unsupportedValue =
      value && !options.some((option) => option.value === value);
    return (
      <Select
        value={unsupportedValue ? "__unsupported__" : selectedValue}
        onValueChange={(next) =>
          update(field, next === DEFAULT_VALUE ? undefined : next)
        }
      >
        <SelectTrigger aria-label={field} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={DEFAULT_VALUE}>
            {t("common.notSet", { defaultValue: "Use Codex default" })}
          </SelectItem>
          {unsupportedValue && (
            <SelectItem value="__unsupported__" disabled>
              {t("codexConfig.providerUnsupportedValue", {
                value,
                defaultValue: `Unsupported current value: ${value}`,
              })}
            </SelectItem>
          )}
          {options.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    );
  };

  const renderBoolean = (field: CodexProviderConfigField) => {
    const value = fields[field];
    const selected = typeof value === "boolean" ? String(value) : DEFAULT_VALUE;
    return (
      <Select
        value={selected}
        onValueChange={(next) =>
          update(field, next === DEFAULT_VALUE ? undefined : next === "true")
        }
      >
        <SelectTrigger aria-label={field} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={DEFAULT_VALUE}>
            {t("common.notSet", { defaultValue: "Use Codex default" })}
          </SelectItem>
          <SelectItem value="true">true</SelectItem>
          <SelectItem value="false">false</SelectItem>
        </SelectContent>
      </Select>
    );
  };

  const renderNumber = (field: CodexProviderConfigField) => {
    const value = fields[field];
    return (
      <Input
        id={`codex-provider-${field}`}
        aria-label={field}
        type="number"
        min={0}
        step={1}
        inputMode="numeric"
        value={typeof value === "number" ? String(value) : ""}
        onChange={(event) => {
          const raw = event.target.value;
          if (!raw) {
            update(field, undefined);
            return;
          }
          const parsed = Number(raw);
          if (Number.isSafeInteger(parsed) && parsed >= 0)
            update(field, parsed);
        }}
      />
    );
  };

  const renderStringMap = (
    field: "env_http_headers" | "http_headers" | "query_params",
  ) => (
    <StructuredOptionsEditor
      id={`codex-provider-${field}`}
      title={field}
      hint={t("codexConfig.providerMapHint", {
        defaultValue: "String-to-string values saved on this provider entry.",
      })}
      addLabel={t("codexConfig.providerMapAdd", { defaultValue: "Add entry" })}
      emptyLabel={t("codexConfig.providerMapEmpty", {
        defaultValue: "No entries",
      })}
      keyLabel={t("codexConfig.providerMapKey", { defaultValue: "Name" })}
      valueLabel={t("codexConfig.providerMapValue", { defaultValue: "Value" })}
      keyPlaceholder={
        field === "query_params" ? "api-version" : "Authorization"
      }
      valuePlaceholder={
        field === "env_http_headers" ? "OPENAI_API_KEY" : "value"
      }
      removeLabel={t("common.delete", { defaultValue: "Remove" })}
      options={stringMap(fields[field])}
      onOptionsChange={(next) => {
        const stringValues = Object.fromEntries(
          Object.entries(next).map(([key, value]) => [
            key,
            typeof value === "string" ? value : JSON.stringify(value),
          ]),
        );
        update(field, stringValues);
      }}
    />
  );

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
            {!open && configuredCount > 0 && (
              <span className="font-normal text-caption text-fg-3">
                {t("codexConfig.providerOptionsCount", {
                  count: configuredCount,
                  defaultValue: `${configuredCount} set`,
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
            {renderFieldLabel("name", "codex-provider-native-name")}
            <Input
              id="codex-provider-native-name"
              value={fields.name ?? ""}
              onChange={(event) =>
                update("name", event.target.value || undefined)
              }
            />
          </div>
          <div className="space-y-2">
            {renderFieldLabel("wire_api")}
            {renderOptionalSelect("wire_api", fields.wire_api, [
              { value: "responses", label: "responses" },
            ])}
          </div>
          <div className="space-y-2">
            {renderFieldLabel("env_key", "codex-provider-env-key")}
            <Input
              id="codex-provider-env-key"
              value={fields.env_key ?? ""}
              onChange={(event) =>
                update("env_key", event.target.value || undefined)
              }
              placeholder="OPENAI_API_KEY"
            />
          </div>
          {(
            [
              "requires_openai_auth",
              "supports_websockets",
              "supports_standalone_web_search",
            ] as const
          ).map((field) => (
            <div key={field} className="space-y-2">
              {renderFieldLabel(field)}
              {renderBoolean(field)}
            </div>
          ))}
          {(
            [
              "request_max_retries",
              "stream_max_retries",
              "stream_idle_timeout_ms",
            ] as const
          ).map((field) => (
            <div key={field} className="space-y-2">
              {renderFieldLabel(field, `codex-provider-${field}`)}
              {renderNumber(field)}
            </div>
          ))}
        </div>

        {renderStringMap("env_http_headers")}
        {renderStringMap("http_headers")}
        {renderStringMap("query_params")}
      </CollapsibleContent>
    </Collapsible>
  );
}
