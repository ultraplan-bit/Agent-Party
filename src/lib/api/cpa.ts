import { invoke } from "@tauri-apps/api/core";

export interface CpaCoreStatus {
  installed: boolean;
  bundled: boolean;
  version: string;
  path: string | null;
  platformSupported: boolean;
  target?: string;
}

export interface ResidentCpaStatus {
  state: "stopped" | "starting" | "running" | "error";
  running: boolean;
  version: string | null;
  host: string | null;
  port: number | null;
  configuredHost: string;
  configuredPort: number;
  pid: number | null;
  pluginSupport: boolean;
  pluginsEnabled: boolean;
  startedAt: string | null;
  restartCount: number;
  lastError: string | null;
  dataDir: string;
}

export interface CpaServerConfig {
  listenAddress: string;
  listenPort: number;
}

export interface ExternalClientKey {
  id: string;
  name: string;
  key: string;
  enabled: boolean;
  createdAt: string;
}

export interface CpaSyncSkipped {
  providerId: string;
  providerName: string;
  reason: string;
}

export interface CpaSyncSummary {
  syncedCount: number;
  skipped: CpaSyncSkipped[];
}

export interface CpaManagementProxyHeaders {
  etag?: string | null;
  version?: string | null;
  pluginSupport?: boolean | null;
}

export interface CpaManagementProxyResponse<T = unknown> {
  status: number;
  headers: CpaManagementProxyHeaders;
  body: T;
}

export type CpaRoutingStrategy =
  | "round-robin"
  | "weighted-round-robin"
  | "fill-first";

export interface CpaRoutingConfig {
  strategy?: CpaRoutingStrategy;
  "session-affinity"?: boolean;
  "session-affinity-ttl"?: string;
  "session-affinity-subagents"?: boolean;
  "force-model-prefix"?: boolean;
  retry?: {
    "request-retry"?: number;
    "max-retry-credentials"?: number;
    "max-retry-interval"?: number;
  };
  cooldown?: {
    "disable-cooling"?: boolean;
    "save-cooldown-status"?: boolean;
    "transient-error-cooldown-seconds"?: number;
  };
}

export interface CpaCredentialItem {
  id?: string;
  auth_index?: string;
  name?: string;
  provider?: string;
  status?: string;
  status_message?: string;
  disabled?: boolean;
  unavailable?: boolean;
  runtime_only?: boolean;
  next_retry_after?: string | null;
  success?: number;
  failed?: number;
}

export const cpaApi = {
  status: (): Promise<CpaCoreStatus> => invoke("get_cpa_core_status"),
  reinstall: (): Promise<CpaCoreStatus> => invoke("reinstall_cpa_core"),

  residentStatus: (): Promise<ResidentCpaStatus> =>
    invoke("get_cpa_resident_status"),
  restartResident: (): Promise<ResidentCpaStatus> =>
    invoke("restart_cpa_resident"),
  residentLogs: (maxLines = 250): Promise<string> =>
    invoke("get_cpa_resident_logs", { maxLines }),
  getResidentServerConfig: (): Promise<CpaServerConfig> =>
    invoke("get_cpa_resident_server_config"),
  setResidentServerConfig: (
    config: CpaServerConfig,
  ): Promise<ResidentCpaStatus> =>
    invoke("set_cpa_resident_server_config", { config }),

  /** Unified secure management proxy to the local resident CPA `/v8/management/*`. */
  managementRequest: <T = unknown>(
    method: "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE",
    path: string,
    body?: unknown,
    headers?: Record<string, string>,
  ): Promise<CpaManagementProxyResponse<T>> =>
    invoke("cpa_management_request", {
      method,
      path,
      body: body === undefined ? null : body,
      headers: headers ?? null,
    }),

  syncProviderPool: (): Promise<CpaSyncSummary> =>
    invoke("sync_cpa_provider_pool"),

  listExternalKeys: (): Promise<ExternalClientKey[]> =>
    invoke("list_cpa_external_keys"),
  createExternalKey: (name: string): Promise<ExternalClientKey> =>
    invoke("create_cpa_external_key", { name }),
  deleteExternalKey: (keyId: string): Promise<ExternalClientKey[]> =>
    invoke("delete_cpa_external_key", { keyId }),
  toggleExternalKey: (
    keyId: string,
    enabled: boolean,
  ): Promise<ExternalClientKey[]> =>
    invoke("toggle_cpa_external_key", { keyId, enabled }),

  /** Direct CPA v8 routing config read via unified management proxy. */
  async getRoutingConfig(): Promise<CpaRoutingConfig> {
    const resp = await cpaApi.managementRequest<CpaRoutingConfig>(
      "GET",
      "/v8/management/config/routing",
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected routing read (HTTP ${resp.status})`);
    }
    return resp.body ?? {};
  },

  /** Direct CPA v8 routing config hot-update via unified management proxy (auto ETag). */
  async updateRoutingConfig(patch: CpaRoutingConfig): Promise<void> {
    const resp = await cpaApi.managementRequest(
      "PATCH",
      "/v8/management/config",
      { routing: patch },
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected routing update (HTTP ${resp.status})`);
    }
  },

  /** Direct CPA v8 credentials list via unified management proxy. */
  async listCredentials(): Promise<CpaCredentialItem[]> {
    const resp = await cpaApi.managementRequest<{
      files?: CpaCredentialItem[];
    }>("GET", "/v8/management/credentials");
    if (resp.status < 200 || resp.status >= 300) {
      return [];
    }
    return resp.body?.files ?? [];
  },

  /** Direct CPA v8 credential cooldown reset via unified management proxy. */
  async resetCredentialCooldown(authIndex: string): Promise<void> {
    const resp = await cpaApi.managementRequest(
      "POST",
      "/v8/management/routing/cooldown/reset",
      { auth_index: authIndex },
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected cooldown reset (HTTP ${resp.status})`);
    }
  },
};

export const cpaCoreQueryKey = ["cpa-core-status"] as const;
export const cpaResidentQueryKey = ["cpa-resident-status"] as const;
export const cpaResidentServerConfigQueryKey = [
  "cpa-resident-server-config",
] as const;
export const cpaRoutingConfigQueryKey = ["cpa-routing-config"] as const;
export const cpaExternalKeysQueryKey = ["cpa-external-keys"] as const;
export const cpaCredentialsQueryKey = ["cpa-credentials"] as const;
