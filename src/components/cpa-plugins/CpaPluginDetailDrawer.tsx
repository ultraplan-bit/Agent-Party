import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Code2,
  Loader2,
  Play,
  Settings2,
  SlidersHorizontal,
  Terminal,
} from "lucide-react";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { Badge } from "@/components/ui/badge";
import { PageTabs } from "@/components/ui/page-tabs";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type {
  CpaHttpMethod,
  CpaPluginConfigField,
  CpaPluginEntry,
} from "@/lib/api/cpaManagement";
import {
  useCpaPluginConfig,
  useInvokeCpaPluginRoute,
  useSaveCpaPluginConfig,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export type CpaPluginDrawerTab = "config" | "routes";

interface CpaPluginDetailDrawerProps {
  plugin: CpaPluginEntry | null;
  initialTab: CpaPluginDrawerTab;
  onClose: () => void;
}

function getFieldDefinitions(
  plugin: CpaPluginEntry | null,
): CpaPluginConfigField[] {
  if (!plugin) return [];
  const raw =
    plugin.config_fields && plugin.config_fields.length > 0
      ? plugin.config_fields
      : (plugin.metadata?.config_fields ?? []);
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

export function CpaPluginDetailDrawer({
  plugin,
  initialTab,
  onClose,
}: CpaPluginDetailDrawerProps) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<CpaPluginDrawerTab>(initialTab);

  // Config tab state
  const configQuery = useCpaPluginConfig(plugin?.id ?? null, Boolean(plugin));
  const saveConfig = useSaveCpaPluginConfig();
  const fields = useMemo(() => getFieldDefinitions(plugin), [plugin]);
  const [rawMode, setRawMode] = useState(false);
  const [formState, setFormState] = useState<Record<string, unknown>>({});
  const [rawJson, setRawJson] = useState("{}");

  // Routes debugger tab state
  const invokeRoute = useInvokeCpaPluginRoute();
  const routes = plugin?.management_routes ?? [];
  const canInvokeRoutes =
    routes.length > 0 && plugin?.runtime_generation != null;
  const [selectedMethod, setSelectedMethod] = useState<CpaHttpMethod>("GET");
  const [subpath, setSubpath] = useState("");
  const [bodyText, setBodyText] = useState("");
  const [responseText, setResponseText] = useState<string | null>(null);

  useEffect(() => {
    if (!plugin) return;
    setTab(
      initialTab === "routes" && plugin.runtime_generation != null
        ? "routes"
        : "config",
    );
    setResponseText(null);
    setSubpath("");
    setBodyText("");
    setSelectedMethod("GET");
  }, [plugin?.id, initialTab]);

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

  const handleInvoke = async () => {
    if (!plugin || !subpath.trim()) return;
    let parsedBody: unknown = undefined;
    if (
      bodyText.trim() &&
      selectedMethod !== "GET" &&
      selectedMethod !== "HEAD"
    ) {
      try {
        parsedBody = JSON.parse(bodyText);
      } catch {
        toast.error(t("cpaPlugins.config.invalidJsonObject"));
        return;
      }
    }
    try {
      const resp = await invokeRoute.mutateAsync({
        plugin,
        method: selectedMethod,
        subpath: subpath.trim(),
        body: parsedBody,
      });
      setResponseText(
        `HTTP ${resp.status}\n${JSON.stringify(resp.body, null, 2)}`,
      );
    } catch (err) {
      setResponseText(extractErrorMessage(err) || t("common.error"));
    }
  };

  const displayName = plugin?.metadata?.name || plugin?.id || "";

  return (
    <Sheet
      open={Boolean(plugin)}
      onOpenChange={(open) => {
        if (!open && !saveConfig.isPending) onClose();
      }}
    >
      <SheetContent width={580} closeLabel={t("common.close")}>
        <SheetHeader>
          <div className="flex flex-wrap items-center gap-2">
            <SheetTitle className="truncate">{displayName}</SheetTitle>
            {plugin?.metadata?.version && (
              <Badge variant="outline" className="font-mono text-[10px]">
                v{plugin.metadata.version}
              </Badge>
            )}
          </div>
          <SheetDescription className="truncate font-mono text-[11px]">
            {plugin?.id || ""}
          </SheetDescription>
        </SheetHeader>

        {canInvokeRoutes && (
          <div className="mt-3 border-b border-border px-5">
            <PageTabs
              aria-label={displayName}
              value={tab}
              onValueChange={(v) => setTab(v as CpaPluginDrawerTab)}
              items={[
                {
                  value: "config",
                  label: (
                    <span className="inline-flex items-center gap-1.5">
                      <Settings2 className="h-3.5 w-3.5" />
                      {t("cpaPlugins.configure")}
                    </span>
                  ),
                },
                {
                  value: "routes",
                  label: (
                    <span className="inline-flex items-center gap-1.5">
                      <Terminal className="h-3.5 w-3.5" />
                      {t("cpaPlugins.routes.button", { count: routes.length })}
                    </span>
                  ),
                },
              ]}
            />
          </div>
        )}

        <SheetBody className="space-y-4">
          {tab === "config" && (
            <>
              <div className="flex items-center justify-between gap-2">
                <p className="m-0 text-caption text-fg-2">
                  {t("cpaPlugins.config.description", { id: plugin?.id || "" })}
                </p>
                {fields.length > 0 && (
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
                )}
              </div>

              {configQuery.isPending ? (
                <div className="flex items-center justify-center py-8 text-caption text-fg-2">
                  <Loader2 className="me-2 h-4 w-4 animate-spin" />
                  {t("common.loading")}
                </div>
              ) : rawMode ? (
                <Textarea
                  value={rawJson}
                  onChange={(e) => setRawJson(e.target.value)}
                  rows={16}
                  spellCheck={false}
                  className="font-mono text-xs"
                />
              ) : (
                <div className="space-y-3">
                  {fields.map((field) => {
                    const value = formState[field.name];
                    const updateField = (next: unknown) =>
                      setFormState((prev) => ({
                        ...prev,
                        [field.name]: next,
                      }));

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
            </>
          )}

          {tab === "routes" && (
            <div className="space-y-3">
              <p className="m-0 text-caption text-fg-2">
                {t("cpaPlugins.routes.description")}
              </p>

              {routes.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {routes.map((r, idx) => (
                    <button
                      key={`${r.method}-${r.path}-${idx}`}
                      type="button"
                      onClick={() => {
                        const m = r.method.toUpperCase() as CpaHttpMethod;
                        setSelectedMethod(m);
                        setSubpath(
                          r.path
                            .replace(/^\/v0\/management\/?/, "")
                            .replace(/^\/+/, ""),
                        );
                      }}
                      className="inline-flex items-center gap-1 rounded-control border border-border bg-subtle px-2 py-1 font-mono text-[11px] text-fg-1 hover:border-border-strong"
                    >
                      <span className="font-semibold text-action-text">
                        {r.method}
                      </span>
                      <span>{r.path}</span>
                    </button>
                  ))}
                </div>
              )}

              <div className="flex items-center gap-2">
                <Select
                  value={selectedMethod}
                  onValueChange={(value) =>
                    setSelectedMethod(value as CpaHttpMethod)
                  }
                >
                  <SelectTrigger
                    size="sm"
                    aria-label="HTTP Method"
                    className="w-[104px] shrink-0 font-mono"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {(
                      ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"] as const
                    ).map((m) => (
                      <SelectItem key={m} value={m} className="font-mono">
                        {m}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Input
                  value={subpath}
                  onChange={(e) => setSubpath(e.target.value)}
                  placeholder="subpath"
                  className="h-8 flex-1 font-mono text-xs"
                />
                <Button
                  variant="solid"
                  size="compact"
                  disabled={!subpath.trim() || invokeRoute.isPending}
                  onClick={() => void handleInvoke()}
                >
                  {invokeRoute.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Play className="h-3.5 w-3.5" />
                  )}
                  {t("cpaPlugins.routes.invoke")}
                </Button>
              </div>

              {selectedMethod !== "GET" && selectedMethod !== "HEAD" && (
                <Textarea
                  value={bodyText}
                  onChange={(e) => setBodyText(e.target.value)}
                  placeholder='{"key": "value"}'
                  rows={5}
                  spellCheck={false}
                  className="font-mono text-xs"
                />
              )}

              {responseText && (
                <pre className="min-h-[160px] max-h-[50vh] overflow-auto rounded-panel border border-border bg-subtle p-3 font-mono text-[11px] whitespace-pre-wrap break-all text-fg-1">
                  {responseText}
                </pre>
              )}
            </div>
          )}
        </SheetBody>

        {tab === "config" && (
          <SheetFooter>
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
          </SheetFooter>
        )}
      </SheetContent>
    </Sheet>
  );
}
