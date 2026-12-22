import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { Activity, BarChart3, Loader2 } from "lucide-react";
import { useUsageTrends } from "@/lib/query/usage";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import {
  getLocaleFromLanguage,
  parseFiniteNumber,
  resolveTrendChartType,
  type TrendChartType,
} from "./format";
import { resolveUsageRange } from "@/lib/usageRange";
import type {
  UsageBucketDrilldown,
  UsageRangeSelection,
} from "@/types/usage";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import { useSettingsQuery } from "@/lib/query";
import { UsageTooltipCard } from "./UsageTooltipCard";
import type { UsageMetric } from "./rememberedChoice";

interface UsageTrendChartProps {
  range: UsageRangeSelection;
  /** 画哪个指标：由上方指标条选 */
  metric: UsageMetric;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
  /** 覆盖或同步外部图表样式（提供 onChartTypeChange 时右上角展示柱/线快切） */
  chartType?: TrendChartType;
  onChartTypeChange?: (next: TrendChartType) => void;
  /** 当前下钻选中的时间桶 xKey */
  selectedBucketKey?: string | null;
  /** 点击某根柱子 / 曲线点下钻到该时间桶 */
  onSelectBucket?: (bucket: UsageBucketDrilldown | null) => void;
}

export interface UsageTrendStatLike {
  date: string;
  requestCount?: number;
  totalInputTokens: number;
  totalOutputTokens: number;
  totalCacheCreationTokens: number;
  totalCacheReadTokens: number;
  totalCost: string | number;
}

export interface UsageTrendChartPoint {
  /** Unique category key for Recharts — must not collide across years. */
  xKey: string;
  rawDate: string;
  /** Short tick label shown on the X axis. */
  label: string;
  /** Fuller label used by the tooltip. */
  tooltipLabel: string;
  hour: number;
  inputTokens: number;
  outputTokens: number;
  cacheCreationTokens: number;
  cacheReadTokens: number;
  /** 请求数（「请求」指标） */
  requests: number;
  /** 真实消耗 Tokens = 新增输入 + 输出 + 缓存写入 + 缓存命中（和指标卡同口径） */
  tokens: number;
  cost: number | null;
  /** 缓存命中率（0–1）= 缓存命中 ÷（新增输入 + 缓存写入 + 缓存命中），和指标条同口径；没有输入时为 null */
  hitRate: number | null;
}

/** 缓存命中率（0–1）；分母（新增输入 + 缓存写入 + 缓存命中）为 0 时没有意义，返回 null */
export function hitRateOf(stat: UsageTrendStatLike): number | null {
  const cacheable =
    stat.totalInputTokens +
    stat.totalCacheCreationTokens +
    stat.totalCacheReadTokens;
  return cacheable > 0 ? stat.totalCacheReadTokens / cacheable : null;
}

/**
 * 命中率 Y 轴的下限：命中率通常都在 90% 以上，从 0 画起柱子几乎一样高。
 * 取这批数据的最低值，往下再留半个「最低值到 100%」的距离（至少 2 个百分点）当余量，
 * 再向下取整到 5% 的整数档；上限固定 100%。没有数据、或算出来低于 50% 时从 0 画。Exported for unit tests.
 */
export function hitRateAxisFloor(rates: (number | null)[]): number {
  const known = rates.filter((rate): rate is number => rate != null);
  if (known.length === 0) return 0;
  const min = Math.min(...known);
  const padded = min - Math.max((1 - min) / 2, 0.02);
  // 加一点容差：0.95 * 20 在浮点下是 18.999…，直接取整会多掉一档
  const floor = Math.floor(padded * 20 + 1e-9) / 20;
  // 数据本身跨度很大（最低值远低于 50%）时截断已无意义，照常从 0 画
  return floor < 0.5 ? 0 : floor;
}

/** Build chart rows from backend trend stats. Exported for unit tests. */
export function buildUsageTrendChartData(
  trends: UsageTrendStatLike[] | undefined,
  options: {
    isHourly: boolean;
    dateLocale: string;
    /** Inclusive range endpoints (unix seconds). Used to decide year labels. */
    startDate: number;
    endDate: number;
  },
): UsageTrendChartPoint[] {
  const { isHourly, dateLocale, startDate, endDate } = options;
  const startYear = new Date(startDate * 1000).getFullYear();
  const endYear = new Date(endDate * 1000).getFullYear();
  const spansMultipleYears = startYear !== endYear;
  // 按小时时刻度只写钟点（日期在标题和时间范围里已经有）；跨天的范围在 0 点那格写日期，标出换日
  const spansMultipleDays =
    new Date(startDate * 1000).toDateString() !==
    new Date(endDate * 1000).toDateString();

  return (
    trends?.map((stat) => {
      const pointDate = new Date(stat.date);
      const cost = parseFiniteNumber(stat.totalCost);
      // Prefer a stable unique key from the source timestamp / date string.
      // Falling back to ISO keeps categories unique even if the backend
      // returns sparse points that share the same local MM/DD across years.
      const xKey = stat.date;
      const tooltipLabel = isHourly
        ? pointDate.toLocaleString(dateLocale, {
            year: "numeric",
            month: "2-digit",
            day: "2-digit",
            hour: "2-digit",
            minute: "2-digit",
          })
        : pointDate.toLocaleDateString(dateLocale, {
            year: "numeric",
            month: "2-digit",
            day: "2-digit",
          });
      const label = isHourly
        ? spansMultipleDays && pointDate.getHours() === 0
          ? pointDate.toLocaleDateString(dateLocale, {
              month: "2-digit",
              day: "2-digit",
            })
          : pointDate.toLocaleTimeString(dateLocale, {
              hour: "2-digit",
              minute: "2-digit",
              hourCycle: "h23",
            })
        : spansMultipleYears
          ? pointDate.toLocaleDateString(dateLocale, {
              year: "2-digit",
              month: "2-digit",
              day: "2-digit",
            })
          : pointDate.toLocaleDateString(dateLocale, {
              month: "2-digit",
              day: "2-digit",
            });

      return {
        xKey,
        rawDate: stat.date,
        label,
        tooltipLabel,
        hour: pointDate.getHours(),
        inputTokens: stat.totalInputTokens,
        outputTokens: stat.totalOutputTokens,
        cacheCreationTokens: stat.totalCacheCreationTokens,
        cacheReadTokens: stat.totalCacheReadTokens,
        requests: stat.requestCount ?? 0,
        tokens:
          stat.totalInputTokens +
          stat.totalOutputTokens +
          stat.totalCacheCreationTokens +
          stat.totalCacheReadTokens,
        cost: cost ?? null,
        hitRate: hitRateOf(stat),
      };
    }) || []
  );
}

/** Resolve a tick label by the unique category key (not by filtered tick index). */
export function formatUsageTrendTickLabel(
  xKey: string,
  chartData: UsageTrendChartPoint[],
): string {
  const point = chartData.find((row) => row.xKey === xKey);
  return point?.label ?? xKey;
}

export interface UsageTrendTokenTickFormatter {
  format(value: number): string;
}

/**
 * 中日文的「万」「亿」各管四位数，5000万、2000亿 比英文的 50M、200B 宽一截，
 * 会把纵轴撑宽；这两段改写成 5千万、2千亿。
 */
function cjkThousandUnits(locale: string): Array<[number, string]> | null {
  if (locale === "zh-TW") {
    return [
      [1e11, "千億"],
      [1e7, "千萬"],
    ];
  }
  if (locale === "zh" || locale.startsWith("zh-")) {
    return [
      [1e11, "千亿"],
      [1e7, "千万"],
    ];
  }
  if (locale === "ja" || locale.startsWith("ja-")) {
    return [
      [1e11, "千億"],
      [1e7, "千万"],
    ];
  }
  return null;
}

export function createUsageTrendTokenTickFormatter(
  locale: string,
): UsageTrendTokenTickFormatter {
  // 不支持的语言统一退回英文，避免 Intl 隐式使用系统语言（例如中文单位）。
  locale = Intl.NumberFormat.supportedLocalesOf(locale)[0] ?? "en-US";
  const compact = new Intl.NumberFormat(locale, {
    notation: "compact",
    compactDisplay: "short",
    maximumFractionDigits: 1,
  });
  const units = cjkThousandUnits(locale);
  if (!units) return compact;
  const plain = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  return {
    format(value) {
      const abs = Math.abs(value);
      for (const [size, unit] of units) {
        if (abs < size || abs >= size * 10) continue;
        const scaled = Number((value / size).toFixed(1));
        // 9.96 千万这类进位到 10 的，交回原格式（9960万）
        if (Math.abs(scaled) < 10) return `${plain.format(scaled)}${unit}`;
      }
      return compact.format(value);
    },
  };
}

export function formatUsageTrendTokenTickLabel(
  value: unknown,
  formatter: UsageTrendTokenTickFormatter,
): string {
  const num = parseFiniteNumber(value);
  if (num == null) return "--";

  return formatter.format(num);
}

/** 计算被点击的趋势时间桶对应的 unix 秒级起止边界 */
function resolveBucketBounds(
  point: UsageTrendChartPoint,
  isHourly: boolean,
): UsageBucketDrilldown | null {
  const startMs = Date.parse(point.rawDate);
  if (!Number.isFinite(startMs)) return null;
  const startDate = Math.floor(startMs / 1000);
  let endDate: number;
  if (isHourly) {
    endDate = startDate + 3600 - 1;
  } else {
    const startLocal = new Date(startMs);
    const nextDay = new Date(
      startLocal.getFullYear(),
      startLocal.getMonth(),
      startLocal.getDate() + 1,
    );
    endDate = Math.floor(nextDay.getTime() / 1000) - 1;
  }
  return {
    startDate,
    endDate,
    label: point.tooltipLabel,
    xKey: point.xKey,
  };
}

const AXIS_TICK = { fill: "var(--text-3)", fontSize: 11 };

/**
 * 量容器宽度给图表用，不用 Recharts 的 ResponsiveContainer / responsive：它们在 ResizeObserver 回调里排一次异步渲染，
 * 侧栏开合时图表会按旧宽度多画一帧，右边缘先错位再跳回来。ResizeObserver 回调在绘制前执行，
 * 这里用 flushSync 当场按新宽度重画，屏幕上第一帧就是对的。
 */
function useContainerWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    setWidth(Math.round(el.getBoundingClientRect().width));
    const observer = new ResizeObserver(([entry]) => {
      const next = Math.round(entry.contentRect.width);
      flushSync(() => setWidth(next));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

export function UsageTrendChart({
  range,
  metric,
  appType,
  providerName,
  model,
  refreshIntervalMs,
  chartType: chartTypeOverride,
  onChartTypeChange,
  selectedBucketKey,
  onSelectBucket,
}: UsageTrendChartProps) {
  const { t, i18n } = useTranslation();
  const { moneyTick, rate } = useMoneyFormat();
  const gradientId = useId();
  // 柱形图 / 曲线面积图：支持直接由 props 切换，或回退到全局设置
  const { data: settings } = useSettingsQuery();
  const chartType =
    chartTypeOverride ?? resolveTrendChartType(settings?.usageDisplay);
  const { startDate, endDate } = resolveUsageRange(range);
  const { data: trends, isLoading } = useUsageTrends(
    range,
    { appType, providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );

  const durationSeconds = Math.max(endDate - startDate, 0);
  const isHourly = durationSeconds <= 24 * 60 * 60;
  const language = i18n.resolvedLanguage || i18n.language || "en";
  const dateLocale = getLocaleFromLanguage(language);
  const tokenTickFormatter = useMemo(
    () => createUsageTrendTokenTickFormatter(dateLocale),
    [dateLocale],
  );

  const chartData = useMemo(
    () =>
      buildUsageTrendChartData(trends, {
        isHourly,
        dateLocale,
        startDate,
        endDate,
      }),
    [trends, isHourly, dateLocale, startDate, endDate],
  );

  // 单指标：图只画指标条选中的那一个，单 Y 轴，标题跟着走；Tooltip 展示完整四维并高亮主指标。
  const metricLabel = {
    cost: t("usage.trend.cost"),
    requests: t("usage.trend.requestsLegend"),
    tokens: t("usage.trend.tokens"),
    hitRate: t("usage.cacheHitRate"),
  }[metric];

  const formatYTick = (value: unknown) => {
    if (metric === "cost") return moneyTick(value);
    // 下限常是 95% 这类，中间刻度会落在 97.5%，留一位小数
    if (metric === "hitRate")
      return `${+((Number(value) || 0) * 100).toFixed(1)}%`;
    return formatUsageTrendTokenTickLabel(value, tokenTickFormatter);
  };

  const hitRateFloor = useMemo(
    () => hitRateAxisFloor(chartData.map((point) => point.hitRate)),
    [chartData],
  );

  const Chart = chartType === "bar" ? BarChart : AreaChart;
  const [chartBoxRef, chartWidth] = useContainerWidth();
  // 成本先换算成显示币种再画，Y 轴才会按这个币种挑整齐的刻度。
  const dataKey =
    metric === "cost"
      ? (point: UsageTrendChartPoint) =>
          point.cost == null ? null : point.cost * rate
      : metric;

  const handlePointSelect = (point: UsageTrendChartPoint | undefined) => {
    if (!onSelectBucket || !point) return;
    if (selectedBucketKey === point.xKey) {
      onSelectBucket(null);
      return;
    }
    const bucket = resolveBucketBounds(point, isHourly);
    if (bucket) onSelectBucket(bucket);
  };

  const renderTooltip = ({ active, payload }: any) => {
    if (!active || !payload || payload.length === 0) return null;
    const point = payload[0]?.payload as UsageTrendChartPoint | undefined;
    if (!point) return null;
    return (
      <UsageTooltipCard
        heading={point.tooltipLabel || point.label}
        tokens={point.tokens}
        requests={point.requests}
        cost={point.cost}
        hitRate={point.hitRate}
        activeMetric={metric}
        hint={
          onSelectBucket
            ? selectedBucketKey === point.xKey
              ? t("usage.drilldown.clickToClear", {
                  defaultValue: "再次点击取消时段筛选",
                })
              : t("usage.drilldown.clickToFilter", {
                  defaultValue: "点击筛选该时段明细",
                })
            : undefined
        }
      />
    );
  };

  return (
    <section aria-labelledby="usage-trend-title" className="px-4 pb-3 pt-5">
      <div className="flex items-center justify-between gap-2">
        <h2
          id="usage-trend-title"
          className="m-0 min-h-7 whitespace-nowrap text-caption font-semibold leading-7 text-fg-2"
        >
          {t("usage.trend.titleMetric", {
            metric: metricLabel,
            granularity: isHourly
              ? t("usage.trend.hourly")
              : t("usage.trend.daily"),
          })}
        </h2>
        {onChartTypeChange && (
          <div
            role="group"
            aria-label={t("usage.display.trendChartType")}
            className="inline-flex h-7 items-center gap-0.5 rounded-[7px] border border-border bg-subtle/60 p-0.5"
          >
            <HoverTip content={t("usage.display.trendChartTypes.bar")}>
              <button
                type="button"
                aria-label={t("usage.display.trendChartTypes.bar")}
                aria-pressed={chartType === "bar"}
                onClick={() => onChartTypeChange("bar")}
                className={cn(
                  "inline-flex h-5 w-6 items-center justify-center rounded-[5px] transition-colors",
                  chartType === "bar"
                    ? "bg-surface text-fg-1 shadow-v7-sm"
                    : "text-fg-3 hover:text-fg-1",
                )}
              >
                <BarChart3 aria-hidden="true" className="h-3.5 w-3.5" />
              </button>
            </HoverTip>
            <HoverTip content={t("usage.display.trendChartTypes.area")}>
              <button
                type="button"
                aria-label={t("usage.display.trendChartTypes.area")}
                aria-pressed={chartType === "area"}
                onClick={() => onChartTypeChange("area")}
                className={cn(
                  "inline-flex h-5 w-6 items-center justify-center rounded-[5px] transition-colors",
                  chartType === "area"
                    ? "bg-surface text-fg-1 shadow-v7-sm"
                    : "text-fg-3 hover:text-fg-1",
                )}
              >
                <Activity aria-hidden="true" className="h-3.5 w-3.5" />
              </button>
            </HoverTip>
          </div>
        )}
      </div>

      <div
        ref={chartBoxRef}
        className={cn("mt-1 h-[144px] w-full", onSelectBucket && "cursor-pointer")}
      >
        {isLoading ? (
          <div className="flex h-full items-center justify-center">
            <Loader2 className="h-5 w-5 animate-spin text-fg-3" />
          </div>
        ) : (
          <Chart
            width={chartWidth}
            height={144}
            data={chartData}
            margin={{ top: 6, right: 0, left: 0, bottom: 0 }}
            onClick={(state: any) => {
              const idx =
                typeof state?.activeTooltipIndex === "number"
                  ? state.activeTooltipIndex
                  : -1;
              if (idx >= 0 && idx < chartData.length) {
                handlePointSelect(chartData[idx]);
              }
            }}
          >
            {chartType === "area" && (
              <defs>
                <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="0%"
                    stopColor="var(--chart-usage)"
                    stopOpacity={0.26}
                  />
                  <stop
                    offset="100%"
                    stopColor="var(--chart-usage)"
                    stopOpacity={0.01}
                  />
                </linearGradient>
              </defs>
            )}
            <CartesianGrid
              vertical={false}
              stroke="var(--chart-grid)"
              strokeDasharray="2 3"
              strokeWidth={1}
            />
            {/* 🔴 分类键必须是后端 RFC3339 桶时间戳（xKey），不能用显示文字，否则跨年错位 */}
            <XAxis
              dataKey="xKey"
              axisLine={false}
              tickLine={false}
              tick={AXIS_TICK}
              tickMargin={6}
              minTickGap={12}
              tickFormatter={(value) =>
                formatUsageTrendTickLabel(String(value), chartData)
              }
              allowDuplicatedCategory={false}
            />
            <YAxis
              width="auto"
              axisLine={false}
              tickLine={false}
              tick={AXIS_TICK}
              tickCount={3}
              domain={metric === "hitRate" ? [hitRateFloor, 1] : undefined}
              tickFormatter={formatYTick}
            />
            <Tooltip
              content={renderTooltip}
              cursor={
                chartType === "bar"
                  ? { fill: "var(--bg-subtle)", radius: 4 }
                  : { stroke: "var(--text-3)", strokeDasharray: "3 3" }
              }
            />
            {chartType === "bar" ? (
              <Bar
                dataKey={dataKey}
                name={metricLabel}
                fill="var(--chart-usage)"
                radius={[4, 4, 0, 0]}
                maxBarSize={36}
                isAnimationActive={false}
              >
                {chartData.map((entry) => {
                  const hasSelection = selectedBucketKey != null;
                  const isSelected = selectedBucketKey === entry.xKey;
                  return (
                    <Cell
                      key={entry.xKey}
                      fill={
                        isSelected ? "var(--action-bg)" : "var(--chart-usage)"
                      }
                      fillOpacity={hasSelection && !isSelected ? 0.32 : 1}
                    />
                  );
                })}
              </Bar>
            ) : (
              <Area
                type="monotone"
                dataKey={dataKey}
                name={metricLabel}
                stroke="var(--chart-usage)"
                strokeWidth={2}
                fill={`url(#${gradientId})`}
                fillOpacity={1}
                dot={chartData.length === 1 ? { r: 3 } : false}
                activeDot={{
                  r: 4,
                  stroke: "var(--bg-card)",
                  strokeWidth: 2,
                }}
                isAnimationActive={false}
              />
            )}
          </Chart>
        )}
      </div>
    </section>
  );
}
