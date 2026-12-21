import { useMemo } from "react";
import { useQueries } from "@tanstack/react-query";
import type { AppId } from "@/lib/api";
import { useCpaResidentStatus } from "@/lib/query/cpa";
import { proxyApi } from "@/lib/api/proxy";
import { useUsageSummary } from "@/lib/query/usage";
import { useCpaCredentialsList } from "@/lib/query/cpaAuth";
import { parseFiniteNumber } from "@/components/usage/format";
import type { UsageRangeSelection } from "@/types/usage";
import type { AppMode, AppModeView } from "@/types/proxy";
import { ROUTE_MODE_APP_IDS, appHas } from "@/config/appSpecs";

export type AppProxyHealth = "running" | "starting" | "offline";

export interface AppNavStatus {
  mode: AppMode;
  /** 代理模式下的服务健康状态；直连模式固定为 null */
  health?: AppProxyHealth | null;
  /** 需要处理：在路由模式，且路由服务已停止或异常（启动中不算异常） */
  alert: boolean;
  /** 异常详情（来自常驻 CPA 状态，悬停提示用） */
  error?: string | null;
}

const TODAY: UsageRangeSelection = { preset: "today" };

/**
 * 侧栏需要的状态：每个应用的模式标签和提醒、今日花费与 Token、CPA 凭据中心是否有账号要重新登录。
 */
export function useSidebarStatus() {
  const { data: residentStatus } = useCpaResidentStatus(true);
  const modeQueries = useQueries({
    queries: ROUTE_MODE_APP_IDS.map((app) => ({
      queryKey: ["providers", app, "mode"],
      queryFn: () => proxyApi.getAppMode(app),
      placeholderData: (previous: AppModeView | undefined) => previous,
    })),
  });
  const { data: todaySummary } = useUsageSummary(TODAY, undefined, {
    refetchInterval: 60_000,
  });

  const serviceRunning = residentStatus?.running ?? false;
  const serviceState = residentStatus?.state;
  const serviceError = residentStatus?.lastError ?? null;
  const { data: cpaCredentials = [] } = useCpaCredentialsList(serviceRunning);
  const modes = ROUTE_MODE_APP_IDS.map(
    (_, index) => modeQueries[index]?.data?.mode,
  );
  const modeKey = modes.join(",");

  const appStatus = useMemo(() => {
    return (app: AppId): AppNavStatus => {
      if (!appHas(app, "routeMode")) {
        return { mode: "direct", health: null, alert: false };
      }
      const mode = modes[ROUTE_MODE_APP_IDS.indexOf(app)] ?? "direct";
      if (mode === "direct") {
        return { mode: "direct", health: null, alert: false };
      }
      if (residentStatus === undefined || serviceState === "starting") {
        return { mode, health: "starting", alert: false };
      }
      if (serviceRunning) {
        return { mode, health: "running", alert: false };
      }
      return {
        mode,
        health: "offline",
        alert: true,
        error: serviceError,
      };
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [residentStatus, serviceRunning, serviceState, serviceError, modeKey]);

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
