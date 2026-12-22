import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { SURFACE_CARD_CLASS, WIDE_CONTAINER_CLASS } from "@/lib/layout";
import {
  ChartColumn,
  Clock,
  Loader2,
  RefreshCw,
  RotateCcw,
  Settings2,
  X,
} from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { HelpTip } from "@/components/ui/help-tip";
import { PageTabs } from "@/components/ui/page-tabs";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  SegmentThumb,
  useSlidingIndicator,
} from "@/components/ui/sliding-indicator";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import {
  KNOWN_APP_TYPES,
  type AppTypeFilter,
  type LogStatusFilter,
  type UsageBucketDrilldown,
  type UsageRangePreset,
  type UsageRangeSelection,
} from "@/types/usage";
import {
  usageKeys,
  useRequestLogs,
  useSessionUsageLastSync,
  useUsageModelOptions,
  useUsageProviderOptions,
} from "@/lib/query/usage";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { useUsageEventBridge } from "@/hooks/useUsageEventBridge";
import { useUsageAutoRefresh } from "@/hooks/useUsageAutoRefresh";
import { usageApi } from "@/lib/api/usage";
import { getUsageRangePresetLabel, resolveUsageRange } from "@/lib/usageRange";
import { cn } from "@/lib/utils";
import { UsageHero } from "./UsageHero";
import { UsageTrendChart } from "./UsageTrendChart";
import { RequestLogTable } from "./RequestLogTable";
import { ProviderStatsTable } from "./ProviderStatsTable";
import { ModelStatsTable } from "./ModelStatsTable";
import { PricingConfigPanel } from "./PricingConfigPanel";
import { RequestDetailPanel } from "./RequestDetailPanel";
import { UsageSettingsSheet } from "./UsageSettingsSheet";
import { resolveRequestLogColumns } from "./requestLogColumns";
import type { UsageDisplaySettings } from "@/types";
import { UsageDateRangePicker } from "./UsageDateRangePicker";
import { UsageHeatmap } from "./UsageHeatmap";
import {
  LOG_PAGE_SIZES,
  type LogPageSize,
  USAGE_CHOICE_KEYS,
  USAGE_METRICS,
  type UsageMetric,
  readRememberedChoice,
  useRememberedChoice,
  writeRememberedChoice,
} from "./rememberedChoice";
import {
  fmtInt,
  formatRelativeTime,
  getLocaleFromLanguage,
  resolveTrendChartType,
  type TrendChartType,
} from "./format";
import { UsageLogToolbar, UsageScopeMenu } from "./UsageFilterMenus";
import { useElementWidth } from "./usageTable";

// 用量页打开时扫描会话日志的间隔；旧版存过的「关」(0) 等无效值回落到默认
const DEFAULT_REFRESH_INTERVAL_MS = 60000;
const REFRESH_INTERVAL_OPTIONS_MS = [5000, 10000, 30000, 60000] as const;
type RefreshIntervalOption = (typeof REFRESH_INTERVAL_OPTIONS_MS)[number];

const isRefreshIntervalOption = (
  value: number | undefined,
): value is RefreshIntervalOption =>
  REFRESH_INTERVAL_OPTIONS_MS.includes(value as RefreshIntervalOption);

const normalizeRefreshInterval = (value: number | undefined) =>
  isRefreshIntervalOption(value) ? value : DEFAULT_REFRESH_INTERVAL_MS;

// 页签只放数据视图；显示和定价设置在「用量设置」抽屉里
type UsageTab = "logs" | "providers" | "models";
const TABS: UsageTab[] = ["logs", "providers", "models"];
/** 记住的时间范围只认预设：自定义的起止日期过几天就不是用户想看的了，选自定义时不改记下的预设 */
const REMEMBERED_RANGE_PRESETS: UsageRangePreset[] = [
  "today",
  "1d",
  "7d",
  "14d",
  "30d",
  "all",
];

/**
 * 手动「立即同步」的时间，离开页面再回来也还在。后端也会记下最近一次扫描（后台定时和
 * 手动都算）完成的时间，页头取两者中较新的；这里留着是为了点完同步立刻显示「刚刚」。
 */
let lastManualSessionSyncAt: number | null = null;

/** 测试用：重置模块级的上次同步时间。 */
export function resetUsageSyncClockForTests() {
  lastManualSessionSyncAt = null;
}

/** 每 30 秒重渲染一次，让「N 分钟前同步」跟着走。 */
function useMinuteTicker() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

const LOG_PAGE_SIZE_OPTIONS = LOG_PAGE_SIZES.map(Number);

interface UsageDashboardProps {
  refreshIntervalMs?: number;
  onRefreshIntervalChange?: (next: number) => Promise<boolean> | boolean | void;
  sessionAutoSyncEnabled?: boolean;
  /** 设置还没读出来时为 false：此时 sessionAutoSyncEnabled 只是默认值，不能据此扫描 */
  settingsReady?: boolean;
  onSessionAutoSyncEnabledChange?: (
    next: boolean,
  ) => Promise<boolean> | boolean | void;
  /** 从应用页「查看此应用的用量」进入时带上的应用筛选 */
  initialAppType?: AppTypeFilter;
  /** 「数据来源」里的「修改记录请求用量」：打开设置 → 本地路由 */
  onOpenRoutingSettings?: () => void;
  /** 金额显示币种与汇率（设备级设置） */
  usageDisplay?: UsageDisplaySettings;
  onUsageDisplayChange?: (
    next: UsageDisplaySettings,
  ) => Promise<boolean> | boolean | void;
}

/**
 * 用量统计全局页：页头 → macOS 分段工具栏 → 概览面板（指标条 + 应用分布 + 趋势图 / 热力图）→ 明细面板（请求日志 / 供应商 / 模型）。
 */
export function UsageDashboard({
  refreshIntervalMs: savedRefreshIntervalMs,
  onRefreshIntervalChange,
  sessionAutoSyncEnabled = true,
  settingsReady = true,
  onSessionAutoSyncEnabledChange,
  initialAppType = "all",
  onOpenRoutingSettings,
  usageDisplay,
  onUsageDisplayChange,
}: UsageDashboardProps = {}) {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const [range, setRange] = useState<UsageRangeSelection>(() => ({
    preset: readRememberedChoice(
      USAGE_CHOICE_KEYS.range,
      REMEMBERED_RANGE_PRESETS,
      "today",
    ),
  }));
  // 点击趋势柱 / 热力图格子临时下钻某时间桶：只作用在下方明细面板，上方图表保留完整上下文并高亮选中桶
  const [bucketDrilldown, setBucketDrilldown] =
    useState<UsageBucketDrilldown | null>(null);

  const applyRange = (next: UsageRangeSelection) => {
    setRange(next);
    setBucketDrilldown(null);
    if (next.preset !== "custom") {
      writeRememberedChoice(USAGE_CHOICE_KEYS.range, next.preset);
    }
  };
  const filterApps = useVisibleAppIds(KNOWN_APP_TYPES);
  const [selectedAppType, setAppType] = useState<AppTypeFilter>(initialAppType);
  const appType =
    selectedAppType === "all" || filterApps.includes(selectedAppType)
      ? selectedAppType
      : "all";
  const [providerName, setProviderName] = useState<string | undefined>(
    undefined,
  );
  const [model, setModel] = useState<string | undefined>(undefined);
  const [statusCode, setStatusCode] = useState<number | undefined>(undefined);
  const [statusFilter, setStatusFilter] = useState<LogStatusFilter | undefined>(
    undefined,
  );
  const [logSearch, setLogSearch] = useState("");

  // 请求日志显示哪些列在工具栏里改，这里只按设置画
  const logColumns = resolveRequestLogColumns(usageDisplay?.requestLogColumns);
  const [tab, setTab] = useRememberedChoice<UsageTab>(
    USAGE_CHOICE_KEYS.tab,
    TABS,
    "logs",
  );
  // 指标条选中的指标，也是趋势图 / 热力图画的指标
  const [metric, setMetric] = useRememberedChoice<UsageMetric>(
    USAGE_CHOICE_KEYS.trendMetric,
    USAGE_METRICS,
    "tokens",
  );
  // 趋势图样式的乐观态：支持图表右上角 1 次点击快切并写回设备设置
  const savedChartType = resolveTrendChartType(usageDisplay);
  const [chartType, setChartType] = useState<TrendChartType>(savedChartType);
  useEffect(() => setChartType(savedChartType), [savedChartType]);
  const handleChartTypeChange = async (next: TrendChartType) => {
    if (next === chartType) return;
    const prev = chartType;
    setChartType(next);
    if (onUsageDisplayChange) {
      const saved = await onUsageDisplayChange({
        ...usageDisplay,
        trendChartType: next,
      });
      if (saved === false) setChartType(prev);
    }
  };

  // 请求日志每页几条：记在本机；页签计数的查询也用它，和表格合并成一次请求
  const [logPageSizeChoice, setLogPageSizeChoice] =
    useRememberedChoice<LogPageSize>(
      USAGE_CHOICE_KEYS.logPageSize,
      LOG_PAGE_SIZES,
      "20",
    );
  const logPageSize = Number(logPageSizeChoice);
  // 定价对话框：抽屉里、成本未定价徽标和空状态都能打开
  const [pricingOpen, setPricingOpen] = useState(false);
  const [refreshIntervalMs, setRefreshIntervalMs] = useState(() =>
    normalizeRefreshInterval(savedRefreshIntervalMs),
  );
  const [detailRequestId, setDetailRequestId] = useState<string | null>(null);
  const [visibleLogIds, setVisibleLogIds] = useState<string[]>([]);
  const handleVisibleLogIdsChange = useCallback((ids: string[]) => {
    setVisibleLogIds((prev) =>
      prev.length === ids.length && prev.every((id, i) => id === ids[i])
        ? prev
        : ids,
    );
  }, []);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [showRebuildConfirm, setShowRebuildConfirm] = useState(false);
  const [rebuildingCodex, setRebuildingCodex] = useState(false);
  const [syncingSession, setSyncingSession] = useState(false);
  const [lastManualSyncAt, setLastManualSyncAt] = useState(
    lastManualSessionSyncAt,
  );
  const { data: lastScanAt } = useSessionUsageLastSync({
    refetchInterval: false,
  });
  const { syncSessionUsage } = useUsageAutoRefresh({
    refreshIntervalMs,
    sessionAutoSyncEnabled,
    paused: rebuildingCodex || !settingsReady,
    // 预设范围和「结束于现在」的自定义范围都随时间移动，没有新用量也要定时重算
    rollingRange: range.preset !== "custom" || !!range.liveEndTime,
  });
  const lastSyncAt = Math.max(lastManualSyncAt ?? 0, lastScanAt ?? 0) || null;
  const [containerRef, measuredWidth] = useElementWidth<HTMLDivElement>();
  const now = useMinuteTicker();

  // 测量不到（测试环境）按宽窗口排
  const width = measuredWidth || 1000;
  const compact = width < 720;

  useEffect(() => {
    setRefreshIntervalMs(normalizeRefreshInterval(savedRefreshIntervalMs));
  }, [savedRefreshIntervalMs]);

  useEffect(() => {
    setAppType(initialAppType);
    setProviderName(undefined);
    setModel(undefined);
    setBucketDrilldown(null);
  }, [initialAppType]);

  // 切应用时清掉下游筛选，避免留下一个在新范围内查无数据的"幽灵"组合；
  // 切供应商同理清掉模型（模型选项随供应商级联）。
  const changeAppType = (next: AppTypeFilter) => {
    setAppType(next);
    if (next !== appType) {
      setProviderName(undefined);
      setModel(undefined);
    }
  };
  // 供应商和模型一次选定（级联菜单）
  const [scopeMenuOpen, setScopeMenuOpen] = useState(false);
  const pickScope = (
    nextProvider: string | undefined,
    nextModel: string | undefined,
  ) => {
    setProviderName(nextProvider);
    setModel(nextModel);
    setScopeMenuOpen(false);
  };

  // 从供应商 / 模型统计行点击直达该维度的请求日志
  const drillToProviderLogs = (name: string) => {
    setProviderName(name);
    setModel(undefined);
    setTab("logs");
  };
  const drillToModelLogs = (name: string) => {
    setModel(name);
    setTab("logs");
  };

  const hasActiveFilters =
    appType !== "all" ||
    providerName != null ||
    model != null ||
    statusCode != null ||
    statusFilter != null ||
    logSearch.trim().length > 0 ||
    bucketDrilldown != null;

  const resetAllFilters = () => {
    setAppType("all");
    setProviderName(undefined);
    setModel(undefined);
    setStatusCode(undefined);
    setStatusFilter(undefined);
    setLogSearch("");
    setBucketDrilldown(null);
  };

  // 后端写入新日志时 emit `usage-log-recorded`，立刻 invalidate 所有 usage 查询
  useUsageEventBridge();

  const changeRefreshInterval = async (next: number) => {
    const normalized = normalizeRefreshInterval(next);
    const previous = refreshIntervalMs;
    setRefreshIntervalMs(normalized);
    try {
      const saved = await onRefreshIntervalChange?.(normalized);
      if (saved === false) {
        setRefreshIntervalMs(previous);
      }
    } catch (error) {
      console.error(
        "[UsageDashboard] Failed to persist refresh interval",
        error,
      );
      setRefreshIntervalMs(previous);
    }
  };

  const rebuildCodexUsage = async () => {
    if (!filterApps.includes("codex")) return;
    setShowRebuildConfirm(false);
    setRebuildingCodex(true);
    try {
      const result = await usageApi.rebuildCodexUsage();
      await queryClient.invalidateQueries({ queryKey: usageKeys.all });
      const message = t("usage.rebuildCodex.completed", {
        imported: result.imported,
        errors: result.errors.length,
        suspected: result.suspectedDuplicates,
        deferred: result.deferredFiles,
      });
      if (result.errors.length > 0 || result.deferredFiles > 0) {
        toast.warning(message);
      } else {
        toast.success(message);
      }
    } catch (error) {
      toast.error(t("usage.rebuildCodex.failed", { error: String(error) }));
    } finally {
      setRebuildingCodex(false);
    }
  };

  const runManualSessionSync = async () => {
    setSyncingSession(true);
    try {
      const result = await syncSessionUsage();
      await queryClient.invalidateQueries({ queryKey: usageKeys.all });
      lastManualSessionSyncAt = Date.now();
      setLastManualSyncAt(lastManualSessionSyncAt);
      const message = t("usage.sessionSync.syncCompleted", {
        imported: result.imported,
        files: result.filesScanned,
        errors: result.errors.length,
      });
      if (result.errors.length > 0) {
        toast.warning(message);
      } else {
        toast.success(message);
      }
    } catch (error) {
      toast.error(t("usage.sessionSync.syncFailed", { error: String(error) }));
    } finally {
      setSyncingSession(false);
    }
  };

  const language = i18n.resolvedLanguage || i18n.language || "en";
  const locale = getLocaleFromLanguage(language);
  const resolvedRange = useMemo(() => resolveUsageRange(range), [range]);
  const rangeLabel = useMemo(() => {
    if (range.preset !== "custom") {
      return getUsageRangePresetLabel(range.preset, t);
    }
    const startStr = new Date(resolvedRange.startDate * 1000).toLocaleString(
      locale,
    );
    if (range.liveEndTime) {
      return `${startStr} → ${t("usage.liveEndTimeNow", "现在")}`;
    }
    const endStr = new Date(resolvedRange.endDate * 1000).toLocaleString(
      locale,
    );
    return `${startStr} - ${endStr}`;
  }, [locale, range, resolvedRange.endDate, resolvedRange.startDate, t]);

  // 下方明细区时间范围：点击图表时间桶下钻时收窄到该桶，否则跟顶部范围走
  const detailRange = useMemo<UsageRangeSelection>(
    () =>
      bucketDrilldown
        ? {
            preset: "custom",
            customStartDate: bucketDrilldown.startDate,
            customEndDate: bucketDrilldown.endDate,
          }
        : range,
    [bucketDrilldown, range],
  );

  // 所有查询均不轮询；使用轻量 options 查询替代重型 stats 查询（跳过首字中位数扫描）
  const refetch = {
    refetchInterval: false as const,
  };
  const { data: providerOptionsData } = useUsageProviderOptions(
    range,
    { appType },
    refetch,
  );
  // 有没有任何用量（不分时间范围）：一条都没有时显示空状态
  const { data: allTimeSummary } = useQuery({
    queryKey: [...usageKeys.all, "all-time-summary"],
    queryFn: () => usageApi.getUsageSummary(),
    staleTime: 60_000,
    refetchInterval: refetch.refetchInterval,
  });
  const isEmpty = allTimeSummary != null && allTimeSummary.totalRequests === 0;

  const providerOptions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of providerOptionsData ?? []) {
      counts.set(item.name, (counts.get(item.name) ?? 0) + item.count);
    }
    // 数据刷新后选中项可能掉出列表（如改了时间范围）；补回去保证用户看得见、能清除
    if (providerName && !counts.has(providerName)) counts.set(providerName, 0);
    return Array.from(counts, ([name, count]) => ({ name, count })).sort(
      (a, b) => b.count - a.count,
    );
  }, [providerOptionsData, providerName]);

  // ── 页头 ─────────────────────────────────────────────────────────────
  const syncedLabel = useMemo(() => {
    if (lastSyncAt == null) return undefined;
    const minutes = Math.max(0, Math.floor((now - lastSyncAt) / 60_000));
    return minutes < 1
      ? t("usage.syncStatus.justNow")
      : t("usage.syncStatus.minutesAgo", { count: minutes });
  }, [lastSyncAt, now, t]);
  const syncButtonLabel = syncingSession
    ? t("usage.syncStatus.syncing")
    : (syncedLabel ?? t("usage.sessionSync.syncNow"));
  const drawerSyncedLabel =
    lastSyncAt == null
      ? undefined
      : t("usage.sources.lastSynced", {
          time: formatRelativeTime(lastSyncAt, t, now),
        });

  const headerActions = (
    <div className="flex h-8 shrink-0 items-stretch overflow-hidden rounded-control border border-border-strong bg-surface">
      <HoverTip
        content={
          sessionAutoSyncEnabled
            ? t("usage.syncStatus.tip")
            : t("usage.syncStatus.tipOff")
        }
      >
        <button
          type="button"
          className="inline-flex items-center gap-1.5 whitespace-nowrap pe-3 ps-2.5 text-body font-medium tabular-nums text-fg-1 transition-colors hover:bg-subtle focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring disabled:text-fg-2"
          disabled={syncingSession}
          onClick={() => void runManualSessionSync()}
        >
          <RefreshCw
            aria-hidden="true"
            className={cn(
              "h-3.5 w-3.5 text-fg-2",
              syncingSession && "motion-safe:animate-spin",
            )}
          />
          {syncButtonLabel}
        </button>
      </HoverTip>
      <HoverTip content={t("usage.settings.title")}>
        <button
          type="button"
          aria-label={t("usage.settings.title")}
          className="inline-flex w-8 items-center justify-center border-s border-border text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          onClick={() => setSettingsOpen(true)}
        >
          <Settings2 aria-hidden="true" className="h-3.5 w-3.5" />
        </button>
      </HoverTip>
    </div>
  );

  // ── 筛选行 ───────────────────────────────────────────────────────────
  const rangeIndicator = useSlidingIndicator<HTMLDivElement>(
    '[aria-pressed="true"]',
    range.preset,
  );
  const appFilterIndicator = useSlidingIndicator<HTMLDivElement>(
    '[aria-pressed="true"]',
    appType,
  );
  const chipClass = (pressed: boolean) =>
    cn(
      "relative inline-flex h-[26px] shrink-0 items-center gap-1.5 whitespace-nowrap rounded-[5px] px-2 text-body transition-colors duration-150",
      pressed
        ? "font-semibold text-fg-1"
        : "font-medium text-fg-2 hover:text-fg-1",
    );

  // macOS 风格工具栏：时间范围分段直达 + 自定义日历按钮 + 应用图标分段 + 供应商/模型级联 + 下钻胶囊/重置
  const filterRow = (
    <div
      className={cn(
        WIDE_CONTAINER_CLASS,
        "flex min-h-12 shrink-0 flex-wrap items-center gap-2 py-2",
      )}
    >
      <div className="flex shrink-0 items-center gap-1.5">
        <div
          ref={rangeIndicator.ref}
          role="group"
          aria-label={t("usage.timeRange")}
          className="relative flex h-8 shrink-0 items-center gap-0.5 rounded-[8px] border border-border-strong bg-surface p-[2px]"
        >
          <SegmentThumb
            rect={rangeIndicator.rect}
            animate={rangeIndicator.animate}
            className="rounded-[5px] bg-subtle shadow-none"
          />
          {REMEMBERED_RANGE_PRESETS.map((preset) => {
            const pressed = range.preset === preset;
            return (
              <button
                key={preset}
                type="button"
                aria-pressed={pressed}
                className={cn(chipClass(pressed), "px-2.5 text-caption")}
                onClick={() => applyRange({ preset })}
              >
                {getUsageRangePresetLabel(preset, t)}
              </button>
            );
          })}
        </div>
        <UsageDateRangePicker
          selection={range}
          triggerLabel={rangeLabel}
          triggerVariant="attached"
          onApply={applyRange}
        />
      </div>
      <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-border" />
      <div
        ref={appFilterIndicator.ref}
        role="group"
        aria-label={t("usage.appFilter.label")}
        className="relative flex h-8 shrink-0 items-center gap-0.5 rounded-[8px] border border-border-strong bg-surface p-[2px]"
      >
        <SegmentThumb
          rect={appFilterIndicator.rect}
          animate={appFilterIndicator.animate}
          className="rounded-[5px] bg-subtle shadow-none"
        />
        <button
          type="button"
          aria-pressed={appType === "all"}
          className={chipClass(appType === "all")}
          onClick={() => changeAppType("all")}
        >
          {t("usage.appFilter.all")}
        </button>
        {/* 应用只露图标，名字放悬停提示和 aria-label */}
        {filterApps.map((app) => (
          <HoverTip key={app} content={APP_DISPLAY_NAME[app]}>
            <button
              type="button"
              aria-pressed={appType === app}
              aria-label={APP_DISPLAY_NAME[app]}
              className={cn(
                chipClass(appType === app),
                "w-[30px] justify-center px-0",
              )}
              onClick={() => changeAppType(app)}
            >
              <AppGlyph
                app={app}
                size={16}
                badgeClassName={appType === app ? "bg-subtle" : "bg-surface"}
              />
            </button>
          </HoverTip>
        ))}
      </div>
      <UsageScopeMenu
        range={range}
        appType={appType}
        providerName={providerName}
        model={model}
        providerOptions={providerOptions}
        locale={locale}
        open={scopeMenuOpen}
        onOpenChange={setScopeMenuOpen}
        onPick={pickScope}
      />
      {bucketDrilldown && (
        <span className="inline-flex h-7 items-center gap-1.5 rounded-full border border-action-border bg-action-soft/60 pe-1.5 ps-2.5 text-caption font-medium tabular-nums text-action-text">
          <Clock aria-hidden="true" className="h-3 w-3 shrink-0" />
          <span>{bucketDrilldown.label}</span>
          <button
            type="button"
            aria-label={t("usage.drilldown.clear", {
              defaultValue: "清除时段钻取",
            })}
            onClick={() => setBucketDrilldown(null)}
            className="inline-flex h-4 w-4 items-center justify-center rounded-full hover:bg-action-soft"
          >
            <X className="h-3 w-3" />
          </button>
        </span>
      )}
      {hasActiveFilters && (
        <Button
          type="button"
          variant="quiet"
          size="compact"
          onClick={resetAllFilters}
          className="gap-1 text-caption text-fg-2 hover:text-fg-1"
        >
          <RotateCcw aria-hidden="true" className="h-3 w-3" />
          {t("usage.filters.reset", { defaultValue: "重置" })}
        </Button>
      )}
    </div>
  );

  // ── 明细面板 ─────────────────────────────────────────────────────────
  const scopedAppType = appType === "all" ? undefined : appType;
  const trimmedLogSearch = logSearch.trim() || undefined;

  // 页签计数走轻量查询：日志复用表格查询；供应商 / 模型只查轻量 options（完全跳过首字中位数扫描），
  // 只有真正切换到对应页签时才加载完整的 ProviderStatsTable / ModelStatsTable。
  const logCount = useRequestLogs({
    filters: {
      appType: scopedAppType,
      providerName,
      model,
      statusCode,
      statusFilter,
      search: trimmedLogSearch,
    },
    range: detailRange,
    page: 0,
    pageSize: logPageSize,
    options: refetch,
  });
  const providerCount = useUsageProviderOptions(
    detailRange,
    { appType, providerName, model },
    refetch,
  );
  const modelCount = useUsageModelOptions(
    detailRange,
    { appType, providerName, model },
    refetch,
  );
  const tabCount: Record<UsageTab, number | undefined> = {
    logs: logCount.data?.total,
    providers: providerCount.data?.length,
    models: modelCount.data?.length,
  };
  const tabLabel: Record<UsageTab, string> = {
    logs: t("usage.requestLogs"),
    providers: t("usage.tabs.providers"),
    models: t("usage.tabs.models"),
  };

  const tabTrailing =
    tab === "logs" ? (
      <UsageLogToolbar
        statusCode={statusCode}
        onStatusCodeChange={setStatusCode}
        statusFilter={statusFilter}
        onStatusFilterChange={setStatusFilter}
        search={logSearch}
        onSearchChange={setLogSearch}
        usageDisplay={usageDisplay}
        onUsageDisplayChange={onUsageDisplayChange}
      />
    ) : null;

  const detailPanel = (
    <section
      aria-label={t("usage.tabs.label")}
      className={cn(
        "flex shrink-0 flex-col overflow-hidden",
        SURFACE_CARD_CLASS,
      )}
    >
      <PageTabs<UsageTab>
        aria-label={t("usage.tabs.label")}
        className="h-11 pe-2 ps-4"
        items={TABS.map((id) => ({
          value: id,
          label: (
            <span className="inline-flex items-center gap-1.5">
              {tabLabel[id]}
              {tabCount[id] != null && (
                <span className="rounded-[4px] bg-subtle px-1.5 text-caption font-medium tabular-nums text-fg-3">
                  {fmtInt(tabCount[id], locale)}
                </span>
              )}
            </span>
          ),
        }))}
        value={tab}
        onValueChange={setTab}
        idPrefix="usage-tab"
        controls="usage-tabpanel"
        trailing={tabTrailing}
      />
      <div
        role="tabpanel"
        id="usage-tabpanel"
        aria-labelledby={`usage-tab-${tab}`}
      >
        {tab === "logs" && (
          <RequestLogTable
            range={detailRange}
            appType={appType}
            providerName={providerName}
            model={model}
            statusCode={statusCode}
            statusFilter={statusFilter}
            search={trimmedLogSearch}
            selectedRequestId={detailRequestId}
            onVisibleRequestIdsChange={handleVisibleLogIdsChange}
            refreshIntervalMs={0}
            onOpenDetail={setDetailRequestId}
            columns={logColumns}
            pageSize={logPageSize}
            pageSizeOptions={LOG_PAGE_SIZE_OPTIONS}
            onPageSizeChange={(size) =>
              setLogPageSizeChoice(String(size) as LogPageSize)
            }
          />
        )}
        {tab === "providers" && (
          <ProviderStatsTable
            range={detailRange}
            appType={appType}
            providerName={providerName}
            model={model}
            refreshIntervalMs={0}
            onSelectProvider={drillToProviderLogs}
          />
        )}
        {tab === "models" && (
          <ModelStatsTable
            range={detailRange}
            appType={appType}
            providerName={providerName}
            model={model}
            refreshIntervalMs={0}
            onSelectModel={drillToModelLogs}
          />
        )}
      </div>
    </section>
  );

  // 概览面板：指标条和图表是同一块面，点指标换图表画的指标
  const overviewPanel = (
    <section className={cn("shrink-0 overflow-hidden", SURFACE_CARD_CLASS)}>
      <UsageHero
        range={range}
        appType={scopedAppType}
        providerName={providerName}
        model={model}
        refreshIntervalMs={0}
        compact={compact}
        metric={metric}
        onMetricChange={setMetric}
        onSelectApp={changeAppType}
        onOpenPricing={() => setPricingOpen(true)}
      />
      {/* 「全部」看长期分布用热力图；24 小时到 30 天这类短范围用趋势图 */}
      {range.preset === "all" ? (
        <UsageHeatmap
          metric={metric}
          appType={appType}
          providerName={providerName}
          model={model}
          refreshIntervalMs={0}
          selectedBucketKey={bucketDrilldown?.xKey ?? null}
          onSelectBucket={setBucketDrilldown}
        />
      ) : (
        <UsageTrendChart
          range={range}
          metric={metric}
          appType={appType}
          providerName={providerName}
          model={model}
          refreshIntervalMs={0}
          chartType={chartType}
          onChartTypeChange={
            onUsageDisplayChange
              ? (next) => void handleChartTypeChange(next)
              : undefined
          }
          selectedBucketKey={bucketDrilldown?.xKey ?? null}
          onSelectBucket={setBucketDrilldown}
        />
      )}
    </section>
  );

  const body = isEmpty ? (
    <div className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto scroll-stable px-6 pb-6">
      <div className="mt-16 flex max-w-[440px] flex-col items-center gap-3 text-center">
        <span
          aria-hidden="true"
          className="flex h-11 w-11 items-center justify-center rounded-full bg-subtle text-fg-2"
        >
          <ChartColumn className="h-5 w-5" strokeWidth={1.5} />
        </span>
        <div className="flex flex-col gap-1">
          <p className="m-0 text-section text-fg-1">{t("usage.empty.title")}</p>
          <p className="m-0 text-body text-fg-2">{t("usage.empty.body")}</p>
        </div>
        <Button
          type="button"
          variant="neutral"
          size="regular"
          disabled={syncingSession}
          onClick={() => void runManualSessionSync()}
        >
          {syncingSession && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          {t("usage.sessionSync.syncNow")}
        </Button>
        <Button
          type="button"
          variant="quiet"
          size="regular"
          onClick={() => setPricingOpen(true)}
        >
          {t("usage.empty.configurePricing")}
        </Button>
      </div>
    </div>
  ) : (
    <div
      id="main-content"
      className="min-h-0 flex-1 overflow-y-auto scroll-stable"
    >
      <div
        className={cn(WIDE_CONTAINER_CLASS, "flex flex-col gap-6 pb-8 pt-1")}
      >
        {overviewPanel}
        {detailPanel}
      </div>
    </div>
  );

  return (
    <div ref={containerRef} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <AppPageHeader
        icon={<ChartColumn className="h-5 w-5" strokeWidth={1.5} />}
        title={t("nav.usage")}
        titleExtra={
          <HelpTip title={t("nav.usage")}>{t("usage.subtitle")}</HelpTip>
        }
        actions={headerActions}
      />
      {filterRow}
      {body}

      <RequestDetailPanel
        requestId={detailRequestId}
        onClose={() => setDetailRequestId(null)}
        requestIds={visibleLogIds}
        onSelectRequest={setDetailRequestId}
      />
      <UsageSettingsSheet
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        sessionAutoSyncEnabled={sessionAutoSyncEnabled}
        onSessionAutoSyncEnabledChange={(value) =>
          void onSessionAutoSyncEnabledChange?.(value)
        }
        syncedLabel={drawerSyncedLabel}
        syncing={syncingSession}
        onSyncNow={() => void runManualSessionSync()}
        onOpenRoutingSettings={onOpenRoutingSettings}
        rebuildingCodex={rebuildingCodex}
        onRebuildCodex={() => setShowRebuildConfirm(true)}
        refreshIntervalMs={refreshIntervalMs}
        refreshIntervalOptions={REFRESH_INTERVAL_OPTIONS_MS}
        onRefreshIntervalChange={(next) => void changeRefreshInterval(next)}
        usageDisplay={usageDisplay}
        onUsageDisplayChange={onUsageDisplayChange}
        onOpenPricing={() => setPricingOpen(true)}
      />
      {/* 定价是二级页不是模态框：新增 / 编辑定价的编辑页也是 FullScreenPanel，
          放进模态框会被压在遮罩下、点不到 */}
      <FullScreenPanel
        isOpen={pricingOpen}
        title={t("usage.tabs.pricing")}
        onClose={() => setPricingOpen(false)}
      >
        <PricingConfigPanel />
      </FullScreenPanel>
      <ConfirmDialog
        isOpen={showRebuildConfirm && filterApps.includes("codex")}
        title={t("usage.rebuildCodex.confirmTitle")}
        message={t("usage.rebuildCodex.confirmMessage")}
        confirmText={t("usage.rebuildCodex.confirmAction")}
        // 重建前会自动备份数据库，可从备份恢复：不算不可撤销，不用红色确认键
        variant="info"
        zIndex="top"
        onConfirm={() => void rebuildCodexUsage()}
        onCancel={() => setShowRebuildConfirm(false)}
      />
    </div>
  );
}
