import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertCircle, ChevronDown } from "lucide-react";
import {
  usePreviousUsageSummary,
  useUsageSummaryByApp,
} from "@/lib/query/usage";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import type { AppId } from "@/lib/api";
import {
  fmtInt,
  formatHitRatePercent,
  formatTokensCompact,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "./format";
import {
  getCacheWriteAvailability,
  KNOWN_APP_TYPES,
  type AppType,
  type AppTypeFilter,
  type UsageRangeSelection,
  type UsageSummary,
  type UsageSummaryByApp,
} from "@/types/usage";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import type { UsageMetric } from "./rememberedChoice";

interface UsageHeroProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
  /** 窄容器下指标排成两列 */
  compact?: boolean;
  /** 选中的指标就是下方趋势图 / 热力图画的指标 */
  metric: UsageMetric;
  onMetricChange: (metric: UsageMetric) => void;
  /** 点击 App 占比条中的某个应用快捷切换顶部应用筛选 */
  onSelectApp?: (app: AppTypeFilter) => void;
  /** 存在未定价请求时点击成本旁的提示直达定价配置 */
  onOpenPricing?: () => void;
}

/**
 * Combine per-app summaries into a single rolled-up summary.
 *
 * The backend's per-app rows already use fresh-input semantics (cache-inclusive
 * providers have been normalized in SQL), so plain addition is correct here.
 * `cacheHitRate` and `successRate` must be re-derived from the summed counts
 * rather than averaged across rows.
 */
export function aggregateSummaries(items: UsageSummary[]): UsageSummary {
  let totalRequests = 0;
  let successCount = 0;
  let totalCostNum = 0;
  let input = 0;
  let output = 0;
  let cacheCreation = 0;
  let cacheRead = 0;
  let unpricedRequestCount = 0;

  for (const s of items) {
    totalRequests += s.totalRequests;
    successCount += Math.round((s.totalRequests * s.successRate) / 100);
    totalCostNum += parseFiniteNumber(s.totalCost) ?? 0;
    input += s.totalInputTokens;
    output += s.totalOutputTokens;
    cacheCreation += s.totalCacheCreationTokens;
    cacheRead += s.totalCacheReadTokens;
    unpricedRequestCount += s.unpricedRequestCount ?? 0;
  }

  const cacheableInput = input + cacheCreation + cacheRead;
  return {
    totalRequests,
    totalCost: totalCostNum.toFixed(6),
    totalInputTokens: input,
    totalOutputTokens: output,
    totalCacheCreationTokens: cacheCreation,
    totalCacheReadTokens: cacheRead,
    successRate: totalRequests > 0 ? (successCount / totalRequests) * 100 : 0,
    realTotalTokens: input + output + cacheCreation + cacheRead,
    cacheHitRate: cacheableInput > 0 ? cacheRead / cacheableInput : 0,
    unpricedRequestCount,
  };
}

function pickSummary(
  apps: UsageSummaryByApp[],
  appType: string | undefined,
): UsageSummary | undefined {
  if (apps.length === 0) return undefined;
  if (appType) {
    return apps.find((a) => a.appType === appType)?.summary;
  }
  return aggregateSummaries(apps.map((a) => a.summary));
}

interface MetricDelta {
  text: string;
  tip: string;
  tone: "neutral" | "positive" | "negative";
}

function formatRatioDelta(
  current: number,
  previous: number,
  previousDisplay: string,
  vsLabel: string,
): MetricDelta | null {
  if (!Number.isFinite(current) || !Number.isFinite(previous) || previous <= 0) {
    return null;
  }
  const ratio = (current - previous) / previous;
  const pct = Math.abs(ratio * 100);
  if (pct < 0.05) {
    return {
      text: "0%",
      tip: `${vsLabel} ${previousDisplay}`,
      tone: "neutral",
    };
  }
  const arrow = ratio > 0 ? "↑" : "↓";
  const rounded = pct >= 100 ? Math.round(pct).toString() : pct.toFixed(1);
  return {
    text: `${arrow}${rounded}%`,
    tip: `${vsLabel} ${previousDisplay}`,
    tone: "neutral",
  };
}

function formatHitRateDelta(
  current: number,
  previous: number,
  previousKnown: boolean,
  vsLabel: string,
): MetricDelta | null {
  if (!previousKnown) return null;
  const diffPts = (current - previous) * 100;
  if (Math.abs(diffPts) < 0.05) {
    return {
      text: "0pt",
      tip: `${vsLabel} ${formatHitRatePercent(previous)}`,
      tone: "neutral",
    };
  }
  const sign = diffPts > 0 ? "+" : "";
  return {
    text: `${sign}${diffPts.toFixed(1)}pt`,
    tip: `${vsLabel} ${formatHitRatePercent(previous)}`,
    tone: diffPts > 0 ? "positive" : "negative",
  };
}

type TokenSegmentKey = "fresh" | "output" | "cacheWrite" | "cacheRead";

const TOKEN_SEGMENT_COLOR: Record<TokenSegmentKey, string> = {
  fresh: "var(--direct-fill)",
  output: "var(--stack-fill)",
  cacheWrite: "var(--warning)",
  cacheRead: "var(--chart-usage)",
};

function isKnownAppType(value: string): value is AppType {
  return (KNOWN_APP_TYPES as readonly string[]).includes(value);
}

/**
 * 指标格：整格是一个按下态按钮（铺满整格、放在内容底下），内容层不接指针事件，
 * 只有「?」和内联提示接——按钮里不能再套按钮。
 */
function MetricCell({
  label,
  help,
  badge,
  value,
  delta,
  title,
  selected,
  onSelect,
}: {
  label: string;
  help?: { title: string; body: string };
  badge?: React.ReactNode;
  value: string;
  delta?: MetricDelta | null;
  title?: string;
  selected: boolean;
  onSelect: () => void;
}) {
  return (
    <div className="group relative min-w-0 px-4 pb-3.5 pt-3">
      <button
        type="button"
        aria-pressed={selected}
        aria-label={`${label} ${value}`}
        onClick={onSelect}
        className={cn(
          "absolute inset-0 transition-[background-color,box-shadow] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
          // 选中：底边 2px macOS 强调色线 + 极淡强调色光晕，深浅色皆克制优雅
          selected
            ? "bg-action-soft/35 shadow-[inset_0_-2px_0_var(--action-bg)]"
            : "group-hover:bg-subtle/70",
        )}
      />
      <div className="pointer-events-none relative flex min-w-0 flex-col gap-0.5">
        <div className="flex h-[18px] min-w-0 items-center gap-1">
          <span
            className={cn(
              "truncate text-caption transition-colors",
              selected ? "font-medium text-fg-1" : "text-fg-2",
            )}
          >
            {label}
          </span>
          {help && (
            <span className="pointer-events-auto flex">
              <HelpTip title={help.title} align="end">
                {help.body}
              </HelpTip>
            </span>
          )}
          {badge && <span className="pointer-events-auto flex">{badge}</span>}
        </div>
        <div className="flex min-w-0 items-baseline gap-2">
          {/* 完整数字的提示挂在数字上、往右弹：挂在整格上会弹到格子底下、盖住展开的第二行 */}
          <HoverTip content={title} side="right">
            <span
              aria-hidden="true"
              onClick={onSelect}
              className={cn(
                "min-w-0 truncate text-metric leading-7 tabular-nums transition-colors",
                title && "pointer-events-auto",
                selected ? "text-fg-1" : "text-fg-2 group-hover:text-fg-1",
              )}
            >
              {value}
            </span>
          </HoverTip>
          {delta && (
            <HoverTip content={delta.tip}>
              <span
                className={cn(
                  "pointer-events-auto shrink-0 rounded-[4px] px-1.5 py-px text-[11px] font-medium leading-4 tabular-nums",
                  delta.tone === "positive"
                    ? "bg-success-soft text-success-text"
                    : delta.tone === "negative"
                      ? "bg-warning-soft text-warning-text"
                      : "bg-subtle text-fg-3",
                )}
              >
                {delta.text}
              </span>
            </HoverTip>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * Tokens 的一个组成部分：展开行里的一格，和上面的指标格同列、同内边距；
 * 带色点与占比百分比，与上方的水平储存条悬停联动。
 */
function SubMetric({
  label,
  value,
  shareText,
  dotColor,
  highlighted,
  onHover,
  title,
  muted,
  help,
}: {
  label: string;
  value: string;
  shareText?: string;
  dotColor: string;
  highlighted?: boolean;
  onHover?: (active: boolean) => void;
  title?: string;
  muted?: boolean;
  help?: { title: string; body: string };
}) {
  return (
    <div
      onMouseEnter={() => onHover?.(true)}
      onMouseLeave={() => onHover?.(false)}
      className={cn(
        "flex min-w-0 flex-col gap-0.5 px-4 py-2.5 transition-colors",
        highlighted && "bg-subtle/80",
      )}
    >
      <span className="flex h-[18px] items-center gap-1.5 whitespace-nowrap text-caption text-fg-3">
        <span
          aria-hidden="true"
          className="h-2 w-2 shrink-0 rounded-[2px]"
          style={{ backgroundColor: dotColor, opacity: muted ? 0.3 : 1 }}
        />
        <span className="truncate">{label}</span>
        {help && <HelpTip title={help.title}>{help.body}</HelpTip>}
      </span>
      <div className="flex items-baseline gap-1.5">
        <HoverTip content={title} side="right">
          <span
            className={cn(
              "self-start whitespace-nowrap text-section tabular-nums",
              muted ? "font-medium text-fg-3" : "text-fg-1",
            )}
          >
            {value}
          </span>
        </HoverTip>
        {shareText && !muted && (
          <span className="text-badge tabular-nums text-fg-3">{shareText}</span>
        )}
      </div>
    </div>
  );
}

/**
 * 指标条（概览面板顶部）：总成本、总请求数、真实消耗 Tokens、缓存命中率 4 格等宽，
 * 带环比微标与未定价内联提醒；多应用总览时下方展示零额外查询成本的「按应用占比条」；
 * 点分隔线正中的箭头展开 Tokens 构成条与 4 项子指标。
 */
export function UsageHero({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
  compact = false,
  metric,
  onMetricChange,
  onSelectApp,
  onOpenPricing,
}: UsageHeroProps) {
  const { t, i18n } = useTranslation();
  const { money, moneyTitle } = useMoneyFormat();
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const [moreOpen, setMoreOpen] = useState(false);
  const [hoveredSegment, setHoveredSegment] = useState<TokenSegmentKey | null>(
    null,
  );
  const moreId = useId();

  const { data, isLoading } = useUsageSummaryByApp(
    range,
    { providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );

  // No client-side filtering: totals must match the Trend/Logs/Stats below,
  // which all go through the backend's full set of app_types. The
  // KNOWN_APP_TYPES list only governs which filter chips appear.
  const allApps = data ?? [];
  const summary = pickSummary(allApps, appType);

  const cacheWriteState = getCacheWriteAvailability(
    appType ? [appType] : allApps.map((a) => a.appType),
  );

  const input = summary?.totalInputTokens ?? 0;
  const output = summary?.totalOutputTokens ?? 0;
  const cacheWrite = summary?.totalCacheCreationTokens ?? 0;
  const cacheRead = summary?.totalCacheReadTokens ?? 0;
  const realTotal = summary?.realTotalTokens ?? 0;
  const hitRate = summary?.cacheHitRate ?? 0;
  const totalCost = parseFiniteNumber(summary?.totalCost);
  const requests = summary?.totalRequests ?? 0;
  const unpricedCount = summary?.unpricedRequestCount ?? 0;

  // 上一周期汇总（仅非 all 且有数据时拉取，走 WAL 只读连接）
  const { data: prevSummary } = usePreviousUsageSummary(
    range,
    { appType, providerName, model },
    { enabled: !isLoading && requests > 0 },
  );

  const vsPrevLabel = t("usage.metrics.vsPrevious", {
    defaultValue: "上期",
  });
  const prevCost = parseFiniteNumber(prevSummary?.totalCost);
  const prevHitRateKnown =
    prevSummary != null &&
    prevSummary.totalInputTokens +
      prevSummary.totalCacheCreationTokens +
      prevSummary.totalCacheReadTokens >
      0;

  const placeholder = isLoading ? "…" : requests === 0 ? "—" : undefined;
  const hitRateKnown = input + cacheWrite + cacheRead > 0;
  const tokens = (value: number) => formatTokensCompact(value, locale);
  const exact = (text: string | undefined) => (placeholder ? undefined : text);
  const columns = compact ? "grid-cols-2" : "grid-cols-4";

  const costDelta =
    !placeholder && totalCost != null && prevCost != null
      ? formatRatioDelta(totalCost, prevCost, money(prevCost, 2), vsPrevLabel)
      : null;
  const reqDelta =
    !placeholder && prevSummary != null
      ? formatRatioDelta(
          requests,
          prevSummary.totalRequests,
          fmtInt(prevSummary.totalRequests, locale),
          vsPrevLabel,
        )
      : null;
  const tokenDelta =
    !placeholder && prevSummary != null
      ? formatRatioDelta(
          realTotal,
          prevSummary.realTotalTokens,
          tokens(prevSummary.realTotalTokens),
          vsPrevLabel,
        )
      : null;
  const hitRateDelta =
    !placeholder && hitRateKnown && prevSummary != null
      ? formatHitRateDelta(
          hitRate,
          prevSummary.cacheHitRate,
          prevHitRateKnown,
          vsPrevLabel,
        )
      : null;

  const cacheWriteHelp =
    cacheWriteState === "na"
      ? t("usage.cacheWriteNotReported")
      : cacheWriteState === "partial"
        ? t("usage.cacheWritePartial")
        : undefined;

  const tokenSegments = useMemo(() => {
    const total = input + output + cacheWrite + cacheRead;
    const items: Array<{
      key: TokenSegmentKey;
      label: string;
      value: number;
      share: number;
      muted?: boolean;
    }> = [
      {
        key: "fresh",
        label: t("usage.freshInput"),
        value: input,
        share: total > 0 ? input / total : 0,
      },
      {
        key: "output",
        label: t("usage.outputTokens"),
        value: output,
        share: total > 0 ? output / total : 0,
      },
      {
        key: "cacheWrite",
        label: t("usage.logColumns.cacheWrite"),
        value: cacheWrite,
        share: total > 0 ? cacheWrite / total : 0,
        muted: cacheWriteState === "na",
      },
      {
        key: "cacheRead",
        label: t("usage.cacheReadTokens"),
        value: cacheRead,
        share: total > 0 ? cacheRead / total : 0,
      },
    ];
    return { total, items };
  }, [cacheRead, cacheWrite, cacheWriteState, input, output, t]);

  // 零额外查询成本的应用分布条：直接复用已拉回的 allApps
  const appMix = useMemo(() => {
    if (appType || allApps.length < 2) return [];
    const valueOf = (item: UsageSummaryByApp) => {
      if (metric === "cost") return parseFiniteNumber(item.summary.totalCost) ?? 0;
      if (metric === "requests") return item.summary.totalRequests;
      if (metric === "hitRate") return item.summary.cacheHitRate;
      return item.summary.realTotalTokens;
    };
    const sorted = [...allApps]
      .filter((item) => item.summary.totalRequests > 0)
      .sort((a, b) => valueOf(b) - valueOf(a));
    if (sorted.length < 2) return [];
    const sum =
      metric === "hitRate"
        ? 0
        : sorted.reduce((acc, item) => acc + valueOf(item), 0);
    return sorted.slice(0, 6).map((item) => {
      const val = valueOf(item);
      const share = metric === "hitRate" ? val : sum > 0 ? val / sum : 0;
      return {
        appType: item.appType,
        val,
        share,
      };
    });
  }, [allApps, appType, metric]);

  const formatShare = (share: number) =>
    share <= 0 ? undefined : `${(share * 100).toFixed(share * 100 >= 10 ? 0 : 1)}%`;

  const unpricedBadge =
    !placeholder && unpricedCount > 0 ? (
      <HoverTip
        content={t("usage.metrics.unpricedTip", {
          count: unpricedCount,
          defaultValue: `${unpricedCount} 条成功请求尚未匹配模型定价，点击配置定价`,
        })}
      >
        <button
          type="button"
          onClick={(event) => {
            event.stopPropagation();
            onOpenPricing?.();
          }}
          className={cn(
            "inline-flex items-center gap-0.5 rounded-full bg-warning-soft px-1.5 py-px text-[11px] font-medium leading-4 tabular-nums text-warning-text transition-colors",
            onOpenPricing && "hover:brightness-95",
          )}
        >
          <AlertCircle aria-hidden="true" className="h-3 w-3 shrink-0" />
          {unpricedCount}
        </button>
      </HoverTip>
    ) : null;

  return (
    <section
      aria-label={t("usage.metrics.label")}
      className="relative z-10 border-b border-border"
    >
      <div className={cn("grid divide-x divide-border/60", columns)}>
        <MetricCell
          label={t("usage.totalCost")}
          badge={unpricedBadge}
          value={placeholder ?? (totalCost == null ? "—" : money(totalCost, 2))}
          delta={costDelta}
          title={
            totalCost == null ? undefined : exact(moneyTitle(totalCost, 6))
          }
          selected={metric === "cost"}
          onSelect={() => onMetricChange("cost")}
        />
        <MetricCell
          label={t("usage.totalRequests")}
          value={placeholder ?? fmtInt(requests, locale)}
          delta={reqDelta}
          selected={metric === "requests"}
          onSelect={() => onMetricChange("requests")}
        />
        <MetricCell
          label={t("usage.realTotal")}
          help={{
            title: t("usage.metrics.realTotalHelpTitle"),
            body: t("usage.metrics.realTotalHelp"),
          }}
          value={placeholder ?? tokens(realTotal)}
          delta={tokenDelta}
          title={exact(fmtInt(realTotal, locale))}
          selected={metric === "tokens"}
          onSelect={() => onMetricChange("tokens")}
        />
        <MetricCell
          label={t("usage.cacheHitRate")}
          help={{
            title: t("usage.metrics.hitRateHelpTitle"),
            body: t("usage.metrics.hitRateHelp"),
          }}
          value={
            placeholder ?? (hitRateKnown ? formatHitRatePercent(hitRate) : "—")
          }
          delta={hitRateDelta}
          selected={metric === "hitRate"}
          onSelect={() => onMetricChange("hitRate")}
        />
      </div>

      {/* 多应用总览时的轻量应用分布条：直接复用已拉取的分应用汇总，零额外查询 */}
      {appMix.length >= 2 && (
        <div
          aria-label={t("usage.metrics.appBreakdown", {
            defaultValue: "按应用分布",
          })}
          className="flex flex-wrap items-center gap-x-2 gap-y-1.5 border-t border-border/70 bg-subtle/25 px-4 pb-3 pt-2"
        >
          <span className="text-badge font-medium text-fg-3">
            {t("usage.metrics.appBreakdown", { defaultValue: "按应用" })}
          </span>
          <div className="flex flex-wrap items-center gap-1.5">
            {appMix.map((entry) => {
              const known = isKnownAppType(entry.appType);
              const name = known
                ? APP_DISPLAY_NAME[entry.appType as AppId]
                : entry.appType;
              const pct = `${(entry.share * 100).toFixed(entry.share * 100 >= 10 ? 0 : 1)}%`;
              return (
                <button
                  key={entry.appType}
                  type="button"
                  disabled={!known || !onSelectApp}
                  onClick={() => {
                    if (isKnownAppType(entry.appType) && onSelectApp) {
                      onSelectApp(entry.appType);
                    }
                  }}
                  className={cn(
                    "inline-flex items-center gap-1.5 rounded-full border border-border/80 bg-surface px-2 py-0.5 text-caption transition-colors",
                    known &&
                      onSelectApp &&
                      "cursor-pointer hover:border-border-strong hover:bg-subtle",
                  )}
                >
                  {known && (
                    <AppGlyph
                      app={entry.appType as AppId}
                      size={13}
                      badgeClassName="bg-surface"
                    />
                  )}
                  <span className="font-medium text-fg-1">{name}</span>
                  <span className="tabular-nums text-fg-3">{pct}</span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* 展开 / 收起：0fr ↔ 1fr 过渡高度；收起时整行 inert，里面的「?」不进 Tab 顺序 */}
      <div
        id={moreId}
        className={cn(
          "grid transition-[grid-template-rows] duration-200 ease-out motion-reduce:transition-none",
          moreOpen ? "grid-rows-[1fr]" : "grid-rows-[0fr]",
        )}
        {...(moreOpen ? {} : { inert: "" })}
      >
        <div className="min-h-0 overflow-hidden">
          <div className="border-t border-border">
            {/* macOS 储存空间风格的水平 Token 构成细条 */}
            {!placeholder && tokenSegments.total > 0 && (
              <div className="px-4 pt-3">
                <div
                  role="img"
                  aria-label={t("usage.metrics.tokenComposition", {
                    defaultValue: "Token 构成比例",
                  })}
                  className="flex h-1.5 w-full overflow-hidden rounded-full bg-subtle"
                >
                  {tokenSegments.items.map((seg) => {
                    if (seg.value <= 0) return null;
                    const dimmed =
                      hoveredSegment != null && hoveredSegment !== seg.key;
                    return (
                      <div
                        key={seg.key}
                        onMouseEnter={() => setHoveredSegment(seg.key)}
                        onMouseLeave={() => setHoveredSegment(null)}
                        className="h-full transition-opacity duration-150 first:rounded-s-full last:rounded-e-full"
                        style={{
                          width: `${Math.max(seg.share * 100, 0.8)}%`,
                          backgroundColor: TOKEN_SEGMENT_COLOR[seg.key],
                          opacity: dimmed ? 0.3 : 1,
                        }}
                      />
                    );
                  })}
                </div>
              </div>
            )}

            <div className={cn("grid", columns)}>
              <SubMetric
                label={t("usage.freshInput")}
                value={placeholder ?? tokens(input)}
                shareText={
                  placeholder
                    ? undefined
                    : formatShare(tokenSegments.items[0].share)
                }
                dotColor={TOKEN_SEGMENT_COLOR.fresh}
                highlighted={hoveredSegment === "fresh"}
                onHover={(active) => setHoveredSegment(active ? "fresh" : null)}
                title={exact(fmtInt(input, locale))}
              />
              <SubMetric
                label={t("usage.outputTokens")}
                value={placeholder ?? tokens(output)}
                shareText={
                  placeholder
                    ? undefined
                    : formatShare(tokenSegments.items[1].share)
                }
                dotColor={TOKEN_SEGMENT_COLOR.output}
                highlighted={hoveredSegment === "output"}
                onHover={(active) =>
                  setHoveredSegment(active ? "output" : null)
                }
                title={exact(fmtInt(output, locale))}
              />
              <SubMetric
                label={t("usage.logColumns.cacheWrite")}
                value={
                  cacheWriteState === "na"
                    ? "N/A"
                    : (placeholder ?? tokens(cacheWrite))
                }
                shareText={
                  placeholder || cacheWriteState === "na"
                    ? undefined
                    : formatShare(tokenSegments.items[2].share)
                }
                dotColor={TOKEN_SEGMENT_COLOR.cacheWrite}
                highlighted={hoveredSegment === "cacheWrite"}
                onHover={(active) =>
                  setHoveredSegment(active ? "cacheWrite" : null)
                }
                title={
                  cacheWriteState === "na"
                    ? undefined
                    : exact(fmtInt(cacheWrite, locale))
                }
                muted={cacheWriteState === "na"}
                help={
                  cacheWriteHelp
                    ? {
                        title: t("usage.logColumns.cacheWrite"),
                        body: cacheWriteHelp,
                      }
                    : undefined
                }
              />
              <SubMetric
                label={t("usage.cacheReadTokens")}
                value={placeholder ?? tokens(cacheRead)}
                shareText={
                  placeholder
                    ? undefined
                    : formatShare(tokenSegments.items[3].share)
                }
                dotColor={TOKEN_SEGMENT_COLOR.cacheRead}
                highlighted={hoveredSegment === "cacheRead"}
                onHover={(active) =>
                  setHoveredSegment(active ? "cacheRead" : null)
                }
                title={exact(fmtInt(cacheRead, locale))}
              />
            </div>
          </div>
        </div>
      </div>

      {/* 展开按钮压在面板分隔线正中 */}
      <HoverTip content={t("usage.metrics.more")}>
        <button
          type="button"
          aria-label={t("usage.metrics.more")}
          aria-expanded={moreOpen}
          aria-controls={moreId}
          onClick={() => setMoreOpen((open) => !open)}
          className="absolute bottom-0 left-1/2 inline-flex h-6 w-6 -translate-x-1/2 translate-y-1/2 items-center justify-center rounded-full border border-border bg-surface text-fg-2 shadow-v7-sm transition-colors hover:bg-subtle hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <ChevronDown
            aria-hidden="true"
            className={cn(
              "h-3.5 w-3.5 transition-transform duration-200 motion-reduce:transition-none",
              moreOpen && "rotate-180",
            )}
          />
        </button>
      </HoverTip>
    </section>
  );
}
