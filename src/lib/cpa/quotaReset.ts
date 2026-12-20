import { cpaManagementApi } from "@/lib/api/cpaManagement";

const CLAUDE_PROFILE_URL = "https://api.anthropic.com/api/oauth/profile";
const CLAUDE_RESET_STATUS_URL =
  "https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1";
const CLAUDE_RESET_HEADERS: Record<string, string> = {
  Authorization: "Bearer $TOKEN$",
  "Content-Type": "application/json",
  "anthropic-beta": "oauth-2025-04-20",
  "User-Agent": "claude-cli/2.1.280 (external, cli)",
};

const CODEX_RESET_CREDITS_URL =
  "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
const CODEX_RESET_CREDITS_CONSUME_URL =
  "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume";
const CODEX_RESET_HEADERS: Record<string, string> = {
  Authorization: "Bearer $TOKEN$",
  "Content-Type": "application/json",
  "User-Agent":
    "codex-tui/0.149.1 (Mac OS 26.5.2; arm64) iTerm.app/3.6.11 (codex-tui; 0.149.1)",
};

const CLAUDE_PENDING_PREFIX = "ap:cpa:claude-reset:";
const CODEX_PENDING_PREFIX = "ap:cpa:codex-reset:";
const RETRY_WINDOW_MS = 10 * 60 * 1000;

function isRecord(v: unknown): v is Record<string, unknown> {
  return Boolean(v) && typeof v === "object" && !Array.isArray(v);
}

function parseJson(raw: unknown): unknown {
  if (typeof raw !== "string") return raw;
  try {
    return JSON.parse(raw);
  } catch {
    return raw;
  }
}

export function createIdempotentRequestId(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }
  const bytes = new Uint8Array(16);
  if (typeof globalThis.crypto?.getRandomValues === "function") {
    globalThis.crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20, 32)}`;
}

// ─── Claude Quota Reset Grants (cedar_ember) ───────────────────

export interface ClaudeResetGrant {
  id: string;
  resetsLeft: number;
  expiresAt?: string;
  label?: string;
}

export interface ClaudeResetStatus {
  available: boolean;
  eligible: boolean;
  reason?: string;
  grants: ClaudeResetGrant[];
}

export interface ClaudePendingClaim {
  authIndex: string;
  grantId: string;
  requestId: string;
  organizationId: string;
  createdAt: number;
}

export type ClaudeRedeemOutcome =
  | "reset"
  | "already_used"
  | "not_limited"
  | "cooldown"
  | "ineligible"
  | "unavailable"
  | "auth_error"
  | "rate_limited"
  | "unknown";

export function parseClaudeResetProgram(rawBody: unknown): ClaudeResetStatus {
  const body = parseJson(rawBody);
  if (!isRecord(body)) {
    return { available: false, eligible: false, grants: [] };
  }
  const program = isRecord(body.cedar_ember) ? body.cedar_ember : null;
  if (!program) {
    return { available: false, eligible: false, grants: [] };
  }
  const rawGrants = Array.isArray(program.grants) ? program.grants : [];
  const grants: ClaudeResetGrant[] = [];
  for (const item of rawGrants) {
    if (!isRecord(item)) continue;
    const id = typeof item.id === "string" ? item.id.trim() : "";
    if (!id) continue;
    const resetsLeft = Number(item.resets_left ?? item.resetsLeft ?? 0);
    const expiresAt =
      typeof item.expires_at === "string"
        ? item.expires_at
        : typeof item.expiresAt === "string"
          ? item.expiresAt
          : undefined;
    grants.push({
      id,
      resetsLeft: Number.isFinite(resetsLeft) ? Math.max(0, resetsLeft) : 0,
      expiresAt,
      label: typeof item.label === "string" ? item.label : undefined,
    });
  }
  const eligible =
    program.eligible !== false && grants.some((g) => g.resetsLeft > 0);
  return {
    available: true,
    eligible,
    reason:
      typeof program.ineligible_reason === "string"
        ? program.ineligible_reason
        : typeof program.reason === "string"
          ? program.reason
          : undefined,
    grants,
  };
}

export function getClaudePendingClaim(
  authIndex: string,
): ClaudePendingClaim | null {
  try {
    const raw = globalThis.localStorage?.getItem(
      `${CLAUDE_PENDING_PREFIX}${authIndex}`,
    );
    if (!raw) return null;
    const parsed = JSON.parse(raw) as ClaudePendingClaim;
    if (
      !parsed?.requestId ||
      Date.now() - parsed.createdAt > RETRY_WINDOW_MS
    ) {
      globalThis.localStorage?.removeItem(
        `${CLAUDE_PENDING_PREFIX}${authIndex}`,
      );
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

function saveClaudePendingClaim(
  authIndex: string,
  claim: ClaudePendingClaim | null,
) {
  try {
    const key = `${CLAUDE_PENDING_PREFIX}${authIndex}`;
    if (claim) {
      globalThis.localStorage?.setItem(key, JSON.stringify(claim));
    } else {
      globalThis.localStorage?.removeItem(key);
    }
  } catch {
    // ignore storage errors
  }
}

export async function fetchClaudeResetGrants(
  authIndex: string,
): Promise<ClaudeResetStatus> {
  const res = await cpaManagementApi.apiCall({
    auth_index: authIndex,
    method: "GET",
    url: CLAUDE_RESET_STATUS_URL,
    header: CLAUDE_RESET_HEADERS,
  });
  if (res.status_code < 200 || res.status_code >= 300) {
    throw new Error(`Claude 重置券查询失败 (HTTP ${res.status_code})`);
  }
  return parseClaudeResetProgram(res.body);
}

export async function redeemClaudeResetGrant(
  authIndex: string,
  grantId: string,
): Promise<{ outcome: ClaudeRedeemOutcome; requestId: string }> {
  const existing = getClaudePendingClaim(authIndex);
  let organizationId =
    existing?.grantId === grantId ? existing.organizationId : "";
  const requestId =
    existing?.grantId === grantId
      ? existing.requestId
      : createIdempotentRequestId();

  if (!organizationId) {
    const profileRes = await cpaManagementApi.apiCall({
      auth_index: authIndex,
      method: "GET",
      url: CLAUDE_PROFILE_URL,
      header: CLAUDE_RESET_HEADERS,
    });
    if (profileRes.status_code < 200 || profileRes.status_code >= 300) {
      throw new Error(
        `读取 Claude 组织身份失败 (HTTP ${profileRes.status_code})`,
      );
    }
    const profile = parseJson(profileRes.body);
    const orgUuid =
      isRecord(profile) && isRecord(profile.organization)
        ? profile.organization.uuid
        : null;
    if (typeof orgUuid !== "string" || !orgUuid.trim()) {
      throw new Error("无法从 Claude 账号资料获取 organization.uuid");
    }
    organizationId = orgUuid.trim().toLowerCase();
  }

  // Persist request_id before sending to guarantee idempotency on retry.
  saveClaudePendingClaim(authIndex, {
    authIndex,
    grantId,
    requestId,
    organizationId,
    createdAt: Date.now(),
  });

  const claimRes = await cpaManagementApi.apiCall({
    auth_index: authIndex,
    method: "POST",
    url: `https://api.anthropic.com/api/organizations/${organizationId}/reset_rate_limits`,
    header: CLAUDE_RESET_HEADERS,
    data: JSON.stringify({
      program: "cedar_ember",
      grant_id: grantId,
      request_id: requestId,
    }),
  });

  if (claimRes.status_code === 401 || claimRes.status_code === 403) {
    saveClaudePendingClaim(authIndex, null);
    return { outcome: "auth_error", requestId };
  }
  if (claimRes.status_code === 429) {
    return { outcome: "rate_limited", requestId };
  }

  const parsed = parseJson(claimRes.body);
  const resultCode =
    isRecord(parsed) && typeof parsed.result === "string"
      ? parsed.result.trim().toLowerCase()
      : "";

  const known: ClaudeRedeemOutcome[] = [
    "reset",
    "already_used",
    "not_limited",
    "cooldown",
    "ineligible",
    "unavailable",
  ];
  if (
    claimRes.status_code >= 200 &&
    claimRes.status_code < 300 &&
    known.includes(resultCode as ClaudeRedeemOutcome)
  ) {
    const outcome = resultCode as ClaudeRedeemOutcome;
    if (outcome === "reset" || outcome === "already_used") {
      try {
        await cpaManagementApi.resetCredentialCooldown(authIndex);
      } catch {
        // best-effort cooldown sync
      }
    }
    saveClaudePendingClaim(authIndex, null);
    return { outcome, requestId };
  }

  return { outcome: "unknown", requestId };
}

// ─── Codex Reset Credits (FEFO + Idempotent Consume) ───────────

export interface CodexResetCreditItem {
  id: string;
  expiresAt?: string;
  expiresMs: number | null;
  status?: string;
  recommended: boolean;
}

export interface CodexPendingRedeem {
  authIndex: string;
  creditId: string;
  redeemRequestId: string;
  createdAt: number;
}

export type CodexRedeemOutcome =
  | "reset"
  | "already_redeemed"
  | "nothing_to_reset"
  | "no_credit"
  | "rejected"
  | "outcome_unknown";

export function parseAndSortCodexResetCredits(
  rawBody: unknown,
): CodexResetCreditItem[] {
  const body = parseJson(rawBody);
  const rawList = Array.isArray(body)
    ? body
    : isRecord(body)
      ? Array.isArray(body.credits)
        ? body.credits
        : Array.isArray(body.items)
          ? body.items
          : Array.isArray(body.available_credits)
            ? body.available_credits
            : []
      : [];

  const parsed: CodexResetCreditItem[] = [];
  for (const item of rawList) {
    if (!isRecord(item)) continue;
    const id =
      typeof item.id === "string"
        ? item.id.trim()
        : typeof item.credit_id === "string"
          ? item.credit_id.trim()
          : "";
    if (!id) continue;
    const rawExp = item.expires_at ?? item.expiresAt ?? item.expiration;
    let expiresAt: string | undefined;
    let expiresMs: number | null = null;
    if (typeof rawExp === "number" && Number.isFinite(rawExp) && rawExp > 0) {
      expiresMs = rawExp < 1e12 ? rawExp * 1000 : rawExp;
      expiresAt = new Date(expiresMs).toISOString();
    } else if (typeof rawExp === "string" && rawExp.trim()) {
      const ms = Date.parse(rawExp.trim());
      expiresMs = Number.isFinite(ms) ? ms : null;
      expiresAt = Number.isFinite(ms)
        ? new Date(ms).toISOString()
        : rawExp.trim();
    }
    const status =
      typeof item.status === "string" ? item.status.trim().toLowerCase() : undefined;
    // Skip already-consumed/expired credits if status explicitly says so
    if (status === "consumed" || status === "redeemed" || status === "expired") {
      continue;
    }
    parsed.push({
      id,
      expiresAt,
      expiresMs,
      status,
      recommended: false,
    });
  }

  // FEFO: First-Expiring, First-Out (earliest valid expiry timestamp first)
  parsed.sort((a, b) => {
    if (a.expiresMs != null && b.expiresMs != null) {
      return a.expiresMs - b.expiresMs;
    }
    if (a.expiresMs != null) return -1;
    if (b.expiresMs != null) return 1;
    return a.id.localeCompare(b.id);
  });

  if (parsed.length > 0) {
    parsed[0].recommended = true;
  }
  return parsed;
}

export function getCodexPendingRedeem(
  authIndex: string,
): CodexPendingRedeem | null {
  try {
    const raw = globalThis.localStorage?.getItem(
      `${CODEX_PENDING_PREFIX}${authIndex}`,
    );
    if (!raw) return null;
    const parsed = JSON.parse(raw) as CodexPendingRedeem;
    if (
      !parsed?.redeemRequestId ||
      Date.now() - parsed.createdAt > RETRY_WINDOW_MS
    ) {
      globalThis.localStorage?.removeItem(`${CODEX_PENDING_PREFIX}${authIndex}`);
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

function saveCodexPendingRedeem(
  authIndex: string,
  pending: CodexPendingRedeem | null,
) {
  try {
    const key = `${CODEX_PENDING_PREFIX}${authIndex}`;
    if (pending) {
      globalThis.localStorage?.setItem(key, JSON.stringify(pending));
    } else {
      globalThis.localStorage?.removeItem(key);
    }
  } catch {
    // ignore storage errors
  }
}

export async function fetchCodexResetCredits(
  authIndex: string,
  accountId?: string | null,
): Promise<CodexResetCreditItem[]> {
  const headers: Record<string, string> = { ...CODEX_RESET_HEADERS };
  if (accountId?.trim()) {
    headers["Chatgpt-Account-Id"] = accountId.trim();
  }
  const res = await cpaManagementApi.apiCall({
    auth_index: authIndex,
    method: "GET",
    url: CODEX_RESET_CREDITS_URL,
    header: headers,
  });
  if (res.status_code < 200 || res.status_code >= 300) {
    throw new Error(`Codex 重置券查询失败 (HTTP ${res.status_code})`);
  }
  return parseAndSortCodexResetCredits(res.body);
}

export async function consumeCodexResetCredit(
  authIndex: string,
  creditId: string,
  accountId?: string | null,
): Promise<{ outcome: CodexRedeemOutcome; redeemRequestId: string; detail?: string }> {
  const trimmedCreditId = creditId.trim();
  if (!trimmedCreditId) {
    throw new Error("缺少 credit_id");
  }
  const existing = getCodexPendingRedeem(authIndex);
  const redeemRequestId =
    existing?.creditId === trimmedCreditId
      ? existing.redeemRequestId
      : createIdempotentRequestId();

  saveCodexPendingRedeem(authIndex, {
    authIndex,
    creditId: trimmedCreditId,
    redeemRequestId,
    createdAt: Date.now(),
  });

  const headers: Record<string, string> = { ...CODEX_RESET_HEADERS };
  if (accountId?.trim()) {
    headers["Chatgpt-Account-Id"] = accountId.trim();
  }

  const res = await cpaManagementApi.apiCall({
    auth_index: authIndex,
    method: "POST",
    url: CODEX_RESET_CREDITS_CONSUME_URL,
    header: headers,
    data: JSON.stringify({
      credit_id: trimmedCreditId,
      redeem_request_id: redeemRequestId,
    }),
  });

  const parsed = parseJson(res.body);
  const code =
    isRecord(parsed) && typeof parsed.code === "string"
      ? parsed.code.trim().toLowerCase()
      : undefined;

  if (
    code === "reset" ||
    code === "already_redeemed" ||
    code === "nothing_to_reset" ||
    code === "no_credit"
  ) {
    if (code === "reset" || code === "already_redeemed") {
      try {
        await cpaManagementApi.resetCredentialCooldown(authIndex);
      } catch {
        // best-effort cooldown sync
      }
    }
    saveCodexPendingRedeem(authIndex, null);
    return { outcome: code, redeemRequestId };
  }

  if (res.status_code >= 400 && res.status_code < 500 && res.status_code !== 408 && res.status_code !== 409) {
    saveCodexPendingRedeem(authIndex, null);
    return {
      outcome: "rejected",
      redeemRequestId,
      detail: `HTTP ${res.status_code}`,
    };
  }

  return {
    outcome: "outcome_unknown",
    redeemRequestId,
    detail: `HTTP ${res.status_code}`,
  };
}
