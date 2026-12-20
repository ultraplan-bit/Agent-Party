import { invoke } from "@tauri-apps/api/core";
import {
  cpaApi,
  type CpaManagementProxyResponse,
} from "@/lib/api/cpa";

export type CpaHttpMethod =
  | "GET"
  | "HEAD"
  | "POST"
  | "PUT"
  | "PATCH"
  | "DELETE";

export interface CpaBuiltinOAuthProvider {
  id: string;
  label: string;
  flowHint: "browser" | "device" | "import";
  badge?: string;
}

/** Built-in OAuth providers natively supported by CLIProxyAPI v8.1.29. */
export const CPA_BUILTIN_OAUTH_PROVIDERS: readonly CpaBuiltinOAuthProvider[] = [
  { id: "claude", label: "Claude", flowHint: "browser" },
  { id: "codex", label: "Codex (ChatGPT)", flowHint: "browser" },
  { id: "antigravity", label: "Antigravity", flowHint: "browser" },
  { id: "copilot", label: "GitHub Copilot", flowHint: "device" },
  { id: "xai", label: "xAI (Grok)", flowHint: "browser" },
  { id: "kimi", label: "Kimi (.com)", flowHint: "device" },
  { id: "kimi-ai", label: "Kimi AI (.ai)", flowHint: "device" },
  { id: "devin", label: "Devin", flowHint: "browser" },
  { id: "meta", label: "Meta AI", flowHint: "device" },
];

const CPA_WEBUI_OAUTH_PROVIDERS = new Set([
  "claude",
  "anthropic",
  "codex",
  "antigravity",
  "xai",
  "devin",
]);

export interface CpaCredentialRefreshError {
  code?: string;
  message?: string;
  http_status?: number;
}

export interface CpaCredentialModelAlias {
  name: string;
  alias: string;
  fork?: boolean;
  "force-mapping"?: boolean;
  openapi?: boolean;
}

export interface CpaCredential {
  id: string;
  auth_index: string;
  name: string;
  type?: string;
  provider: string;
  label?: string;
  email?: string;
  account?: string;
  account_type?: string;
  project_id?: string;
  status?: string;
  status_message?: string;
  disabled?: boolean;
  unavailable?: boolean;
  runtime_only?: boolean;
  source?: string;
  size?: number;
  success?: number;
  failed?: number;
  next_retry_after?: string | null;
  created_at?: string;
  updated_at?: string;
  last_refresh?: string;
  priority?: number;
  weight?: number;
  note?: string;
  request_retry?: number;
  oauth_provider?: string;
  organization_type?: string;
  rate_limit_tier?: string;
  access_token_expires_at?: string;
  next_refresh_after?: string;
  requires_sign_in?: boolean;
  renewal_state?: string;
  recovery_stage?: string;
  quota_blocked?: boolean;
  adopted?: boolean;
  adopted_at?: string;
  inference_verified?: boolean;
  last_inference_verified_at?: string;
  renewal_verified?: boolean;
  last_renewal_verified_at?: string;
  refresh_error?: CpaCredentialRefreshError | null;
  next_action?: string;
  recovery_hint?: string;
  siwc_bind_supported?: boolean;
  use_siwc?: boolean;
  siwc_status?: "off" | "valid" | "invalid" | string;
  siwc_bound?: boolean;
  siwc_expires_at?: string;
  supports_quota?: boolean;
  quota_provider?: string;
  quota_plugin_id?: string;
  tos_appeal_url?: string;
  tos_appeal_url_text?: string;
  cooldowns?: unknown;
}

/** Non-secret credential routing fields returned by redacted `/credentials/download`. */
export interface CpaCredentialDetails {
  prefix?: string;
  proxy_url?: string;
  priority?: number;
  weight?: number;
  note?: string;
  request_retry?: number;
  disable_cooling?: boolean | null;
  "disable-cooling"?: boolean | null;
  excluded_models?: string[];
  model_aliases?: CpaCredentialModelAlias[];
  email?: string;
  project_id?: string;
  account_id?: string;
  chatgpt_account_id?: string;
  location?: string;
  type?: string;
  provider?: string;
}

export interface CpaCredentialFieldPatch {
  prefix?: string | null;
  proxy_url?: string | null;
  priority?: number | null;
  weight?: number | null;
  note?: string | null;
  request_retry?: number | null;
  disable_cooling?: boolean | null;
  excluded_models?: string[] | null;
  model_aliases?: CpaCredentialModelAlias[] | null;
}

export interface CpaCredentialModel {
  id: string;
  display_name?: string;
  type?: string;
  owned_by?: string;
}

export interface CpaOAuthStartOptions {
  provider: string;
  name?: string;
  authIndex?: string;
  proxyUrl?: string;
  verify?: boolean;
  verifyModel?: string;
}

export interface CpaOAuthStartResponse {
  status?: string;
  url?: string;
  state: string;
  flow?: string;
  user_code?: string;
  verification_uri?: string;
  verification_uri_complete?: string;
  expires_in?: number;
  target_auth_id?: string;
}

export interface CpaOAuthStatusResponse {
  status: "wait" | "ok" | "error";
  error?: string;
  auth_id?: string;
  saved?: boolean;
  adopted?: boolean;
  adopt_error?: string;
  verify_error?: string;
}

export interface CpaVerifyCredentialResponse {
  status: "ok" | "error";
  verified: boolean;
  error?: string;
  recovery_stage?: string;
  renewal_state?: string;
  quota_blocked?: boolean;
  inference_verified?: boolean;
  credential?: CpaCredential;
}

export interface CpaPluginConfigField {
  name: string;
  type?: string;
  default?: unknown;
  enum_values?: string[];
  description?: string;
}

export interface CpaPluginOAuthProviderEntry {
  identifier: string;
  name: string;
  logo?: string;
}

export interface CpaPluginManagementRoute {
  method: string;
  path: string;
}

export interface CpaPluginMenu {
  path: string;
  menu: string;
  description?: string;
}

export interface CpaPluginExtensionDrawerTab {
  id: string;
  target: "account-detail";
  providers: string[];
  label: string | Record<string, string>;
  entry: string;
  order?: number;
}

export interface CpaPluginExtensionManifest {
  schemaVersion: 1;
  ui?: {
    nativeKit?: boolean;
    shell?: "full-bleed" | "contained";
  };
  locales?: Record<string, { name?: string; description?: string }>;
  providers?: Record<string, unknown>;
  drawerTabs?: CpaPluginExtensionDrawerTab[];
}

export interface CpaPluginMetadata {
  name?: string;
  version?: string;
  author?: string;
  github_repository?: string;
  logo?: string;
  config_fields?: CpaPluginConfigField[];
}

export interface CpaPluginEntry {
  id: string;
  path?: string;
  configured: boolean;
  registered: boolean;
  priority?: number;
  fused?: boolean;
  artifact_sha256?: string;
  runtime_generation?: number;
  enabled: boolean;
  effective_enabled: boolean;
  supports_oauth: boolean;
  oauth_provider?: string;
  oauth_providers?: string[];
  oauth_provider_entries?: CpaPluginOAuthProviderEntry[];
  supports_quota?: boolean;
  quota_provider?: string;
  logo?: string;
  config_fields?: CpaPluginConfigField[];
  menus?: CpaPluginMenu[];
  management_routes?: CpaPluginManagementRoute[];
  metadata?: CpaPluginMetadata | null;
}

export interface CpaPluginListResponse {
  plugins_enabled: boolean;
  plugins_dir: string;
  plugins: CpaPluginEntry[];
  pluginSupport?: boolean;
}

export interface CpaPluginStoreSource {
  id: string;
  name: string;
  url: string;
}

export interface CpaPluginStoreSourceError {
  source_id: string;
  source_name: string;
  source_url: string;
  message: string;
}

export interface CpaPluginStoreEntry {
  store_id: string;
  source_id: string;
  source_name: string;
  source_url: string;
  id: string;
  name: string;
  description: string;
  author: string;
  version: string;
  repository?: string;
  install_type?: string;
  auth_required?: boolean;
  auth_configured?: boolean;
  platforms?: Array<{ goos: string; goarch: string }>;
  logo?: string;
  homepage?: string;
  license?: string;
  tags?: string[];
  installed: boolean;
  installed_version?: string;
  installed_source_id?: string;
  enabled: boolean;
  effective_enabled: boolean;
  registered: boolean;
  update_available: boolean;
}

export interface CpaPluginStoreResponse {
  plugins_enabled: boolean;
  plugins_dir: string;
  sources: CpaPluginStoreSource[];
  source_errors?: CpaPluginStoreSourceError[];
  plugins: CpaPluginStoreEntry[];
}

export interface CpaPluginInstallResponse {
  status: string;
  source_id?: string;
  source_name?: string;
  id: string;
  version?: string;
  install_type?: string;
  path?: string;
  plugins_enabled?: boolean;
  restart_required?: boolean;
}

export interface CpaLocalPluginInstallResult {
  id: string;
  version: string | null;
  fileName: string;
  path: string;
  registered: boolean;
  restartRequired: boolean;
}

export interface CpaVertexImportResponse {
  status?: string;
  "auth-file"?: string;
  project_id?: string;
  email?: string;
  location?: string;
}

export interface CpaApiCallRequest {
  auth_index?: string;
  method: string;
  url: string;
  proxy_url?: string;
  header?: Record<string, string>;
  data?: string;
}

export interface CpaApiCallResponse {
  status_code: number;
  header?: Record<string, string[]>;
  body: string;
}

export class CpaManagementError extends Error {
  status: number;
  payload: unknown;

  constructor(message: string, status: number, payload?: unknown) {
    super(message);
    this.name = "CpaManagementError";
    this.status = status;
    this.payload = payload;
  }
}

function extractCpaErrorMessage(body: unknown, fallback: string): string {
  if (typeof body === "string" && body.trim()) {
    return body.trim();
  }
  if (body && typeof body === "object") {
    const rec = body as Record<string, unknown>;
    const msg =
      (typeof rec.message === "string" && rec.message.trim()) ||
      (typeof rec.error === "string" && rec.error.trim());
    if (msg) return msg;
    if (rec.error && typeof rec.error === "object") {
      const nested = (rec.error as Record<string, unknown>).message;
      if (typeof nested === "string" && nested.trim()) return nested.trim();
    }
  }
  return fallback;
}

function assertOk<T>(
  resp: CpaManagementProxyResponse<T>,
  fallbackMessage: string,
): CpaManagementProxyResponse<T> {
  if (resp.status < 200 || resp.status >= 300) {
    throw new CpaManagementError(
      extractCpaErrorMessage(
        resp.body,
        `${fallbackMessage} (HTTP ${resp.status})`,
      ),
      resp.status,
      resp.body,
    );
  }
  return resp;
}

export const cpaManagementApi = {
  // ─── OAuth & Import ──────────────────────────────────────────

  async startOAuthLogin(
    options: CpaOAuthStartOptions,
  ): Promise<CpaOAuthStartResponse> {
    const normalizedProvider = options.provider.trim();
    const lower = normalizedProvider.toLowerCase();
    const v8Provider = lower === "anthropic" ? "claude" : normalizedProvider;
    const params = new URLSearchParams({ provider: v8Provider });
    if (CPA_WEBUI_OAUTH_PROVIDERS.has(lower)) {
      params.set("is_webui", "true");
    }
    if (options.name) params.set("name", options.name);
    if (options.authIndex) params.set("auth_index", options.authIndex);
    if (options.proxyUrl?.trim()) params.set("proxy_url", options.proxyUrl.trim());
    if (options.verify) params.set("verify", "true");
    if (options.verifyModel?.trim()) {
      params.set("verify_model", options.verifyModel.trim());
    }

    const resp = assertOk(
      await cpaApi.managementRequest<CpaOAuthStartResponse>(
        "GET",
        `/v8/management/oauth/auth-url?${params.toString()}`,
      ),
      "Failed to start OAuth login",
    );
    return resp.body;
  },

  async getOAuthStatus(state: string): Promise<CpaOAuthStatusResponse> {
    const resp = assertOk(
      await cpaApi.managementRequest<CpaOAuthStatusResponse>(
        "GET",
        `/v8/management/oauth/status?state=${encodeURIComponent(state)}`,
      ),
      "Failed to read OAuth status",
    );
    return resp.body;
  },

  async submitOAuthCallback(payload: {
    provider?: string;
    redirectUrl?: string;
    state?: string;
    code?: string;
    error?: string;
  }): Promise<{ status: string }> {
    const body: Record<string, string> = {};
    if (payload.provider) body.provider = payload.provider;
    if (payload.redirectUrl) body.redirect_url = payload.redirectUrl;
    if (payload.state) body.state = payload.state;
    if (payload.code) body.code = payload.code;
    if (payload.error) body.error = payload.error;
    const resp = assertOk(
      await cpaApi.managementRequest<{ status: string }>(
        "POST",
        "/v8/management/oauth/callback",
        body,
      ),
      "Failed to submit OAuth callback",
    );
    return resp.body;
  },

  async cancelOAuthSession(state: string): Promise<void> {
    await cpaApi.managementRequest(
      "DELETE",
      `/v8/management/oauth/session?state=${encodeURIComponent(state)}`,
    );
  },

  async startSiwcBind(name: string): Promise<CpaOAuthStartResponse> {
    const resp = assertOk(
      await cpaApi.managementRequest<CpaOAuthStartResponse>(
        "POST",
        "/v8/management/oauth/siwc/bind",
        { name },
      ),
      "Failed to start Codex SIWC binding",
    );
    return resp.body;
  },

  async getSiwcStatus(
    name: string,
  ): Promise<{ status: "off" | "valid" | "invalid" }> {
    const resp = assertOk(
      await cpaApi.managementRequest<{ status: "off" | "valid" | "invalid" }>(
        "GET",
        `/v8/management/oauth/siwc/status?name=${encodeURIComponent(name)}`,
      ),
      "Failed to read Codex SIWC status",
    );
    return resp.body;
  },

  importVertexCredential(
    filePath: string,
    location?: string,
  ): Promise<CpaVertexImportResponse> {
    return invoke("cpa_oauth_import_vertex", {
      filePath,
      location: location?.trim() || null,
    });
  },

  // ─── Credentials ─────────────────────────────────────────────

  async listCredentials(): Promise<CpaCredential[]> {
    const resp = assertOk(
      await cpaApi.managementRequest<{ files?: CpaCredential[] }>(
        "GET",
        "/v8/management/credentials",
      ),
      "Failed to list credentials",
    );
    return resp.body?.files ?? [];
  },

  async getCredentialDetails(name: string): Promise<CpaCredentialDetails> {
    const resp = assertOk(
      await cpaApi.managementRequest<CpaCredentialDetails>(
        "GET",
        `/v8/management/credentials/download?name=${encodeURIComponent(name)}`,
      ),
      "Failed to read credential details",
    );
    return resp.body ?? {};
  },

  async setCredentialDisabled(
    name: string,
    disabled: boolean,
    authIndex?: string,
  ): Promise<void> {
    const body: Record<string, unknown> = { name, disabled };
    if (authIndex) body.auth_index = authIndex;
    assertOk(
      await cpaApi.managementRequest(
        "PATCH",
        "/v8/management/credentials/status",
        body,
      ),
      "Failed to update credential status",
    );
  },

  async patchCredentialFields(
    name: string,
    patch: CpaCredentialFieldPatch,
  ): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "PATCH",
        "/v8/management/credentials/fields",
        { name, ...patch },
      ),
      "Failed to update credential fields",
    );
  },

  async verifyCredential(
    name: string,
    model?: string,
  ): Promise<CpaVerifyCredentialResponse> {
    const body: Record<string, string> = { name };
    if (model?.trim()) body.model = model.trim();
    const resp = await cpaApi.managementRequest<CpaVerifyCredentialResponse>(
      "POST",
      "/v8/management/credentials/verify",
      body,
    );
    if (resp.status >= 200 && resp.status < 300) {
      return resp.body;
    }
    const errMsg = extractCpaErrorMessage(
      resp.body,
      `Verification failed (HTTP ${resp.status})`,
    );
    throw new CpaManagementError(errMsg, resp.status, resp.body);
  },

  async refreshCredentials(): Promise<unknown> {
    const resp = assertOk(
      await cpaApi.managementRequest(
        "POST",
        "/v8/management/credentials/refresh",
        {},
      ),
      "Failed to refresh credentials",
    );
    return resp.body;
  },

  async getCredentialModels(name: string): Promise<CpaCredentialModel[]> {
    const resp = assertOk(
      await cpaApi.managementRequest<{ models?: CpaCredentialModel[] }>(
        "GET",
        `/v8/management/credentials/models?name=${encodeURIComponent(name)}`,
      ),
      "Failed to load credential models",
    );
    return resp.body?.models ?? [];
  },

  async deleteCredential(name: string): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "DELETE",
        `/v8/management/credentials?name=${encodeURIComponent(name)}`,
      ),
      "Failed to delete credential",
    );
  },

  async resetCredentialCooldown(authIndex: string): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "POST",
        "/v8/management/routing/cooldown/reset",
        { auth_index: authIndex },
      ),
      "Failed to reset credential cooldown",
    );
  },

  async releaseSessionAffinity(params: {
    name?: string;
    authIndex?: string;
    sessionId?: string;
  }): Promise<{ removed?: number; active?: boolean }> {
    const search = new URLSearchParams();
    if (params.sessionId) search.set("session_id", params.sessionId);
    else if (params.authIndex) search.set("auth_index", params.authIndex);
    else if (params.name) search.set("name", params.name);
    const resp = assertOk(
      await cpaApi.managementRequest<{ removed?: number; active?: boolean }>(
        "DELETE",
        `/v8/management/routing/session-affinity?${search.toString()}`,
      ),
      "Failed to release session affinity",
    );
    return resp.body ?? {};
  },

  // ─── Channel-Level OAuth Model Rules ─────────────────────────

  async getOAuthModelAliases(): Promise<
    Record<string, CpaCredentialModelAlias[]>
  > {
    const resp = await cpaApi.managementRequest<
      Record<string, CpaCredentialModelAlias[]>
    >("GET", "/v8/management/config/oauth/model-alias");
    if (resp.status === 404) return {};
    assertOk(resp, "Failed to read channel model aliases");
    return resp.body && typeof resp.body === "object" && !Array.isArray(resp.body)
      ? resp.body
      : {};
  },

  async saveOAuthModelAliases(
    channel: string,
    aliases: CpaCredentialModelAlias[],
  ): Promise<void> {
    const ch = channel.trim().toLowerCase();
    if (!ch) throw new Error("Channel is required");
    const encoded = encodeURIComponent(ch);
    if (aliases.length === 0) {
      const resp = await cpaApi.managementRequest(
        "DELETE",
        `/v8/management/config/oauth/model-alias/${encoded}`,
      );
      if (resp.status !== 404) {
        assertOk(resp, "Failed to clear channel model aliases");
      }
      return;
    }
    assertOk(
      await cpaApi.managementRequest(
        "PUT",
        `/v8/management/config/oauth/model-alias/${encoded}`,
        aliases,
      ),
      "Failed to save channel model aliases",
    );
  },

  async getOAuthExcludedModels(): Promise<Record<string, string[]>> {
    const resp = await cpaApi.managementRequest<Record<string, string[]>>(
      "GET",
      "/v8/management/config/oauth/excluded-models",
    );
    if (resp.status === 404) return {};
    assertOk(resp, "Failed to read channel excluded models");
    return resp.body && typeof resp.body === "object" && !Array.isArray(resp.body)
      ? resp.body
      : {};
  },

  async saveOAuthExcludedModels(
    channel: string,
    models: string[],
  ): Promise<void> {
    const ch = channel.trim().toLowerCase();
    if (!ch) throw new Error("Channel is required");
    const encoded = encodeURIComponent(ch);
    const cleaned = Array.from(
      new Set(models.map((m) => m.trim()).filter(Boolean)),
    );
    if (cleaned.length === 0) {
      const resp = await cpaApi.managementRequest(
        "DELETE",
        `/v8/management/config/oauth/excluded-models/${encoded}`,
      );
      if (resp.status !== 404) {
        assertOk(resp, "Failed to clear channel excluded models");
      }
      return;
    }
    assertOk(
      await cpaApi.managementRequest(
        "PUT",
        `/v8/management/config/oauth/excluded-models/${encoded}`,
        cleaned,
      ),
      "Failed to save channel excluded models",
    );
  },

  // ─── Authenticated API Call & Plugin Quota Proxy ─────────────

  async apiCall(request: CpaApiCallRequest): Promise<CpaApiCallResponse> {
    const resp = assertOk(
      await cpaApi.managementRequest<CpaApiCallResponse>(
        "POST",
        "/v8/management/requests/api-call",
        request,
      ),
      "CPA upstream API call failed",
    );
    return resp.body;
  },

  async fetchPluginQuota(pluginId: string, authIndex: string): Promise<unknown> {
    const resp = assertOk(
      await cpaApi.managementRequest(
        "POST",
        `/v8/management/plugins/${encodeURIComponent(pluginId)}/quota`,
        { auth_index: authIndex },
      ),
      "Failed to fetch plugin quota",
    );
    return resp.body;
  },

  async resetPluginQuota(pluginId: string, authIndex: string): Promise<unknown> {
    const resp = assertOk(
      await cpaApi.managementRequest(
        "DELETE",
        `/v8/management/plugins/${encodeURIComponent(pluginId)}/quota?auth_index=${encodeURIComponent(authIndex)}`,
      ),
      "Failed to reset plugin quota",
    );
    return resp.body;
  },

  // ─── Plugins & Plugin Store ──────────────────────────────────

  async listPlugins(): Promise<CpaPluginListResponse> {
    const resp = assertOk(
      await cpaApi.managementRequest<CpaPluginListResponse>(
        "GET",
        "/v8/management/plugins",
      ),
      "Failed to list CPA plugins",
    );
    return {
      plugins_enabled: Boolean(resp.body?.plugins_enabled),
      plugins_dir: resp.body?.plugins_dir ?? "",
      plugins: resp.body?.plugins ?? [],
      pluginSupport: resp.headers.pluginSupport ?? undefined,
    };
  },

  async listPluginStore(refresh = false): Promise<CpaPluginStoreResponse> {
    const path = refresh
      ? "/v8/management/plugins/store?refresh=true"
      : "/v8/management/plugins/store";
    const resp = assertOk(
      await cpaApi.managementRequest<CpaPluginStoreResponse>("GET", path),
      "Failed to load CPA plugin store",
    );
    return {
      plugins_enabled: Boolean(resp.body?.plugins_enabled),
      plugins_dir: resp.body?.plugins_dir ?? "",
      sources: resp.body?.sources ?? [],
      source_errors: resp.body?.source_errors ?? [],
      plugins: resp.body?.plugins ?? [],
    };
  },

  async installPluginFromStore(
    pluginId: string,
    version?: string,
    sourceId?: string,
  ): Promise<CpaPluginInstallResponse> {
    const body = version?.trim() ? { version: version.trim() } : {};
    const qs = new URLSearchParams();
    if (sourceId?.trim()) qs.set("source", sourceId.trim());
    const suffix = qs.toString() ? `?${qs.toString()}` : "";
    const resp = assertOk(
      await cpaApi.managementRequest<CpaPluginInstallResponse>(
        "POST",
        `/v8/management/plugins/store/${encodeURIComponent(pluginId)}/install${suffix}`,
        body,
      ),
      "Failed to install plugin from store",
    );
    return resp.body;
  },

  async fetchPluginExtensionManifest(
    plugin: Pick<
      CpaPluginEntry,
      "id" | "runtime_generation" | "artifact_sha256"
    >,
  ): Promise<CpaPluginExtensionManifest | null> {
    if (plugin.runtime_generation == null) return null;
    try {
      const resp = await cpaManagementApi.invokePluginRoute<unknown>(
        plugin,
        "GET",
        `cpamp-ext/${encodeURIComponent(plugin.id)}/manifest`,
      );
      if (resp.status < 200 || resp.status >= 300) return null;
      const body = resp.body;
      if (!body || typeof body !== "object" || Array.isArray(body)) return null;
      const rec = body as Record<string, unknown>;
      if (rec.schemaVersion !== 1) return null;
      const rawTabs = Array.isArray(rec.drawerTabs) ? rec.drawerTabs : [];
      const drawerTabs: CpaPluginExtensionDrawerTab[] = [];
      for (const item of rawTabs) {
        if (!item || typeof item !== "object" || Array.isArray(item)) continue;
        const tab = item as Record<string, unknown>;
        if (
          typeof tab.id === "string" &&
          tab.id.trim() &&
          tab.target === "account-detail" &&
          typeof tab.entry === "string" &&
          tab.entry.trim()
        ) {
          drawerTabs.push({
            id: tab.id.trim(),
            target: "account-detail",
            providers: Array.isArray(tab.providers)
              ? tab.providers
                  .filter((p): p is string => typeof p === "string")
                  .map((p) => p.trim().toLowerCase())
                  .filter(Boolean)
              : [],
            label:
              typeof tab.label === "string" ||
              (tab.label && typeof tab.label === "object")
                ? (tab.label as string | Record<string, string>)
                : tab.id.trim(),
            entry: tab.entry.trim(),
            order: typeof tab.order === "number" ? tab.order : 0,
          });
        }
      }
      return {
        schemaVersion: 1,
        ui:
          rec.ui && typeof rec.ui === "object"
            ? (rec.ui as CpaPluginExtensionManifest["ui"])
            : undefined,
        locales:
          rec.locales && typeof rec.locales === "object"
            ? (rec.locales as CpaPluginExtensionManifest["locales"])
            : undefined,
        providers:
          rec.providers && typeof rec.providers === "object"
            ? (rec.providers as Record<string, unknown>)
            : undefined,
        ...(drawerTabs.length > 0 ? { drawerTabs } : {}),
      };
    } catch {
      return null;
    }
  },

  async deletePlugin(pluginId: string): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "DELETE",
        `/v8/management/plugins/${encodeURIComponent(pluginId)}`,
      ),
      "Failed to delete plugin",
    );
  },

  async getPluginConfig(pluginId: string): Promise<Record<string, unknown>> {
    const resp = await cpaApi.managementRequest<Record<string, unknown>>(
      "GET",
      `/v8/management/config/plugins/configs/${encodeURIComponent(pluginId)}`,
    );
    if (resp.status === 404) {
      return {};
    }
    assertOk(resp, "Failed to read plugin configuration");
    return resp.body && typeof resp.body === "object" ? resp.body : {};
  },

  async putPluginConfig(
    pluginId: string,
    config: Record<string, unknown>,
  ): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "PUT",
        `/v8/management/config/plugins/configs/${encodeURIComponent(pluginId)}`,
        config,
      ),
      "Failed to save plugin configuration",
    );
  },

  async patchPluginConfig(
    pluginId: string,
    patch: Record<string, unknown>,
  ): Promise<void> {
    assertOk(
      await cpaApi.managementRequest(
        "PATCH",
        `/v8/management/config/plugins/configs/${encodeURIComponent(pluginId)}`,
        patch,
      ),
      "Failed to update plugin configuration",
    );
  },

  async setPluginEnabled(pluginId: string, enabled: boolean): Promise<void> {
    await cpaManagementApi.patchPluginConfig(pluginId, { enabled });
  },

  /**
   * Invoke a plugin-owned management route (`/v8/management/plugin-routes/<id>/<subpath>`)
   * with the required `X-CPA-Plugin-Generation` and recommended `X-CPA-Plugin-SHA256` headers.
   */
  async invokePluginRoute<T = unknown>(
    plugin: Pick<
      CpaPluginEntry,
      "id" | "runtime_generation" | "artifact_sha256"
    >,
    method: CpaHttpMethod,
    subpath: string,
    body?: unknown,
  ): Promise<CpaManagementProxyResponse<T>> {
    if (plugin.runtime_generation == null) {
      throw new Error("Plugin is not currently registered at runtime");
    }
    const cleanSubpath = subpath.trim().replace(/^\/+/, "");
    const headers: Record<string, string> = {
      "X-CPA-Plugin-Generation": String(plugin.runtime_generation),
    };
    if (plugin.artifact_sha256) {
      headers["X-CPA-Plugin-SHA256"] = plugin.artifact_sha256;
    }
    return cpaApi.managementRequest<T>(
      method,
      `/v8/management/plugin-routes/${encodeURIComponent(plugin.id)}/${cleanSubpath}`,
      body,
      headers,
    );
  },

  installLocalPlugin(filePath: string): Promise<CpaLocalPluginInstallResult> {
    return invoke("cpa_install_local_plugin", { filePath });
  },
};
