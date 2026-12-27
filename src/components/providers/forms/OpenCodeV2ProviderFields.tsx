import { useEffect, useMemo, useRef, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Label } from "@/components/ui/label";
import { HelpTip } from "@/components/ui/help-tip";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import type { OpenCodeV2ModelConfig, OpenCodeV2ProviderConfig } from "@/types";
import {
  isJsonObject,
  locateOpenCodeV2Declaration,
  nativeOpenCodeV2Problem,
  parseJsonObject,
} from "./helpers/opencodeV2Config";

function ModelAliasField({
  id,
  onRename,
}: {
  id: string;
  onRename: (next: string) => boolean;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState(id);
  useEffect(() => setValue(id), [id]);
  return (
    <div className="space-y-1.5">
      <Label htmlFor={`opencode-v2-alias-${id}`}>
        {t("opencode.nativeModelAlias")}
      </Label>
      <ImeSafeInput
        id={`opencode-v2-alias-${id}`}
        value={value}
        onValueChange={setValue}
        onBlur={() => {
          const next = value.trim();
          if (next && next !== id && !onRename(next)) setValue(id);
        }}
      />
    </div>
  );
}

function JsonValueField({
  id,
  label,
  value,
  accept,
  onChange,
  onValidityChange,
}: {
  id: string;
  label: string;
  value?: unknown;
  accept: (value: unknown) => boolean;
  onChange: (value: unknown | undefined) => void;
  onValidityChange: (invalid: boolean) => void;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState(() =>
    value === undefined ? "" : JSON.stringify(value, null, 2),
  );
  const [invalid, setInvalid] = useState(false);
  const onValidityChangeRef = useRef(onValidityChange);
  onValidityChangeRef.current = onValidityChange;

  useEffect(() => {
    setText(value === undefined ? "" : JSON.stringify(value, null, 2));
    setInvalid(false);
    onValidityChangeRef.current(false);
  }, [value]);

  const change = (nextText: string) => {
    setText(nextText);
    if (!nextText.trim()) {
      setInvalid(false);
      onValidityChange(false);
      onChange(undefined);
      return;
    }
    try {
      const parsed: unknown = JSON.parse(nextText);
      const valid = accept(parsed);
      setInvalid(!valid);
      onValidityChange(!valid);
      if (valid) onChange(parsed);
    } catch {
      setInvalid(true);
      onValidityChange(true);
    }
  };

  return (
    <div className="space-y-1.5">
      <Label htmlFor={id}>{label}</Label>
      <Textarea
        id={id}
        value={text}
        rows={4}
        aria-invalid={invalid || undefined}
        onChange={(event) => change(event.target.value)}
        className="font-mono text-xs"
        placeholder="{}"
      />
      {invalid && (
        <p role="alert" className="text-xs text-destructive">
          {t("opencode.nativeFieldInvalid")}
        </p>
      )}
    </div>
  );
}

export function OpenCodeV2ProviderFields({
  providerId,
  configText,
  onConfigChange,
  onValidityChange,
}: {
  providerId: string;
  configText: string;
  onConfigChange: (text: string) => void;
  onValidityChange: (valid: boolean) => void;
}) {
  const { t } = useTranslation();
  const root = useMemo(() => parseJsonObject(configText), [configText]);
  const location = root
    ? locateOpenCodeV2Declaration(root, providerId)
    : undefined;
  const declaration = location?.declaration;
  const problem = declaration ? nativeOpenCodeV2Problem(declaration) : "";
  const [invalidFields, setInvalidFields] = useState<Set<string>>(
    () => new Set(),
  );
  const valid = problem === undefined && invalidFields.size === 0;

  useEffect(() => {
    onValidityChange(valid);
  }, [onValidityChange, valid]);

  const setJsonFieldValidity = (key: string, invalid: boolean) =>
    setInvalidFields((current) => {
      if (current.has(key) === invalid) return current;
      const next = new Set(current);
      if (invalid) next.add(key);
      else next.delete(key);
      return next;
    });

  const updateDeclaration = (next: OpenCodeV2ProviderConfig) => {
    if (!root || !location) return;
    onConfigChange(JSON.stringify(location.update(next), null, 2));
  };
  const updateProviderField = (key: string, value: unknown) => {
    if (!declaration) return;
    const next = { ...declaration };
    if (value === undefined || value === "") delete next[key];
    else next[key] = value;
    updateDeclaration(next);
  };

  if (!root || !location || !declaration) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {t("opencode.nativeJsonInvalid")}
      </p>
    );
  }

  const models = isJsonObject(declaration.models)
    ? (declaration.models as Record<string, OpenCodeV2ModelConfig>)
    : {};
  const updateModel = (id: string, patch: Record<string, unknown>) => {
    const current = models[id] ?? {};
    const next = { ...models };
    const model = { ...current } as Record<string, unknown>;
    for (const [key, value] of Object.entries(patch)) {
      if (value === undefined || value === "") delete model[key];
      else model[key] = value;
    }
    next[id] = model as OpenCodeV2ModelConfig;
    updateDeclaration({ ...declaration, models: next });
  };

  const addModel = () => {
    let index = Object.keys(models).length + 1;
    let id = `model-${index}`;
    while (Object.prototype.hasOwnProperty.call(models, id))
      id = `model-${++index}`;
    updateModel(id, { name: id });
  };

  const removeModel = (id: string) => {
    const next = { ...models };
    delete next[id];
    updateDeclaration({ ...declaration, models: next });
    for (const suffix of [
      "capabilities",
      "cost",
      "compatibility",
      "variants",
      "settings",
      "body",
      "headers",
    ])
      setJsonFieldValidity(`${id}.${suffix}`, false);
  };

  const renameModel = (previousId: string, nextId: string) => {
    if (Object.prototype.hasOwnProperty.call(models, nextId)) return false;
    const next: Record<string, OpenCodeV2ModelConfig> = {};
    for (const [id, model] of Object.entries(models))
      next[id === previousId ? nextId : id] = model;
    updateDeclaration({ ...declaration, models: next });
    return true;
  };

  const updateLimit = (
    id: string,
    field: "context" | "input" | "output",
    value: string,
  ) => {
    const limit = { ...(models[id]?.limit ?? {}) };
    if (value.trim() === "") delete limit[field];
    else limit[field] = Number(value);
    updateModel(id, { limit: Object.keys(limit).length ? limit : undefined });
  };

  return (
    <section className="space-y-5 rounded-panel border border-border bg-surface p-4 sm:p-5">
      <div>
        <div className="flex items-center gap-1.5">
          <h3 className="text-strong font-medium text-fg-1">
            {t("opencode.nativeProviderTitle")}
          </h3>
          <HelpTip title={t("opencode.nativeProviderTitle")}>
            {t("opencode.nativeProviderHint")}
          </HelpTip>
        </div>
        <p className="mt-1 text-xs text-fg-2">
          {t("opencode.nativeProviderHint")}
        </p>
      </div>

      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor="opencode-v2-provider-name">
            {t("opencode.nativeDisplayName")}
          </Label>
          <Input
            id="opencode-v2-provider-name"
            value={declaration.name ?? ""}
            onChange={(event) =>
              updateProviderField("name", event.target.value)
            }
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="opencode-v2-package">
            {t("opencode.nativePackage")}
          </Label>
          <Input
            id="opencode-v2-package"
            value={declaration.package ?? ""}
            onChange={(event) =>
              updateProviderField("package", event.target.value)
            }
            placeholder="@opencode/ai/providers/openai-compatible"
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="opencode-v2-canonical">
            {t("opencode.nativeCanonical")}
          </Label>
          <Input
            id="opencode-v2-canonical"
            value={declaration.canonical ?? ""}
            onChange={(event) =>
              updateProviderField("canonical", event.target.value)
            }
          />
        </div>
        <div className="space-y-2 sm:col-span-2">
          <Label htmlFor="opencode-v2-env">{t("opencode.nativeEnv")}</Label>
          <Textarea
            id="opencode-v2-env"
            value={
              Array.isArray(declaration.env) ? declaration.env.join("\n") : ""
            }
            rows={2}
            placeholder="OPENAI_API_KEY"
            onChange={(event) => {
              const env = event.target.value
                .split(/\r?\n/)
                .map((name) => name.trim())
                .filter(Boolean);
              updateProviderField("env", env.length ? env : undefined);
            }}
          />
        </div>
        {(["settings", "body", "compatibility"] as const).map((field) => (
          <JsonValueField
            key={field}
            id={`opencode-v2-${field}`}
            label={t(
              `opencode.native${field[0].toUpperCase()}${field.slice(1)}`,
            )}
            value={declaration[field]}
            accept={(value) =>
              nativeOpenCodeV2Problem({ [field]: value }) === undefined
            }
            onChange={(value) => updateProviderField(field, value)}
            onValidityChange={(invalid) =>
              setJsonFieldValidity(`provider.${field}`, invalid)
            }
          />
        ))}
        <JsonValueField
          id="opencode-v2-headers"
          label={t("opencode.nativeHeaders")}
          value={declaration.headers}
          accept={(value) =>
            isJsonObject(value) &&
            Object.values(value).every((entry) => typeof entry === "string")
          }
          onChange={(value) => updateProviderField("headers", value)}
          onValidityChange={(invalid) =>
            setJsonFieldValidity("provider.headers", invalid)
          }
        />
      </div>

      {problem !== undefined && (
        <p role="alert" className="text-xs text-destructive">
          {t("opencode.nativeFieldInvalidPath", { path: problem || "<root>" })}
        </p>
      )}

      <div className="flex items-center justify-between gap-3 border-t border-border pt-4">
        <div>
          <div className="flex items-center gap-1.5">
            <h4 className="text-strong font-medium text-fg-1">
              {t("opencode.nativeModelsTitle")}
            </h4>
            <HelpTip title={t("opencode.nativeModelsTitle")}>
              {t("opencode.nativeModelsHint")}
            </HelpTip>
          </div>
          <p className="mt-1 text-xs text-fg-2">
            {t("opencode.nativeModelsHint")}
          </p>
        </div>
        <Button type="button" variant="outline" size="sm" onClick={addModel}>
          <Plus className="me-1 h-3.5 w-3.5" />
          {t("opencode.addModel")}
        </Button>
      </div>
      {Object.entries(models).map(([id, model]) => (
        <div
          key={id}
          className="space-y-4 rounded-control border border-border p-3"
        >
          <div className="flex items-center gap-2">
            <div className="min-w-0 flex-1">
              <ModelAliasField
                id={id}
                onRename={(next) => renameModel(id, next)}
              />
            </div>
            <div className="flex items-center gap-2">
              <Label htmlFor={`opencode-v2-disabled-${id}`}>
                {t("opencode.nativeDisabled")}
              </Label>
              <Switch
                id={`opencode-v2-disabled-${id}`}
                checked={model.disabled === true}
                onCheckedChange={(disabled) => updateModel(id, { disabled })}
              />
            </div>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              aria-label={t("common.delete")}
              onClick={() => removeModel(id)}
            >
              <Trash2 className="h-4 w-4" />
            </Button>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            {(["modelID", "name", "family", "package"] as const).map(
              (field) => (
                <div key={field} className="space-y-1.5">
                  <Label htmlFor={`opencode-v2-${field}-${id}`}>
                    {t(
                      `opencode.native${field[0].toUpperCase()}${field.slice(1)}`,
                    )}
                  </Label>
                  <Input
                    id={`opencode-v2-${field}-${id}`}
                    value={model[field] ?? ""}
                    onChange={(event) =>
                      updateModel(id, { [field]: event.target.value })
                    }
                  />
                </div>
              ),
            )}
            {(["context", "input", "output"] as const).map((field) => (
              <div key={field} className="space-y-1.5">
                <Label htmlFor={`opencode-v2-limit-${field}-${id}`}>
                  {t(
                    `opencode.nativeLimit${field[0].toUpperCase()}${field.slice(1)}`,
                  )}
                </Label>
                <Input
                  id={`opencode-v2-limit-${field}-${id}`}
                  type="number"
                  step="1"
                  value={model.limit?.[field] ?? ""}
                  onChange={(event) =>
                    updateLimit(id, field, event.target.value)
                  }
                />
              </div>
            ))}
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            {(
              [
                "capabilities",
                "cost",
                "compatibility",
                "variants",
                "settings",
                "headers",
                "body",
              ] as const
            ).map((field) => (
              <JsonValueField
                key={field}
                id={`opencode-v2-model-${field}-${id}`}
                label={t(
                  `opencode.nativeModel${field[0].toUpperCase()}${field.slice(1)}`,
                )}
                value={model[field]}
                accept={(value) => {
                  const declaration = {
                    models: { validate: { [field]: value } },
                  };
                  return nativeOpenCodeV2Problem(declaration) === undefined;
                }}
                onChange={(value) => updateModel(id, { [field]: value })}
                onValidityChange={(invalid) =>
                  setJsonFieldValidity(`${id}.${field}`, invalid)
                }
              />
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}
