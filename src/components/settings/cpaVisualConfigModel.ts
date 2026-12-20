import type {
  CpaDisableImageGenerationMode,
  CpaPluginStoreAuthApplyTo,
  CpaPluginStoreAuthRule,
  CpaPluginStoreAuthType,
} from "@/lib/api/cpa";

export type CpaSecretKeyAction = "unchanged" | "replace" | "clear";

export interface PluginStoreAuthRuleDraft {
  id: string;
  match: string;
  applyTo: CpaPluginStoreAuthApplyTo[];
  type: CpaPluginStoreAuthType;
  tokenEnv: string;
  usernameEnv: string;
  passwordEnv: string;
  headerName: string;
  headerValueEnv: string;
  allowInsecure: boolean;
}

export interface CpaVisualConfigDraft {
  // Requests & Network
  proxyUrl: string;
  passthroughHeaders: boolean;

  // Server & TLS
  commercialMode: boolean;
  tlsEnable: boolean;
  tlsCert: string;
  tlsKey: string;

  // Management & Control Panel
  rmAllowRemote: boolean;
  rmDisableControlPanel: boolean;
  rmDisableAutoUpdatePanel: boolean;
  rmPanelRepo: string;
  rmSecretKeyConfigured: boolean;
  rmSecretKeyAction: CpaSecretKeyAction;
  rmSecretKey: string;

  // Observability, Usage & pprof
  usageStatisticsEnabled: boolean;
  redisUsageQueueRetentionSeconds: string;
  pprofEnable: boolean;
  pprofAddr: string;

  // OAuth, Refresh Workers & Quota Fallback
  authDir: string;
  authAutoRefreshWorkers: string;
  wsAuth: boolean;
  agSignatureCache: boolean;
  agSignatureBypassStrict: boolean;
  quotaAntigravityCredits: boolean;
  quotaSwitchProject: boolean;
  quotaSwitchPreviewModel: boolean;

  // Plugins & Plugin Store Auth
  pluginsEnabled: boolean;
  pluginsDir: string;
  pluginStoreSourcesText: string;
  pluginStoreAuth: PluginStoreAuthRuleDraft[];

  // Multimedia
  disableImageGeneration: CpaDisableImageGenerationMode;
  gptImage2BaseModel: string;
  videoResultAuthCacheTtl: string;

  // Upstream Headers & Cloaking
  disableClaudeCloakMode: boolean;
  claudeUserAgent: string;
  claudePackageVersion: string;
  claudeRuntimeVersion: string;
  claudeOs: string;
  claudeArch: string;
  claudeTimeout: string;
  claudeStabilizeDeviceProfile: boolean;
  codexIdentityConfuse: boolean;
  codexUserAgent: string;
  codexBetaFeatures: string;
}

export const PLUGIN_STORE_AUTH_TYPES: readonly CpaPluginStoreAuthType[] = [
  "none",
  "bearer",
  "basic",
  "header",
  "github-token",
];

export const PLUGIN_STORE_AUTH_APPLY_TO: readonly CpaPluginStoreAuthApplyTo[] =
  ["registry", "metadata", "artifact"];

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function asNumberString(value: unknown): string {
  if (typeof value === "number" && Number.isFinite(value)) return String(value);
  if (typeof value === "string" && value.trim()) return value.trim();
  return "";
}

export function parseDisableImageGeneration(
  raw: unknown,
): CpaDisableImageGenerationMode {
  if (raw === true) return "true";
  if (typeof raw === "string") {
    const normalized = raw.trim().toLowerCase();
    if (normalized === "true") return "true";
    if (normalized === "chat") return "chat";
    if (normalized === "passthrough") return "passthrough";
  }
  return "false";
}

function serializeDisableImageGeneration(
  mode: CpaDisableImageGenerationMode,
): boolean | "chat" | "passthrough" {
  if (mode === "chat" || mode === "passthrough") return mode;
  return mode === "true";
}

function parsePluginStoreAuthRules(raw: unknown): PluginStoreAuthRuleDraft[] {
  if (!Array.isArray(raw)) return [];
  const out: PluginStoreAuthRuleDraft[] = [];
  raw.forEach((item, idx) => {
    const rec = asRecord(item);
    const rawType = asString(rec.type).trim().toLowerCase();
    const type: CpaPluginStoreAuthType = PLUGIN_STORE_AUTH_TYPES.includes(
      rawType as CpaPluginStoreAuthType,
    )
      ? (rawType as CpaPluginStoreAuthType)
      : "none";
    const rawApply = Array.isArray(rec["apply-to"])
      ? rec["apply-to"]
      : Array.isArray(rec.apply_to)
        ? rec.apply_to
        : [];
    const applyTo = rawApply
      .map((s) => String(s ?? "").trim().toLowerCase())
      .filter((s): s is CpaPluginStoreAuthApplyTo =>
        PLUGIN_STORE_AUTH_APPLY_TO.includes(s as CpaPluginStoreAuthApplyTo),
      );
    const rule: PluginStoreAuthRuleDraft = {
      id: `store-auth-${idx}`,
      match: asString(rec.match),
      applyTo,
      type,
      tokenEnv: asString(rec["token-env"]),
      usernameEnv: asString(rec["username-env"]),
      passwordEnv: asString(rec["password-env"]),
      headerName: asString(rec["header-name"]),
      headerValueEnv: asString(rec["header-value-env"]),
      allowInsecure: Boolean(rec["allow-insecure"] ?? rec.allow_insecure),
    };
    if (
      rule.match.trim() ||
      rule.type !== "none" ||
      rule.applyTo.length > 0 ||
      rule.tokenEnv.trim() ||
      rule.usernameEnv.trim() ||
      rule.passwordEnv.trim() ||
      rule.headerName.trim() ||
      rule.headerValueEnv.trim() ||
      rule.allowInsecure
    ) {
      out.push(rule);
    }
  });
  return out;
}

export function serializePluginStoreAuthRules(
  rules: PluginStoreAuthRuleDraft[],
): CpaPluginStoreAuthRule[] {
  const out: CpaPluginStoreAuthRule[] = [];
  for (const rule of rules) {
    const match = rule.match.trim();
    if (!match) continue;
    const item: CpaPluginStoreAuthRule = {
      match,
      type: rule.type,
    };
    if (rule.applyTo.length > 0) item["apply-to"] = [...rule.applyTo];
    if (rule.tokenEnv.trim()) item["token-env"] = rule.tokenEnv.trim();
    if (rule.usernameEnv.trim()) item["username-env"] = rule.usernameEnv.trim();
    if (rule.passwordEnv.trim()) item["password-env"] = rule.passwordEnv.trim();
    if (rule.headerName.trim()) item["header-name"] = rule.headerName.trim();
    if (rule.headerValueEnv.trim()) {
      item["header-value-env"] = rule.headerValueEnv.trim();
    }
    if (rule.allowInsecure) item["allow-insecure"] = true;
    out.push(item);
  }
  return out;
}

export function parseCpaVisualConfig(
  rawConfig?: Record<string, unknown>,
): CpaVisualConfigDraft {
  const cfg = asRecord(rawConfig);
  const server = asRecord(cfg.server);
  const tls = asRecord(server.tls);
  const management = asRecord(cfg.management);
  const requests = asRecord(cfg.requests);
  const observability = asRecord(cfg.observability);
  const usage = asRecord(observability.usage);
  const pprof = asRecord(observability.pprof);
  const oauth = asRecord(cfg.oauth);
  const oauthProviders = asRecord(oauth.providers);
  const aistudio = asRecord(oauthProviders.aistudio);
  const antigravity = asRecord(oauthProviders.antigravity);
  const codex = asRecord(oauthProviders.codex);
  const codexHeaders = asRecord(codex["header-defaults"]);
  const quotaExceeded = asRecord(cfg["quota-exceeded"]);
  const plugins = asRecord(cfg.plugins);
  const multimedia = asRecord(cfg.multimedia);
  const upstream = asRecord(cfg.upstream);
  const upstreamClaude = asRecord(upstream.claude);
  const claudeHeaders = asRecord(upstreamClaude["header-defaults"]);

  const rawSources = Array.isArray(plugins["store-sources"])
    ? plugins["store-sources"]
    : [];
  const storeSources = rawSources
    .map((s) => (typeof s === "string" ? s.trim() : ""))
    .filter(Boolean);

  return {
    proxyUrl: asString(requests["proxy-url"]),
    passthroughHeaders: Boolean(requests["passthrough-headers"]),

    commercialMode: Boolean(server["commercial-mode"]),
    tlsEnable: Boolean(tls.enable),
    tlsCert: asString(tls.cert),
    tlsKey: asString(tls.key),

    rmAllowRemote: Boolean(management["allow-remote"]),
    rmDisableControlPanel: Boolean(management["disable-control-panel"]),
    rmDisableAutoUpdatePanel: Boolean(management["disable-auto-update-panel"]),
    rmPanelRepo: asString(
      management["panel-github-repository"] ?? management["panel-repo"],
    ),
    rmSecretKeyConfigured: asString(management["secret-key"]).trim().length > 0,
    rmSecretKeyAction: "unchanged",
    rmSecretKey: "",

    usageStatisticsEnabled:
      usage["usage-statistics-enabled"] !== undefined
        ? Boolean(usage["usage-statistics-enabled"])
        : true,
    redisUsageQueueRetentionSeconds: asNumberString(
      usage["redis-usage-queue-retention-seconds"],
    ),
    pprofEnable: Boolean(pprof.enable),
    pprofAddr: asString(pprof.addr, "127.0.0.1:8316"),

    authDir: asString(oauth["auth-dir"]),
    authAutoRefreshWorkers: asNumberString(oauth["auth-auto-refresh-workers"]),
    wsAuth: aistudio["ws-auth"] !== undefined ? Boolean(aistudio["ws-auth"]) : true,
    agSignatureCache:
      antigravity["signature-cache-enabled"] !== undefined
        ? Boolean(antigravity["signature-cache-enabled"])
        : true,
    agSignatureBypassStrict: Boolean(antigravity["signature-bypass-strict"]),
    quotaAntigravityCredits: Boolean(antigravity["antigravity-credits"]),
    quotaSwitchProject:
      quotaExceeded["switch-project"] !== undefined
        ? Boolean(quotaExceeded["switch-project"])
        : true,
    quotaSwitchPreviewModel:
      quotaExceeded["switch-preview-model"] !== undefined
        ? Boolean(quotaExceeded["switch-preview-model"])
        : true,

    pluginsEnabled: Boolean(plugins.enabled),
    pluginsDir: asString(plugins.dir),
    pluginStoreSourcesText: storeSources.join("\n"),
    pluginStoreAuth: parsePluginStoreAuthRules(plugins["store-auth"]),

    disableImageGeneration: parseDisableImageGeneration(
      multimedia["disable-image-generation"],
    ),
    gptImage2BaseModel: asString(multimedia["gpt-image-2-base-model"]),
    videoResultAuthCacheTtl: asString(multimedia["video-result-auth-cache-ttl"]),

    disableClaudeCloakMode: Boolean(
      upstreamClaude["disable-claude-cloak-mode"],
    ),
    claudeUserAgent: asString(claudeHeaders["user-agent"]),
    claudePackageVersion: asString(claudeHeaders["package-version"]),
    claudeRuntimeVersion: asString(claudeHeaders["runtime-version"]),
    claudeOs: asString(claudeHeaders.os),
    claudeArch: asString(claudeHeaders.arch),
    claudeTimeout: asString(claudeHeaders.timeout),
    claudeStabilizeDeviceProfile: Boolean(
      claudeHeaders["stabilize-device-profile"],
    ),
    codexIdentityConfuse: Boolean(codex["identity-confuse"]),
    codexUserAgent: asString(codexHeaders["user-agent"]),
    codexBetaFeatures: asString(codexHeaders["beta-features"]),
  };
}

export function validateCpaVisualConfig(
  draft: CpaVisualConfigDraft,
): Record<string, string> {
  const errors: Record<string, string> = {};

  const checkNonNegInt = (val: string, key: string, label: string) => {
    const trimmed = val.trim();
    if (!trimmed) return;
    if (!/^\d+$/.test(trimmed)) {
      errors[key] = `${label}必须为非负整数`;
    }
  };

  checkNonNegInt(
    draft.redisUsageQueueRetentionSeconds,
    "redisUsageQueueRetentionSeconds",
    "用量队列保留时长",
  );
  checkNonNegInt(
    draft.authAutoRefreshWorkers,
    "authAutoRefreshWorkers",
    "自动刷新并发数",
  );

  if (draft.rmSecretKeyAction === "replace" && !draft.rmSecretKey.trim()) {
    errors.rmSecretKey = "选择替换密钥时必须填写新密钥";
  }

  return errors;
}

function setNested(
  target: Record<string, unknown>,
  path: string[],
  value: unknown,
) {
  let cursor = target;
  for (let i = 0; i < path.length - 1; i += 1) {
    const seg = path[i];
    const next = cursor[seg];
    if (!next || typeof next !== "object" || Array.isArray(next)) {
      cursor[seg] = {};
    }
    cursor = cursor[seg] as Record<string, unknown>;
  }
  cursor[path[path.length - 1]] = value;
}

function parseOptionalInt(raw: string): number {
  const trimmed = raw.trim();
  if (!trimmed) return 0;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : 0;
}

function storeAuthEqual(
  a: PluginStoreAuthRuleDraft[],
  b: PluginStoreAuthRuleDraft[],
): boolean {
  return (
    JSON.stringify(serializePluginStoreAuthRules(a)) ===
    JSON.stringify(serializePluginStoreAuthRules(b))
  );
}

/**
 * Computes a minimal RFC 7396 merge-patch containing ONLY changed fields
 * between `baseline` and `draft`, respecting local-mode read-only boundaries.
 */
export function buildCpaVisualConfigPatch(
  baseline: CpaVisualConfigDraft,
  draft: CpaVisualConfigDraft,
  options: { isRemoteMode: boolean },
): Record<string, unknown> {
  const patch: Record<string, unknown> = {};

  // Requests & Network
  if (draft.proxyUrl.trim() !== baseline.proxyUrl.trim()) {
    setNested(patch, ["requests", "proxy-url"], draft.proxyUrl.trim());
  }
  if (draft.passthroughHeaders !== baseline.passthroughHeaders) {
    setNested(
      patch,
      ["requests", "passthrough-headers"],
      draft.passthroughHeaders,
    );
  }

  // Server & TLS
  if (draft.commercialMode !== baseline.commercialMode) {
    setNested(patch, ["server", "commercial-mode"], draft.commercialMode);
  }
  if (draft.tlsEnable !== baseline.tlsEnable) {
    setNested(patch, ["server", "tls", "enable"], draft.tlsEnable);
  }
  if (draft.tlsCert.trim() !== baseline.tlsCert.trim()) {
    setNested(patch, ["server", "tls", "cert"], draft.tlsCert.trim());
  }
  if (draft.tlsKey.trim() !== baseline.tlsKey.trim()) {
    setNested(patch, ["server", "tls", "key"], draft.tlsKey.trim());
  }

  // Management (remote-only for secret-key & allow-remote to avoid local lockout)
  if (options.isRemoteMode) {
    if (draft.rmAllowRemote !== baseline.rmAllowRemote) {
      setNested(patch, ["management", "allow-remote"], draft.rmAllowRemote);
    }
    if (draft.rmDisableControlPanel !== baseline.rmDisableControlPanel) {
      setNested(
        patch,
        ["management", "disable-control-panel"],
        draft.rmDisableControlPanel,
      );
    }
    if (draft.rmDisableAutoUpdatePanel !== baseline.rmDisableAutoUpdatePanel) {
      setNested(
        patch,
        ["management", "disable-auto-update-panel"],
        draft.rmDisableAutoUpdatePanel,
      );
    }
    if (draft.rmPanelRepo.trim() !== baseline.rmPanelRepo.trim()) {
      setNested(
        patch,
        ["management", "panel-github-repository"],
        draft.rmPanelRepo.trim(),
      );
    }
    if (draft.rmSecretKeyAction === "replace" && draft.rmSecretKey.trim()) {
      setNested(patch, ["management", "secret-key"], draft.rmSecretKey.trim());
    } else if (draft.rmSecretKeyAction === "clear") {
      setNested(patch, ["management", "secret-key"], "");
    }
  }

  // Observability
  if (draft.usageStatisticsEnabled !== baseline.usageStatisticsEnabled) {
    setNested(
      patch,
      ["observability", "usage", "usage-statistics-enabled"],
      draft.usageStatisticsEnabled,
    );
  }
  if (
    draft.redisUsageQueueRetentionSeconds.trim() !==
    baseline.redisUsageQueueRetentionSeconds.trim()
  ) {
    setNested(
      patch,
      ["observability", "usage", "redis-usage-queue-retention-seconds"],
      parseOptionalInt(draft.redisUsageQueueRetentionSeconds),
    );
  }
  if (draft.pprofEnable !== baseline.pprofEnable) {
    setNested(patch, ["observability", "pprof", "enable"], draft.pprofEnable);
  }
  if (draft.pprofAddr.trim() !== baseline.pprofAddr.trim()) {
    setNested(
      patch,
      ["observability", "pprof", "addr"],
      draft.pprofAddr.trim() || "127.0.0.1:8316",
    );
  }

  // OAuth & Quota
  if (options.isRemoteMode && draft.authDir.trim() !== baseline.authDir.trim()) {
    setNested(patch, ["oauth", "auth-dir"], draft.authDir.trim());
  }
  if (
    draft.authAutoRefreshWorkers.trim() !==
    baseline.authAutoRefreshWorkers.trim()
  ) {
    setNested(
      patch,
      ["oauth", "auth-auto-refresh-workers"],
      parseOptionalInt(draft.authAutoRefreshWorkers),
    );
  }
  if (draft.wsAuth !== baseline.wsAuth) {
    setNested(
      patch,
      ["oauth", "providers", "aistudio", "ws-auth"],
      draft.wsAuth,
    );
  }
  if (draft.agSignatureCache !== baseline.agSignatureCache) {
    setNested(
      patch,
      ["oauth", "providers", "antigravity", "signature-cache-enabled"],
      draft.agSignatureCache,
    );
  }
  if (draft.agSignatureBypassStrict !== baseline.agSignatureBypassStrict) {
    setNested(
      patch,
      ["oauth", "providers", "antigravity", "signature-bypass-strict"],
      draft.agSignatureBypassStrict,
    );
  }
  if (draft.quotaAntigravityCredits !== baseline.quotaAntigravityCredits) {
    setNested(
      patch,
      ["oauth", "providers", "antigravity", "antigravity-credits"],
      draft.quotaAntigravityCredits,
    );
  }
  if (draft.quotaSwitchProject !== baseline.quotaSwitchProject) {
    setNested(
      patch,
      ["quota-exceeded", "switch-project"],
      draft.quotaSwitchProject,
    );
  }
  if (draft.quotaSwitchPreviewModel !== baseline.quotaSwitchPreviewModel) {
    setNested(
      patch,
      ["quota-exceeded", "switch-preview-model"],
      draft.quotaSwitchPreviewModel,
    );
  }

  // Plugins
  if (draft.pluginsEnabled !== baseline.pluginsEnabled) {
    setNested(patch, ["plugins", "enabled"], draft.pluginsEnabled);
  }
  if (
    options.isRemoteMode &&
    draft.pluginsDir.trim() !== baseline.pluginsDir.trim()
  ) {
    setNested(patch, ["plugins", "dir"], draft.pluginsDir.trim());
  }
  const normalizeLines = (text: string) =>
    text
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
  const nextSources = normalizeLines(draft.pluginStoreSourcesText);
  const baseSources = normalizeLines(baseline.pluginStoreSourcesText);
  if (JSON.stringify(nextSources) !== JSON.stringify(baseSources)) {
    setNested(patch, ["plugins", "store-sources"], nextSources);
  }
  if (!storeAuthEqual(draft.pluginStoreAuth, baseline.pluginStoreAuth)) {
    setNested(
      patch,
      ["plugins", "store-auth"],
      serializePluginStoreAuthRules(draft.pluginStoreAuth),
    );
  }

  // Multimedia
  if (draft.disableImageGeneration !== baseline.disableImageGeneration) {
    setNested(
      patch,
      ["multimedia", "disable-image-generation"],
      serializeDisableImageGeneration(draft.disableImageGeneration),
    );
  }
  if (draft.gptImage2BaseModel.trim() !== baseline.gptImage2BaseModel.trim()) {
    setNested(
      patch,
      ["multimedia", "gpt-image-2-base-model"],
      draft.gptImage2BaseModel.trim(),
    );
  }
  if (
    draft.videoResultAuthCacheTtl.trim() !==
    baseline.videoResultAuthCacheTtl.trim()
  ) {
    setNested(
      patch,
      ["multimedia", "video-result-auth-cache-ttl"],
      draft.videoResultAuthCacheTtl.trim(),
    );
  }

  // Upstream Headers & Cloaking
  if (draft.disableClaudeCloakMode !== baseline.disableClaudeCloakMode) {
    setNested(
      patch,
      ["upstream", "claude", "disable-claude-cloak-mode"],
      draft.disableClaudeCloakMode,
    );
  }
  if (draft.claudeUserAgent.trim() !== baseline.claudeUserAgent.trim()) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "user-agent"],
      draft.claudeUserAgent.trim(),
    );
  }
  if (
    draft.claudePackageVersion.trim() !== baseline.claudePackageVersion.trim()
  ) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "package-version"],
      draft.claudePackageVersion.trim(),
    );
  }
  if (
    draft.claudeRuntimeVersion.trim() !== baseline.claudeRuntimeVersion.trim()
  ) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "runtime-version"],
      draft.claudeRuntimeVersion.trim(),
    );
  }
  if (draft.claudeOs.trim() !== baseline.claudeOs.trim()) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "os"],
      draft.claudeOs.trim(),
    );
  }
  if (draft.claudeArch.trim() !== baseline.claudeArch.trim()) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "arch"],
      draft.claudeArch.trim(),
    );
  }
  if (draft.claudeTimeout.trim() !== baseline.claudeTimeout.trim()) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "timeout"],
      draft.claudeTimeout.trim(),
    );
  }
  if (
    draft.claudeStabilizeDeviceProfile !== baseline.claudeStabilizeDeviceProfile
  ) {
    setNested(
      patch,
      ["upstream", "claude", "header-defaults", "stabilize-device-profile"],
      draft.claudeStabilizeDeviceProfile,
    );
  }
  if (draft.codexIdentityConfuse !== baseline.codexIdentityConfuse) {
    setNested(
      patch,
      ["oauth", "providers", "codex", "identity-confuse"],
      draft.codexIdentityConfuse,
    );
  }
  if (draft.codexUserAgent.trim() !== baseline.codexUserAgent.trim()) {
    setNested(
      patch,
      ["oauth", "providers", "codex", "header-defaults", "user-agent"],
      draft.codexUserAgent.trim(),
    );
  }
  if (draft.codexBetaFeatures.trim() !== baseline.codexBetaFeatures.trim()) {
    setNested(
      patch,
      ["oauth", "providers", "codex", "header-defaults", "beta-features"],
      draft.codexBetaFeatures.trim(),
    );
  }

  return patch;
}
