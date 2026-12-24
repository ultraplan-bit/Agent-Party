import { useEffect, useMemo, useRef, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  Check,
  Download,
  ExternalLink,
  Globe,
  KeyRound,
  Loader2,
  Pencil,
  Plus,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Star,
  Wrench,
} from "lucide-react";
import { toast } from "@/lib/toast";
import {
  formatCompactCount,
  formatShortDate,
} from "@/utils/formatMarketMeta";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { settingsApi } from "@/lib/api";
import {
  MCP_RESOLVE_CANCELLED,
  mcpApi,
  type McpRegistrySource,
} from "@/lib/api/mcp";
import { parseRepoUrl, isInsecureRepoUrl } from "@/components/skills/repoUrl";
import { MONO_FIELD_CLASS } from "./formBits";
import type { McpServer } from "@/types";
import {
  MCP_CATALOG_ENTRIES,
  loadCustomMcpCatalog,
  loadMcpMarketSettings,
  parseCustomMcpCatalogJson,
  registryEntryToCatalogEntry,
  saveCustomMcpCatalog,
  saveMcpMarketSettings,
  type McpCatalogCategory,
  type McpCatalogEntry,
  type McpMarketSettings,
} from "@/config/mcpCatalog";
import { Button } from "@/components/ui/button";
import { CancellableActionButton } from "@/components/ui/cancellable-action-button";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { SearchField } from "@/components/ui/search-field";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  ResourceTagBadges,
  ResourceTagFilterBar,
  collectTagCounts,
  matchesSelectedTags,
} from "@/components/resources/ResourceTagFilterBar";
import { cn } from "@/lib/utils";

type DiscoverSource = "curated" | "registry";
type CategoryFilter = "all" | McpCatalogCategory;
type TransportFilter = "all" | "stdio" | "http" | "sse";

interface McpDiscoverViewProps {
  existingServers: Record<string, McpServer>;
  disabled?: boolean;
  onInstall: (entry: McpCatalogEntry) => void | Promise<void>;
  onEdit?: (id: string) => void;
}

const CATEGORIES: readonly CategoryFilter[] = [
  "all",
  "search",
  "dev",
  "data",
  "productivity",
];

const REGISTRY_SOURCES: ReadonlyArray<{
  value: McpRegistrySource;
  labelKey: string;
  fallbackLabel: string;
}> = [
  {
    value: "official",
    labelKey: "mcpPage.discover.registrySources.official",
    fallbackLabel: "Official v0.1",
  },
  {
    value: "github",
    labelKey: "mcpPage.discover.registrySources.github",
    fallbackLabel: "GitHub",
  },
  {
    value: "modelscope",
    labelKey: "mcpPage.discover.registrySources.modelscope",
    fallbackLabel: "ModelScope",
  },
  {
    value: "docker",
    labelKey: "mcpPage.discover.registrySources.docker",
    fallbackLabel: "Docker",
  },
];

const CUSTOM_CATALOG_EXAMPLE = JSON.stringify(
  [
    {
      id: "my-mcp",
      name: "My Team MCP",
      category: "dev",
      description: "Internal team MCP server",
      tags: ["internal", "http"],
      server: { type: "http", url: "https://mcp.example.com/mcp" },
      repoUrl: "https://github.com/example/my-mcp",
    },
  ],
  null,
  2,
);

export function McpDiscoverView({
  existingServers,
  disabled = false,
  onInstall,
  onEdit,
}: McpDiscoverViewProps) {
  const { t, i18n } = useTranslation();
  const [source, setSource] = useState<DiscoverSource>("curated");
  const [registrySource, setRegistrySource] =
    useState<McpRegistrySource>("official");
  const [search, setSearch] = useState("");
  const [registryInput, setRegistryInput] = useState("");
  const [registryQuery, setRegistryQuery] = useState("");
  const [registryCursor, setRegistryCursor] = useState<string | undefined>(
    undefined,
  );
  const [accumulatedRegistry, setAccumulatedRegistry] = useState<
    McpCatalogEntry[]
  >([]);
  const [resolvingKey, setResolvingKey] = useState<string | null>(null);
  const [cancellingKey, setCancellingKey] = useState<string | null>(null);
  const cancelledResolveRef = useRef<Set<string>>(new Set());
  const forceRegistryRefreshRef = useRef(false);

  const [category, setCategory] = useState<CategoryFilter>("all");
  const [transport, setTransport] = useState<TransportFilter>("all");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [customEntries, setCustomEntries] = useState<McpCatalogEntry[]>(() =>
    loadCustomMcpCatalog(),
  );
  const [customDialogOpen, setCustomDialogOpen] = useState(false);
  const [customJsonDraft, setCustomJsonDraft] = useState("");
  const [customError, setCustomError] = useState("");
  const [repoUrl, setRepoUrl] = useState("");
  const [repoBranch, setRepoBranch] = useState("");
  const [loadingRepo, setLoadingRepo] = useState(false);

  const [marketSettings, setMarketSettings] = useState<McpMarketSettings>(() =>
    loadMcpMarketSettings(),
  );
  const [marketSettingsOpen, setMarketSettingsOpen] = useState(false);
  const [marketSettingsDraft, setMarketSettingsDraft] =
    useState<McpMarketSettings>(marketSettings);

  const isRegistry = source === "registry";

  const activeApiKey = useMemo(() => {
    switch (registrySource) {
      case "modelscope":
        return marketSettings.modelscopeApiKey.trim() || undefined;
      case "github":
        return marketSettings.githubToken.trim() || undefined;
      default:
        return undefined;
    }
  }, [marketSettings, registrySource]);

  const registryResult = useQuery({
    queryKey: [
      "mcp",
      "registry",
      registrySource,
      registryQuery,
      registryCursor ?? "",
      activeApiKey ? "key-set" : "anon",
    ],
    queryFn: () => {
      const force = forceRegistryRefreshRef.current;
      forceRegistryRefreshRef.current = false;
      return mcpApi.searchRegistry(registryQuery, 60, force, {
        source: registrySource,
        cursor: registryCursor,
        apiKey: activeApiKey,
      });
    },
    enabled: isRegistry,
    staleTime: 5 * 60 * 1000,
    placeholderData: keepPreviousData,
  });

  useEffect(() => {
    if (
      !registryResult.data ||
      registryResult.isPlaceholderData ||
      (registryResult.data.source ?? "official") !== registrySource
    ) {
      return;
    }
    const mapped = registryResult.data.entries.map(registryEntryToCatalogEntry);
    if (!registryCursor) {
      setAccumulatedRegistry(mapped);
    } else {
      setAccumulatedRegistry((prev) => {
        const seen = new Set(prev.map((item) => item.registryId ?? item.id));
        const next = [...prev];
        for (const item of mapped) {
          const key = item.registryId ?? item.id;
          if (!seen.has(key)) {
            seen.add(key);
            next.push(item);
          }
        }
        return next;
      });
    }
  }, [
    registryResult.data,
    registryResult.dataUpdatedAt,
    registryResult.isPlaceholderData,
    registryCursor,
    registrySource,
  ]);

  const activeRegistryMeta =
    REGISTRY_SOURCES.find((item) => item.value === registrySource) ??
    REGISTRY_SOURCES[0];
  const activeRegistryLabel = t(activeRegistryMeta.labelKey, {
    defaultValue: activeRegistryMeta.fallbackLabel,
  });

  const activeRegistryData =
    !registryResult.isPlaceholderData &&
    (registryResult.data?.source ?? "official") === registrySource
      ? registryResult.data
      : undefined;
  const nextCursor = activeRegistryData?.nextCursor;
  const attribution = activeRegistryData?.attribution;

  const allEntries = useMemo<McpCatalogEntry[]>(() => {
    const byId = new Map<string, McpCatalogEntry>();
    for (const entry of MCP_CATALOG_ENTRIES) {
      byId.set(entry.id, entry);
    }
    for (const entry of customEntries) {
      byId.set(entry.id, entry);
    }
    return [...byId.values()];
  }, [customEntries]);

  const tagOptions = useMemo(() => collectTagCounts(allEntries), [allEntries]);
  const activeTags = useMemo(() => {
    const valid = new Set(tagOptions.map((item) => item.tag));
    return selectedTags.filter((tag) => valid.has(tag));
  }, [selectedTags, tagOptions]);

  const resolveDescription = (entry: McpCatalogEntry) =>
    entry.descriptionKey
      ? t(entry.descriptionKey, { defaultValue: entry.description ?? "" })
      : (entry.description ?? "");

  const filteredEntries = useMemo(() => {
    if (isRegistry) {
      return accumulatedRegistry.filter((entry) => {
        if (transport !== "all" && entry.transport !== transport) return false;
        return true;
      });
    }
    const query = search.trim().toLocaleLowerCase();
    return allEntries.filter((entry) => {
      if (category !== "all" && entry.category !== category) return false;
      if (transport !== "all" && entry.transport !== transport) return false;
      if (!matchesSelectedTags(entry.tags, activeTags)) return false;
      if (!query) return true;
      const desc = resolveDescription(entry);
      return [
        entry.id,
        entry.name,
        desc,
        entry.transport,
        ...entry.tags,
        ...(entry.requiredEnv?.map((env) => env.key) ?? []),
        ...(entry.requiredHeaders?.map((header) => header.key) ?? []),
      ].some((value) => value.toLocaleLowerCase().includes(query));
    });
  }, [
    accumulatedRegistry,
    activeTags,
    allEntries,
    category,
    isRegistry,
    search,
    t,
    transport,
  ]);

  const selectRegistrySource = (next: McpRegistrySource) => {
    if (next === registrySource) return;
    setRegistrySource(next);
    setRegistryQuery(registryInput.trim());
    setRegistryCursor(undefined);
    setAccumulatedRegistry([]);
    setTransport("all");
  };

  const submitRegistrySearch = () => {
    const next = registryInput.trim();
    setRegistryCursor(undefined);
    if (next === registryQuery) {
      setAccumulatedRegistry([]);
      forceRegistryRefreshRef.current = true;
      void registryResult.refetch();
      return;
    }
    setAccumulatedRegistry([]);
    setRegistryQuery(next);
  };

  const handleRegistryInputChange = (value: string) => {
    setRegistryInput(value);
    if (!value.trim() && registryQuery !== "") {
      setRegistryCursor(undefined);
      setAccumulatedRegistry([]);
      setRegistryQuery("");
    }
  };

  const refreshRegistry = () => {
    setRegistryCursor(undefined);
    setAccumulatedRegistry([]);
    forceRegistryRefreshRef.current = true;
    void registryResult.refetch();
  };

  const handleCancelResolve = async (entry: McpCatalogEntry) => {
    const key = entry.registryId ?? entry.id;
    if (resolvingKey !== key || cancellingKey === key) return;
    setCancellingKey(key);
    cancelledResolveRef.current.add(key);
    if (entry.registryId) {
      try {
        await mcpApi.cancelRegistryResolve(
          entry.registrySource ?? registrySource,
          entry.registryId,
        );
      } catch (error) {
        console.error(
          `[McpDiscoverView] Failed to cancel resolve for ${entry.registryId}`,
          error,
        );
      }
    }
  };

  const handleInstallEntry = async (entry: McpCatalogEntry) => {
    const key = entry.registryId ?? entry.id;
    cancelledResolveRef.current.delete(key);
    setResolvingKey(key);
    try {
      if (entry.needsDetail && entry.registryId) {
        const resolved = await mcpApi.resolveRegistryEntry(
          entry.registrySource ?? registrySource,
          entry.registryId,
          activeApiKey,
        );
        if (cancelledResolveRef.current.has(key)) {
          toast.info(
            t("mcpPage.discover.resolveCancelled", {
              name: entry.name,
              defaultValue: `Cancelled installing ${entry.name}`,
            }),
            { closeButton: true },
          );
          return;
        }
        await onInstall(registryEntryToCatalogEntry(resolved));
      } else {
        await onInstall(entry);
      }
    } catch (error) {
      const detail = error instanceof Error ? error.message : String(error);
      if (
        detail.includes(MCP_RESOLVE_CANCELLED) ||
        cancelledResolveRef.current.has(key)
      ) {
        toast.info(
          t("mcpPage.discover.resolveCancelled", {
            name: entry.name,
            defaultValue: `Cancelled installing ${entry.name}`,
          }),
          { closeButton: true },
        );
        return;
      }
      toast.error(
        t("mcpPage.discover.resolveFailed", {
          error: detail,
          defaultValue: `Failed to fetch server configuration: ${detail}`,
        }),
      );
    } finally {
      cancelledResolveRef.current.delete(key);
      setResolvingKey((prev) => (prev === key ? null : prev));
      setCancellingKey((prev) => (prev === key ? null : prev));
    }
  };

  const toggleTag = (tag: string) => {
    setSelectedTags((prev) =>
      prev.includes(tag) ? prev.filter((item) => item !== tag) : [...prev, tag],
    );
  };

  const openCustomDialog = () => {
    setCustomJsonDraft(
      customEntries.length > 0 ? JSON.stringify(customEntries, null, 2) : "",
    );
    setCustomError("");
    setRepoUrl("");
    setRepoBranch("");
    setCustomDialogOpen(true);
  };

  const openMarketSettings = () => {
    setMarketSettingsDraft(marketSettings);
    setMarketSettingsOpen(true);
  };

  const handleSaveMarketSettings = () => {
    saveMcpMarketSettings(marketSettingsDraft);
    setMarketSettings(marketSettingsDraft);
    setMarketSettingsOpen(false);
    setRegistryCursor(undefined);
    setAccumulatedRegistry([]);
    toast.success(
      t("mcpPage.discover.marketSettingsSaved", {
        defaultValue: "Market settings saved",
      }),
      { closeButton: true },
    );
  };

  const handleLoadRepo = async () => {
    const repo = parseRepoUrl(repoUrl);
    if (!repo || isInsecureRepoUrl(repoUrl)) {
      setCustomError(t("skills.repo.invalidUrl"));
      return;
    }
    const draft = customJsonDraft.trim()
      ? parseCustomMcpCatalogJson(customJsonDraft)
      : { ok: true as const, entries: [] };
    if (!draft.ok) {
      setCustomError(draft.error);
      return;
    }
    setCustomError("");
    setLoadingRepo(true);
    try {
      const result = await mcpApi.scanRepo({
        ...repo,
        branch: repoBranch.trim() || "main",
        enabled: true,
      });
      const parsed = parseCustomMcpCatalogJson(JSON.stringify(result));
      if (!parsed.ok) throw new Error(parsed.error);
      const byId = new Map(draft.entries.map((entry) => [entry.id, entry]));
      for (const entry of parsed.entries) byId.set(entry.id, entry);
      setCustomJsonDraft(JSON.stringify([...byId.values()], null, 2));
      toast.success(
        t("mcpPage.discover.repoLoaded", { count: parsed.entries.length }),
      );
    } catch (error) {
      setCustomError(String(error));
    } finally {
      setLoadingRepo(false);
    }
  };

  const handleSaveCustomCatalog = () => {
    const parsed = customJsonDraft.trim()
      ? parseCustomMcpCatalogJson(customJsonDraft)
      : { ok: true as const, entries: [] };
    if (!parsed.ok) {
      setCustomError(parsed.error);
      return;
    }
    try {
      saveCustomMcpCatalog(parsed.entries);
    } catch (error) {
      setCustomError(String(error));
      return;
    }
    setCustomEntries(parsed.entries);
    setSearch("");
    setCategory("all");
    setTransport("all");
    setSelectedTags([]);
    setCustomDialogOpen(false);
    toast.success(
      parsed.entries.length > 0
        ? t("mcpPage.discover.customSaved", { count: parsed.entries.length })
        : t("mcpPage.discover.customCleared"),
      { closeButton: true },
    );
  };

  const registryLoading =
    isRegistry &&
    accumulatedRegistry.length === 0 &&
    (registryResult.isPending || registryResult.isFetching);

  const showResultCount =
    !registryLoading &&
    !(isRegistry && registryResult.isError && filteredEntries.length === 0);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-14 shrink-0 flex-wrap items-center gap-2.5 px-6 py-2">
        <SegmentedControl<DiscoverSource>
          size="sm"
          aria-label={t("mcpPage.discover.sourceAria")}
          value={source}
          onValueChange={(next) => {
            setSource(next);
            setTransport("all");
          }}
          items={[
            {
              value: "curated",
              label: t("mcpPage.discover.sourceCurated"),
            },
            {
              value: "registry",
              label: t("mcpPage.discover.sourceRegistry"),
            },
          ]}
        />
        <div className="flex min-w-[240px] max-w-[520px] flex-1 items-center gap-2">
          {isRegistry ? (
            <>
              <SearchField
                containerClassName="flex-1"
                value={registryInput}
                onValueChange={handleRegistryInputChange}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    submitRegistrySearch();
                  }
                }}
                busy={registryResult.isFetching}
                clearLabel={t("mcpPage.clearSearch")}
                aria-label={t("mcpPage.discover.registrySearchAria", {
                  source: activeRegistryLabel,
                })}
                placeholder={t("mcpPage.discover.registrySearchPlaceholder", {
                  source: activeRegistryLabel,
                })}
              />
              <Button
                type="button"
                variant="neutral"
                size="compact"
                className="shrink-0"
                disabled={registryResult.isFetching}
                onClick={submitRegistrySearch}
              >
                {t("mcpPage.discover.registrySearchSubmit")}
              </Button>
            </>
          ) : (
            <SearchField
              containerClassName="flex-1"
              value={search}
              onValueChange={setSearch}
              clearLabel={t("mcpPage.clearSearch")}
              aria-label={t("mcpPage.discover.searchAria")}
              placeholder={t("mcpPage.discover.searchPlaceholder")}
            />
          )}
        </div>
        <div className="ms-auto flex shrink-0 items-center gap-1.5">
          {isRegistry ? (
            <>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                onClick={openMarketSettings}
              >
                <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
                {t("mcpPage.discover.marketSettings", {
                  defaultValue: "Market settings",
                })}
              </Button>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                disabled={registryResult.isFetching}
                onClick={refreshRegistry}
              >
                <RefreshCw
                  className={cn(
                    "h-3.5 w-3.5",
                    registryResult.isFetching && "animate-spin",
                  )}
                  aria-hidden="true"
                />
                {t("common.refresh")}
              </Button>
            </>
          ) : (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={openCustomDialog}
            >
              <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t("mcpPage.discover.customSource")}
              {customEntries.length > 0 ? ` (${customEntries.length})` : ""}
            </Button>
          )}
        </div>
      </div>

      <div className="flex shrink-0 flex-wrap items-center gap-2 px-6 pb-2.5">
        {isRegistry ? (
          <div
            role="group"
            aria-label={t("mcpPage.discover.registrySourceAria", {
              defaultValue: "MCP Registry provider",
            })}
            className="flex flex-wrap items-center gap-1.5"
          >
            {REGISTRY_SOURCES.map((item) => {
              const active = registrySource === item.value;
              return (
                <button
                  key={item.value}
                  type="button"
                  aria-pressed={active}
                  onClick={() => selectRegistrySource(item.value)}
                  className={cn(
                    "inline-flex h-7 items-center rounded-full border px-3 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    active
                      ? "border-action-border bg-action-soft font-medium text-action-text"
                      : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                  )}
                >
                  {t(item.labelKey, { defaultValue: item.fallbackLabel })}
                </button>
              );
            })}
          </div>
        ) : (
          <div
            role="group"
            aria-label={t("mcpPage.discover.categoryAria")}
            className="flex flex-wrap items-center gap-1.5"
          >
            {CATEGORIES.map((item) => {
              const active = category === item;
              return (
                <button
                  key={item}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setCategory(item)}
                  className={cn(
                    "inline-flex h-7 items-center rounded-full border px-3 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    active
                      ? "border-action-border bg-action-soft font-medium text-action-text"
                      : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                  )}
                >
                  {t(`mcpPage.discover.categories.${item}`)}
                </button>
              );
            })}
          </div>
        )}
        <span
          aria-hidden="true"
          className="hidden h-4 w-px shrink-0 bg-border sm:inline-block"
        />
        <SegmentedControl<TransportFilter>
          size="sm"
          aria-label={t("mcpPage.discover.transportAria")}
          value={transport}
          onValueChange={setTransport}
          items={[
            { value: "all", label: t("mcpPage.discover.transportAll") },
            { value: "stdio", label: "stdio" },
            { value: "http", label: "HTTP" },
            { value: "sse", label: "SSE" },
          ]}
        />
        <div className="ms-auto flex shrink-0 items-center gap-2.5 text-caption tabular-nums text-fg-2">
          {showResultCount && (
            <span>
              {t("mcpPage.discover.count", { count: filteredEntries.length })}
            </span>
          )}
          {isRegistry && attribution && (
            <span className="text-badge text-fg-3">
              {t("mcpPage.discover.poweredBy", {
                source: attribution,
                defaultValue: `Powered by ${attribution}`,
              })}
            </span>
          )}
        </div>
      </div>

      {!isRegistry && tagOptions.length > 0 && (
        <ResourceTagFilterBar
          tags={tagOptions}
          selectedTags={activeTags}
          onToggleTag={toggleTag}
          onClearTags={() => setSelectedTags([])}
        />
      )}

      <div className="flex min-h-0 flex-1 flex-col px-6 pb-5">
        {registryLoading ? (
          <div
            className={cn(
              "flex items-center justify-center gap-2 px-6 py-12 text-body text-fg-2",
              SURFACE_CARD_CLASS,
            )}
          >
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
            <span>
              {t("mcpPage.discover.registryLoading", {
                source: activeRegistryLabel,
              })}
            </span>
          </div>
        ) : isRegistry &&
          registryResult.isError &&
          filteredEntries.length === 0 ? (
          <div
            className={cn(
              "flex flex-col items-center gap-3 px-6 py-10 text-center",
              SURFACE_CARD_CLASS,
            )}
          >
            <span className="text-body text-fg-2">
              {t("mcpPage.discover.registryError", {
                source: activeRegistryLabel,
              })}
            </span>
            {registryResult.error && (
              <span className="max-w-[520px] break-words text-caption text-fg-3">
                {String(registryResult.error)}
              </span>
            )}
            <div className="flex items-center gap-2">
              <Button
                type="button"
                variant="neutral"
                size="compact"
                onClick={refreshRegistry}
              >
                {t("common.retry")}
              </Button>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                onClick={openMarketSettings}
              >
                {t("mcpPage.discover.marketSettings", {
                  defaultValue: "Market settings",
                })}
              </Button>
            </div>
          </div>
        ) : filteredEntries.length === 0 ? (
          <div
            className={cn(
              "flex flex-col items-center gap-3 px-6 py-10 text-center",
              SURFACE_CARD_CLASS,
            )}
          >
            <span className="text-body text-fg-2">
              {isRegistry
                ? t("mcpPage.discover.registryEmpty", {
                    source: activeRegistryLabel,
                  })
                : t("mcpPage.discover.empty")}
            </span>
            <Button
              type="button"
              variant="neutral"
              size="compact"
              onClick={() => {
                if (isRegistry) {
                  setRegistryInput("");
                  setRegistryQuery("");
                  setRegistryCursor(undefined);
                  setAccumulatedRegistry([]);
                  setTransport("all");
                } else {
                  setSearch("");
                  setCategory("all");
                  setTransport("all");
                  setSelectedTags([]);
                }
              }}
            >
              {t("skillsPage.clearFilters")}
            </Button>
          </div>
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto scroll-stable">
            <ul
              aria-label={t("mcpPage.discover.listAria")}
              className="m-0 grid list-none gap-3 p-0 md:grid-cols-2"
            >
              {filteredEntries.map((entry) => {
                const entryKey = entry.registryId ?? entry.id;
                const installed = Boolean(existingServers[entry.id]);
                const resolving = resolvingKey === entryKey;
                const description = resolveDescription(entry);
                const repoLink =
                  entry.attributionUrl ||
                  entry.repoUrl ||
                  entry.docs ||
                  entry.homepage;
                const requiredInputs = [
                  ...(entry.requiredEnv ?? []),
                  ...(entry.requiredHeaders ?? []),
                ];
                const updatedLabel = formatShortDate(entry.updatedAt);
                const hasMetaLine =
                  Boolean(entry.publisher) ||
                  Boolean(entry.registryCategory) ||
                  (typeof entry.toolCount === "number" &&
                    entry.toolCount > 0) ||
                  Boolean(entry.license) ||
                  Boolean(updatedLabel);
                return (
                  <li
                    key={entryKey}
                    data-testid={`mcp-discover-card-${entry.id}`}
                    className={cn(
                      "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
                      SURFACE_CARD_CLASS,
                    )}
                  >
                    <div className="space-y-2">
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="text-body font-semibold text-fg-1">
                              {entry.name}
                            </span>
                            {entry.verified && (
                              <ShieldCheck
                                aria-label={t("mcpPage.discover.verified")}
                                className="h-3.5 w-3.5 shrink-0 text-action-text"
                              />
                            )}
                            {entry.fromRegistry && (
                              <Globe
                                aria-label={t(
                                  "mcpPage.discover.sourceRegistry",
                                )}
                                className="h-3.5 w-3.5 shrink-0 text-fg-3"
                              />
                            )}
                            {entry.custom && (
                              <span className="rounded-full bg-subtle px-1.5 py-0.5 text-badge text-fg-2">
                                {t("mcpPage.discover.customBadge")}
                              </span>
                            )}
                            <span className="rounded-full border border-border bg-subtle px-2 py-0.5 font-mono text-badge text-fg-2">
                              {entry.transport}
                            </span>
                            {entry.runtime && (
                              <span className="rounded-full bg-subtle px-2 py-0.5 font-mono text-badge text-fg-2">
                                {entry.runtime}
                              </span>
                            )}
                            {entry.version && (
                              <span className="font-mono text-badge tabular-nums text-fg-3">
                                v{entry.version.replace(/^v/i, "")}
                              </span>
                            )}
                            {typeof entry.usageCount === "number" &&
                              entry.usageCount > 0 && (
                                <span
                                  className="inline-flex items-center gap-0.5 text-badge tabular-nums text-fg-2"
                                  title={t("marketplaceMeta.downloads", {
                                    count: entry.usageCount,
                                    defaultValue: "{{count}} downloads",
                                  })}
                                >
                                  <Download
                                    className="h-3 w-3 shrink-0"
                                    aria-hidden="true"
                                  />
                                  {formatCompactCount(
                                    entry.usageCount,
                                    i18n.language,
                                  )}
                                </span>
                              )}
                            {typeof entry.stars === "number" &&
                              entry.stars > 0 && (
                                <span
                                  className="inline-flex items-center gap-0.5 text-badge tabular-nums text-fg-2"
                                  title={t("marketplaceMeta.stars", {
                                    count: entry.stars,
                                    defaultValue: "{{count}} stars",
                                  })}
                                >
                                  <Star
                                    className="h-3 w-3 shrink-0"
                                    aria-hidden="true"
                                  />
                                  {formatCompactCount(
                                    entry.stars,
                                    i18n.language,
                                  )}
                                </span>
                              )}
                          </div>
                          <span className="block truncate font-mono text-caption text-fg-3">
                            {entry.registryId ?? entry.id}
                          </span>
                        </div>
                        {installed && (
                          <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-success-soft px-2 py-0.5 text-badge font-medium text-success-text">
                            <Check className="h-3 w-3" aria-hidden="true" />
                            {t("mcpPage.discover.installedBadge")}
                          </span>
                        )}
                      </div>

                      {description && (
                        <p className="m-0 whitespace-normal break-words text-caption leading-relaxed text-fg-2">
                          {description}
                        </p>
                      )}

                      {hasMetaLine && (
                        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-badge text-fg-3">
                          {entry.registryCategory && (
                            <span className="rounded-full bg-subtle px-2 py-0.5 text-fg-2">
                              {entry.registryCategory}
                            </span>
                          )}
                          {entry.publisher && (
                            <span className="truncate font-mono">
                              {entry.publisher}
                            </span>
                          )}
                          {typeof entry.toolCount === "number" &&
                            entry.toolCount > 0 && (
                              <span
                                className="inline-flex items-center gap-0.5 tabular-nums text-fg-2"
                                title={t("marketplaceMeta.tools", {
                                  count: entry.toolCount,
                                  defaultValue: "{{count}} tools",
                                })}
                              >
                                <Wrench
                                  className="h-3 w-3 shrink-0"
                                  aria-hidden="true"
                                />
                                {t("marketplaceMeta.tools", {
                                  count: entry.toolCount,
                                  defaultValue: "{{count}} tools",
                                })}
                              </span>
                            )}
                          {entry.license && (
                            <span className="font-mono">{entry.license}</span>
                          )}
                          {updatedLabel && (
                            <span className="tabular-nums">{updatedLabel}</span>
                          )}
                        </div>
                      )}

                      {!isRegistry && entry.tags.length > 0 && (
                        <ResourceTagBadges
                          tags={entry.tags}
                          activeTags={activeTags}
                          onToggleTag={toggleTag}
                        />
                      )}

                      {isRegistry && entry.tags.length > 0 && (
                        <div className="flex flex-wrap items-center gap-1">
                          {entry.tags.slice(0, 5).map((tag) => (
                            <span
                              key={tag}
                              className="rounded-full border border-border bg-subtle/60 px-1.5 py-0.5 text-badge text-fg-3"
                            >
                              #{tag}
                            </span>
                          ))}
                        </div>
                      )}

                      {requiredInputs.length > 0 ? (
                        <div className="rounded-control border border-border bg-subtle/70 px-2.5 py-2 text-caption">
                          <div className="mb-1 flex items-center gap-1 font-medium text-fg-2">
                            <KeyRound
                              className="h-3 w-3 shrink-0"
                              aria-hidden="true"
                            />
                            <span>
                              {t("mcpPage.discover.requiredEnvTitle")}
                            </span>
                          </div>
                          <ul className="m-0 list-none space-y-1 p-0">
                            {requiredInputs.map((env) => (
                              <li
                                key={env.key}
                                className="flex flex-wrap items-baseline gap-1.5"
                              >
                                <code className="font-mono text-badge text-fg-1">
                                  {env.key}
                                </code>
                                <span className="text-badge text-fg-3">
                                  {env.descriptionKey
                                    ? t(env.descriptionKey, {
                                        defaultValue: env.description ?? "",
                                      })
                                    : (env.description ?? "")}
                                </span>
                              </li>
                            ))}
                          </ul>
                        </div>
                      ) : entry.needsDetail ? (
                        <p className="m-0 text-badge text-fg-3">
                          {t("mcpPage.discover.detailLoadedOnInstall", {
                            defaultValue:
                              "Configuration will be fetched when you click Install.",
                          })}
                        </p>
                      ) : (
                        <p className="m-0 text-badge text-fg-3">
                          {t("mcpPage.discover.noEnvRequired")}
                        </p>
                      )}
                    </div>

                    <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                      {repoLink ? (
                        <button
                          type="button"
                          onClick={() =>
                            void settingsApi
                              .openExternal(repoLink)
                              .catch(() => undefined)
                          }
                          className="inline-flex min-w-0 items-center gap-1 truncate text-caption text-fg-2 underline decoration-border-strong underline-offset-2 hover:text-fg-1"
                        >
                          <ExternalLink
                            className="h-3.5 w-3.5 shrink-0"
                            aria-hidden="true"
                          />
                          <span className="truncate">
                            {t("mcpPage.discover.sourceRepo")}
                          </span>
                        </button>
                      ) : (
                        <span />
                      )}
                      {resolving ? (
                        <CancellableActionButton
                          busyLabel={t("mcpPage.discover.resolving", {
                            defaultValue: "Preparing…",
                          })}
                          cancelling={cancellingKey === entryKey}
                          onCancel={() => void handleCancelResolve(entry)}
                        />
                      ) : (
                        <Button
                          type="button"
                          variant={installed ? "neutral" : "solid"}
                          size="compact"
                          disabled={disabled}
                          onClick={() => {
                            if (installed && onEdit) {
                              onEdit(entry.id);
                            } else {
                              void handleInstallEntry(entry);
                            }
                          }}
                        >
                          {installed && onEdit ? (
                            <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                          ) : (
                            <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                          )}
                          {installed
                            ? onEdit
                              ? t("mcpPage.discover.openEdit")
                              : t("mcpPage.discover.installAgain")
                            : t("mcpPage.discover.install")}
                        </Button>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>

            {isRegistry && nextCursor && (
              <div className="mt-4 flex justify-center">
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={registryResult.isFetching}
                  onClick={() => setRegistryCursor(nextCursor)}
                >
                  {registryResult.isFetching && (
                    <Loader2
                      className="h-3.5 w-3.5 animate-spin"
                      aria-hidden="true"
                    />
                  )}
                  {t("skills.skillssh.loadMore")}
                </Button>
              </div>
            )}
          </div>
        )}
      </div>

      {/* Custom JSON / Repo catalog sheet (Curated mode) */}
      <Sheet
        open={customDialogOpen}
        onOpenChange={(open) => {
          if (!loadingRepo) setCustomDialogOpen(open);
        }}
      >
        <SheetContent width={560} closeLabel={t("common.close")}>
          <SheetHeader>
            <SheetTitle>{t("mcpPage.discover.customDialogTitle")}</SheetTitle>
            <SheetDescription>
              {t("mcpPage.discover.customDialogDescription")}
            </SheetDescription>
          </SheetHeader>
          <SheetBody className="flex flex-col gap-2.5">
            <label
              htmlFor="mcp-catalog-repo"
              className="block text-caption font-medium"
            >
              {t("skills.repo.url")}
            </label>
            <input
              id="mcp-catalog-repo"
              className={MONO_FIELD_CLASS}
              placeholder={t("skills.repo.urlPlaceholder")}
              value={repoUrl}
              disabled={loadingRepo}
              onChange={(event) => setRepoUrl(event.target.value)}
            />
            <label
              htmlFor="mcp-catalog-branch"
              className="block text-caption font-medium"
            >
              {t("skills.repo.branch")}
            </label>
            <div className="flex items-center gap-2">
              <input
                id="mcp-catalog-branch"
                className={MONO_FIELD_CLASS}
                placeholder="main"
                value={repoBranch}
                disabled={loadingRepo}
                onChange={(event) => setRepoBranch(event.target.value)}
              />
              <Button
                type="button"
                variant="neutral"
                disabled={loadingRepo || !repoUrl.trim()}
                onClick={() => void handleLoadRepo()}
              >
                {loadingRepo
                  ? t("common.loading")
                  : t("mcpPage.discover.loadRepo")}
              </Button>
            </div>
            <p className="text-caption text-fg-3">
              {t("mcpPage.discover.repoHint")}
            </p>
            <textarea
              disabled={loadingRepo}
              aria-label={t("mcpPage.discover.customJsonAria")}
              placeholder={CUSTOM_CATALOG_EXAMPLE}
              value={customJsonDraft}
              onChange={(event) => {
                setCustomJsonDraft(event.target.value);
                setCustomError("");
              }}
              rows={16}
              spellCheck={false}
              className="min-h-[240px] flex-1 w-full rounded-control border border-border bg-subtle p-3 font-mono text-caption text-fg-1 outline-none focus-visible:ring-2 focus-visible:ring-ring"
            />
            {customError && (
              <p role="alert" className="m-0 text-caption text-danger-text">
                {customError}
              </p>
            )}
          </SheetBody>
          <SheetFooter>
            <Button
              type="button"
              variant="quiet"
              disabled={loadingRepo}
              onClick={() => setCustomDialogOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              variant="solid"
              disabled={loadingRepo}
              onClick={handleSaveCustomCatalog}
            >
              {t("common.save")}
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>

      {/* Online Registry Market Settings Sheet (Custom v0.1 Subregistry + BYOK API Keys) */}
      <Sheet open={marketSettingsOpen} onOpenChange={setMarketSettingsOpen}>
        <SheetContent width={520} closeLabel={t("common.close")}>
          <SheetHeader>
            <SheetTitle>
              {t("mcpPage.discover.marketSettingsTitle", {
                defaultValue: "Online MCP Market Settings",
              })}
            </SheetTitle>
            <SheetDescription>
              {t("mcpPage.discover.marketSettingsDescription", {
                defaultValue:
                  "Configure optional API tokens (stored locally only) to raise rate limits or unlock hosted MCP endpoints.",
              })}
            </SheetDescription>
          </SheetHeader>
          <SheetBody className="flex flex-col gap-3">
            <div className="space-y-1.5">
              <label
                htmlFor="mcp-modelscope-key"
                className="text-caption font-medium"
              >
                ModelScope Access Token (optional, unlocks hosted URLs)
              </label>
              <input
                id="mcp-modelscope-key"
                type="password"
                autoComplete="off"
                className={MONO_FIELD_CLASS}
                placeholder="ms-..."
                value={marketSettingsDraft.modelscopeApiKey}
                onChange={(event) =>
                  setMarketSettingsDraft((prev) => ({
                    ...prev,
                    modelscopeApiKey: event.target.value,
                  }))
                }
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="mcp-github-token"
                className="text-caption font-medium"
              >
                GitHub Token (optional, raises GitHub MCP Registry rate limit)
              </label>
              <input
                id="mcp-github-token"
                type="password"
                autoComplete="off"
                className={MONO_FIELD_CLASS}
                placeholder="ghp_..."
                value={marketSettingsDraft.githubToken}
                onChange={(event) =>
                  setMarketSettingsDraft((prev) => ({
                    ...prev,
                    githubToken: event.target.value,
                  }))
                }
              />
            </div>
          </SheetBody>
          <SheetFooter>
            <Button
              type="button"
              variant="quiet"
              onClick={() => setMarketSettingsOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              variant="solid"
              onClick={handleSaveMarketSettings}
            >
              {t("common.save")}
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    </div>
  );
}
