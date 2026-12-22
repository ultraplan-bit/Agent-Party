import { invoke } from "@tauri-apps/api/core";

export interface CpaCoreStatus {
  installed: boolean;
  bundled: boolean;
  version: string;
  bundledVersion?: string;
  path: string | null;
  platformSupported: boolean;
  target?: string;
}

export type CpaDownloadSource = "github" | "gh-proxy" | "gh-fast";

export interface CpaCoreLatestInfo {
  version: string;
  assetName: string;
  currentVersion: string | null;
  updateAvailable: boolean;
}

export interface CpaCoreVersionOption {
  version: string;
  assetName: string;
  prerelease: boolean;
  isBundled: boolean;
  isCurrent: boolean;
}

export interface CpaCoreInstallTask {
  running: boolean;
  cancellable: boolean;
  phase: string;
  targetVersion: string | null;
  downloaded: number;
  total: number | null;
  percent: number | null;
  message: string | null;
}

export const CPA_CORE_INSTALL_PROGRESS_EVENT = "cpa-core-install-progress";

export type CpaConnectionMode = "local" | "remote";

export interface ResidentCpaCapabilities {
  restart: boolean;
  repair: boolean;
  localPluginInstall: boolean;
  listenConfig: boolean;
  externalKeys: boolean;
  localLogFile: boolean;
}

export interface ResidentCpaStatus {
  state: "stopped" | "starting" | "running" | "error";
  running: boolean;
  mode: CpaConnectionMode;
  remoteUrl: string | null;
  capabilities: ResidentCpaCapabilities;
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
  mode?: CpaConnectionMode;
  listenAddress: string;
  listenPort: number;
  remoteManagementUrl?: string | null;
  remoteManagementKey?: string | null;
  remoteInferenceUrl?: string | null;
  remoteClientApiKey?: string | null;
  syncProviderPool?: boolean;
  drainUsageQueue?: boolean;
}

export interface CpaRemoteTestResult {
  ok: boolean;
  version: string | null;
  pluginSupport: boolean;
  pluginsEnabled: boolean;
  message: string | null;
}

export interface CpaCredentialFailureSample {
  requestId: string;
  model: string;
  statusCode: number;
  latencyMs: number;
  errorMessage: string | null;
  createdAt: number;
}

export interface CpaCredentialDiagnostics {
  providerId: string;
  totalRequests: number;
  failedRequests: number;
  failureRate: number;
  avgLatencyMs: number | null;
  p95LatencyMs: number | null;
  lastRequestAt: number | null;
  recentFailures: CpaCredentialFailureSample[];
}

export interface CpaObservabilityLogsResponse {
  lines: string[];
  lineCount: number;
  latestTimestamp: number;
  nextCursor?: string;
}

export interface CpaErrorLogFile {
  name: string;
  size?: number;
  modified?: number;
}

export interface CpaObservabilityLogsConfig {
  debug?: boolean;
  "request-log"?: boolean;
  "logging-to-file"?: boolean;
  "logs-max-total-size-mb"?: number;
  "error-logs-max-files"?: number;
}

export interface CpaPayloadModelMatcher {
  name: string;
  protocol?: string;
  "from-protocol"?: string;
  headers?: Record<string, string>;
  match?: Array<Record<string, unknown>>;
  "not-match"?: Array<Record<string, unknown>>;
  exist?: string[];
  "not-exist"?: string[];
}

export type CpaDisableImageGenerationMode =
  | "false"
  | "true"
  | "chat"
  | "passthrough";

export type CpaPluginStoreAuthType =
  | "none"
  | "bearer"
  | "basic"
  | "header"
  | "github-token";

export type CpaPluginStoreAuthApplyTo = "registry" | "metadata" | "artifact";

export interface CpaPluginStoreAuthRule {
  match: string;
  "apply-to"?: CpaPluginStoreAuthApplyTo[];
  type: CpaPluginStoreAuthType;
  "token-env"?: string;
  "username-env"?: string;
  "password-env"?: string;
  "header-name"?: string;
  "header-value-env"?: string;
  "allow-insecure"?: boolean;
}

export interface CpaAccessApiKeysSnapshot {
  keys: string[];
  etag: string | null;
}

export interface CpaPayloadRule {
  models: CpaPayloadModelMatcher[];
  params: Record<string, unknown>;
}

export interface CpaPayloadRawRule {
  models: CpaPayloadModelMatcher[];
  params: Record<string, string>;
}

export interface CpaPayloadFilterRule {
  models: CpaPayloadModelMatcher[];
  params: string[];
}

export interface CpaPayloadConfig {
  default?: CpaPayloadRule[];
  "default-raw"?: CpaPayloadRawRule[];
  override?: CpaPayloadRule[];
  "override-raw"?: CpaPayloadRawRule[];
  filter?: CpaPayloadFilterRule[];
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

export type CpaApiKeyBucket =
  | "claude"
  | "codex"
  | "openai-compatibility"
  | "gemini"
  | "vertex"
  | "xai"
  | "interactions"
  | "meta";

export const CPA_API_KEY_BUCKETS: readonly CpaApiKeyBucket[] = [
  "claude",
  "codex",
  "openai-compatibility",
  "gemini",
  "vertex",
  "xai",
  "interactions",
  "meta",
] as const;

export const CPA_MANAGED_ROUTE_ID = "__cpa_managed__";
export const CPA_GATEWAY_PROVIDER_ID = "cpa-gateway";

export interface CpaAvailableModel {
  id: string;
  ownedBy?: string | null;
  modelType?: string | null;
}

export interface CpaAgentRouteConfig {
  model?: string | null;
  models?: string[];
  channelPrefix?: string | null;
  envModels?: Record<string, string>;
  modelContextWindow?: number | null;
  modelAutoCompactTokenLimit?: number | null;
  modelReasoningEffort?: string | null;
  planModeReasoningEffort?: string | null;
  reviewModel?: string | null;
}

export interface CpaApiKeyEntry {
  apiKey: string;
  weight?: number | null;
  proxyUrl?: string | null;
  extra?: Record<string, unknown>;
}

export interface CpaApiKeyModel {
  name: string;
  alias?: string | null;
  forceMapping?: boolean | null;
  inputModalities?: string[];
  outputModalities?: string[];
  thinking?: Record<string, unknown> | null;
  extra?: Record<string, unknown>;
}

export interface CpaClaudeCloakConfig {
  mode?: string | null;
  strictMode?: boolean | null;
  cacheUserId?: boolean | null;
  sensitiveWords?: string[];
  extra?: Record<string, unknown>;
}

export interface CpaApiKeyGroup {
  bucket: string;
  index: number;
  managedByAp: boolean;
  apProviderId?: string | null;
  disabled: boolean;
  name?: string | null;
  baseUrl?: string | null;
  prefix?: string | null;
  priority?: number | null;
  requestRetry?: number | null;
  disableCooling?: boolean | null;
  proxyUrl?: string | null;
  testModel?: string | null;
  websockets?: boolean | null;
  fingerprintProfile?: string | null;
  rebuildMidSystemMessage?: boolean | null;
  cloak?: CpaClaudeCloakConfig | null;
  headers: Record<string, string>;
  models: CpaApiKeyModel[];
  excludedModels: string[];
  keys: CpaApiKeyEntry[];
  extra?: Record<string, unknown>;
}

export interface CpaApiKeysSnapshot {
  groups: CpaApiKeyGroup[];
  etag?: string | null;
}

export interface CpaApiKeyGroupTarget {
  bucket: string;
  index: number;
  originalName?: string | null;
}

export interface CpaApiKeyGroupInput {
  bucket: CpaApiKeyBucket;
  disabled?: boolean;
  name?: string | null;
  baseUrl?: string | null;
  prefix?: string | null;
  priority?: number | null;
  requestRetry?: number | null;
  disableCooling?: boolean | null;
  proxyUrl?: string | null;
  testModel?: string | null;
  websockets?: boolean | null;
  fingerprintProfile?: string | null;
  rebuildMidSystemMessage?: boolean | null;
  cloak?: CpaClaudeCloakConfig | null;
  headers: Record<string, string>;
  models: CpaApiKeyModel[];
  excludedModels: string[];
  keys: CpaApiKeyEntry[];
  extra?: Record<string, unknown>;
}

export interface SaveCpaApiKeyGroupInput {
  target?: CpaApiKeyGroupTarget | null;
  group: CpaApiKeyGroupInput;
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
  checkLatestCore: (
    source?: CpaDownloadSource,
  ): Promise<CpaCoreLatestInfo> =>
    invoke("check_latest_cpa_core", { source: source ?? null }),
  listCoreVersions: (
    source?: CpaDownloadSource,
  ): Promise<CpaCoreVersionOption[]> =>
    invoke("list_cpa_core_versions", { source: source ?? null }),
  getCoreInstallTask: (): Promise<CpaCoreInstallTask> =>
    invoke("get_cpa_core_install_task"),
  cancelCoreInstall: (): Promise<void> => invoke("cancel_cpa_core_install"),
  installCoreVersion: (
    version: string,
    source?: CpaDownloadSource,
  ): Promise<CpaCoreStatus> =>
    invoke("install_cpa_core_version", { version, source: source ?? null }),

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
  testRemoteConnection: (
    managementUrl: string,
    managementKey: string,
  ): Promise<CpaRemoteTestResult> =>
    invoke("test_cpa_remote_connection", { managementUrl, managementKey }),

  uploadCredential: (fileName: string, content: string): Promise<unknown> =>
    invoke("cpa_upload_credential", { fileName, content }),

  getCredentialDiagnostics: (
    providerId: string,
    limit = 20,
  ): Promise<CpaCredentialDiagnostics> =>
    invoke("get_cpa_credential_diagnostics", { providerId, limit }),

  /** Unified secure management proxy to the local/remote CPA `/v8/management/*`. */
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

  async getFullConfig(): Promise<{
    config: Record<string, unknown>;
    etag: string | null;
  }> {
    const resp = await cpaApi.managementRequest<Record<string, unknown>>(
      "GET",
      "/v8/management/config",
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected config read (HTTP ${resp.status})`);
    }
    return {
      config:
        resp.body && typeof resp.body === "object" && !Array.isArray(resp.body)
          ? resp.body
          : {},
      etag: resp.headers.etag ?? null,
    };
  },

  async patchConfig(patch: Record<string, unknown>): Promise<void> {
    const resp = await cpaApi.managementRequest(
      "PATCH",
      "/v8/management/config",
      patch,
    );
    if (resp.status < 200 || resp.status >= 300) {
      const detail =
        resp.body &&
        typeof resp.body === "object" &&
        typeof (resp.body as Record<string, unknown>).error === "string"
          ? String((resp.body as Record<string, unknown>).error)
          : `CPA rejected config update (HTTP ${resp.status})`;
      throw new Error(detail);
    }
  },

  async putFullConfig(
    config: Record<string, unknown>,
    etag?: string | null,
  ): Promise<void> {
    const headers = etag ? { "If-Match": etag } : undefined;
    const resp = await cpaApi.managementRequest(
      "PUT",
      "/v8/management/config",
      config,
      headers,
    );
    if (resp.status < 200 || resp.status >= 300) {
      const detail =
        resp.body &&
        typeof resp.body === "object" &&
        typeof (resp.body as Record<string, unknown>).error === "string"
          ? String((resp.body as Record<string, unknown>).error)
          : `CPA rejected full config save (HTTP ${resp.status})`;
      throw new Error(detail);
    }
  },

  async fetchObservabilityLogs(params?: {
    limit?: number;
    after?: number;
    cursor?: string;
  }): Promise<CpaObservabilityLogsResponse> {
    const qs = new URLSearchParams();
    if (params?.limit != null) qs.set("limit", String(params.limit));
    if (params?.after != null) qs.set("after", String(params.after));
    if (params?.cursor) qs.set("cursor", params.cursor);
    const suffix = qs.toString() ? `?${qs.toString()}` : "";
    const resp = await cpaApi.managementRequest<Record<string, unknown>>(
      "GET",
      `/v8/management/observability/logs${suffix}`,
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected logs read (HTTP ${resp.status})`);
    }
    const body =
      resp.body && typeof resp.body === "object" ? resp.body : {};
    const lines = Array.isArray(body.lines)
      ? body.lines.map((l) => String(l ?? ""))
      : [];
    return {
      lines,
      lineCount: Number(body["line-count"] ?? body.lineCount ?? lines.length),
      latestTimestamp: Number(
        body["latest-timestamp"] ?? body.latestTimestamp ?? 0,
      ),
      nextCursor:
        typeof body["next-cursor"] === "string"
          ? body["next-cursor"]
          : typeof body.nextCursor === "string"
            ? body.nextCursor
            : undefined,
    };
  },

  async clearObservabilityLogs(): Promise<void> {
    const resp = await cpaApi.managementRequest(
      "DELETE",
      "/v8/management/observability/logs",
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected log clear (HTTP ${resp.status})`);
    }
  },

  async listErrorLogFiles(): Promise<CpaErrorLogFile[]> {
    const resp = await cpaApi.managementRequest<{
      files?: CpaErrorLogFile[];
    }>("GET", "/v8/management/observability/logs/errors");
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected error logs list (HTTP ${resp.status})`);
    }
    return Array.isArray(resp.body?.files) ? resp.body.files : [];
  },

  async getErrorLogContent(filename: string): Promise<string> {
    const resp = await cpaApi.managementRequest<unknown>(
      "GET",
      `/v8/management/observability/logs/errors/${encodeURIComponent(filename)}`,
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected error log read (HTTP ${resp.status})`);
    }
    return typeof resp.body === "string"
      ? resp.body
      : JSON.stringify(resp.body, null, 2);
  },

  async getRequestLogById(requestId: string): Promise<string> {
    const resp = await cpaApi.managementRequest<unknown>(
      "GET",
      `/v8/management/observability/logs/requests/${encodeURIComponent(requestId.trim())}`,
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected request log lookup (HTTP ${resp.status})`);
    }
    return typeof resp.body === "string"
      ? resp.body
      : JSON.stringify(resp.body, null, 2);
  },

  syncProviderPool: (): Promise<CpaSyncSummary> =>
    invoke("sync_cpa_provider_pool"),

  listApiKeyGroups: (): Promise<CpaApiKeysSnapshot> =>
    invoke("list_cpa_api_key_groups"),
  saveApiKeyGroup: (
    input: SaveCpaApiKeyGroupInput,
  ): Promise<CpaApiKeysSnapshot> =>
    invoke("save_cpa_api_key_group", { input }),
  deleteApiKeyGroup: (
    target: CpaApiKeyGroupTarget,
  ): Promise<CpaApiKeysSnapshot> =>
    invoke("delete_cpa_api_key_group", { target }),
  toggleApiKeyGroup: (
    target: CpaApiKeyGroupTarget,
    disabled: boolean,
  ): Promise<CpaApiKeysSnapshot> =>
    invoke("toggle_cpa_api_key_group", { target, disabled }),

  listModels: (): Promise<CpaAvailableModel[]> => invoke("list_cpa_models"),
  getAgentRouteConfig: (appType: string): Promise<CpaAgentRouteConfig> =>
    invoke("get_cpa_agent_route_config", { appType }),
  setAgentRouteConfig: (
    appType: string,
    config: CpaAgentRouteConfig,
  ): Promise<CpaAgentRouteConfig> =>
    invoke("set_cpa_agent_route_config", { appType, config }),
  syncGatewayProvider: (
    appType: string,
    config: CpaAgentRouteConfig,
  ): Promise<CpaAgentRouteConfig> =>
    invoke("sync_cpa_gateway_provider", { appType, config }),
  removeGatewayProvider: (appType: string): Promise<boolean> =>
    invoke("remove_cpa_gateway_provider", { appType }),

  listExternalKeys: (): Promise<ExternalClientKey[]> =>
    invoke("list_cpa_external_keys"),
  createExternalKey: (
    name: string,
    key?: string | null,
  ): Promise<ExternalClientKey> =>
    invoke("create_cpa_external_key", {
      name,
      ...(key !== undefined ? { key } : {}),
    }),
  updateExternalKey: (
    keyId: string,
    name: string,
    key?: string | null,
  ): Promise<ExternalClientKey[]> =>
    invoke("update_cpa_external_key", {
      keyId,
      name,
      key: key ?? null,
    }),
  deleteExternalKey: (keyId: string): Promise<ExternalClientKey[]> =>
    invoke("delete_cpa_external_key", { keyId }),
  toggleExternalKey: (
    keyId: string,
    enabled: boolean,
  ): Promise<ExternalClientKey[]> =>
    invoke("toggle_cpa_external_key", { keyId, enabled }),

  /** Read CPA live `access.api-keys` list (works for both local and remote CPA v8). */
  async listAccessApiKeys(): Promise<CpaAccessApiKeysSnapshot> {
    const resp = await cpaApi.managementRequest<unknown>(
      "GET",
      "/v8/management/config/access/api-keys",
    );
    if (resp.status === 404) {
      return { keys: [], etag: resp.headers.etag ?? null };
    }
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected access keys read (HTTP ${resp.status})`);
    }
    const keys = Array.isArray(resp.body)
      ? resp.body
          .filter((item): item is string => typeof item === "string")
          .map((item) => item.trim())
          .filter(Boolean)
      : [];
    return {
      keys,
      etag: resp.headers.etag ?? null,
    };
  },

  /** Replace CPA `access.api-keys` list atomically with optional ETag concurrency check. */
  async replaceAccessApiKeys(
    keys: string[],
    etag?: string | null,
  ): Promise<void> {
    const headers = etag ? { "If-Match": etag } : undefined;
    const resp = await cpaApi.managementRequest(
      "PUT",
      "/v8/management/config/access/api-keys",
      keys,
      headers,
    );
    if (resp.status < 200 || resp.status >= 300) {
      const detail =
        resp.body &&
        typeof resp.body === "object" &&
        typeof (resp.body as Record<string, unknown>).error === "string"
          ? String((resp.body as Record<string, unknown>).error)
          : `CPA rejected access keys update (HTTP ${resp.status})`;
      throw new Error(detail);
    }
  },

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

  /** Reset all credential cooldowns in one operation. */
  async resetAllCooldowns(): Promise<void> {
    const resp = await cpaApi.managementRequest(
      "POST",
      "/v8/management/routing/cooldown/reset",
      {},
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(`CPA rejected cooldown reset (HTTP ${resp.status})`);
    }
  },

  /** Clear all sticky session-affinity bindings in CPA. */
  async releaseAllSessionAffinity(): Promise<{ removed?: number }> {
    const resp = await cpaApi.managementRequest<{ removed?: number }>(
      "DELETE",
      "/v8/management/routing/session-affinity",
    );
    if (resp.status < 200 || resp.status >= 300) {
      throw new Error(
        `CPA rejected session affinity reset (HTTP ${resp.status})`,
      );
    }
    return resp.body ?? {};
  },
};

export const cpaCoreQueryKey = ["cpa-core-status"] as const;
export const cpaResidentQueryKey = ["cpa-resident-status"] as const;
export const cpaResidentServerConfigQueryKey = [
  "cpa-resident-server-config",
] as const;
export const cpaRoutingConfigQueryKey = ["cpa-routing-config"] as const;
export const cpaFullConfigQueryKey = ["cpa-full-config"] as const;
export const cpaApiKeyGroupsQueryKey = ["cpa-api-key-groups"] as const;
export const cpaModelsQueryKey = ["cpa-models"] as const;
export const cpaAgentRouteConfigQueryKey = (appType: string) =>
  ["cpa-agent-route-config", appType] as const;
export const cpaExternalKeysQueryKey = ["cpa-external-keys"] as const;
export const cpaAccessApiKeysQueryKey = ["cpa-access-api-keys"] as const;
export const cpaCredentialsQueryKey = ["cpa-credentials"] as const;
export const cpaCredentialDiagnosticsQueryKey = (providerId: string) =>
  ["cpa-credential-diagnostics", providerId] as const;
