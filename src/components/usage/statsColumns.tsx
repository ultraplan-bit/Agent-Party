import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDown, ArrowUp } from "lucide-react";
import { HelpTip } from "@/components/ui/help-tip";
import { cn } from "@/lib/utils";
import {
  fmtInt,
  formatFirstTokenSeconds,
  formatTokensPerSecond,
  getAggregateTokensPerSecond,
} from "./format";
import { usageTable } from "./usageTable";
import { formatHitPercent } from "./RequestLogTable";

/** 供应商 / 模型统计行共有的命中率分子分母，口径同指标卡。 */
export interface CacheTotals {
  cacheReadTokens: number;
  cacheableInputTokens: number;
}

export type StatsSortKey =
  | "requests"
  | "cost"
  | "tokens"
  | "hitRate"
  | "successRate"
  | "speed"
  | "firstToken";

export type SortDirection = "asc" | "desc";

export interface StatsSortState {
  key: StatsSortKey;
  dir: SortDirection;
}

export function toggleStatsSort(
  current: StatsSortState,
  key: StatsSortKey,
): StatsSortState {
  if (current.key === key) {
    return { key, dir: current.dir === "desc" ? "asc" : "desc" };
  }
  // 首字越低越快默认升序，其余指标默认降序
  return { key, dir: key === "firstToken" ? "asc" : "desc" };
}

export function getHitRateNumeric(stat: CacheTotals): number {
  return stat.cacheableInputTokens > 0
    ? stat.cacheReadTokens / stat.cacheableInputTokens
    : -1;
}

export function getSpeedNumeric(stat: SpeedTotals): number {
  const exact = getAggregateTokensPerSecond(
    stat.speedOutputTokens,
    stat.speedGenerationMs,
  );
  if (exact != null) return exact;
  const est = getAggregateTokensPerSecond(
    stat.estSpeedOutputTokens,
    stat.estSpeedDurationMs,
  );
  return est ?? -1;
}

export function getFirstTokenNumeric(stat: SpeedTotals): number {
  const val = stat.firstTokenMedianMs ?? stat.estFirstTokenMedianMs;
  return val != null && Number.isFinite(val) ? val : Number.POSITIVE_INFINITY;
}

/** 可点击排序的表头单元 */
export function SortableTh({
  sortKey,
  sort,
  onSort,
  className,
  help,
  children,
}: {
  sortKey: StatsSortKey;
  sort: StatsSortState;
  onSort: (key: StatsSortKey) => void;
  className?: string;
  help?: { title: string; body: string };
  children: ReactNode;
}) {
  const active = sort.key === sortKey;
  const Icon = active && sort.dir === "asc" ? ArrowUp : ArrowDown;
  return (
    <th
      className={cn(usageTable.th, className)}
      aria-sort={
        active ? (sort.dir === "asc" ? "ascending" : "descending") : "none"
      }
    >
      <span className="inline-flex items-center gap-0.5">
        <button
          type="button"
          onClick={() => onSort(sortKey)}
          className={cn(
            "inline-flex items-center gap-1 rounded-[4px] py-0.5 transition-colors hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
            active ? "font-semibold text-fg-1" : "text-fg-2",
          )}
        >
          {children}
          <Icon
            aria-hidden="true"
            className={cn(
              "h-3 w-3 transition-opacity",
              active ? "text-action-text opacity-100" : "opacity-0 group-hover:opacity-40",
            )}
            strokeWidth={2}
          />
        </button>
        {help && (
          <HelpTip title={help.title} align="end">
            {help.body}
          </HelpTip>
        )}
      </span>
    </th>
  );
}

/** 表格内联占比细条：macOS Activity Monitor 风格的克制水平进度条 + 百分比 */
export function ShareMeter({
  share,
  value,
  subLabel,
  emphasize,
}: {
  share: number;
  value: ReactNode;
  subLabel?: string;
  emphasize?: boolean;
}) {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(share) ? share : 0));
  const pct = clamped * 100;
  const pctText =
    pct <= 0 ? "" : pct < 0.1 ? "<0.1%" : `${pct.toFixed(pct >= 10 ? 0 : 1)}%`;
  return (
    <div className="flex min-w-[92px] flex-col gap-1 py-1">
      <div className="flex items-baseline justify-between gap-2">
        <span className={cn(emphasize && "font-medium text-fg-1")}>
          {value}
        </span>
        {pctText && (
          <span className="text-[11px] tabular-nums text-fg-3">
            {subLabel ?? pctText}
          </span>
        )}
      </div>
      <div
        aria-hidden="true"
        className="h-[3px] w-full overflow-hidden rounded-full bg-subtle"
      >
        <div
          className="h-full rounded-full bg-chart-usage/75 transition-[width] duration-200"
          style={{ width: `${clamped > 0 ? Math.max(pct, 2) : 0}%` }}
        />
      </div>
    </div>
  );
}

/** 「命中率」列表头，支持点击排序。 */
export function CacheHitRateHeader({
  sort,
  onSort,
}: {
  sort?: StatsSortState;
  onSort?: (key: StatsSortKey) => void;
} = {}) {
  const { t } = useTranslation();
  if (sort && onSort) {
    return (
      <SortableTh
        sortKey="hitRate"
        sort={sort}
        onSort={onSort}
        help={{
          title: t("usage.metrics.hitRateHelpTitle"),
          body: t("usage.metrics.hitRateHelp"),
        }}
      >
        {t("usage.logColumns.hitRate")}
      </SortableTh>
    );
  }
  return (
    <th className={usageTable.th}>
      <span className="inline-flex items-center gap-0.5">
        {t("usage.logColumns.hitRate")}
        <HelpTip title={t("usage.metrics.hitRateHelpTitle")} align="end">
          {t("usage.metrics.hitRateHelp")}
        </HelpTip>
      </span>
    </th>
  );
}

/** 「命中率」单元格：没有可缓存的输入时写「—」，悬停显示分子分母。 */
export function CacheHitRateCell({
  stat,
  locale,
}: {
  stat: CacheTotals;
  locale: string;
}) {
  const { t } = useTranslation();
  const known = stat.cacheableInputTokens > 0;
  return (
    <td
      className={cn(usageTable.td, !known && usageTable.muted)}
      title={
        known
          ? t("usage.logColumns.hitRateTip", {
              read: fmtInt(stat.cacheReadTokens, locale),
              total: fmtInt(stat.cacheableInputTokens, locale),
            })
          : undefined
      }
    >
      {known
        ? formatHitPercent(stat.cacheReadTokens / stat.cacheableInputTokens)
        : "—"}
    </td>
  );
}

/** 供应商 / 模型统计行共有的速度分子分母与首字中位数（后端只统计满足条件的明细请求）。 */
export interface SpeedTotals {
  speedOutputTokens?: number;
  speedGenerationMs?: number;
  estSpeedOutputTokens?: number;
  estSpeedDurationMs?: number;
  firstTokenMedianMs?: number | null;
  estFirstTokenMedianMs?: number | null;
}

/** 一行的汇总速度：Σ输出 ÷ Σ生成时间。 */
export function getStatsSpeed(stat: SpeedTotals): string | null {
  return formatTokensPerSecond(
    getAggregateTokensPerSecond(stat.speedOutputTokens, stat.speedGenerationMs),
  );
}

/**
 * 会话日志导入的请求的汇总估算速度：Σ输出 ÷ Σ估算耗时（含首字等待）。
 * 没有精确速度时才拿它顶上，显示时前面带 ≈。
 */
export function getStatsEstimatedSpeed(stat: SpeedTotals): string | null {
  return formatTokensPerSecond(
    getAggregateTokensPerSecond(
      stat.estSpeedOutputTokens,
      stat.estSpeedDurationMs,
    ),
  );
}

/** 「成功率」「速度」「首字」三列的表头，供应商和模型统计共用；支持点击排序。 */
export function PerformanceHeaders({
  sort,
  onSort,
}: {
  sort?: StatsSortState;
  onSort?: (key: StatsSortKey) => void;
} = {}) {
  const { t } = useTranslation();
  if (sort && onSort) {
    return (
      <>
        <SortableTh
          sortKey="successRate"
          sort={sort}
          onSort={onSort}
          className={usageTable.groupGap}
        >
          {t("usage.successRate")}
        </SortableTh>
        <SortableTh
          sortKey="speed"
          sort={sort}
          onSort={onSort}
          help={{
            title: t("usage.speedSumHelpTitle"),
            body: t("usage.speedSumHelp"),
          }}
        >
          {t("usage.speed")}
        </SortableTh>
        <SortableTh
          sortKey="firstToken"
          sort={sort}
          onSort={onSort}
          help={{
            title: t("usage.firstTokenSumHelpTitle"),
            body: t("usage.firstTokenSumHelp"),
          }}
        >
          {t("usage.firstToken")}
        </SortableTh>
      </>
    );
  }
  return (
    <>
      <th className={cn(usageTable.th, usageTable.groupGap)}>
        {t("usage.successRate")}
      </th>
      <th className={usageTable.th}>
        <span className="inline-flex items-center gap-0.5">
          {t("usage.speed")}
          <HelpTip title={t("usage.speedSumHelpTitle")} align="end">
            {t("usage.speedSumHelp")}
          </HelpTip>
        </span>
      </th>
      <th className={usageTable.th}>
        <span className="inline-flex items-center gap-0.5">
          {t("usage.firstToken")}
          <HelpTip title={t("usage.firstTokenSumHelpTitle")} align="end">
            {t("usage.firstTokenSumHelp")}
          </HelpTip>
        </span>
      </th>
    </>
  );
}

/** 「成功率」「速度」「首字」三列的单元格；精确值缺失时用会话日志的估算值，带 ≈。 */
export function PerformanceCells({
  stat,
}: {
  stat: SpeedTotals & { successRate: number };
}) {
  const exactSpeed = getStatsSpeed(stat);
  const estimatedSpeed =
    exactSpeed == null ? getStatsEstimatedSpeed(stat) : null;
  const speed = exactSpeed ?? estimatedSpeed;
  const exactFirstToken = formatFirstTokenSeconds(stat.firstTokenMedianMs);
  const estimatedFirstToken =
    exactFirstToken == null
      ? formatFirstTokenSeconds(stat.estFirstTokenMedianMs)
      : null;
  const firstToken = exactFirstToken ?? estimatedFirstToken;
  return (
    <>
      <td className={cn(usageTable.td, usageTable.groupGap)}>
        {stat.successRate.toFixed(stat.successRate >= 99.95 ? 0 : 1)}%
      </td>
      <td className={cn(usageTable.td, speed == null && usageTable.muted)}>
        {speed == null ? (
          "—"
        ) : (
          <>
            {estimatedSpeed != null && "≈"}
            {speed}
            <span className="ms-0.5 text-badge font-normal text-fg-3">
              tok/s
            </span>
          </>
        )}
      </td>
      <td className={cn(usageTable.td, firstToken == null && usageTable.muted)}>
        {estimatedFirstToken != null && "≈"}
        {firstToken ?? "—"}
      </td>
    </>
  );
}
