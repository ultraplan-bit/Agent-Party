import { invoke } from "@tauri-apps/api/core";

export interface CpaCoreStatus {
  installed: boolean;
  version: string;
  path: string | null;
  platformSupported: boolean;
  target?: string;
}

export interface CpaKernelDiagnostics {
  namespace: string;
  healthy: boolean;
  lastError: string | null;
  providerCount: number;
  modelCount: number;
  oauthAccountCount: number;
  routingStrategy: CpaRoutingStrategy;
  maxRetryInterval: number;
  startedAt: string;
}

export interface CpaDiagnosticsSnapshot {
  pendingUsageFiles: number;
  kernels: CpaKernelDiagnostics[];
}

export type CpaRoutingStrategy = "fill-first" | "round-robin";

export interface CpaRoutingPolicy {
  strategy: CpaRoutingStrategy;
  maxRetryInterval: number;
}

export interface CpaProviderCredentialStatus {
  providerId: string;
  authIndex: string;
  status: "active" | "cooling" | "error" | "disabled";
  unavailable: boolean;
  statusMessage: string | null;
  nextRetryAfter: string | null;
  success: number;
  failed: number;
  isOauth: boolean;
}

export interface UniversalGatewayProvider {
  appType: string;
  providerId: string;
  aliasPrefix?: string | null;
}

export interface UniversalGatewayApiKey {
  id: string;
  name: string;
  key: string;
  enabled: boolean;
  createdAt: string;
}

export interface UniversalGatewayConfig {
  enabled: boolean;
  strategy: CpaRoutingStrategy;
  maxRetries: number;
  maxRetryInterval: number;
  publishedProviders: UniversalGatewayProvider[];
  apiKeys: UniversalGatewayApiKey[];
}

export const cpaApi = {
  status: (): Promise<CpaCoreStatus> => invoke("get_cpa_core_status"),
  install: (): Promise<CpaCoreStatus> => invoke("install_cpa_core"),
  uninstall: (): Promise<CpaCoreStatus> => invoke("uninstall_cpa_core"),
  reinstall: (): Promise<CpaCoreStatus> => invoke("reinstall_cpa_core"),

  diagnostics: (): Promise<CpaDiagnosticsSnapshot> =>
    invoke("get_cpa_diagnostics"),
  runtimeLogs: (namespace: string, maxLines = 200): Promise<string> =>
    invoke("get_cpa_runtime_logs", { namespace, maxLines }),
  restartKernel: (namespace: string): Promise<void> =>
    invoke("restart_cpa_kernel", { namespace }),

  getRoutingPolicy: (appType: string): Promise<CpaRoutingPolicy> =>
    invoke("get_cpa_routing_policy", { appType }),
  setRoutingPolicy: (
    appType: string,
    policy: CpaRoutingPolicy,
  ): Promise<CpaRoutingPolicy> =>
    invoke("set_cpa_routing_policy", { appType, policy }),

  providerHealth: (namespace: string): Promise<CpaProviderCredentialStatus[]> =>
    invoke("get_cpa_provider_health", { namespace }),
  resetProviderCooldown: (
    namespace: string,
    providerId: string,
  ): Promise<void> =>
    invoke("reset_cpa_provider_cooldown", { namespace, providerId }),

  getUniversalGatewayConfig: (): Promise<UniversalGatewayConfig> =>
    invoke("get_universal_gateway_config"),
  saveUniversalGatewayConfig: (
    config: UniversalGatewayConfig,
  ): Promise<UniversalGatewayConfig> =>
    invoke("save_universal_gateway_config", { config }),
  createUniversalGatewayKey: (name: string): Promise<UniversalGatewayApiKey> =>
    invoke("create_universal_gateway_key", { name }),
  deleteUniversalGatewayKey: (keyId: string): Promise<UniversalGatewayConfig> =>
    invoke("delete_universal_gateway_key", { keyId }),
  toggleUniversalGatewayKey: (
    keyId: string,
    enabled: boolean,
  ): Promise<UniversalGatewayConfig> =>
    invoke("toggle_universal_gateway_key", { keyId, enabled }),
};

export const cpaCoreQueryKey = ["cpa-core-status"] as const;
export const cpaDiagnosticsQueryKey = ["cpa-diagnostics"] as const;
export const cpaRoutingPolicyQueryKey = (appType: string) =>
  ["cpa-routing-policy", appType] as const;
export const cpaProviderHealthQueryKey = (namespace: string) =>
  ["cpa-provider-health", namespace] as const;
export const universalGatewayQueryKey = ["universal-gateway-config"] as const;
