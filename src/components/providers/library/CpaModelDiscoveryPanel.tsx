import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  Loader2,
  RefreshCw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import {
  buildChannelModelsEndpoint,
  discoverCpaChannelModels,
  findMissingConfiguredModels,
  normalizeChannelModelName,
  type DiscoveredChannelModel,
  type ModelDiscoveryCompleteness,
} from "@/lib/cpa/channelDiscovery";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import type { CpaApiKeyBucket } from "@/lib/api/cpa";

export interface ConfiguredModelRowRef {
  id: string;
  name: string;
  alias: string;
}

export interface CpaModelDiscoveryPanelProps {
  bucket: CpaApiKeyBucket;
  baseUrl: string;
  apiKey: string;
  proxyUrl: string;
  headers: Record<string, string>;
  configuredModels: readonly ConfiguredModelRowRef[];
  multiCredentialBlocked?: boolean;
  onApplyModels: (selected: DiscoveredChannelModel[]) => void;
  onRemoveMissingRows: (rowIds: ReadonlySet<string>) => void;
  onDiscoveredModelsChange?: (models: DiscoveredChannelModel[]) => void;
  onClose: () => void;
}

export function CpaModelDiscoveryPanel({
  bucket,
  baseUrl,
  apiKey,
  proxyUrl,
  headers,
  configuredModels,
  multiCredentialBlocked = false,
  onApplyModels,
  onRemoveMissingRows,
  onDiscoveredModelsChange,
  onClose,
}: CpaModelDiscoveryPanelProps) {
  const { t } = useTranslation();

  const [fetching, setFetching] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [discoveredModels, setDiscoveredModels] = useState<
    DiscoveredChannelModel[]
  >([]);
  const [completeness, setCompleteness] =
    useState<ModelDiscoveryCompleteness>("unknown");
  const [search, setSearch] = useState("");
  const [selectedNames, setSelectedNames] = useState<Set<string>>(
    () => new Set(),
  );
  const [selectedMissingIds, setSelectedMissingIds] = useState<Set<string>>(
    () => new Set(),
  );

  const requestIdRef = useRef(0);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestIdRef.current += 1;
    };
  }, []);

  const endpoint = useMemo(
    () => buildChannelModelsEndpoint(bucket, baseUrl),
    [bucket, baseUrl],
  );

  const headersSignature = useMemo(
    () =>
      Object.entries(headers)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([k, v]) => `${k}:${v}`)
        .join("|"),
    [headers],
  );

  const fetchModels = useCallback(async () => {
    const reqId = ++requestIdRef.current;
    const isCurrent = () => mountedRef.current && requestIdRef.current === reqId;

    setFetching(true);
    setError(null);
    try {
      const result = await discoverCpaChannelModels({
        bucket,
        baseUrl,
        apiKey,
        proxyUrl,
        headers,
      });
      if (!isCurrent()) return;
      setDiscoveredModels(result.models);
      setCompleteness(result.completeness);
      setLoaded(true);
      setSelectedNames(new Set());
      setSelectedMissingIds(new Set());
      onDiscoveredModelsChange?.(result.models);
    } catch (err) {
      if (!isCurrent()) return;
      setError(extractErrorMessage(err));
    } finally {
      if (isCurrent()) {
        setFetching(false);
      }
    }
    // headersSignature tracks value equality of headers
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bucket, baseUrl, apiKey, proxyUrl, headersSignature]);

  useEffect(() => {
    void fetchModels();
  }, [fetchModels]);

  const configuredNameSet = useMemo(() => {
    const set = new Set<string>();
    for (const row of configuredModels) {
      const normalized = normalizeChannelModelName(bucket, row.name);
      if (normalized) set.add(normalized.toLowerCase());
    }
    return set;
  }, [bucket, configuredModels]);

  const filteredModels = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return discoveredModels;
    return discoveredModels.filter((m) => {
      const name = m.name.toLowerCase();
      const alias = (m.alias ?? "").toLowerCase();
      const displayName = (m.displayName ?? "").toLowerCase();
      const desc = (m.description ?? "").toLowerCase();
      return (
        name.includes(q) ||
        alias.includes(q) ||
        displayName.includes(q) ||
        desc.includes(q)
      );
    });
  }, [discoveredModels, search]);

  const visibleSelectableNames = useMemo(
    () =>
      filteredModels
        .map((m) => m.name)
        .filter((name) => !configuredNameSet.has(name.toLowerCase())),
    [configuredNameSet, filteredModels],
  );

  const allVisibleSelected = useMemo(
    () =>
      visibleSelectableNames.length > 0 &&
      visibleSelectableNames.every((name) => selectedNames.has(name)),
    [selectedNames, visibleSelectableNames],
  );

  useEffect(() => {
    const valid = new Set(discoveredModels.map((m) => m.name));
    setSelectedNames((prev) => {
      let changed = false;
      const next = new Set<string>();
      for (const name of prev) {
        if (valid.has(name) && !configuredNameSet.has(name.toLowerCase())) {
          next.add(name);
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [configuredNameSet, discoveredModels]);

  const missingModels = useMemo(() => {
    if (!loaded || fetching || error) return [];
    return findMissingConfiguredModels({
      bucket,
      configuredModels,
      discoveredModels,
      completeness,
      multiCredentialBlocked,
    });
  }, [
    bucket,
    completeness,
    configuredModels,
    discoveredModels,
    error,
    fetching,
    loaded,
    multiCredentialBlocked,
  ]);

  useEffect(() => {
    const validIds = new Set(missingModels.map((m) => m.rowId));
    setSelectedMissingIds((prev) => {
      let changed = false;
      const next = new Set<string>();
      for (const id of prev) {
        if (validIds.has(id)) next.add(id);
        else changed = true;
      }
      return changed ? next : prev;
    });
  }, [missingModels]);

  const allMissingSelected =
    missingModels.length > 0 &&
    missingModels.every((m) => selectedMissingIds.has(m.rowId));

  const toggleModel = (name: string) => {
    if (configuredNameSet.has(name.toLowerCase())) return;
    setSelectedNames((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const handleToggleSelectVisible = () => {
    if (allVisibleSelected) {
      setSelectedNames((prev) => {
        const next = new Set(prev);
        for (const name of visibleSelectableNames) next.delete(name);
        return next;
      });
    } else {
      setSelectedNames((prev) => {
        const next = new Set(prev);
        for (const name of visibleSelectableNames) next.add(name);
        return next;
      });
    }
  };

  const handleApplySelected = () => {
    const chosen = discoveredModels.filter((m) => selectedNames.has(m.name));
    if (chosen.length === 0) return;
    onApplyModels(chosen);
    setSelectedNames(new Set());
  };

  const handleRemoveSelectedMissing = () => {
    if (selectedMissingIds.size === 0) return;
    onRemoveMissingRows(selectedMissingIds);
    setSelectedMissingIds(new Set());
  };

  return (
    <div
      data-testid="cpa-model-discovery-panel"
      className="space-y-3 rounded-panel border border-action-border/50 bg-subtle/40 p-3.5"
    >
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-caption font-semibold text-fg-1">
            {t("providerLibrary.cpaTab.fetchModelsTitle", {
              defaultValue: "从上游 /models 获取模型",
            })}
          </span>
          {loaded && discoveredModels.length > 0 && (
            <Badge variant="secondary" className="text-badge">
              {filteredModels.length}/{discoveredModels.length}
            </Badge>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            size="compact"
            variant="outline"
            disabled={fetching}
            onClick={() => void fetchModels()}
          >
            <RefreshCw
              className={cn("h-3.5 w-3.5", fetching && "animate-spin")}
              aria-hidden="true"
            />
            {t("common.refresh", { defaultValue: "刷新" })}
          </Button>
          <Button
            type="button"
            size="compact"
            variant="ghost"
            aria-label={t("common.close", { defaultValue: "关闭" })}
            onClick={onClose}
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </Button>
        </div>
      </div>

      {/* Endpoint bar */}
      <div className="flex items-center gap-2 rounded-control border border-border bg-surface px-2.5 py-1.5 text-[11px]">
        <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
          GET
        </Badge>
        <span className="min-w-0 flex-1 truncate font-mono text-fg-2">
          {endpoint || "—"}
        </span>
      </div>

      {/* Error */}
      {error && (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-control border border-danger-border bg-danger-soft px-3 py-2 text-caption text-danger-text"
        >
          <AlertTriangle
            className="mt-0.5 h-3.5 w-3.5 shrink-0"
            aria-hidden="true"
          />
          <span className="min-w-0 flex-1 break-words">{error}</span>
        </div>
      )}

      {/* Missing configured models diff section */}
      {missingModels.length > 0 && (
        <div
          data-testid="cpa-missing-models-panel"
          className="space-y-2 rounded-control border border-amber-500/35 bg-amber-500/[0.06] p-2.5"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <span className="text-caption font-medium text-fg-1">
                {t("providerLibrary.cpaTab.missingModelsTitle", {
                  defaultValue: "上游清单未返回的已配置模型",
                })}
              </span>
              <Badge variant="outline" className="text-badge">
                {missingModels.length}
              </Badge>
            </div>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                size="compact"
                variant="outline"
                disabled={fetching}
                onClick={() => {
                  if (allMissingSelected) {
                    setSelectedMissingIds(new Set());
                  } else {
                    setSelectedMissingIds(
                      new Set(missingModels.map((m) => m.rowId)),
                    );
                  }
                }}
              >
                {allMissingSelected
                  ? t("providerLibrary.cpaTab.clearSelection", {
                      defaultValue: "取消全选",
                    })
                  : t("providerLibrary.cpaTab.selectAllMissing", {
                      defaultValue: "全选未返回",
                    })}
              </Button>
              <Button
                type="button"
                size="compact"
                variant="destructive"
                disabled={fetching || selectedMissingIds.size === 0}
                onClick={handleRemoveSelectedMissing}
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                {t("providerLibrary.cpaTab.removeSelectedMissing", {
                  count: selectedMissingIds.size,
                  defaultValue: `移除所选 (${selectedMissingIds.size})`,
                })}
              </Button>
            </div>
          </div>

          {completeness === "unknown" && (
            <p className="text-[11px] leading-relaxed text-fg-2">
              {t("providerLibrary.cpaTab.missingModelsCaution", {
                defaultValue:
                  "提示：上游未声明分页完整性，当前列表可能仅含部分模型；请在确认模型已下线后再手动勾选清理。",
              })}
            </p>
          )}

          <div className="max-h-32 space-y-1 overflow-y-auto scroll-stable">
            {missingModels.map((item) => {
              const checked = selectedMissingIds.has(item.rowId);
              return (
                <label
                  key={item.rowId}
                  className={cn(
                    "flex cursor-pointer items-center justify-between gap-2 rounded-control border px-2.5 py-1.5 text-caption transition-colors",
                    checked
                      ? "border-danger-border bg-danger-soft/40"
                      : "border-border bg-surface/80 hover:bg-surface",
                  )}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <Checkbox
                      checked={checked}
                      onCheckedChange={() =>
                        setSelectedMissingIds((prev) => {
                          const next = new Set(prev);
                          if (next.has(item.rowId)) next.delete(item.rowId);
                          else next.add(item.rowId);
                          return next;
                        })
                      }
                    />
                    <span className="truncate font-mono text-fg-1">
                      {item.name}
                    </span>
                    {item.alias && item.alias !== item.name && (
                      <span className="truncate font-mono text-[11px] text-fg-3">
                        → {item.alias}
                      </span>
                    )}
                  </span>
                  <Badge variant="outline" className="shrink-0 text-[10px]">
                    {t("providerLibrary.cpaTab.notReturnedBadge", {
                      defaultValue: "未返回",
                    })}
                  </Badge>
                </label>
              );
            })}
          </div>
        </div>
      )}

      {/* Search + selection controls */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-[180px] flex-1">
          <Search
            aria-hidden="true"
            className="pointer-events-none absolute start-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-3"
          />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            aria-label={t("providerLibrary.cpaTab.searchDiscoveredModels", {
              defaultValue: "筛选获取到的模型",
            })}
            placeholder={t(
              "providerLibrary.cpaTab.searchDiscoveredPlaceholder",
              {
                defaultValue: "筛选模型名称、别名或描述...",
              },
            )}
            className="h-8 pe-7 ps-8 text-caption"
          />
          {search && (
            <button
              type="button"
              aria-label={t("common.clear", { defaultValue: "清除" })}
              onClick={() => setSearch("")}
              className="absolute inset-y-0 end-0 flex items-center px-2 text-fg-3 hover:text-fg-1"
            >
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {visibleSelectableNames.length > 0 && (
            <Button
              type="button"
              size="compact"
              variant="outline"
              disabled={fetching}
              onClick={handleToggleSelectVisible}
            >
              {allVisibleSelected
                ? t("providerLibrary.cpaTab.clearSelection", {
                    defaultValue: "取消全选",
                  })
                : t("providerLibrary.cpaTab.selectVisible", {
                    defaultValue: "全选当前",
                  })}
            </Button>
          )}
          <Button
            type="button"
            size="compact"
            disabled={fetching || selectedNames.size === 0}
            onClick={handleApplySelected}
          >
            <Check className="h-3.5 w-3.5" aria-hidden="true" />
            {t("providerLibrary.cpaTab.addSelectedModels", {
              count: selectedNames.size,
              defaultValue: `添加所选 (${selectedNames.size})`,
            })}
          </Button>
        </div>
      </div>

      {/* Model list */}
      {fetching && !loaded ? (
        <div className="flex items-center justify-center gap-2 py-6 text-caption text-fg-2">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
          <span>
            {t("providerLibrary.cpaTab.fetchingModels", {
              defaultValue: "正在从上游 /models 获取模型列表...",
            })}
          </span>
        </div>
      ) : !loaded && error ? null : filteredModels.length === 0 ? (
        <p className="py-5 text-center text-caption text-fg-3">
          {discoveredModels.length === 0
            ? t("providerLibrary.cpaTab.noModelsReturned", {
                defaultValue: "上游接口未返回可用模型",
              })
            : t("providerLibrary.cpaTab.noMatchingModels", {
                defaultValue: "没有匹配的模型",
              })}
        </p>
      ) : (
        <div className="max-h-64 space-y-1 overflow-y-auto scroll-stable pe-0.5">
          {filteredModels.map((model) => {
            const alreadyAdded = configuredNameSet.has(
              model.name.toLowerCase(),
            );
            const checked = alreadyAdded || selectedNames.has(model.name);
            const secondaryLabel = model.alias || model.displayName;
            return (
              <label
                key={model.name}
                className={cn(
                  "flex items-start gap-2.5 rounded-control border px-2.5 py-2 text-caption transition-colors",
                  alreadyAdded
                    ? "cursor-default border-border/70 bg-subtle/60 opacity-75"
                    : checked
                      ? "cursor-pointer border-action-border bg-action-soft/35"
                      : "cursor-pointer border-border bg-surface hover:border-border-strong",
                )}
              >
                <Checkbox
                  checked={checked}
                  disabled={alreadyAdded}
                  aria-label={model.name}
                  className="mt-0.5"
                  onCheckedChange={() => toggleModel(model.name)}
                />
                <div className="min-w-0 flex-1 space-y-0.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                      <span className="truncate font-mono font-medium text-fg-1">
                        {model.name}
                      </span>
                      {secondaryLabel && secondaryLabel !== model.name && (
                        <span className="truncate text-[11px] text-fg-3">
                          ({secondaryLabel})
                        </span>
                      )}
                    </div>
                    {alreadyAdded && (
                      <Badge
                        variant="secondary"
                        className="shrink-0 text-[10px]"
                      >
                        {t("providerLibrary.cpaTab.modelAlreadyAdded", {
                          defaultValue: "已添加",
                        })}
                      </Badge>
                    )}
                  </div>
                  {model.description && (
                    <p className="line-clamp-2 text-[11px] text-fg-3">
                      {model.description}
                    </p>
                  )}
                </div>
              </label>
            );
          })}
        </div>
      )}
    </div>
  );
}
