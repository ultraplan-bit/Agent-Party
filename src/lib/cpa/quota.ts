import {
  cpaManagementApi,
  type CpaCredential,
} from "@/lib/api/cpaManagement";

export interface CpaQuotaRow {
  label: string;
  remainingPercent: number | null;
  resetAt?: string;
  detail?: string;
}

export interface CpaQuotaSnapshot {
  status: "ok" | "error" | "unsupported";
  plan?: string;
  rows: CpaQuotaRow[];
  fetchedAt: number;
  error?: string;
}

type BuiltinQuotaProvider =
  | "claude"
  | "codex"
  | "antigravity"
  | "copilot"
  | "kimi"
  | "xai"
  | "devin"
  | "meta";

const PROVIDER_ALIASES: Record<string, BuiltinQuotaProvider> = {
  claude: "claude",
  anthropic: "claude",
  codex: "codex",
  antigravity: "antigravity",
  "anti-gravity": "antigravity",
  copilot: "copilot",
  "github-copilot": "copilot",
  kimi: "kimi",
  "kimi-ai": "kimi",
  xai: "xai",
  "x-ai": "xai",
  grok: "xai",
  devin: "devin",
  cognition: "devin",
  meta: "meta",
  muse: "meta",
};

const BUILTIN_ENDPOINTS: Record<BuiltinQuotaProvider, string> = {
  claude: "https://api.anthropic.com/api/oauth/usage",
  codex: "https://chatgpt.com/backend-api/wham/usage",
  antigravity:
    "https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
  copilot: "https://api.github.com/copilot_internal/user",
  kimi: "https://api.kimi.com/coding/v1/usages",
  xai: "https://cli-chat-proxy.grok.com/v1/billing",
  devin:
    "https://server.codeium.com/exa.seat_management_pb.SeatManagementService/GetUserStatus",
  meta: "https://api.meta.ai/muse-code/key",
};

const ANTIGRAVITY_FALLBACK_URLS = [
  BUILTIN_ENDPOINTS.antigravity,
  "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:retrieveUserQuotaSummary",
  "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function asNumber(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() !== "") {
    const n = Number(value);
    return Number.isFinite(n) ? n : null;
  }
  return null;
}

function asString(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function clampPercent(value: number | null): number | null {
  if (value === null || !Number.isFinite(value)) return null;
  return Math.max(0, Math.min(100, Math.round(value * 10) / 10));
}

function remainingFromUsedPercent(used: unknown): number | null {
  const n = asNumber(used);
  if (n === null) return null;
  return clampPercent(100 - n);
}

function parseJsonBody(raw: unknown): unknown {
  if (typeof raw !== "string") return raw;
  try {
    return JSON.parse(raw);
  } catch {
    return raw;
  }
}

function formatResetTimestamp(raw: unknown): string | undefined {
  if (typeof raw === "number" && Number.isFinite(raw) && raw > 0) {
    const ms = raw < 1e12 ? raw * 1000 : raw;
    return new Date(ms).toISOString();
  }
  const str = asString(raw);
  if (!str) return undefined;
  const parsed = Date.parse(str);
  return Number.isFinite(parsed) ? new Date(parsed).toISOString() : str;
}

function formatResetAfterSeconds(seconds: unknown): string | undefined {
  const n = asNumber(seconds);
  if (n === null || n <= 0) return undefined;
  return new Date(Date.now() + n * 1000).toISOString();
}

export function resolveBuiltinQuotaProvider(
  credential: Pick<CpaCredential, "provider" | "type">,
): BuiltinQuotaProvider | null {
  const raw = (credential.provider || credential.type || "")
    .trim()
    .toLowerCase()
    .replace(/_/g, "-");
  return PROVIDER_ALIASES[raw] ?? null;
}

export function supportsQuotaCheck(credential: CpaCredential): boolean {
  if (!credential.auth_index) return false;
  if (credential.supports_quota && credential.quota_plugin_id) return true;
  return resolveBuiltinQuotaProvider(credential) !== null;
}

export function parseClaudeQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const rows: CpaQuotaRow[] = [];

  const windowSpecs: Array<[string, string]> = [
    ["five_hour", "5h Window"],
    ["seven_day", "7d Window"],
    ["seven_day_opus", "7d Opus"],
    ["seven_day_sonnet", "7d Sonnet"],
    ["seven_day_oauth_apps", "7d OAuth Apps"],
  ];

  for (const [key, label] of windowSpecs) {
    const win = body[key];
    if (!isRecord(win)) continue;
    const remaining = remainingFromUsedPercent(win.utilization);
    if (remaining === null) continue;
    rows.push({
      label,
      remainingPercent: remaining,
      resetAt: formatResetTimestamp(win.resets_at ?? win.resetsAt),
    });
  }

  const extra = isRecord(body.extra_usage)
    ? body.extra_usage
    : isRecord(body.extraUsage)
      ? body.extraUsage
      : null;
  if (extra && (extra.is_enabled === true || extra.isEnabled === true)) {
    const limit = asNumber(extra.monthly_limit ?? extra.monthlyLimit);
    const used = asNumber(extra.used_credits ?? extra.usedCredits);
    const computed =
      limit !== null && limit > 0 && used !== null
        ? clampPercent(((limit - used) / limit) * 100)
        : null;
    rows.push({
      label: "Extra Usage",
      remainingPercent: remainingFromUsedPercent(extra.utilization) ?? computed,
      detail:
        used !== null && limit !== null
          ? `$${(used / 100).toFixed(2)} / $${(limit / 100).toFixed(2)}`
          : undefined,
    });
  }

  return { rows };
}

export function parseCodexQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const rows: CpaQuotaRow[] = [];
  const plan = asString(body.plan_type) || undefined;

  const pushWindow = (label: string, win: unknown) => {
    if (!isRecord(win)) return;
    const remaining = remainingFromUsedPercent(win.used_percent);
    if (remaining === null) return;
    rows.push({
      label,
      remainingPercent: remaining,
      resetAt:
        formatResetTimestamp(win.reset_at) ??
        formatResetAfterSeconds(win.reset_after_seconds),
    });
  };

  if (isRecord(body.rate_limit)) {
    pushWindow("Primary Window", body.rate_limit.primary_window);
    pushWindow("Secondary Window", body.rate_limit.secondary_window);
  }
  if (isRecord(body.code_review_rate_limit)) {
    pushWindow("Code Review", body.code_review_rate_limit.primary_window);
  }
  if (isRecord(body.credits)) {
    const unlimited = body.credits.unlimited === true;
    const balance = asString(body.credits.balance);
    if (unlimited || balance) {
      rows.push({
        label: "Credits",
        remainingPercent: unlimited ? 100 : null,
        detail: unlimited ? "Unlimited" : balance,
      });
    }
  }

  return { plan, rows };
}

export function parseCopilotQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const plan = asString(body.copilot_plan) || undefined;
  const rows: CpaQuotaRow[] = [];
  const resetAt = formatResetTimestamp(
    body.quota_reset_date_utc ?? body.quota_reset_date,
  );
  const snapshots = isRecord(body.quota_snapshots)
    ? body.quota_snapshots
    : null;

  if (snapshots) {
    const entries: Array<[string, string]> = [
      ["premium_interactions", "Premium Requests"],
      ["chat", "Chat"],
      ["completions", "Completions"],
    ];
    for (const [key, label] of entries) {
      const snap = snapshots[key];
      if (!isRecord(snap)) continue;
      if (snap.unlimited === true) {
        rows.push({
          label,
          remainingPercent: 100,
          resetAt,
          detail: "Unlimited",
        });
        continue;
      }
      const pct = clampPercent(asNumber(snap.percent_remaining));
      const entitlement = asNumber(snap.entitlement);
      const remaining = asNumber(snap.remaining);
      rows.push({
        label,
        remainingPercent:
          pct ??
          (entitlement !== null && entitlement > 0 && remaining !== null
            ? clampPercent((remaining / entitlement) * 100)
            : null),
        resetAt,
        detail:
          remaining !== null && entitlement !== null
            ? `${remaining} / ${entitlement}`
            : undefined,
      });
    }
  }

  return { plan, rows };
}

export function parseAntigravityQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const groups = Array.isArray(body.groups) ? body.groups : [];
  const rows: CpaQuotaRow[] = [];

  for (const group of groups) {
    if (!isRecord(group) || !Array.isArray(group.buckets)) continue;
    const groupLabel =
      asString(group.display_name ?? group.displayName) || "Quota";
    for (const bucket of group.buckets) {
      if (!isRecord(bucket)) continue;
      const frac = asNumber(
        bucket.remaining_fraction ?? bucket.remainingFraction,
      );
      if (frac === null) continue;
      const winLabel = asString(
        bucket.display_name ?? bucket.displayName ?? bucket.window,
      );
      rows.push({
        label:
          winLabel && winLabel !== groupLabel
            ? `${groupLabel} · ${winLabel}`
            : groupLabel,
        remainingPercent: clampPercent(frac <= 1 ? frac * 100 : frac),
        resetAt: formatResetTimestamp(bucket.reset_time ?? bucket.resetTime),
      });
    }
  }

  return { rows };
}

export function parseKimiQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const rows: CpaQuotaRow[] = [];

  const items: unknown[] = Array.isArray(body.limits) ? [...body.limits] : [];
  if (isRecord(body.usage)) items.push(body.usage);

  items.forEach((item, idx) => {
    if (!isRecord(item)) return;
    const detail = isRecord(item.detail) ? item.detail : item;
    const limit = asNumber(detail.limit);
    const used = asNumber(detail.used);
    const remaining = asNumber(detail.remaining);
    const usedVal =
      used ??
      (limit !== null && remaining !== null ? Math.max(0, limit - remaining) : null);
    if (limit === null && usedVal === null) return;
    const label =
      asString(item.label ?? item.name ?? item.title ?? detail.name) ||
      `Limit #${idx + 1}`;
    rows.push({
      label,
      remainingPercent:
        limit !== null && limit > 0 && usedVal !== null
          ? clampPercent(((limit - usedVal) / limit) * 100)
          : null,
      resetAt: formatResetTimestamp(
        detail.reset_at ?? detail.resetAt ?? detail.reset_time ?? detail.resetTime,
      ),
      detail: limit !== null ? `${usedVal ?? 0} / ${limit}` : undefined,
    });
  });

  if (isRecord(body.usages)) {
    for (const [key, label] of [
      ["limit_month_total", "Monthly Total"],
      ["limit_month_code", "Monthly Code"],
    ] as const) {
      const m = body.usages[key];
      if (!isRecord(m)) continue;
      const ratio = asNumber(m.used_ratio);
      if (ratio === null) continue;
      rows.push({
        label,
        remainingPercent: remainingFromUsedPercent(ratio * 100),
        resetAt: formatResetTimestamp(m.reset_time),
      });
    }
  }

  return { rows };
}

export function parseXaiQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const cfg = isRecord(body.config) ? body.config : body;
  const rows: CpaQuotaRow[] = [];

  const usagePercent = asNumber(cfg.usagePercent ?? cfg.usage_percent);
  const monthlyLimit = asNumber(cfg.monthlyLimitCents ?? cfg.monthly_limit_cents);
  const usedCents = asNumber(cfg.usedCents ?? cfg.used_cents);
  if (usagePercent !== null || monthlyLimit !== null) {
    const remaining =
      usagePercent !== null
        ? remainingFromUsedPercent(usagePercent)
        : monthlyLimit !== null && monthlyLimit > 0 && usedCents !== null
          ? clampPercent(((monthlyLimit - usedCents) / monthlyLimit) * 100)
          : null;
    rows.push({
      label: "Included Quota",
      remainingPercent: remaining,
      resetAt: formatResetTimestamp(
        cfg.billingPeriodEnd ?? cfg.billing_period_end ?? cfg.periodEnd,
      ),
      detail:
        monthlyLimit !== null && usedCents !== null
          ? `$${((monthlyLimit - usedCents) / 100).toFixed(2)} / $${(monthlyLimit / 100).toFixed(2)}`
          : undefined,
    });
  }

  return { plan: asString(cfg.planName ?? cfg.plan) || undefined, rows };
}

export function parseDevinQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const userStatus = isRecord(body.userStatus) ? body.userStatus : body;
  const planStatus = isRecord(userStatus.planStatus)
    ? userStatus.planStatus
    : userStatus;
  const rows: CpaQuotaRow[] = [];

  const daily = asNumber(planStatus.dailyQuotaRemainingPercent);
  if (daily !== null) {
    rows.push({ label: "Daily", remainingPercent: clampPercent(daily) });
  }
  const weekly = asNumber(planStatus.weeklyQuotaRemainingPercent);
  if (weekly !== null) {
    rows.push({ label: "Weekly", remainingPercent: clampPercent(weekly) });
  }
  return {
    plan: asString(planStatus.planName ?? planStatus.plan) || undefined,
    rows,
  };
}

export function parseMetaQuota(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const rows: CpaQuotaRow[] = [];
  const plan = asString(body.plan ?? body.tier) || undefined;
  const quotas = Array.isArray(body.quotas)
    ? body.quotas
    : Array.isArray(body.windows)
      ? body.windows
      : [];
  quotas.forEach((q, idx) => {
    if (!isRecord(q)) return;
    const rem =
      asNumber(q.remaining_percent ?? q.remainingPercent) ??
      remainingFromUsedPercent(q.used_percent ?? q.usedPercent);
    rows.push({
      label: asString(q.label ?? q.name ?? q.window) || `Window ${idx + 1}`,
      remainingPercent: clampPercent(rem),
      resetAt: formatResetTimestamp(q.reset_at ?? q.resetAt),
    });
  });
  return { plan, rows };
}

export function parsePluginQuotaResponse(payload: unknown): {
  plan?: string;
  rows: CpaQuotaRow[];
} {
  const body = parseJsonBody(payload);
  if (!isRecord(body)) return { rows: [] };
  const plan =
    asString(body.plan ?? body.plan_name ?? body.tier ?? body.subscription) ||
    undefined;

  const candidateLists = [
    body.rows,
    body.windows,
    body.items,
    body.quotas,
    body.buckets,
  ];
  const list = candidateLists.find(Array.isArray) as unknown[] | undefined;
  const rows: CpaQuotaRow[] = [];

  if (list) {
    list.forEach((entry, idx) => {
      if (!isRecord(entry)) return;
      const label =
        asString(
          entry.label ??
            entry.name ??
            entry.title ??
            entry.window ??
            entry.model ??
            entry.id,
        ) || `Quota #${idx + 1}`;
      let remaining =
        asNumber(
          entry.remaining_percent ??
            entry.remainingPercent ??
            entry.percent_remaining,
        ) ??
        remainingFromUsedPercent(
          entry.used_percent ?? entry.usedPercent ?? entry.utilization,
        );
      if (remaining === null) {
        const frac = asNumber(
          entry.remaining_fraction ?? entry.remainingFraction,
        );
        if (frac !== null) {
          remaining = frac <= 1 ? frac * 100 : frac;
        }
      }
      const limit = asNumber(entry.limit ?? entry.total ?? entry.entitlement);
      const used = asNumber(entry.used);
      const remCount = asNumber(entry.remaining);
      if (remaining === null && limit !== null && limit > 0) {
        if (remCount !== null) remaining = (remCount / limit) * 100;
        else if (used !== null) remaining = ((limit - used) / limit) * 100;
      }

      const detail =
        asString(entry.detail ?? entry.description ?? entry.summary) ||
        (remCount !== null && limit !== null
          ? `${remCount} / ${limit}`
          : used !== null && limit !== null
            ? `${used} / ${limit}`
            : undefined);

      rows.push({
        label,
        remainingPercent: clampPercent(remaining),
        resetAt: formatResetTimestamp(
          entry.reset_at ??
            entry.resetAt ??
            entry.reset_time ??
            entry.resetTime ??
            entry.resets_at,
        ),
        detail,
      });
    });
  } else if (
    asNumber(body.remaining_percent ?? body.remainingPercent) !== null ||
    asNumber(body.used_percent ?? body.usedPercent) !== null
  ) {
    rows.push({
      label: asString(body.label ?? body.name) || "Quota",
      remainingPercent:
        clampPercent(asNumber(body.remaining_percent ?? body.remainingPercent)) ??
        remainingFromUsedPercent(body.used_percent ?? body.usedPercent),
      resetAt: formatResetTimestamp(body.reset_at ?? body.resetAt),
      detail: asString(body.detail ?? body.summary) || undefined,
    });
  }

  return { plan, rows };
}

/**
 * Fetch quota for a CPA credential via CPA's authenticated proxy endpoints so
 * raw OAuth tokens never leave CPA.
 */
export async function fetchCredentialQuota(
  credential: CpaCredential,
): Promise<CpaQuotaSnapshot> {
  const fetchedAt = Date.now();
  if (!credential.auth_index) {
    return { status: "unsupported", rows: [], fetchedAt };
  }

  // 1. Plugin-owned quota provider (preferred when declared by CPA)
  if (credential.supports_quota && credential.quota_plugin_id) {
    try {
      const payload = await cpaManagementApi.fetchPluginQuota(
        credential.quota_plugin_id,
        credential.auth_index,
      );
      const parsed = parsePluginQuotaResponse(payload);
      return {
        status: "ok",
        plan: parsed.plan,
        rows: parsed.rows,
        fetchedAt,
      };
    } catch (err) {
      return {
        status: "error",
        rows: [],
        fetchedAt,
        error: err instanceof Error ? err.message : String(err),
      };
    }
  }

  // 2. Built-in CPA channels via POST /v8/management/requests/api-call ($TOKEN$ injected by CPA)
  const provider = resolveBuiltinQuotaProvider(credential);
  if (!provider) {
    return { status: "unsupported", rows: [], fetchedAt };
  }

  try {
    const authIndex = credential.auth_index;

    if (provider === "antigravity") {
      const projectId = credential.project_id?.trim();
      if (!projectId) {
        return {
          status: "error",
          rows: [],
          fetchedAt,
          error: "Missing Google Cloud project_id on Antigravity credential",
        };
      }
      let lastError = "Antigravity quota request failed";
      for (const url of ANTIGRAVITY_FALLBACK_URLS) {
        const res = await cpaManagementApi.apiCall({
          auth_index: authIndex,
          method: "POST",
          url,
          header: {
            Authorization: "Bearer $TOKEN$",
            "Content-Type": "application/json",
            "User-Agent": "antigravity/hub/2.23.0 darwin/arm64",
          },
          data: JSON.stringify({ project: projectId }),
        });
        if (res.status_code >= 200 && res.status_code < 300) {
          const parsed = parseAntigravityQuota(res.body);
          return { status: "ok", plan: parsed.plan, rows: parsed.rows, fetchedAt };
        }
        lastError = `HTTP ${res.status_code}`;
      }
      return { status: "error", rows: [], fetchedAt, error: lastError };
    }

    const requestByProvider = (): Parameters<typeof cpaManagementApi.apiCall>[0] => {
      switch (provider) {
        case "claude":
          return {
            auth_index: authIndex,
            method: "GET",
            url: BUILTIN_ENDPOINTS.claude,
            header: {
              Authorization: "Bearer $TOKEN$",
              "Content-Type": "application/json",
              "anthropic-beta": "oauth-2025-04-20",
            },
          };
        case "codex":
          return {
            auth_index: authIndex,
            method: "GET",
            url: BUILTIN_ENDPOINTS.codex,
            header: {
              Authorization: "Bearer $TOKEN$",
              "Content-Type": "application/json",
              "User-Agent":
                "codex-tui/0.149.1 (Mac OS 26.5.2; arm64) iTerm.app/3.6.11 (codex-tui; 0.149.1)",
            },
          };
        case "copilot":
          return {
            auth_index: authIndex,
            method: "GET",
            url: BUILTIN_ENDPOINTS.copilot,
            header: {
              Authorization: "Bearer $TOKEN$",
              Accept: "application/json",
              "User-Agent": "copilot/1.0.114",
            },
          };
        case "kimi":
          return {
            auth_index: authIndex,
            method: "GET",
            url: BUILTIN_ENDPOINTS.kimi,
            header: {
              Authorization: "Bearer $TOKEN$",
            },
          };
        case "xai":
          return {
            auth_index: authIndex,
            method: "GET",
            url: BUILTIN_ENDPOINTS.xai,
            header: {
              Authorization: "Bearer $TOKEN$",
              "x-xai-token-auth": "xai-grok-cli",
              "x-grok-client-version": "0.2.91",
              accept: "*/*",
            },
          };
        case "devin":
          return {
            auth_index: authIndex,
            method: "POST",
            url: BUILTIN_ENDPOINTS.devin,
            header: {
              "Content-Type": "application/json",
              "Connect-Protocol-Version": "1",
            },
            data: JSON.stringify({
              metadata: {
                ideName: "chisel",
                ideVersion: "3000.10.21",
                apiKey: "$TOKEN$",
                locale: "en",
                os: "darwin",
                extensionVersion: "3000.10.21",
                clientName: "chisel",
              },
            }),
          };
        case "meta":
          return {
            auth_index: authIndex,
            method: "POST",
            url: BUILTIN_ENDPOINTS.meta,
            header: {
              Authorization: "Bearer $TOKEN$",
              Accept: "application/json",
              "Content-Type": "application/json",
              "x-api-version": "1.0.0",
            },
            data: "{}",
          };
      }
    };

    const res = await cpaManagementApi.apiCall(requestByProvider());
    if (res.status_code < 200 || res.status_code >= 300) {
      return {
        status: "error",
        rows: [],
        fetchedAt,
        error: `Upstream returned HTTP ${res.status_code}`,
      };
    }

    const parsed = (() => {
      switch (provider) {
        case "claude":
          return parseClaudeQuota(res.body);
        case "codex":
          return parseCodexQuota(res.body);
        case "copilot":
          return parseCopilotQuota(res.body);
        case "kimi":
          return parseKimiQuota(res.body);
        case "xai":
          return parseXaiQuota(res.body);
        case "devin":
          return parseDevinQuota(res.body);
        case "meta":
          return parseMetaQuota(res.body);
      }
    })();

    return {
      status: "ok",
      plan: parsed.plan,
      rows: parsed.rows,
      fetchedAt,
    };
  } catch (err) {
    return {
      status: "error",
      rows: [],
      fetchedAt,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}
