import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { formatHitRatePercent, formatTokensShort } from "./format";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import type { UsageMetric } from "./rememberedChoice";

interface UsageTooltipCardProps {
  heading: string;
  tokens: number;
  requests: number;
  /** 美元；null 表示没有可计价的数据 */
  cost: number | null;
  /** 传了才多显示一行缓存命中率（0–1）；null 表示没有输入、无从算起 */
  hitRate?: number | null;
  /** 当前主指标高亮，便于在多维数据中一眼聚焦 */
  activeMetric?: UsageMetric;
  /** 底部操作提示（例如「点击钻取该时段」） */
  hint?: string;
}

/** 热力图格子、趋势柱的统一悬停卡片：macOS 轻毛玻璃浮层，同时展示多维指标并高亮当前主指标。 */
export function UsageTooltipCard({
  heading,
  tokens,
  requests,
  cost,
  hitRate,
  activeMetric,
  hint,
}: UsageTooltipCardProps) {
  const { t, i18n } = useTranslation();
  const { money } = useMoneyFormat();
  const language = i18n.resolvedLanguage || i18n.language || "en";
  const rows: Array<{
    key: UsageMetric;
    label: string;
    value: string;
  }> = [
    {
      key: "tokens",
      label: t("usage.trend.tokens"),
      value: formatTokensShort(tokens, language),
    },
    {
      key: "requests",
      label: t("usage.trend.requests"),
      value: formatTokensShort(requests, language),
    },
    {
      key: "cost",
      label: t("usage.trend.cost"),
      value: cost == null ? "—" : money(cost, 4),
    },
    ...(hitRate === undefined
      ? []
      : [
          {
            key: "hitRate" as const,
            label: t("usage.cacheHitRate"),
            value: hitRate == null ? "—" : formatHitRatePercent(hitRate),
          },
        ]),
  ];

  return (
    <div className="min-w-[196px] rounded-[10px] border border-black/[0.08] bg-surface/95 px-3.5 py-2.5 backdrop-blur-md shadow-v7-lg dark:border-white/[0.1]">
      <p className="m-0 mb-2 whitespace-nowrap text-caption font-semibold text-fg-1">
        {heading}
      </p>
      <div className="grid grid-cols-[auto_1fr] items-center gap-x-5 gap-y-1 text-caption">
        {rows.map((row) => {
          const isActive = activeMetric === row.key;
          return (
            <div key={row.key} className="contents">
              <span
                className={cn(
                  "inline-flex items-center gap-1.5 whitespace-nowrap",
                  isActive ? "font-medium text-fg-1" : "text-fg-2",
                )}
              >
                <span
                  aria-hidden="true"
                  className={cn(
                    "h-1.5 w-1.5 rounded-full",
                    isActive ? "bg-chart-usage" : "bg-transparent",
                  )}
                />
                {row.label}
              </span>
              <span
                className={cn(
                  "whitespace-nowrap text-end tabular-nums",
                  isActive ? "font-semibold text-fg-1" : "text-fg-2",
                )}
              >
                {row.value}
              </span>
            </div>
          );
        })}
      </div>
      {hint && (
        <p className="m-0 mt-2 border-t border-border pt-1.5 text-[11px] text-fg-3">
          {hint}
        </p>
      )}
    </div>
  );
}
