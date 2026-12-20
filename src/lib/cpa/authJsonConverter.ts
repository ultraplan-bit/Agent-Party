export type AuthJsonSourceFormat = "cpa" | "session" | "sub2api";

export interface ConvertedAuthCredential {
  fileName: string;
  provider: string;
  label: string;
  sourceFormat: AuthJsonSourceFormat;
  authJson: Record<string, unknown>;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function firstStr(...values: unknown[]): string | undefined {
  for (const v of values) {
    if (typeof v === "string" && v.trim()) return v.trim();
  }
  return undefined;
}

function sanitizeFilenamePart(raw: string): string {
  return (
    raw
      .toLowerCase()
      .replace(/[^a-z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "account"
  );
}

function decodeJwtPayload(token?: string): Record<string, unknown> | null {
  if (!token) return null;
  const parts = token.split(".");
  if (parts.length < 2) return null;
  try {
    const base64 = parts[1].replace(/-/g, "+").replace(/_/g, "/");
    const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
    const decoded = atob(padded);
    const parsed = JSON.parse(decoded);
    return isRecord(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function inferProviderFromRecord(rec: Record<string, unknown>): string {
  const explicit = firstStr(
    rec.type,
    rec.provider,
    rec.platform,
    rec.oauth_provider,
    rec.channel,
  );
  if (explicit) {
    const lower = explicit.toLowerCase();
    if (lower === "anthropic" || lower === "claude-code" || lower === "claude_code") {
      return "claude";
    }
    if (lower === "openai" || lower === "chatgpt" || lower === "codex-oauth") {
      return "codex";
    }
    if (lower === "github-copilot") return "copilot";
    if (lower === "grok" || lower === "x-ai") return "xai";
    return lower;
  }
  const creds = isRecord(rec.credentials) ? rec.credentials : null;
  const tokens = isRecord(rec.tokens) ? rec.tokens : null;
  const accessToken = firstStr(
    rec.access_token,
    creds?.access_token,
    tokens?.access_token,
  );
  if (accessToken?.startsWith("sk-ant-oat") || rec.claudeAiOauth) {
    return "claude";
  }
  if (
    rec.chatgpt_account_id ||
    rec.account_id ||
    tokens?.id_token ||
    rec.id_token ||
    rec.OPENAI_API_KEY !== undefined
  ) {
    return "codex";
  }
  return "codex";
}

function convertSub2ApiItem(
  item: Record<string, unknown>,
  index: number,
): ConvertedAuthCredential | null {
  const creds = isRecord(item.credentials) ? item.credentials : item;
  const extra = isRecord(item.extra) ? item.extra : {};
  const provider = inferProviderFromRecord({
    ...item,
    credentials: creds,
  });
  const accessToken = firstStr(
    creds.access_token,
    creds.accessToken,
    item.access_token,
  );
  const refreshToken = firstStr(
    creds.refresh_token,
    creds.refreshToken,
    item.refresh_token,
  );
  const idToken = firstStr(creds.id_token, creds.idToken, item.id_token);

  if (!accessToken && !refreshToken && !idToken) {
    return null;
  }

  const jwt = decodeJwtPayload(idToken ?? accessToken);
  const email = firstStr(
    extra.email,
    item.email,
    creds.email,
    jwt?.email,
    item.name,
  );
  const accountId = firstStr(
    extra.chatgpt_account_id,
    creds.chatgpt_account_id,
    creds.account_id,
    item.account_id,
  );
  const expiresAt = firstStr(
    creds.expires_at,
    creds.expired,
    creds.access_token_expires_at,
  );

  const authJson: Record<string, unknown> = {
    type: provider,
    ...(accessToken ? { access_token: accessToken } : {}),
    ...(refreshToken ? { refresh_token: refreshToken } : {}),
    ...(idToken ? { id_token: idToken } : {}),
    ...(email ? { email } : {}),
    ...(accountId ? { account_id: accountId } : {}),
    ...(expiresAt ? { expired: expiresAt } : {}),
    ...(typeof item.proxy_url === "string" && item.proxy_url.trim()
      ? { proxy_url: item.proxy_url.trim() }
      : {}),
    ...(typeof item.notes === "string" && item.notes.trim()
      ? { note: item.notes.trim() }
      : {}),
  };

  const label = email || accountId || `${provider}-${index + 1}`;
  const fileName = `${provider}-${sanitizeFilenamePart(label)}.json`;
  return {
    fileName,
    provider,
    label,
    sourceFormat: "sub2api",
    authJson,
  };
}

function convertSessionObject(
  rec: Record<string, unknown>,
  fallbackName?: string,
): ConvertedAuthCredential | null {
  // Claude CLI `.credentials.json` (`{ claudeAiOauth: { accessToken, refreshToken, expiresAt } }`)
  if (isRecord(rec.claudeAiOauth)) {
    const oauth = rec.claudeAiOauth;
    const accessToken = firstStr(oauth.accessToken, oauth.access_token);
    const refreshToken = firstStr(oauth.refreshToken, oauth.refresh_token);
    if (!accessToken && !refreshToken) return null;
    const rawExp = oauth.expiresAt ?? oauth.expires_at;
    let expired: string | undefined;
    if (typeof rawExp === "number" && Number.isFinite(rawExp)) {
      expired = new Date(rawExp < 1e12 ? rawExp * 1000 : rawExp).toISOString();
    } else if (typeof rawExp === "string" && rawExp.trim()) {
      expired = rawExp.trim();
    }
    const email = firstStr(rec.email, oauth.email);
    const authJson: Record<string, unknown> = {
      type: "claude",
      ...(accessToken ? { access_token: accessToken } : {}),
      ...(refreshToken ? { refresh_token: refreshToken } : {}),
      ...(email ? { email } : {}),
      ...(expired ? { expired } : {}),
    };
    const label = email || fallbackName || "claude-session";
    return {
      fileName: `claude-${sanitizeFilenamePart(label)}.json`,
      provider: "claude",
      label,
      sourceFormat: "session",
      authJson,
    };
  }

  // Codex CLI `auth.json` (`{ tokens: { access_token, refresh_token, id_token, account_id } }`)
  if (isRecord(rec.tokens)) {
    const tokens = rec.tokens;
    const accessToken = firstStr(tokens.access_token, tokens.accessToken);
    const refreshToken = firstStr(tokens.refresh_token, tokens.refreshToken);
    const idToken = firstStr(tokens.id_token, tokens.idToken);
    if (!accessToken && !refreshToken && !idToken) return null;
    const jwt = decodeJwtPayload(idToken ?? accessToken);
    const email = firstStr(rec.email, tokens.email, jwt?.email);
    const accountId = firstStr(
      tokens.account_id,
      tokens.chatgpt_account_id,
      rec.account_id,
    );
    const lastRefresh = firstStr(rec.last_refresh);
    const authJson: Record<string, unknown> = {
      type: "codex",
      ...(accessToken ? { access_token: accessToken } : {}),
      ...(refreshToken ? { refresh_token: refreshToken } : {}),
      ...(idToken ? { id_token: idToken } : {}),
      ...(email ? { email } : {}),
      ...(accountId ? { account_id: accountId } : {}),
      ...(lastRefresh ? { last_refresh: lastRefresh } : {}),
    };
    const label = email || accountId || fallbackName || "codex-session";
    return {
      fileName: `codex-${sanitizeFilenamePart(label)}.json`,
      provider: "codex",
      label,
      sourceFormat: "session",
      authJson,
    };
  }

  return null;
}

function isSub2ApiAccountRecord(rec: Record<string, unknown>): boolean {
  return (
    isRecord(rec.credentials) &&
    (typeof rec.platform === "string" ||
      typeof rec.type === "string" ||
      isRecord(rec.extra))
  );
}

function convertSingleObject(
  rec: Record<string, unknown>,
  index: number,
  fallbackName?: string,
): ConvertedAuthCredential {
  const session = convertSessionObject(rec, fallbackName);
  if (session) return session;

  if (isSub2ApiAccountRecord(rec)) {
    const converted = convertSub2ApiItem(rec, index);
    if (converted) return converted;
  }

  // Native CPA Auth JSON
  const provider = inferProviderFromRecord(rec);
  const accessToken = firstStr(rec.access_token, rec.accessToken);
  const refreshToken = firstStr(rec.refresh_token, rec.refreshToken);
  const idToken = firstStr(rec.id_token, rec.idToken);
  const apiKey = firstStr(rec.api_key, rec.apiKey);
  const serviceAccount = isRecord(rec.service_account) ? rec.service_account : null;

  if (!accessToken && !refreshToken && !idToken && !apiKey && !serviceAccount) {
    throw new Error(
      `第 ${index + 1} 条记录缺少有效的令牌或凭据字段（access_token / refresh_token / id_token）`,
    );
  }

  const normalized: Record<string, unknown> = {
    ...rec,
    type: firstStr(rec.type) ?? provider,
  };
  const label =
    firstStr(
      normalized.email,
      normalized.account,
      normalized.account_id,
      normalized.label,
      fallbackName,
    ) || `${provider}-${index + 1}`;
  const fileName =
    fallbackName && fallbackName.toLowerCase().endsWith(".json")
      ? fallbackName
      : `${provider}-${sanitizeFilenamePart(label)}.json`;

  return {
    fileName,
    provider,
    label,
    sourceFormat: "cpa",
    authJson: normalized,
  };
}

/**
 * Parse and convert pasted or uploaded JSON into one or more CPA-ready Auth JSON payloads.
 * Supports:
 * - CPA native Auth JSON (single object or array)
 * - Codex CLI `auth.json` & Claude Code `.credentials.json` session formats
 * - Sub2API OAuth batch export (`{ data: { accounts: [...] } }` / `{ accounts: [...] }` / array)
 */
export function parseAndConvertAuthJson(
  rawText: string,
  fallbackFileName?: string,
): ConvertedAuthCredential[] {
  const trimmed = rawText.trim();
  if (!trimmed) {
    throw new Error("请输入或选择 JSON 内容");
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch (err) {
    throw new Error(
      `JSON 解析失败: ${err instanceof Error ? err.message : String(err)}`,
    );
  }

  // Sub2API envelope: { data: { accounts: [...] } } or { accounts: [...] }
  if (isRecord(parsed)) {
    const dataRec = isRecord(parsed.data) ? parsed.data : null;
    const sub2List = Array.isArray(dataRec?.accounts)
      ? dataRec.accounts
      : Array.isArray(parsed.accounts)
        ? parsed.accounts
        : null;
    if (sub2List) {
      const converted: ConvertedAuthCredential[] = [];
      sub2List.forEach((entry, idx) => {
        if (!isRecord(entry)) return;
        const item = convertSub2ApiItem(entry, idx);
        if (item) converted.push(item);
      });
      if (converted.length === 0) {
        throw new Error("Sub2API 导出中未找到包含 OAuth 令牌的有效账号");
      }
      return converted;
    }
    return [convertSingleObject(parsed, 0, fallbackFileName)];
  }

  if (Array.isArray(parsed)) {
    if (parsed.length === 0) {
      throw new Error("JSON 数组为空");
    }
    const results: ConvertedAuthCredential[] = [];
    parsed.forEach((entry, idx) => {
      if (!isRecord(entry)) {
        throw new Error(`第 ${idx + 1} 条记录不是 JSON 对象`);
      }
      results.push(convertSingleObject(entry, idx));
    });
    return results;
  }

  throw new Error("顶层 JSON 必须是对象或对象数组");
}

/**
 * Mask email addresses or account names for privacy mode.
 */
export function maskAccountLabel(raw?: string | null): string {
  const value = (raw ?? "").trim();
  if (!value) return "—";
  const atIndex = value.indexOf("@");
  if (atIndex > 0 && atIndex < value.length - 1) {
    const local = value.slice(0, atIndex);
    const domain = value.slice(atIndex + 1);
    const dotIndex = domain.lastIndexOf(".");
    const maskedLocal =
      local.length <= 2
        ? `${local[0] ?? "*"}***`
        : `${local.slice(0, 2)}***${local.slice(-1)}`;
    const maskedDomain =
      dotIndex > 1
        ? `${domain.slice(0, 2)}***${domain.slice(dotIndex)}`
        : `***${dotIndex >= 0 ? domain.slice(dotIndex) : ""}`;
    return `${maskedLocal}@${maskedDomain}`;
  }
  if (value.length <= 4) return `${value[0] ?? "*"}***`;
  return `${value.slice(0, 2)}••••${value.slice(-2)}`;
}
