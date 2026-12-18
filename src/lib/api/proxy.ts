import { invoke } from "@tauri-apps/api/core";
import type {
  ProxyStatus,
  ProxyServerInfo,
  ProxyTakeoverStatus,
  CodexDaemonRestartOutcome,
  AppModeView,
  StartupAttachFailure,
} from "@/types/proxy";

export const proxyApi = {
  async startProxyServer(): Promise<ProxyServerInfo> {
    return invoke("start_proxy_server");
  },

  async stopProxyServer(): Promise<void> {
    return invoke("stop_proxy_server");
  },

  async stopProxyWithRestore(): Promise<void> {
    return invoke("stop_proxy_with_restore");
  },

  async getProxyStatus(): Promise<ProxyStatus> {
    return invoke("get_proxy_status");
  },

  async getProxyTakeoverStatus(): Promise<ProxyTakeoverStatus> {
    return invoke("get_proxy_takeover_status");
  },

  /** 为指定应用进入 / 退出 CPA 路由模式。 */
  async setProxyTakeoverForApp(
    appType: string,
    enabled: boolean,
    route?: string | null,
  ): Promise<void> {
    return invoke("set_proxy_takeover_for_app", {
      appType,
      enabled,
      route: route ?? null,
    });
  },

  async getAppMode(appType: string): Promise<AppModeView> {
    return invoke("get_app_mode", { appType });
  },

  async takeStartupAttachFailures(): Promise<StartupAttachFailure[]> {
    return invoke("take_startup_attach_failures");
  },

  async restartCodexAppServerDaemon(): Promise<CodexDaemonRestartOutcome> {
    return invoke("restart_codex_app_server_daemon");
  },

  async acknowledgeCodexStaleClients(): Promise<void> {
    return invoke("acknowledge_codex_stale_clients");
  },

  async getProxyClientHost(): Promise<string> {
    return invoke("get_proxy_client_host");
  },

  async setProxyClientHost(host: string): Promise<void> {
    return invoke("set_proxy_client_host", { host });
  },

  async getPricingModelSource(appType: string): Promise<string> {
    return invoke("get_pricing_model_source", { appType });
  },

  async setPricingModelSource(appType: string, value: string): Promise<void> {
    return invoke("set_pricing_model_source", { appType, value });
  },
};
