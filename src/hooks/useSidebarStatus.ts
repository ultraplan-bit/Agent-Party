import { useMemo } from "react";
import { useQueries } from "@tanstack/react-query";
import type { AppId } from "@/lib/api";
import { useProxyStatusQuery } from "@/lib/query/proxy";
import { proxyApi } from "@/lib/api/proxy";
import { useUsageSummary } from "@/lib/query/usage";
import { useCpaCredentialsList } from "@/lib/query/cpaAuth";
import { parseFiniteNumber } from "@/components/usage/format";
import type { UsageRangeSelection } from "@/types/usage";
import type { AppMode } from "@/types/proxy";
import { ROUTE_MODE_APP_IDS, appHas } from "@/config/appSpecs";

export interface AppNavStatus {
  mode: AppMode;
  /** 需要处理：在路由模式，但路由服务没在运行 */
  alert: boolean;
}

const TODAY: UsageRangeSelection = { preset: "today" };

/**
 * 侧栏需要的状态：每个应用的模式标签和提醒、今日花费与 Token、CPA 凭据中心是否有账号要重新登录。
 */
export function useSidebarStatus() {
  const { data: proxyStatus } = useProxyStatusQuery();
  const modeQueries = useQueries({
    queries: ROUTE_MODE_APP_IDS.map((app) => ({
      queryKey: ["providers", app, "mode"],
      queryFn: () => proxyApi.getAppMode(app),
    })),
  });
  const { data: todaySummary } = useUsageSummary(TODAY, undefined, {
    refetchInterval: 60_000,
  });

  const serviceRunning = proxyStatus?.running ?? false;
  const { data: cpaCredentials = [] } = useCpaCredentialsList(serviceRunning);
  const modes = ROUTE_MODE_APP_IDS.map(
    (_, index) => modeQueries[index]?.data?.mode,
  );
  const modeKey = modes.join(",");

  const appStatus = useMemo(() => {
    return (app: AppId): AppNavStatus => {
      if (!appHas(app, "routeMode")) {
        return { mode: "direct", alert: false };
      }
      const mode = modes[ROUTE_MODE_APP_IDS.indexOf(app)] ?? "direct";
      return {
        mode,
        alert:
          mode !== "direct" && proxyStatus !== undefined && !serviceRunning,
      };
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [proxyStatus, serviceRunning, modeKey]);

  const todayCost = parseFiniteNumber(todaySummary?.totalCost) ?? 0;
  const todayTokens = todaySummary?.realTotalTokens ?? 0;
  const todayRequests = todaySummary?.totalRequests ?? 0;
  const todayHitRate = todaySummary?.cacheHitRate ?? 0;

  const authNeedsAttention = cpaCredentials.some(
    (cred) =>
      !cred.disabled &&
      (cred.requires_sign_in === true ||
        cred.recovery_stage === "sign_in_required"),
  );

  return {
    appStatus,
    todayCost,
    todayTokens,
    todayRequests,
    todayHitRate,
    authNeedsAttention,
  };
}
