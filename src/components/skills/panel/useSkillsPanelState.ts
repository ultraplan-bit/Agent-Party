import { useEffect, useMemo, useRef, useState } from "react";
import { useDelayedFlag } from "@/hooks/useDelayedFlag";
import { useTranslation } from "react-i18next";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  type InstalledSkill,
  type SkillUpdateInfo,
  useBulkToggleSkillApp,
  useCheckSkillUpdates,
  useDeleteSkillBackup,
  useImportSkillsFromApps,
  useImportSkillsFromLocalPaths,
  useInstallSkillFromMdFile,
  useInstallSkillsFromZip,
  useInstalledSkills,
  useMissingSkills,
  useRefreshLocalSkillMetadata,
  useRemoveMissingSkills,
  useRestoreSkillBackup,
  useScanUnmanagedSkills,
  useSkillBackups,
  useToggleSkillApp,
  useUninstallSkill,
  useUpdateSkill,
  useUpdateSkillTags,
} from "@/hooks/useSkills";
import type { LocalScannedSkill } from "@/lib/api/skills";
import {
  collectTagCounts,
  matchesSelectedTags,
} from "@/components/resources/ResourceTagFilterBar";
import type { AppId } from "@/lib/api/types";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { useSkillsResync } from "../useSkillsResync";
import { useSkillInstallTargets } from "../useSkillInstallTargets";
import { APP_IDS_WITH } from "@/config/appSpecs";
import {
  SkillsView,
  StatusFilter,
  WriteFailure,
  ConfirmState,
  UnifiedSkillsPanelProps,
} from "./types";
function isEditableTarget(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target instanceof HTMLTextAreaElement) return true;
  if (target instanceof HTMLInputElement) {
    return (
      target.type !== "checkbox" &&
      target.type !== "radio" &&
      target.value !== ""
    );
  }
  return false;
}
export function useSkillsPanelState({
  agentApp,
  libraryOnly = false,
  initialView = "installed",
  onInteractionBlockedChange,
  onNavigationBlockedChange,
}: UnifiedSkillsPanelProps) {
  const { t, i18n } = useTranslation();
  const visibleAppIds = useVisibleAppIds(APP_IDS_WITH.skills);
  const appIds = useMemo(
    () => (agentApp ? [agentApp] : visibleAppIds),
    [agentApp, visibleAppIds],
  );
  const installTargetOptions = useMemo(
    () =>
      agentApp
        ? { defaultTargets: [agentApp], persist: false }
        : libraryOnly
          ? { fixedTargets: [] as const }
          : undefined,
    [agentApp, libraryOnly],
  );
  const { targets, setTargets, installTo } = useSkillInstallTargets(
    appIds,
    installTargetOptions,
  );

  const [view, setView] = useState<SkillsView>(initialView);
  // 「发现」段第一次打开后就一直挂着（隐藏而不卸载），来回切不再重新加载仓库列表
  const [discoverMounted, setDiscoverMounted] = useState(
    initialView === "discover",
  );
  useEffect(() => {
    if (view === "discover") setDiscoverMounted(true);
  }, [view]);
  const [discoverQuery, setDiscoverQuery] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedStatusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const statusFilter =
    selectedStatusFilter.startsWith("app:") &&
    !appIds.includes(selectedStatusFilter.slice(4) as (typeof appIds)[number])
      ? "all"
      : selectedStatusFilter;
  const [sourceFilter, setSourceFilter] = useState("all");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [editingTagsSkillId, setEditingTagsSkillId] = useState<string | null>(
    null,
  );
  const [batchTagsOpen, setBatchTagsOpen] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [batchMode, setBatchMode] = useState(false);
  const [usageId, setUsageId] = useState<string | null>(null);
  const [fails, setFails] = useState<Record<string, WriteFailure>>({});
  const [confirm, setConfirm] = useState<ConfirmState | null>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [localFolderImport, setLocalFolderImport] = useState<{
    folderPath: string;
    skills: LocalScannedSkill[];
  } | null>(null);
  const [restoreOpen, setRestoreOpen] = useState(false);
  const [storageOpen, setStorageOpen] = useState(false);
  const [repoManagerOpen, setRepoManagerOpen] = useState(false);
  const [dismissedUnmanaged, setDismissedUnmanaged] = useState<number | null>(
    null,
  );
  const [dismissedMissing, setDismissedMissing] = useState<number | null>(null);
  /** 关掉的是哪一次检查的「仓库没读到」横幅（按检查时间记） */
  const [dismissedRepoFailAt, setDismissedRepoFailAt] = useState<number | null>(
    null,
  );
  const [highlightId, setHighlightId] = useState<string | null>(null);
  const [writePending, setWritePending] = useState(false);
  const [isUpdatingMany, setIsUpdatingMany] = useState(false);
  // 更新进度：确认框点完就关，进度显示在搜索框旁的按钮上
  const [updateProgress, setUpdateProgress] = useState<{
    done: number;
    total: number;
  } | null>(null);
  const writeLockRef = useRef(false);
  const checkUpdatesLockRef = useRef(false);

  const {
    data: skills,
    isLoading,
    isError,
    error: loadError,
    refetch,
  } = useInstalledSkills();
  // 列表先用数据库快照渲染；本地元数据在后台线程刷新，有新结果时才刷新列表。
  // 独立 query 让开关/安装引起的列表失效不再重复扫描 SSOT 目录（issue #7848）。
  useRefreshLocalSkillMetadata();
  const {
    data: skillBackups = [],
    refetch: refetchSkillBackups,
    isFetching: isFetchingSkillBackups,
  } = useSkillBackups();
  const deleteBackupMutation = useDeleteSkillBackup();
  const toggleAppMutation = useToggleSkillApp();
  const bulkToggleAppMutation = useBulkToggleSkillApp();
  const uninstallMutation = useUninstallSkill();
  const { data: missingIds } = useMissingSkills();
  const removeMissingMutation = useRemoveMissingSkills();
  const restoreBackupMutation = useRestoreSkillBackup();
  // 进入页面时静默扫描一次「本机已有但未管理」的 Skill
  const { data: unmanagedSkills, refetch: scanUnmanaged } =
    useScanUnmanagedSkills({ enabled: true });
  const importMutation = useImportSkillsFromApps();
  const importLocalPathsMutation = useImportSkillsFromLocalPaths();
  const installFromZipMutation = useInstallSkillsFromZip();
  const installFromMdMutation = useInstallSkillFromMdFile();
  const {
    data: updateCheck,
    refetch: checkUpdates,
    isFetching: isCheckingUpdates,
    dataUpdatedAt: updatesCheckedAt,
  } = useCheckSkillUpdates();
  const skillUpdates = updateCheck?.updates;
  const updateRepoFailures = updateCheck?.failures ?? [];
  const updateSkillMutation = useUpdateSkill();
  const updateTagsMutation = useUpdateSkillTags();
  const {
    resync: resyncToApps,
    isPending: resyncPending,
    canResync,
  } = useSkillsResync();

  const mutationPending =
    deleteBackupMutation.isPending ||
    toggleAppMutation.isPending ||
    bulkToggleAppMutation.isPending ||
    uninstallMutation.isPending ||
    removeMissingMutation.isPending ||
    restoreBackupMutation.isPending ||
    importMutation.isPending ||
    importLocalPathsMutation.isPending ||
    installFromZipMutation.isPending ||
    installFromMdMutation.isPending ||
    updateSkillMutation.isPending ||
    updateTagsMutation.isPending ||
    isUpdatingMany;
  const dialogOpen =
    importOpen ||
    localFolderImport !== null ||
    restoreOpen ||
    confirm !== null ||
    repoManagerOpen ||
    editingTagsSkillId !== null ||
    batchTagsOpen;
  const navigationBlocked =
    writePending || mutationPending || dialogOpen || usageId !== null;
  const interactionBlocked = navigationBlocked || isCheckingUpdates;
  // 外观上的禁用晚 300ms 才出现：点一个格子写得很快时不让整页按钮闪一下变灰。
  // 写入本身仍由写锁（writeLockRef / interactionBlocked）拦着。
  const controlsDisabled = useDelayedFlag(interactionBlocked);

  useEffect(() => {
    onInteractionBlockedChange?.(interactionBlocked);
  }, [interactionBlocked, onInteractionBlockedChange]);

  useEffect(() => {
    onNavigationBlockedChange?.(navigationBlocked);
  }, [navigationBlocked, onNavigationBlockedChange]);

  useEffect(
    () => () => {
      onInteractionBlockedChange?.(false);
      onNavigationBlockedChange?.(false);
    },
    [onInteractionBlockedChange, onNavigationBlockedChange],
  );

  const beginWrite = (allowOpenDialog = false) => {
    if (
      checkUpdatesLockRef.current ||
      isCheckingUpdates ||
      writeLockRef.current ||
      mutationPending ||
      (!allowOpenDialog && dialogOpen)
    ) {
      return false;
    }
    writeLockRef.current = true;
    setWritePending(true);
    return true;
  };

  const endWrite = () => {
    writeLockRef.current = false;
    setWritePending(false);
  };

  const listSeparator = t("mcpPage.listSeparator");
  const names = (apps: AppId[]) =>
    apps.map((app) => APP_DISPLAY_NAME[app]).join(listSeparator);
  const noun = t("skillsPage.noun");
  const installedSkills = skills ?? [];
  const usageSkill = installedSkills.find((skill) => skill.id === usageId);
  const editingTagsSkill = editingTagsSkillId
    ? (installedSkills.find((skill) => skill.id === editingTagsSkillId) ?? null)
    : null;
  useEffect(() => {
    if (usageId && !isLoading && !isError && !usageSkill) setUsageId(null);
  }, [usageId, usageSkill, isLoading, isError]);
  useEffect(() => {
    if (editingTagsSkillId && !isLoading && !isError && !editingTagsSkill) {
      setEditingTagsSkillId(null);
    }
  }, [editingTagsSkillId, editingTagsSkill, isLoading, isError]);

  // ─── 更新 ───────────────────────────────────────────────────────────
  const applicableSkillUpdates = useMemo(() => {
    const installedIds = new Set(installedSkills.map((skill) => skill.id));
    return (skillUpdates ?? []).filter((update) => installedIds.has(update.id));
  }, [skillUpdates, installedSkills]);

  const updatesMap = useMemo(() => {
    const map: Record<string, SkillUpdateInfo> = {};
    for (const update of applicableSkillUpdates) map[update.id] = update;
    return map;
  }, [applicableSkillUpdates]);

  const lastCheckedText = useMemo(() => {
    if (!updatesCheckedAt) return "";
    const minutes = Math.floor((Date.now() - updatesCheckedAt) / 60_000);
    if (minutes < 1) return t("skillsPage.justNow");
    try {
      const rtf = new Intl.RelativeTimeFormat(i18n.language, {
        numeric: "auto",
      });
      return minutes < 60
        ? rtf.format(-minutes, "minute")
        : rtf.format(-Math.floor(minutes / 60), "hour");
    } catch {
      return "";
    }
  }, [updatesCheckedAt, i18n.language, t]);

  // ─── 来源 / 筛选 ────────────────────────────────────────────────────
  const sourceKey = (skill: InstalledSkill) =>
    skill.repoOwner && skill.repoName
      ? `repo:${skill.repoOwner}/${skill.repoName}`
      : "local";

  const sourceLabel = (key: string) =>
    key === "local" ? t("skillsPage.source.local") : key.slice(5);

  const sourceOptions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const skill of installedSkills) {
      const key = sourceKey(skill);
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return [...counts.entries()].sort(([a], [b]) => {
      if (a === "local") return 1;
      if (b === "local") return -1;
      return a.localeCompare(b);
    });
  }, [installedSkills]);

  const tagOptions = useMemo(
    () => collectTagCounts(installedSkills),
    [installedSkills],
  );
  const activeTags = useMemo(() => {
    const valid = new Set(tagOptions.map((item) => item.tag));
    return selectedTags.filter((tag) => valid.has(tag));
  }, [selectedTags, tagOptions]);
  const toggleTag = (tag: string) => {
    setSelectedTags((prev) =>
      prev.includes(tag) ? prev.filter((item) => item !== tag) : [...prev, tag],
    );
  };
  const clearTags = () => setSelectedTags([]);

  const enabledCount = (skill: InstalledSkill) =>
    appIds.filter((app) => skill.apps[app]).length;

  const normalizedQuery = searchQuery.trim().toLocaleLowerCase();
  const filteredSkills = useMemo(() => {
    return installedSkills.filter((skill) => {
      if (statusFilter === "updates" && !updatesMap[skill.id]) return false;
      if (statusFilter === "none" && enabledCount(skill) > 0) return false;
      if (statusFilter.startsWith("app:")) {
        const app = statusFilter.slice(4) as AppId;
        if (!skill.apps[app]) return false;
      }
      if (sourceFilter !== "all" && sourceKey(skill) !== sourceFilter) {
        return false;
      }
      if (!matchesSelectedTags(skill.tags, activeTags)) {
        return false;
      }
      if (!normalizedQuery) return true;
      return [
        skill.name,
        skill.id,
        skill.description,
        skill.directory,
        ...(skill.tags ?? []),
        skill.repoOwner,
        skill.repoName,
        skill.repoOwner && skill.repoName
          ? `${skill.repoOwner}/${skill.repoName}`
          : undefined,
      ].some((value) => value?.toLocaleLowerCase().includes(normalizedQuery));
    });
  }, [
    appIds,
    installedSkills,
    statusFilter,
    sourceFilter,
    activeTags,
    normalizedQuery,
    updatesMap,
  ]);

  // 「可更新」筛选下把最后一个也更新完：回到全部，免得停在空表上
  const nApplicableUpdates = applicableSkillUpdates.length;
  const prevUpdatesRef = useRef(nApplicableUpdates);
  useEffect(() => {
    if (
      prevUpdatesRef.current > 0 &&
      nApplicableUpdates === 0 &&
      statusFilter === "updates"
    ) {
      setStatusFilter("all");
    }
    prevUpdatesRef.current = nApplicableUpdates;
  }, [nApplicableUpdates, statusFilter]);

  // 已经不在列表里的勾选自动丢掉
  useEffect(() => {
    if (selected.size === 0) return;
    const ids = new Set(installedSkills.map((skill) => skill.id));
    const next = new Set([...selected].filter((id) => ids.has(id)));
    if (next.size !== selected.size) setSelected(next);
  }, [installedSkills, selected]);

  // 从「发现」跳回来时定位到那一行
  useEffect(() => {
    if (!highlightId || view !== "installed") return;
    const row = document.getElementById(`sk-row-${highlightId}`);
    row?.scrollIntoView?.({ block: "center" });
    row?.focus?.({ preventScroll: true });
  }, [highlightId, view]);

  // 在「发现」段按 Escape 回到「已安装」
  useEffect(() => {
    if (view !== "discover") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.body.style.overflow === "hidden") return;
      if (isEditableTarget(event.target)) return;
      event.preventDefault();
      setView("installed");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view]);

  const showInstalled = (skillId: string) => {
    setSearchQuery("");
    setStatusFilter("all");
    setSourceFilter("all");
    setSelectedTags([]);
    setView("installed");
    setHighlightId(skillId);
  };

  const missingIdSet = useMemo(() => new Set(missingIds), [missingIds]);
  const missingSkills = installedSkills.filter((skill) =>
    missingIdSet.has(skill.id),
  );
  const nMissing = missingSkills.length;

  // ─── 渲染：页头 ─────────────────────────────────────────────────────
  const nInstalled = installedSkills.length;
  const nUpdates = applicableSkillUpdates.length;
  const nUnmanaged = unmanagedSkills?.length ?? 0;
  const loadOk = !isLoading && !isError;
  const selectionActive = selected.size > 0;
  const showUnmanagedBanner =
    nUnmanaged > 0 && dismissedUnmanaged !== nUnmanaged && nInstalled > 0;
  const showUpdateRepoFailBanner =
    updateRepoFailures.length > 0 && dismissedRepoFailAt !== updatesCheckedAt;
  const showMissingBanner = nMissing > 0 && dismissedMissing !== nMissing;
  const showNotices =
    showUnmanagedBanner || showUpdateRepoFailBanner || showMissingBanner;
  const showInstalledToolbar = loadOk && nInstalled > 0;

  const removeMissingTargets =
    confirm?.kind === "removeMissing"
      ? installedSkills.filter((skill) => confirm.ids.includes(skill.id))
      : [];
  const uninstallTargets =
    confirm?.kind === "uninstall"
      ? installedSkills.filter((skill) => confirm.ids.includes(skill.id))
      : [];
  const nUninstallMissing = uninstallTargets.filter((skill) =>
    missingIdSet.has(skill.id),
  ).length;
  return {
    agentApp,
    libraryOnly,
    appIds,
    targets,
    setTargets,
    installTo,
    view,
    setView,
    discoverMounted,
    setDiscoverMounted,
    discoverQuery,
    setDiscoverQuery,
    searchQuery,
    setSearchQuery,
    selectedStatusFilter,
    setStatusFilter,
    statusFilter,
    sourceFilter,
    setSourceFilter,
    tagOptions,
    activeTags,
    toggleTag,
    clearTags,
    editingTagsSkillId,
    setEditingTagsSkillId,
    editingTagsSkill,
    batchTagsOpen,
    setBatchTagsOpen,
    selected,
    setSelected,
    batchMode,
    setBatchMode,
    usageId,
    setUsageId,
    fails,
    setFails,
    confirm,
    setConfirm,
    importOpen,
    setImportOpen,
    localFolderImport,
    setLocalFolderImport,
    restoreOpen,
    setRestoreOpen,
    storageOpen,
    setStorageOpen,
    repoManagerOpen,
    setRepoManagerOpen,
    dismissedUnmanaged,
    setDismissedUnmanaged,
    dismissedRepoFailAt,
    setDismissedRepoFailAt,
    highlightId,
    setHighlightId,
    writePending,
    setWritePending,
    isUpdatingMany,
    setIsUpdatingMany,
    updateProgress,
    setUpdateProgress,
    writeLockRef,
    checkUpdatesLockRef,
    skills,
    isLoading,
    isError,
    loadError,
    refetch,
    skillBackups,
    refetchSkillBackups,
    isFetchingSkillBackups,
    deleteBackupMutation,
    toggleAppMutation,
    bulkToggleAppMutation,
    uninstallMutation,
    removeMissingMutation,
    restoreBackupMutation,
    unmanagedSkills,
    scanUnmanaged,
    importMutation,
    importLocalPathsMutation,
    installFromZipMutation,
    installFromMdMutation,
    updateCheck,
    checkUpdates,
    isCheckingUpdates,
    updatesCheckedAt,
    skillUpdates,
    updateRepoFailures,
    updateSkillMutation,
    updateTagsMutation,
    resyncToApps,
    resyncPending,
    canResync,
    mutationPending,
    dialogOpen,
    navigationBlocked,
    interactionBlocked,
    controlsDisabled,
    beginWrite,
    endWrite,
    listSeparator,
    names,
    noun,
    installedSkills,
    usageSkill,
    applicableSkillUpdates,
    updatesMap,
    lastCheckedText,
    sourceKey,
    sourceLabel,
    sourceOptions,
    enabledCount,
    normalizedQuery,
    filteredSkills,
    nApplicableUpdates,
    prevUpdatesRef,
    showInstalled,
    nInstalled,
    nUpdates,
    nUnmanaged,
    missingIdSet,
    missingSkills,
    nMissing,
    setDismissedMissing,
    loadOk,
    selectionActive,
    showUnmanagedBanner,
    showUpdateRepoFailBanner,
    showMissingBanner,
    showNotices,
    showInstalledToolbar,
    removeMissingTargets,
    uninstallTargets,
    nUninstallMissing,
  };
}
export type SkillsPanelState = ReturnType<typeof useSkillsPanelState>;
