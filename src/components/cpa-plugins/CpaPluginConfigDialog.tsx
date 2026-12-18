import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Code2, Loader2, SlidersHorizontal } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type {
  CpaPluginConfigField,
  CpaPluginEntry,
} from "@/lib/api/cpaManagement";
import {
  useCpaPluginConfig,
  useSaveCpaPluginConfig,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaPluginConfigDialogProps {
  plugin: CpaPluginEntry | null;
  onClose: () => void;
}

function getFieldDefinitions(plugin: CpaPluginEntry | null): CpaPluginConfigField[] {
  if (!plugin) return [];
  const raw =
    plugin.config_fields && plugin.config_fields.length > 0
      ? plugin.config_fields
      : plugin.metadata?.config_fields ?? [];
  return raw.filter((f) => Boolean(f.name?.trim()));
}

function isBooleanField(field: CpaPluginConfigField): boolean {
  const t = (field.type ?? "").toLowerCase();
  return t === "bool" || t === "boolean" || typeof field.default === "boolean";
}

function isNumberField(field: CpaPluginConfigField): boolean {
  const t = (field.type ?? "").toLowerCase();
  return (
    t === "int" ||
    t === "integer" ||
    t === "number" ||
    t === "float" ||
    t === "float64" ||
    typeof field.default === "number"
  );
}

export function CpaPluginConfigDialog({
  plugin,
  onClose,
}: CpaPluginConfigDialogProps) {
  const { t } = useTranslation();
  const configQuery = useCpaPluginConfig(plugin?.id ?? null, Boolean(plugin));
  const saveConfig = useSaveCpaPluginConfig();

  const fields = useMemo(() => getFieldDefinitions(plugin), [plugin]);
  const [rawMode, setRawMode] = useState(false);
  const [formState, setFormState] = useState<Record<string, unknown>>({});
  const [rawJson, setRawJson] = useState("{}");

  useEffect(() => {
    if (!plugin) return;
    const loaded = configQuery.data ?? {};
    const merged: Record<string, unknown> = { ...loaded };
    for (const field of fields) {
      if (!(field.name in merged) && field.default !== undefined) {
        merged[field.name] = field.default;
      }
    }
    if (!("enabled" in merged)) {
      merged.enabled = plugin.enabled;
    }
    setFormState(merged);
    setRawJson(JSON.stringify(merged, null, 2));
    setRawMode(fields.length === 0);
  }, [plugin, configQuery.data, fields]);

  const handleSwitchMode = (toRaw: boolean) => {
    if (toRaw) {
      setRawJson(JSON.stringify(formState, null, 2));
      setRawMode(true);
    } else {
      try {
        const parsed = JSON.parse(rawJson);
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          toast.error(t("cpaPlugins.config.invalidJsonObject"));
          return;
        }
        setFormState(parsed as Record<string, unknown>);
        setRawMode(false);
      } catch {
        toast.error(t("cpaPlugins.config.invalidJsonObject"));
      }
    }
  };

  const handleSave = async () => {
    if (!plugin) return;
    let payload: Record<string, unknown>;
    if (rawMode) {
      try {
        const parsed = JSON.parse(rawJson);
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          toast.error(t("cpaPlugins.config.invalidJsonObject"));
          return;
        }
        payload = parsed as Record<string, unknown>;
      } catch {
        toast.error(t("cpaPlugins.config.invalidJsonObject"));
        return;
      }
    } else {
      payload = { ...formState };
    }

    try {
      await saveConfig.mutateAsync({ pluginId: plugin.id, config: payload });
      toast.success(t("cpaPlugins.config.saved"));
      onClose();
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaPlugins.config.saveFailed"),
      );
    }
  };

  return (
    <Dialog
      open={Boolean(plugin)}
      onOpenChange={(open) => {
        if (!open && !saveConfig.isPending) onClose();
      }}
    >
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {t("cpaPlugins.config.title", {
              name: plugin?.metadata?.name || plugin?.id || "",
            })}
          </DialogTitle>
          <DialogDescription>
            {t("cpaPlugins.config.description", { id: plugin?.id || "" })}
          </DialogDescription>
        </DialogHeader>

        <div className="max-h-[60vh] space-y-4 overflow-y-auto px-6 py-2">
          {fields.length > 0 && (
            <div className="flex justify-end">
              <Button
                variant="ghost"
                size="compact"
                type="button"
                onClick={() => handleSwitchMode(!rawMode)}
              >
                {rawMode ? (
                  <>
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    {t("cpaPlugins.config.formMode")}
                  </>
                ) : (
                  <>
                    <Code2 className="h-3.5 w-3.5" />
                    {t("cpaPlugins.config.jsonMode")}
                  </>
                )}
              </Button>
            </div>
          )}

          {configQuery.isPending ? (
            <div className="flex items-center justify-center py-8 text-caption text-fg-2">
              <Loader2 className="me-2 h-4 w-4 animate-spin" />
              {t("common.loading")}
            </div>
          ) : rawMode ? (
            <div className="space-y-1.5">
              <Textarea
                value={rawJson}
                onChange={(e) => setRawJson(e.target.value)}
                rows={12}
                className="font-mono text-xs"
              />
            </div>
          ) : (
            <div className="space-y-3">
              {fields.map((field) => {
                const value = formState[field.name];
                const updateField = (next: unknown) =>
                  setFormState((prev) => ({ ...prev, [field.name]: next }));

                if (isBooleanField(field)) {
                  return (
                    <div
                      key={field.name}
                      className="flex items-center justify-between gap-3 rounded-control border border-border bg-subtle/40 px-3 py-2.5"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="font-mono text-xs font-medium text-fg-1">
                          {field.name}
                        </div>
                        {field.description && (
                          <div className="text-[11px] text-fg-3">
                            {field.description}
                          </div>
                        )}
                      </div>
                      <Switch
                        checked={Boolean(value)}
                        onCheckedChange={(checked) => updateField(checked)}
                      />
                    </div>
                  );
                }

                if (field.enum_values && field.enum_values.length > 0) {
                  return (
                    <div key={field.name} className="space-y-1">
                      <label className="font-mono text-xs font-medium text-fg-2">
                        {field.name}
                      </label>
                      <Select
                        value={String(value ?? field.default ?? "")}
                        onValueChange={(next) => updateField(next)}
                      >
                        <SelectTrigger className="h-8 text-xs">
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          {field.enum_values.map((opt) => (
                            <SelectItem key={opt} value={opt}>
                              {opt}
                            </SelectItem>
                          ))}
                        </SelectContent>
                      </Select>
                      {field.description && (
                        <p className="m-0 text-[11px] text-fg-3">
                          {field.description}
                        </p>
                      )}
                    </div>
                  );
                }

                if (isNumberField(field)) {
                  return (
                    <div key={field.name} className="space-y-1">
                      <label className="font-mono text-xs font-medium text-fg-2">
                        {field.name}
                      </label>
                      <Input
                        type="number"
                        value={value == null ? "" : String(value)}
                        onChange={(e) => {
                          const raw = e.target.value;
                          updateField(raw === "" ? undefined : Number(raw));
                        }}
                        className="h-8 font-mono text-xs"
                      />
                      {field.description && (
                        <p className="m-0 text-[11px] text-fg-3">
                          {field.description}
                        </p>
                      )}
                    </div>
                  );
                }

                return (
                  <div key={field.name} className="space-y-1">
                    <label className="font-mono text-xs font-medium text-fg-2">
                      {field.name}
                    </label>
                    <Input
                      value={
                        value == null
                          ? ""
                          : typeof value === "string"
                            ? value
                            : JSON.stringify(value)
                      }
                      onChange={(e) => updateField(e.target.value)}
                      className="h-8 font-mono text-xs"
                    />
                    {field.description && (
                      <p className="m-0 text-[11px] text-fg-3">
                        {field.description}
                      </p>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <DialogFooter>
          <Button
            variant="neutral"
            size="regular"
            disabled={saveConfig.isPending}
            onClick={onClose}
          >
            {t("common.cancel")}
          </Button>
          <Button
            variant="solid"
            size="regular"
            disabled={saveConfig.isPending || configQuery.isPending}
            onClick={() => void handleSave()}
          >
            {saveConfig.isPending && (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            )}
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
