import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  useDiscoverableSkills,
  useDiscoverableSkillsFailures,
  useInstallMarketplaceSkill,
  useInstallSkill,
  useInstalledSkills,
  usePopularSkillsSh,
  useRefreshDiscoverableSkills,
  useRefreshPopularSkillsSh,
  useSearchSkillMarketplace,
  useSearchSkillsSh,
  useSkillRepos,
} from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import type {
  InstalledSkill,
  MarketplaceSkill,
  SkillsShDiscoverableSkill,
} from "@/lib/api/skills";
import { formatSkillError } from "@/lib/errors/skillErrorParser";
import { useSkillRepoActions } from "./useSkillRepoActions";
import {
  SKILLSSH_PAGE_SIZE,
  installedKey,
  isExternalMarketplaceSource,
  loadSkillMarketSettings,
  saveSkillMarketSettings,
  type SkillMarketSettings,
  type SkillsPageSource,
  type SkillsPageProps,
  type DiscoverRow,
} from "./skillDiscoveryData";

export function useSkillDiscovery({
  visibleAppIds,
  installTargets,
  installTo,
  onEnableFailures,
  initialQuery = "",
}: Pick<
  SkillsPageProps,
  | "visibleAppIds"
  | "installTargets"
  | "installTo"
  | "onEnableFailures"
  | "initialQuery"
>) {
  const { t, i18n } = useTranslation();
  const [source, setSource] = useState<SkillsPageSource>("repos");
  const [query, setQuery] = useState(initialQuery);
  const [statusFilter, setStatusFilter] = useState<"all" | "uninstalled">(
    "all",
  );
  const [skillsShQuery, setSkillsShQuery] = useState("");
  const [skillsShOffset, setSkillsShOffset] = useState(0);
  const [accumulated, setAccumulated] = useState<SkillsShDiscoverableSkill[]>(
    [],
  );

  // External marketplaces (ClawHub, ModelScope, SkillsMP, Well-Known)
  const [marketQuery, setMarketQuery] = useState("");
  const [marketCursor, setMarketCursor] = useState<string | undefined>(
    undefined,
  );
  const [marketAccumulated, setMarketAccumulated] = useState<
    MarketplaceSkill[]
  >([]);
  const [marketForceRefresh, setMarketForceRefresh] = useState(false);
  const [marketSettings, setMarketSettings] = useState<SkillMarketSettings>(
    () => loadSkillMarketSettings(),
  );
  const [wellKnownInput, setWellKnownInput] = useState(
    () => marketSettings.wellKnownSites[0] ?? "",
  );
  const [wellKnownUrl, setWellKnownUrl] = useState(
    () => marketSettings.wellKnownSites[0] ?? "",
  );

  const [installing, setInstalling] = useState<Set<string>>(new Set());
  const [failed, setFailed] = useState<Record<string, string>>({});

  const {
    data: discoverable,
    isLoading: loadingDiscoverable,
    isFetching: fetchingDiscoverable,
    isError: discoverError,
    error: discoverErrorValue,
  } = useDiscoverableSkills();
  const refreshDiscoverable = useRefreshDiscoverableSkills();
  const { data: repoFailures = [] } = useDiscoverableSkillsFailures();
  const { data: installedSkills = [] } = useInstalledSkills();
  const {
    data: repos = [],
    isLoading: loadingRepos,
    refetch: refetchRepos,
  } = useSkillRepos();
  const {
    data: skillsShResult,
    isLoading: loadingSkillsSh,
    isFetching: fetchingSkillsSh,
    isPlaceholderData: placeholderSkillsSh,
    isError: skillsShError,
    refetch: refetchSkillsSh,
  } = useSearchSkillsSh(skillsShQuery, SKILLSSH_PAGE_SIZE, skillsShOffset);
  const installMutation = useInstallSkill();
  const installMarketplaceMutation = useInstallMarketplaceSkill();
  const { setRepoEnabled } = useSkillRepoActions();

  useEffect(() => {
    if (skillsShResult && !placeholderSkillsSh) {
      setAccumulated((prev) =>
        skillsShOffset === 0
          ? skillsShResult.skills
          : [...prev, ...skillsShResult.skills],
      );
    }
  }, [skillsShResult, skillsShOffset, placeholderSkillsSh]);

  // 没配置任何仓库时直接看 skills.sh；仓库读出来是空的仍留在仓库，方便重试
  const effectiveSource: SkillsPageSource =
    source === "repos" && !loadingRepos && repos.length === 0
      ? "skillssh"
      : source;
  const isSkillsSh = effectiveSource === "skillssh";
  const isExternalMarket = isExternalMarketplaceSource(effectiveSource);
  const enabledRepos = repos.filter((repo) => repo.enabled);

  const activeMarketApiKey = useMemo(() => {
    if (effectiveSource === "skillsmp") {
      return marketSettings.skillsmpApiKey.trim() || undefined;
    }
    if (effectiveSource === "modelscope") {
      return marketSettings.modelscopeApiKey.trim() || undefined;
    }
    return undefined;
  }, [effectiveSource, marketSettings]);

  const marketEnabled =
    isExternalMarket &&
    (effectiveSource === "well_known"
      ? Boolean(wellKnownUrl.trim())
      : effectiveSource === "skillsmp"
        ? marketQuery.trim().length >= 2
        : true);

  const {
    data: marketResult,
    isLoading: loadingMarket,
    isFetching: fetchingMarket,
    isPlaceholderData: placeholderMarket,
    isError: marketError,
    error: marketErrorValue,
    refetch: refetchMarket,
  } = useSearchSkillMarketplace(
    {
      source: isExternalMarket ? effectiveSource : "clawhub",
      query: effectiveSource === "well_known" ? "" : marketQuery,
      limit: 24,
      cursor: marketCursor,
      forceRefresh: marketForceRefresh,
      wellKnownUrl:
        effectiveSource === "well_known" ? wellKnownUrl.trim() : undefined,
      apiKey: activeMarketApiKey,
    },
    marketEnabled,
  );

  useEffect(() => {
    if (!marketResult || placeholderMarket) return;
    if (marketForceRefresh) {
      setMarketForceRefresh(false);
    }
    if (!marketCursor) {
      setMarketAccumulated(marketResult.skills);
    } else {
      setMarketAccumulated((prev) => {
        const seen = new Set(prev.map((s) => s.key));
        const next = [...prev];
        for (const item of marketResult.skills) {
          if (!seen.has(item.key)) {
            seen.add(item.key);
            next.push(item);
          }
        }
        return next;
      });
    }
  }, [marketResult, placeholderMarket, marketCursor, marketForceRefresh]);

  const {
    data: popularSkillsShResult,
    isLoading: loadingPopularSkillsSh,
    isFetching: fetchingPopularSkillsSh,
    isError: popularSkillsShError,
  } = usePopularSkillsSh(isSkillsSh);
  const refreshPopularSkillsSh = useRefreshPopularSkillsSh();

  const handleSourceChange = (next: SkillsPageSource) => {
    setSource(next);
    setMarketCursor(undefined);
    setMarketAccumulated([]);
    if (isExternalMarketplaceSource(next)) {
      setMarketQuery(query.trim());
    }
  };

  const handleQueryChange = (next: string) => {
    setQuery(next);
    if (!next.trim()) {
      if (skillsShQuery !== "") {
        setSkillsShQuery("");
        setSkillsShOffset(0);
        setAccumulated([]);
      }
      if (marketQuery !== "") {
        setMarketQuery("");
        setMarketCursor(undefined);
        setMarketAccumulated([]);
      }
    }
  };

  const submitRemoteSearch = () => {
    const trimmed = query.trim();
    if (isSkillsSh) {
      if (trimmed.length < 2) return;
      if (trimmed === skillsShQuery && skillsShOffset === 0) return;
      setSkillsShOffset(0);
      setAccumulated([]);
      setSkillsShQuery(trimmed);
      return;
    }
    if (isExternalMarket && effectiveSource !== "well_known") {
      if (effectiveSource === "skillsmp" && trimmed.length < 2) return;
      setMarketCursor(undefined);
      setMarketAccumulated([]);
      if (trimmed === marketQuery) {
        setMarketForceRefresh(true);
        void refetchMarket();
      } else {
        setMarketQuery(trimmed);
      }
    }
  };

  const submitWellKnownSite = (overrideUrl?: string) => {
    const next = (overrideUrl ?? wellKnownInput).trim();
    if (!next) return;
    setWellKnownInput(next);
    setMarketCursor(undefined);
    setMarketAccumulated([]);
    if (!marketSettings.wellKnownSites.includes(next)) {
      const updated: SkillMarketSettings = {
        ...marketSettings,
        wellKnownSites: [next, ...marketSettings.wellKnownSites].slice(0, 8),
      };
      setMarketSettings(updated);
      saveSkillMarketSettings(updated);
    }
    if (next === wellKnownUrl) {
      void refetchMarket();
    } else {
      setWellKnownUrl(next);
    }
  };

  const removeWellKnownSite = (site: string) => {
    const updated: SkillMarketSettings = {
      ...marketSettings,
      wellKnownSites: marketSettings.wellKnownSites.filter((s) => s !== site),
    };
    setMarketSettings(updated);
    saveSkillMarketSettings(updated);
  };

  const updateMarketSettings = (next: SkillMarketSettings) => {
    saveSkillMarketSettings(next);
    setMarketSettings(next);
    setMarketCursor(undefined);
    setMarketAccumulated([]);
  };

  // 第一页失败时 query key 没变，光把 offset 设回 0 什么都不会发生，要显式重新请求
  const retrySkillsSh = () => {
    if (skillsShQuery.length < 2) {
      void refreshPopularSkillsSh();
      return;
    }
    setAccumulated([]);
    if (skillsShOffset === 0) {
      void refetchSkillsSh();
    } else {
      setSkillsShOffset(0);
    }
  };

  const refreshMarket = () => {
    setMarketCursor(undefined);
    setMarketAccumulated([]);
    setMarketForceRefresh(true);
    void refetchMarket();
  };

  // ─── 已安装 / 目录名占用 ────────────────────────────────────────────
  const installedById = useMemo(() => {
    const map = new Map<string, InstalledSkill>();
    for (const skill of installedSkills) {
      map.set(skill.id, skill);
    }
    return map;
  }, [installedSkills]);

  const installedByKey = useMemo(() => {
    const map = new Map<string, InstalledSkill>();
    for (const skill of installedSkills) {
      map.set(
        installedKey(
          skill.directory,
          skill.repoOwner,
          skill.repoName,
          skill.repoHost,
        ),
        skill,
      );
    }
    return map;
  }, [installedSkills]);

  const installedByDir = useMemo(() => {
    const map = new Map<string, InstalledSkill>();
    for (const skill of installedSkills) {
      map.set(skill.directory.toLowerCase(), skill);
    }
    return map;
  }, [installedSkills]);

  const enabledAppCount = (skill: InstalledSkill) =>
    visibleAppIds.filter((app) => skill.apps[app]).length;

  const sourceLabel = (skill: InstalledSkill) =>
    skill.repoOwner && skill.repoName
      ? `${skill.repoOwner}/${skill.repoName}`
      : t("skillsPage.source.local");

  // ─── 行数据 ─────────────────────────────────────────────────────────
  const repoRows: DiscoverRow[] = useMemo(
    () =>
      (discoverable ?? []).map((skill) => ({
        key: skill.key,
        name: skill.name,
        directory: skill.directory,
        description: skill.description,
        repoOwner: skill.repoOwner,
        repoName: skill.repoName,
        skill,
      })),
    [discoverable],
  );

  // 同一仓库里同名但路径不同的行：在仓库名后显示仓库内相对路径，按全部行计算避免搜索时闪烁。
  const ambiguousRowKeys = useMemo(() => {
    const groups = new Map<string, string[]>();
    for (const row of repoRows) {
      const id =
        `${row.skill.repoHost || "github.com"}/${row.repoOwner}/${row.repoName}:${row.name}`.toLowerCase();
      groups.set(id, [...(groups.get(id) ?? []), row.key]);
    }
    const result = new Set<string>();
    for (const keys of groups.values()) {
      if (keys.length > 1) keys.forEach((key) => result.add(key));
    }
    return result;
  }, [repoRows]);

  const isSkillsShSearching = skillsShQuery.length >= 2;
  const popularSkillsSh = popularSkillsShResult?.skills ?? [];
  const popularSkillsShFallback = popularSkillsShResult?.fromFallback === true;

  const toSkillsShRow = (item: SkillsShDiscoverableSkill): DiscoverRow => ({
    key: item.key,
    name: item.name,
    directory: item.directory,
    description: "",
    repoOwner: item.repoOwner,
    repoName: item.repoName,
    installs: item.installs > 0 ? item.installs : undefined,
    skill: {
      key: item.key,
      name: item.name,
      description: "",
      directory: item.directory,
      repoOwner: item.repoOwner,
      repoName: item.repoName,
      repoBranch: item.repoBranch,
      readmeUrl: item.readmeUrl,
    },
  });

  const skillsShRows: DiscoverRow[] = useMemo(
    () =>
      (isSkillsShSearching ? accumulated : popularSkillsSh).map(toSkillsShRow),
    [accumulated, isSkillsShSearching, popularSkillsSh],
  );

  const marketRows: DiscoverRow[] = useMemo(
    () =>
      marketAccumulated.map((item) => ({
        key: item.key,
        name: item.name,
        directory: item.directory,
        description: item.description,
        repoOwner: item.publisher || item.source,
        repoName: item.source,
        installs: item.installs,
        stars: item.stars,
        version: item.version,
        category: item.category,
        tags: item.tags,
        updatedAt: item.updatedAt,
        verified: item.verified,
        audited: item.audited,
        marketSource: item.source,
        marketplaceSkill: item,
        skill: {
          key: item.key,
          name: item.name,
          description: item.description,
          directory: item.directory,
          repoOwner: item.publisher || item.source,
          repoName: item.source,
          repoBranch: item.version || "main",
          readmeUrl: item.detailUrl,
        },
      })),
    [marketAccumulated],
  );

  const statusOf = (row: DiscoverRow) => {
    const byId = installedById.get(row.key);
    if (byId) return { kind: "installed" as const, skill: byId };
    const installed = installedByKey.get(
      installedKey(
        row.directory,
        row.repoOwner,
        row.repoName,
        row.skill.repoHost,
      ),
    );
    if (installed) return { kind: "installed" as const, skill: installed };
    const dir = row.directory.split(/[/\\]/).pop()?.toLowerCase() ?? "";
    const owner = installedByDir.get(dir);
    if (owner) return { kind: "conflict" as const, skill: owner };
    return { kind: "available" as const };
  };

  const normalizedQuery = query.trim().toLowerCase();
  const visibleRows = isSkillsSh
    ? isSkillsShSearching || !normalizedQuery
      ? skillsShRows
      : skillsShRows.filter((row) =>
          [row.name, row.directory, `${row.repoOwner}/${row.repoName}`].some(
            (value) => value?.toLowerCase().includes(normalizedQuery),
          ),
        )
    : isExternalMarket
      ? effectiveSource === "well_known" && normalizedQuery
        ? marketRows.filter((row) =>
            [row.name, row.directory, row.description, row.repoOwner].some(
              (value) => value?.toLowerCase().includes(normalizedQuery),
            ),
          )
        : marketRows
      : repoRows.filter((row) => {
          if (
            statusFilter === "uninstalled" &&
            statusOf(row).kind !== "available"
          )
            return false;
          if (!normalizedQuery) return true;
          return [
            row.name,
            row.directory,
            row.description,
            `${row.repoOwner}/${row.repoName}`,
          ].some((value) => value?.toLowerCase().includes(normalizedQuery));
        });

  // 卡片网格虚拟化：按容器宽度自动切换 1/2 列，按行实际高度动态测量以完整展示简介与元数据
  const listScrollRef = useRef<HTMLDivElement>(null);
  const [columns, setColumns] = useState(2);
  useEffect(() => {
    const el = listScrollRef.current;
    if (!el) return;
    const syncColumns = (width: number) => {
      if (width > 0) {
        setColumns(width < 680 ? 1 : 2);
      }
    };
    syncColumns(el.clientWidth);
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? el.clientWidth;
      syncColumns(width);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const gridRowCount = Math.ceil(visibleRows.length / columns);
  const rowVirtualizer = useVirtualizer({
    count: gridRowCount,
    getScrollElement: () => listScrollRef.current,
    estimateSize: () => 188,
    gap: 12,
    measureElement: (el) => {
      const h = el.getBoundingClientRect().height;
      return h > 0 ? h : 188;
    },
    getItemKey: (rowIndex) => {
      const start = rowIndex * columns;
      const keys: string[] = [];
      for (let offset = 0; offset < columns; offset += 1) {
        const row = visibleRows[start + offset];
        if (row) keys.push(row.key);
      }
      return `${columns}:${keys.join("|") || rowIndex}`;
    },
    overscan: 4,
  });

  // ─── 安装 ───────────────────────────────────────────────────────────
  const names = (apps: AppId[]) =>
    apps.map((app) => APP_DISPLAY_NAME[app]).join(t("mcpPage.listSeparator"));

  const handleInstall = async (row: DiscoverRow) => {
    if (installing.has(row.key)) return;
    setInstalling((prev) => new Set(prev).add(row.key));
    setFailed((prev) => {
      const next = { ...prev };
      delete next[row.key];
      return next;
    });
    try {
      const { failures } = await installTo(async (firstApp) => [
        row.marketplaceSkill
          ? await installMarketplaceMutation.mutateAsync({
              skill: row.marketplaceSkill,
              currentApp: firstApp,
              apiKey: activeMarketApiKey,
            })
          : await installMutation.mutateAsync({
              skill: row.skill,
              currentApp: firstApp,
            }),
      ]);
      toast.success(
        t(
          installTargets.length
            ? "skillsPage.toast.installed"
            : "skillsPage.toast.savedToLibrary",
          {
            name: row.name,
            apps: names(installTargets),
          },
        ),
        { closeButton: true },
      );
      if (failures.length) {
        onEnableFailures(failures);
        toast.warning(
          t("skillsPage.toast.enableFailed", {
            apps: names(failures.map((failure) => failure.app)),
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      const { title, description } = formatSkillError(
        message,
        t,
        "skills.installFailed",
      );
      setFailed((prev) => ({ ...prev, [row.key]: description || title }));
    } finally {
      setInstalling((prev) => {
        const next = new Set(prev);
        next.delete(row.key);
        return next;
      });
    }
  };

  const reload = () => {
    void refreshDiscoverable();
    void refetchRepos();
  };

  // ─── 渲染 ───────────────────────────────────────────────────────────
  const installToLabel =
    installTargets.length === 0
      ? t("skillsPage.installTo.libraryOnly")
      : installTargets.length <= 2
        ? names(installTargets)
        : t("skillsPage.installTo.many", {
            first: APP_DISPLAY_NAME[installTargets[0]],
            count: installTargets.length,
          });

  const loadingList = isSkillsSh
    ? isSkillsShSearching
      ? (loadingSkillsSh || fetchingSkillsSh) && accumulated.length === 0
      : (loadingPopularSkillsSh || fetchingPopularSkillsSh) &&
        popularSkillsSh.length === 0
    : isExternalMarket
      ? marketEnabled &&
        (loadingMarket || fetchingMarket) &&
        marketAccumulated.length === 0
      : loadingDiscoverable || (fetchingDiscoverable && !discoverable?.length);

  const hasMoreSkillsSh =
    isSkillsSh &&
    isSkillsShSearching &&
    skillsShResult &&
    accumulated.length < skillsShResult.totalCount;

  const marketNextCursor = isExternalMarket
    ? marketResult?.nextCursor
    : undefined;
  const marketAttribution = isExternalMarket
    ? marketResult?.attribution
    : undefined;

  return {
    t,
    i18n,
    setSource: handleSourceChange,
    query,
    setQuery: handleQueryChange,
    statusFilter,
    setStatusFilter,
    skillsShQuery,
    setSkillsShOffset,
    accumulated,
    installing,
    failed,
    discoverable,
    fetchingDiscoverable,
    discoverError,
    discoverErrorValue,
    repoFailures,
    repos,
    fetchingSkillsSh: isSkillsShSearching
      ? fetchingSkillsSh
      : fetchingPopularSkillsSh,
    skillsShError: isSkillsShSearching ? skillsShError : popularSkillsShError,
    popularSkillsShFallback,
    refreshPopularSkillsSh,
    setRepoEnabled,
    effectiveSource,
    isSkillsSh,
    isExternalMarket,
    enabledRepos,
    submitSkillsSh: submitRemoteSearch,
    retrySkillsSh,
    enabledAppCount,
    sourceLabel,
    repoRows,
    ambiguousRowKeys,
    statusOf,
    normalizedQuery,
    visibleRows,
    columns,
    listScrollRef,
    rowVirtualizer,
    names,
    handleInstall,
    reload,
    installToLabel,
    loadingList,
    hasMoreSkillsSh,
    // External marketplaces
    marketQuery,
    marketCursor,
    setMarketCursor,
    marketNextCursor,
    marketAttribution,
    fetchingMarket,
    marketError,
    marketErrorValue,
    refreshMarket,
    marketSettings,
    updateMarketSettings,
    wellKnownInput,
    setWellKnownInput,
    wellKnownUrl,
    submitWellKnownSite,
    removeWellKnownSite,
  };
}

export type SkillDiscovery = ReturnType<typeof useSkillDiscovery>;
