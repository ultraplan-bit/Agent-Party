import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  useDiscoverableSkills,
  useDiscoverableSkillsFailures,
  useInstallSkill,
  useInstalledSkills,
  usePopularSkillsSh,
  useRefreshDiscoverableSkills,
  useRefreshPopularSkillsSh,
  useSearchSkillsSh,
  useSkillRepos,
} from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import type {
  InstalledSkill,
  SkillsShDiscoverableSkill,
} from "@/lib/api/skills";
import { formatSkillError } from "@/lib/errors/skillErrorParser";
import { useSkillRepoActions } from "./useSkillRepoActions";
import {
  ROW_HEIGHT,
  SKILLSSH_PAGE_SIZE,
  installedKey,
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
  const enabledRepos = repos.filter((repo) => repo.enabled);

  const {
    data: popularSkillsShResult,
    isLoading: loadingPopularSkillsSh,
    isFetching: fetchingPopularSkillsSh,
    isError: popularSkillsShError,
  } = usePopularSkillsSh(isSkillsSh);
  const refreshPopularSkillsSh = useRefreshPopularSkillsSh();

  const handleQueryChange = (next: string) => {
    setQuery(next);
    if (!next.trim() && skillsShQuery !== "") {
      setSkillsShQuery("");
      setSkillsShOffset(0);
      setAccumulated([]);
    }
  };

  const submitSkillsSh = () => {
    const trimmed = query.trim();
    if (trimmed.length < 2) return;
    if (trimmed === skillsShQuery && skillsShOffset === 0) return;
    setSkillsShOffset(0);
    setAccumulated([]);
    setSkillsShQuery(trimmed);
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

  // ─── 已安装 / 目录名占用 ────────────────────────────────────────────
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

  const statusOf = (row: DiscoverRow) => {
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

  // 列表虚拟化：几个仓库加起来上千行，只渲染可视区域和前后各几行（每行固定 56）
  const listScrollRef = useRef<HTMLDivElement>(null);
  const rowVirtualizer = useVirtualizer({
    count: visibleRows.length,
    getScrollElement: () => listScrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    getItemKey: (index) => visibleRows[index]?.key ?? index,
    overscan: 8,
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
        await installMutation.mutateAsync({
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
    : loadingDiscoverable || (fetchingDiscoverable && !discoverable?.length);

  const hasMoreSkillsSh =
    isSkillsSh &&
    isSkillsShSearching &&
    skillsShResult &&
    accumulated.length < skillsShResult.totalCount;
  return {
    t,
    i18n,
    setSource,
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
    enabledRepos,
    submitSkillsSh,
    retrySkillsSh,
    enabledAppCount,
    sourceLabel,
    repoRows,
    ambiguousRowKeys,
    statusOf,
    normalizedQuery,
    visibleRows,
    listScrollRef,
    rowVirtualizer,
    names,
    handleInstall,
    reload,
    installToLabel,
    loadingList,
    hasMoreSkillsSh,
  };
}

export type SkillDiscovery = ReturnType<typeof useSkillDiscovery>;
