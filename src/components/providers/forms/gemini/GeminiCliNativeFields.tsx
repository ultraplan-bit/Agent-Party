import { Plus, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { FormSectionCard } from "../shared";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const AUTH_TYPES = [
  "oauth-personal",
  "gemini-api-key",
  "vertex-ai",
  "cloud-shell",
  "compute-default-credentials",
  "gateway",
] as const;
type AuthType = (typeof AUTH_TYPES)[number];

type ObjectValue = Record<string, unknown>;
const UNSET = "__gemini_cli_default__";

function asObject(value: unknown): ObjectValue | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as ObjectValue)
    : undefined;
}

function parseConfig(value: string): ObjectValue | undefined {
  try {
    return asObject(JSON.parse(value.trim() || "{}"));
  } catch {
    return undefined;
  }
}

export function validateGeminiCliNativeConfig(
  configText: string,
): string | undefined {
  if (!configText.trim()) return undefined;
  const config = parseConfig(configText);
  if (!config) return "settings.json must be a JSON object";
  const auth = asObject(asObject(config.security)?.auth);
  const selectedType = auth?.selectedType;
  if (
    selectedType !== undefined &&
    (typeof selectedType !== "string" ||
      !AUTH_TYPES.includes(selectedType as AuthType))
  ) {
    return "security.auth.selectedType must use a Gemini CLI auth type";
  }
  const modelConfigs = config.modelConfigs;
  if (modelConfigs === undefined) return undefined;
  const modelConfigRecord = asObject(modelConfigs);
  if (!modelConfigRecord) return "modelConfigs must be an object";
  const customAliases = modelConfigRecord.customAliases;
  if (customAliases === undefined) return undefined;
  const aliasRecord = asObject(customAliases);
  if (!aliasRecord) return "modelConfigs.customAliases must be an object";
  for (const [aliasId, value] of Object.entries(aliasRecord)) {
    const alias = asObject(value);
    if (!alias)
      return `modelConfigs.customAliases.${aliasId} must be an object`;
    if (alias.extends !== undefined && typeof alias.extends !== "string") {
      return `modelConfigs.customAliases.${aliasId}.extends must be a string`;
    }
    const aliasModelConfig = alias.modelConfig;
    if (aliasModelConfig !== undefined) {
      const modelConfigValue = asObject(aliasModelConfig);
      if (!modelConfigValue) {
        return `modelConfigs.customAliases.${aliasId}.modelConfig must be an object`;
      }
      if (
        modelConfigValue.model !== undefined &&
        typeof modelConfigValue.model !== "string"
      ) {
        return `modelConfigs.customAliases.${aliasId}.modelConfig.model must be a string`;
      }
    }
  }
  return undefined;
}

function selectedAuthType(config: ObjectValue | undefined): string | undefined {
  return asObject(asObject(config?.security)?.auth)?.selectedType as
    | string
    | undefined;
}

function setSelectedAuthType(
  configText: string,
  selectedType: string | undefined,
): string | undefined {
  const config = parseConfig(configText);
  if (!config) return undefined;
  const security = { ...(asObject(config.security) ?? {}) };
  const auth = { ...(asObject(security.auth) ?? {}) };
  if (selectedType) auth.selectedType = selectedType;
  else delete auth.selectedType;
  if (Object.keys(auth).length > 0) security.auth = auth;
  else delete security.auth;
  if (Object.keys(security).length > 0) config.security = security;
  else delete config.security;
  return JSON.stringify(config, null, 2);
}

function readEnvValue(envText: string, key: string): string {
  let value = "";
  for (const line of envText.split(/\r?\n/)) {
    const trimmed = line.trim().replace(/^export\s+/, "");
    const equal = trimmed.indexOf("=");
    if (equal <= 0 || trimmed.slice(0, equal).trim() !== key) continue;
    const raw = trimmed.slice(equal + 1).trim();
    if (
      raw.length >= 2 &&
      ((raw.startsWith('"') && raw.endsWith('"')) ||
        (raw.startsWith("'") && raw.endsWith("'")))
    ) {
      value = raw.slice(1, -1);
    } else {
      value = raw.split("#", 1)[0].trimEnd();
    }
  }
  return value;
}

function formatEnvValue(value: string): string {
  return /[\s#'"\\]/.test(value) ? JSON.stringify(value) : value;
}

function setEnvValue(envText: string, key: string, value: string): string {
  const lines = envText ? envText.split(/\r?\n/) : [];
  const result: string[] = [];
  let written = false;
  for (const line of lines) {
    const trimmed = line.trim().replace(/^export\s+/, "");
    const equal = trimmed.indexOf("=");
    if (equal <= 0 || trimmed.slice(0, equal).trim() !== key) {
      result.push(line);
      continue;
    }
    if (written || !value) continue;
    result.push(`${key}=${formatEnvValue(value)}`);
    written = true;
  }
  if (value && !written) result.push(`${key}=${formatEnvValue(value)}`);
  while (result.length > 0 && result[result.length - 1] === "") result.pop();
  return result.join("\n");
}

interface AliasRow {
  id: string;
  extends?: string;
  model?: string;
}

function getAliasRows(config: ObjectValue | undefined): AliasRow[] {
  const aliases = asObject(asObject(config?.modelConfigs)?.customAliases);
  if (!aliases) return [];
  return Object.entries(aliases).flatMap(([id, value]) => {
    const alias = asObject(value);
    if (!alias) return [];
    const modelConfig = asObject(alias.modelConfig);
    return [
      {
        id,
        ...(typeof alias.extends === "string"
          ? { extends: alias.extends }
          : {}),
        ...(typeof modelConfig?.model === "string"
          ? { model: modelConfig.model }
          : {}),
      },
    ];
  });
}

function updateAlias(
  configText: string,
  aliasId: string,
  update: (alias: ObjectValue) => ObjectValue,
  nextId?: string,
): string | undefined {
  const config = parseConfig(configText);
  if (!config) return undefined;
  const modelConfigs = { ...(asObject(config.modelConfigs) ?? {}) };
  const aliases = { ...(asObject(modelConfigs.customAliases) ?? {}) };
  const oldAlias = asObject(aliases[aliasId]) ?? {};
  const nextAlias = update({ ...oldAlias });
  if (nextId && nextId !== aliasId) delete aliases[aliasId];
  aliases[nextId ?? aliasId] = nextAlias;
  modelConfigs.customAliases = aliases;
  config.modelConfigs = modelConfigs;
  return JSON.stringify(config, null, 2);
}

export interface GeminiCliNativeFieldsProps {
  envValue: string;
  onEnvChange: (value: string) => void;
  configValue: string;
  onConfigChange: (value: string) => void;
  authSelectionFixed?: boolean;
}

/** Structured fields owned by Gemini CLI. AGY does not mount this component. */
export function GeminiCliNativeFields({
  envValue,
  onEnvChange,
  configValue,
  onConfigChange,
  authSelectionFixed = false,
}: GeminiCliNativeFieldsProps) {
  const { t } = useTranslation();
  const config = useMemo(() => parseConfig(configValue), [configValue]);
  const authType = selectedAuthType(config);
  const aliases = useMemo(() => getAliasRows(config), [config]);
  const configValidationError = validateGeminiCliNativeConfig(configValue);
  const title = t("geminiConfig.nativeOptionsTitle", {
    defaultValue: "Gemini CLI settings",
  });
  const hint = t("geminiConfig.nativeOptionsHint", {
    defaultValue:
      "Global Gemini CLI settings for authentication, Vertex AI, ADC and model aliases. These values do not write to project-level settings files.",
  });
  const aliasesTitle = "modelConfigs.customAliases";
  const aliasesHint = t("geminiConfig.modelAliasesHint", {
    defaultValue:
      "Optional named model configurations from modelConfigs.customAliases. Other model settings remain available in the advanced JSON editor.",
  });
  const nativeEnvHints = {
    GOOGLE_CLOUD_PROJECT: t("geminiConfig.nativeFieldHints.cloudProject"),
    GOOGLE_CLOUD_PROJECT_ID: t("geminiConfig.nativeFieldHints.cloudProjectId"),
    GOOGLE_CLOUD_LOCATION: t("geminiConfig.nativeFieldHints.cloudLocation"),
    GOOGLE_GENAI_USE_VERTEXAI: t("geminiConfig.nativeFieldHints.useVertexAi"),
    GOOGLE_APPLICATION_CREDENTIALS: t(
      "geminiConfig.nativeFieldHints.applicationCredentials",
    ),
    GOOGLE_API_KEY: t("geminiConfig.nativeFieldHints.apiKey"),
  };
  const updateEnv = (key: string, value: string) =>
    onEnvChange(setEnvValue(envValue, key, value));
  const updateAuth = (value: string) => {
    const next = setSelectedAuthType(
      configValue,
      value === UNSET ? undefined : value,
    );
    if (next !== undefined) onConfigChange(next);
  };

  const addAlias = () => {
    let suffix = aliases.length + 1;
    let id = `custom-model-${suffix}`;
    while (aliases.some((alias) => alias.id === id)) {
      suffix += 1;
      id = `custom-model-${suffix}`;
    }
    const next = updateAlias(configValue, id, (alias) => ({
      ...alias,
      modelConfig: asObject(alias.modelConfig) ?? {},
    }));
    if (next !== undefined) onConfigChange(next);
  };

  const removeAlias = (id: string) => {
    const parsed = parseConfig(configValue);
    if (!parsed) return;
    const modelConfigs = { ...(asObject(parsed.modelConfigs) ?? {}) };
    const current = { ...(asObject(modelConfigs.customAliases) ?? {}) };
    delete current[id];
    if (Object.keys(current).length > 0) modelConfigs.customAliases = current;
    else delete modelConfigs.customAliases;
    if (Object.keys(modelConfigs).length > 0)
      parsed.modelConfigs = modelConfigs;
    else delete parsed.modelConfigs;
    onConfigChange(JSON.stringify(parsed, null, 2));
  };

  const updateAliasField = (
    id: string,
    field: "extends" | "model",
    value: string,
  ) => {
    const next = updateAlias(configValue, id, (alias) => {
      if (field === "extends") {
        if (value) alias.extends = value;
        else delete alias.extends;
      } else {
        const modelConfig = { ...(asObject(alias.modelConfig) ?? {}) };
        if (value) modelConfig.model = value;
        else delete modelConfig.model;
        alias.modelConfig = modelConfig;
      }
      return alias;
    });
    if (next !== undefined) onConfigChange(next);
  };

  const renameAlias = (id: string, nextId: string) => {
    const normalized = nextId.trim();
    if (
      !normalized ||
      (normalized !== id && aliases.some((alias) => alias.id === normalized))
    ) {
      return;
    }
    const next = updateAlias(configValue, id, (alias) => alias, normalized);
    if (next !== undefined) onConfigChange(next);
  };

  return (
    <FormSectionCard
      title={
        <>
          <span>{title}</span>
          <HelpTip title={title}>{hint}</HelpTip>
        </>
      }
      description={hint}
    >
      {configValidationError && (
        <p role="alert" className="text-xs text-destructive">
          {configValidationError}
        </p>
      )}

      <div className="space-y-2">
        <div className="flex items-center gap-1">
          <Label htmlFor="gemini-cli-auth-type">
            security.auth.selectedType
          </Label>
          <HelpTip title="security.auth.selectedType">
            {t("geminiConfig.nativeFieldHints.authType")}
          </HelpTip>
        </div>
        {authSelectionFixed ? (
          <p className="text-sm text-fg-2">oauth-personal</p>
        ) : (
          <Select
            value={authType ?? UNSET}
            onValueChange={updateAuth}
            disabled={!config}
          >
            <SelectTrigger id="gemini-cli-auth-type">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={UNSET}>
                {t("common.notSet", { defaultValue: "Use CLI default" })}
              </SelectItem>
              {authType && !AUTH_TYPES.includes(authType as AuthType) && (
                <SelectItem value={authType} disabled>
                  {authType} (current value)
                </SelectItem>
              )}
              {AUTH_TYPES.map((type) => (
                <SelectItem key={type} value={type}>
                  {type}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        {(
          [
            "GOOGLE_CLOUD_PROJECT",
            "GOOGLE_CLOUD_PROJECT_ID",
            "GOOGLE_CLOUD_LOCATION",
            "GOOGLE_GENAI_USE_VERTEXAI",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_API_KEY",
          ] as const
        ).map((key) => (
          <div key={key} className="space-y-2">
            <div className="flex items-center gap-1">
              <Label htmlFor={`gemini-native-${key}`}>{key}</Label>
              <HelpTip title={key}>{nativeEnvHints[key]}</HelpTip>
            </div>
            <Input
              id={`gemini-native-${key}`}
              value={readEnvValue(envValue, key)}
              onChange={(event) => updateEnv(key, event.target.value)}
              placeholder={
                key === "GOOGLE_APPLICATION_CREDENTIALS"
                  ? "/path/to/service-account.json"
                  : ""
              }
            />
          </div>
        ))}
      </div>

      <div className="space-y-3 rounded-control border border-border/70 bg-subtle/40 p-3">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0 space-y-1">
            <div className="flex items-center gap-1.5">
              <Label>{aliasesTitle}</Label>
              <HelpTip title={aliasesTitle}>{aliasesHint}</HelpTip>
            </div>
            <p className="text-caption text-fg-2">{aliasesHint}</p>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={addAlias}
            disabled={!config}
          >
            <Plus className="mr-1 h-3.5 w-3.5" />
            {t("common.add", { defaultValue: "Add" })}
          </Button>
        </div>
        {aliases.length === 0 ? (
          <p className="text-sm text-fg-2">
            {t("geminiConfig.noModelAliases", {
              defaultValue: "No custom model aliases configured.",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            {aliases.map((alias, index) => (
              <div
                key={`${alias.id}-${index}`}
                className="grid gap-2 rounded-control border border-border/70 bg-surface p-2 sm:grid-cols-3"
              >
                <AliasIdInput
                  id={alias.id}
                  onCommit={(next) => renameAlias(alias.id, next)}
                />
                <div className="space-y-1">
                  <div className="flex items-center gap-1">
                    <Label htmlFor={`gemini-alias-extends-${index}`}>
                      extends
                    </Label>
                    <HelpTip title="extends">
                      {t("geminiConfig.nativeFieldHints.aliasExtends")}
                    </HelpTip>
                  </div>
                  <Input
                    id={`gemini-alias-extends-${index}`}
                    value={alias.extends ?? ""}
                    onChange={(event) =>
                      updateAliasField(alias.id, "extends", event.target.value)
                    }
                    placeholder="chat-base"
                  />
                </div>
                <div className="flex items-end gap-2">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex items-center gap-1">
                      <Label htmlFor={`gemini-alias-model-${index}`}>
                        modelConfig.model
                      </Label>
                      <HelpTip title="modelConfig.model">
                        {t("geminiConfig.nativeFieldHints.aliasModel")}
                      </HelpTip>
                    </div>
                    <Input
                      id={`gemini-alias-model-${index}`}
                      value={alias.model ?? ""}
                      onChange={(event) =>
                        updateAliasField(alias.id, "model", event.target.value)
                      }
                    />
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    aria-label={t("common.delete", { defaultValue: "Remove" })}
                    onClick={() => removeAlias(alias.id)}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </FormSectionCard>
  );
}

function AliasIdInput({
  id,
  onCommit,
}: {
  id: string;
  onCommit: (next: string) => void;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState(id);
  useEffect(() => setValue(id), [id]);
  return (
    <div className="space-y-1">
      <div className="flex items-center gap-1">
        <Label htmlFor={`gemini-alias-id-${id}`}>alias</Label>
        <HelpTip title="alias">
          {t("geminiConfig.nativeFieldHints.aliasId")}
        </HelpTip>
      </div>
      <Input
        id={`gemini-alias-id-${id}`}
        value={value}
        onChange={(event) => setValue(event.target.value)}
        onBlur={() => {
          onCommit(value);
          setValue(id);
        }}
      />
    </div>
  );
}
