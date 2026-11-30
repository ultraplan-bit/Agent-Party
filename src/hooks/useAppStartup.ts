import { useEffect, useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { providersQueryOptions, useSettingsQuery } from "@/lib/query";
import { useAgentAvailability } from "@/hooks/useAgentAvailability";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { APP_IDS, APP_IDS_WITH } from "@/config/appSpecs";
import { DEFAULT_VISIBLE_APPS, orderAppIds } from "@/config/appConfig";
import {
  checkToolUpdatesInBackground,
  useToolUpdatesAvailable,
} from "@/components/apps/useToolManagement";
import { proxyApi } from "@/lib/api/proxy";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import type { StartupAttachFailure } from "@/types/proxy";

/** Resolve available Agents before prefetching and expose one-time startup results. */
export function useAppStartup(activeApp: AppId) {
  const queryClient = useQueryClient();
  const { data: settingsData, isPending: isSettingsPending } =
    useSettingsQuery();
  const { isPending: isAvailabilityPending } = useAgentAvailability();
  const availableAppIds = useVisibleAppIds(APP_IDS);
  const promptApps = useVisibleAppIds(APP_IDS_WITH.prompts);
  const visibleApps = useMemo<VisibleApps>(
    () => ({
      ...DEFAULT_VISIBLE_APPS,
      ...settingsData?.visibleApps,
    }),
    [settingsData?.visibleApps],
  );

  // 用户偏好与本机状态分别保存：安装探测不能覆盖隐藏偏好或资源启用状态。
  const sidebarVisibleApps = useMemo<VisibleApps>(
    () =>
      Object.fromEntries(
        APP_IDS.map((app) => [app, availableAppIds.includes(app)]),
      ) as VisibleApps,
    [availableAppIds],
  );
  const firstVisibleApp = orderAppIds(settingsData?.appOrder).find(
    (app) => sidebarVisibleApps[app],
  );

  // 启动后把其他可见应用的供应商列表预取进缓存：第一次切过去直接有数据，不先画骨架
  const providersPrefetchedRef = useRef(false);
  useEffect(() => {
    if (
      !settingsData ||
      isAvailabilityPending ||
      providersPrefetchedRef.current
    )
      return;
    providersPrefetchedRef.current = true;
    for (const app of APP_IDS) {
      if (app !== activeApp && sidebarVisibleApps[app]) {
        void queryClient.prefetchQuery(providersQueryOptions(app));
      }
    }
  }, [
    settingsData,
    isAvailabilityPending,
    sidebarVisibleApps,
    activeApp,
    queryClient,
  ]);

  // 「启动时检查应用更新」（默认关）：打开了才在后台查一次，查到新版本侧栏「应用」上出现圆点
  const checkToolUpdatesOnStartup =
    settingsData?.checkToolUpdatesOnStartup ?? false;
  const toolUpdatesAvailable = useToolUpdatesAvailable();
  const startupToolCheckDoneRef = useRef(false);
  useEffect(() => {
    if (!checkToolUpdatesOnStartup || startupToolCheckDoneRef.current) return;
    startupToolCheckDoneRef.current = true;
    void checkToolUpdatesInBackground();
  }, [checkToolUpdatesOnStartup]);

  // 启动时没能接上路由 / 聚合、已退回直连的应用：在对应的应用页提示一次并给「重试」
  const [startupFailures, setStartupFailures] = useState<
    StartupAttachFailure[]
  >([]);
  useEffect(() => {
    proxyApi
      .takeStartupAttachFailures()
      .then((failures) => {
        if (failures?.length) setStartupFailures(failures);
      })
      .catch(() => undefined);
  }, []);

  return {
    settingsData,
    isSettingsPending,
    isAvailabilityPending,
    availableAppIds,
    promptApps,
    visibleApps,
    sidebarVisibleApps,
    firstVisibleApp,
    appsUpdateAvailable: checkToolUpdatesOnStartup && toolUpdatesAvailable,
    startupFailures,
    setStartupFailures,
  };
}
