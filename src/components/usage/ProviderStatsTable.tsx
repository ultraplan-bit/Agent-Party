import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useProviderStats } from "@/lib/query/usage";
import { TablePagination, useClientPagination } from "./TablePagination";
import { cn } from "@/lib/utils";
import {
  fmtInt,
  formatTokensCompact,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "./format";
import { usageTable } from "./usageTable";
import { getUsageProviderLabel, usageProviderTitle } from "./providerLabel";
import {
  CacheHitRateCell,
  CacheHitRateHeader,
  PerformanceCells,
  PerformanceHeaders,
  ShareMeter,
  SortableTh,
  getFirstTokenNumeric,
  getHitRateNumeric,
  getSpeedNumeric,
  toggleStatsSort,
  type StatsSortKey,
  type StatsSortState,
} from "./statsColumns";
import type { ProviderStats, UsageRangeSelection } from "@/types/usage";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";

interface ProviderStatsTableProps {
  range: UsageRangeSelection;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
  /** 点击某一行直接筛选该供应商并切到请求日志 */
  onSelectProvider?: (providerName: string) => void;
}

function compareProviderStats(
  a: ProviderStats,
  b: ProviderStats,
  key: StatsSortKey,
): number {
  switch (key) {
    case "requests":
      return a.requestCount - b.requestCount;
    case "cost":
      return (
        (parseFiniteNumber(a.totalCost) ?? 0) -
        (parseFiniteNumber(b.totalCost) ?? 0)
      );
    case "tokens":
      return a.totalTokens - b.totalTokens;
    case "hitRate":
      return getHitRateNumeric(a) - getHitRateNumeric(b);
    case "successRate":
      return a.successRate - b.successRate;
    case "speed":
      return getSpeedNumeric(a) - getSpeedNumeric(b);
    case "firstToken":
      return getFirstTokenNumeric(a) - getFirstTokenNumeric(b);
  }
}

export function ProviderStatsTable({
  range,
  appType,
  providerName,
  model,
  refreshIntervalMs,
  onSelectProvider,
}: ProviderStatsTableProps) {
  const { t, i18n } = useTranslation();
  const { money, moneyTitle } = useMoneyFormat();
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const [sort, setSort] = useState<StatsSortState>({
    key: "requests",
    dir: "desc",
  });
  const { data: stats, isLoading } = useProviderStats(
    range,
    { appType, providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );

  const { rows, totalCostSum, totalTokensSum } = useMemo(() => {
    const list = [...(stats ?? [])];
    let costSum = 0;
    let tokensSum = 0;
    for (const s of list) {
      costSum += parseFiniteNumber(s.totalCost) ?? 0;
      tokensSum += s.totalTokens;
    }
    const factor = sort.dir === "asc" ? 1 : -1;
    list.sort(
      (a, b) =>
        compareProviderStats(a, b, sort.key) * factor ||
        b.requestCount - a.requestCount,
    );
    return { rows: list, totalCostSum: costSum, totalTokensSum: tokensSum };
  }, [stats, sort]);

  const pagination = useClientPagination(
    rows,
    JSON.stringify([range, appType, providerName, model, sort]),
  );

  const handleSort = (key: StatsSortKey) =>
    setSort((prev) => toggleStatsSort(prev, key));

  if (isLoading) {
    return <div className={usageTable.skeleton} />;
  }

  return (
    <div className="flex flex-col">
      <div className={usageTable.scroller}>
        <table
          className={cn(usageTable.table, "w-max min-w-full")}
          aria-label={t("usage.providerStats")}
        >
          <thead>
            <tr className={usageTable.headRow}>
              <th className={usageTable.th}>{t("usage.provider")}</th>
              <SortableTh sortKey="requests" sort={sort} onSort={handleSort}>
                {t("usage.requests")}
              </SortableTh>
              <SortableTh
                sortKey="cost"
                sort={sort}
                onSort={handleSort}
                className={usageTable.groupGap}
              >
                {t("usage.cost")}
              </SortableTh>
              <SortableTh
                sortKey="tokens"
                sort={sort}
                onSort={handleSort}
                className={usageTable.groupGap}
              >
                {t("usage.tokens")}
              </SortableTh>
              <CacheHitRateHeader sort={sort} onSort={handleSort} />
              <PerformanceHeaders sort={sort} onSort={handleSort} />
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td colSpan={8} className={usageTable.empty}>
                  {t("usage.noData")}
                </td>
              </tr>
            ) : (
              pagination.pageRows.map((stat) => {
                const provider = getUsageProviderLabel(stat.providerName, t);
                const costVal = parseFiniteNumber(stat.totalCost) ?? 0;
                const costShare = totalCostSum > 0 ? costVal / totalCostSum : 0;
                const tokenShare =
                  totalTokensSum > 0 ? stat.totalTokens / totalTokensSum : 0;
                return (
                  <tr
                    key={JSON.stringify([stat.appType, stat.providerId])}
                    className={
                      onSelectProvider
                        ? usageTable.rowInteractive
                        : usageTable.row
                    }
                    onClick={
                      onSelectProvider
                        ? () => onSelectProvider(stat.providerName)
                        : undefined
                    }
                  >
                    <td className={usageTable.td}>
                      <span
                        className="font-medium text-fg-1"
                        title={usageProviderTitle(provider)}
                      >
                        {provider.label}
                      </span>
                    </td>
                    <td className={usageTable.td}>
                      {fmtInt(stat.requestCount, locale)}
                    </td>
                    <td
                      className={cn(usageTable.td, usageTable.groupGap)}
                      title={moneyTitle(stat.totalCost, 6)}
                    >
                      <ShareMeter
                        share={costShare}
                        value={money(stat.totalCost, 2)}
                        emphasize
                      />
                    </td>
                    <td
                      className={cn(usageTable.td, usageTable.groupGap)}
                      title={fmtInt(stat.totalTokens, locale)}
                    >
                      <ShareMeter
                        share={tokenShare}
                        value={formatTokensCompact(stat.totalTokens, locale)}
                      />
                    </td>
                    <CacheHitRateCell stat={stat} locale={locale} />
                    <PerformanceCells stat={stat} />
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>
      <TablePagination
        page={pagination.page}
        totalPages={pagination.totalPages}
        total={pagination.total}
        onPageChange={pagination.setPage}
      />
    </div>
  );
}
