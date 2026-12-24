import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { providersApi, type AppId, type ProviderSwitchEvent } from "@/lib/api";
import { cpaResidentQueryKey } from "@/lib/api/cpa";
import { proxyKeys } from "@/lib/query";
import { invalidatePiProviderCaches } from "@/lib/query/pi";
import type { SubscriptionQuota } from "@/types/subscription";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { toast } from "@/lib/toast";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";

interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
}

/** Keep main-window query caches in step with backend and tray operations. */
export function useAppEvents() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  useUsageCacheBridge();
  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let active = true;

    const setupListener = async () => {
      try {
        const off = await providersApi.onSwitched(
          async (event: ProviderSwitchEvent) => {
            // 按前缀失效：故障转移只改路由指针，「路由中」标记读的是
            // ["providers", app, "mode"]，只 refetch 列表会让它停在旧那家
            await queryClient.invalidateQueries({
              queryKey: ["providers", event.appType],
            });
            // Tray/provider switches can make the applied Profile stale.
            await queryClient.invalidateQueries({ queryKey: ["profiles"] });
            if (event.appType === "pi") {
              await invalidatePiProviderCaches(queryClient);
            }
            if (event.appType === "claude") {
              // 托盘切卡、应用项目同样可能把默认登录收成新账号
              await queryClient.invalidateQueries({
                queryKey: ["managed-auth-status", "claude_official"],
              });
            }
            // 切换会顺带刷新托管 ChatGPT 账号的令牌（托盘切换也一样）：
            // 重查停在失败上的账号额度，免得主界面一直显示旧的「登录过期」
            await queryClient.invalidateQueries({
              predicate: (query) =>
                query.queryKey[0] === "codex_oauth" &&
                query.queryKey[1] === "quota" &&
                (query.state.status === "error" ||
                  (query.state.data as SubscriptionQuota | undefined)
                    ?.success === false),
            });
          },
        );
        if (!active) {
          off();
          return;
        }
        unsubscribe = off;
      } catch (error) {
        console.error("[App] Failed to subscribe provider switch event", error);
      }
    };

    void setupListener();
    return () => {
      active = false;
      unsubscribe?.();
    };
  }, [queryClient]);

  useTauriEvent("app-select-all", () => {
    const active = document.activeElement as HTMLElement | null;
    if (
      active instanceof HTMLInputElement ||
      active instanceof HTMLTextAreaElement
    ) {
      active.select();
      return;
    }
    if (active?.isContentEditable || active?.closest(".cm-editor")) {
      document.execCommand?.("selectAll");
      return;
    }
    const customEvent = new CustomEvent("agent-party:select-all", {
      cancelable: true,
    });
    window.dispatchEvent(customEvent);
    if (!customEvent.defaultPrevented) {
      document.execCommand?.("selectAll");
    }
  });

  useTauriEvent("universal-provider-synced", async () => {
    await queryClient.invalidateQueries({ queryKey: ["providers"] });
    await queryClient.invalidateQueries({ queryKey: ["profiles"] });
    try {
      await providersApi.updateTrayMenu();
    } catch (error) {
      console.error("[App] Failed to update tray menu", error);
    }
  });

  // 应用项目后刷新相关缓存（providers 由既有 provider-switched 监听承接；
  // proxy 状态由后端直接改 DB，不走 mutation，必须显式刷新）
  useTauriEvent("profile-applied", async () => {
    await queryClient.invalidateQueries({ queryKey: ["profiles"] });
    await queryClient.invalidateQueries({ queryKey: ["mcp", "all"] });
    await queryClient.invalidateQueries({ queryKey: ["skills"] });
    await queryClient.invalidateQueries({ queryKey: ["prompts"] });
    await queryClient.invalidateQueries({
      queryKey: proxyKeys.takeoverStatus,
    });
    await queryClient.invalidateQueries({ queryKey: proxyKeys.status });
    await queryClient.invalidateQueries({ queryKey: cpaResidentQueryKey });
    await queryClient.invalidateQueries({
      queryKey: ["providers", "claude-desktop"],
    });
  });

  useTauriEvent("cpa-resident-status-changed", async () => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: cpaResidentQueryKey }),
      queryClient.invalidateQueries({ queryKey: proxyKeys.status }),
      queryClient.invalidateQueries({ queryKey: proxyKeys.takeoverStatus }),
      queryClient.invalidateQueries({
        predicate: (query) =>
          query.queryKey[0] === "providers" && query.queryKey[2] === "mode",
      }),
    ]);
  });

  useTauriEvent("profile-application-changed", async () => {
    await queryClient.invalidateQueries({ queryKey: ["profiles"] });
  });

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "webdav-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
        return;
      }
      toast.error(
        t("settings.webdavSync.autoSyncFailedToast", {
          error: statusPayload.error || t("common.unknown"),
        }),
      );
    },
  );

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    "s3-sync-status-updated",
    async (payload) => {
      const statusPayload = payload ?? {};
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      if (statusPayload.source !== "auto" || statusPayload.status !== "error") {
        return;
      }
      toast.error(
        t("settings.s3Sync.autoSyncFailedToast", {
          error: statusPayload.error || t("common.unknown"),
        }),
      );
    },
  );

  useTauriEvent<{ appType: string; providerName: string }>(
    "proxy-official-warning",
    (payload) => {
      toast.warning(
        t("notifications.proxyOfficialWarning", {
          name: payload.providerName,
          defaultValue: `当前供应商 ${payload.providerName} 是官方供应商，建议切换到第三方供应商后再使用代理接管`,
        }),
        { duration: 8000 },
      );
    },
  );

  // Codex / Grok Build 跟随系统代理发请求：发往本地路由的请求被系统代理接走时客户端只看到
  // 空正文 502，Agent Party 这边没有日志（#9221），进入路由时后端自检一次，没回来就提示。
  useTauriEvent<{ appType: AppId; origin: string }>(
    "proxy-loopback-hijacked",
    (payload) => {
      const app = APP_DISPLAY_NAME[payload.appType] ?? payload.appType;
      toast.warning(
        t("notifications.proxyLoopbackHijacked", {
          app,
          origin: payload.origin,
        }),
        { duration: 15000 },
      );
    },
  );
}
