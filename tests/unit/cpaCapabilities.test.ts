import { describe, expect, it } from "vitest";
import { CPA_BUILTIN_OAUTH_PROVIDERS } from "@/lib/api/cpaManagement";
import {
  maskAccountLabel,
  parseAndConvertAuthJson,
} from "@/lib/cpa/authJsonConverter";
import {
  parseAndSortCodexResetCredits,
  parseClaudeResetProgram,
} from "@/lib/cpa/quotaReset";
import {
  compilePayloadRulesSection,
  isValidPayloadJsonPath,
} from "@/components/settings/CpaPayloadRulesEditor";
import { classifyCredentialAnomaly } from "@/components/cpa-auth/CpaHealthInspectionTab";
import { getCredentialStatusCategory } from "@/components/cpa-auth/CpaCredentialsList";

describe("CPA OAuth provider flowHints", () => {
  it("uses browser flow for xai and device flow for meta", () => {
    const xai = CPA_BUILTIN_OAUTH_PROVIDERS.find((p) => p.id === "xai");
    const meta = CPA_BUILTIN_OAUTH_PROVIDERS.find((p) => p.id === "meta");
    expect(xai?.flowHint).toBe("browser");
    expect(meta?.flowHint).toBe("device");
  });
});

describe("Auth JSON / Session / Sub2API converter", () => {
  it("converts native CPA auth JSON", () => {
    const res = parseAndConvertAuthJson(
      JSON.stringify({
        type: "claude",
        email: "alice@example.com",
        access_token: "sk-ant-oat-1234",
        refresh_token: "rt-1234",
      }),
    );
    expect(res).toHaveLength(1);
    expect(res[0].sourceFormat).toBe("cpa");
    expect(res[0].provider).toBe("claude");
    expect(res[0].fileName).toBe("claude-alice-example.com.json");
  });

  it("converts Claude CLI session JSON", () => {
    const res = parseAndConvertAuthJson(
      JSON.stringify({
        email: "dev@anthropic.test",
        claudeAiOauth: {
          accessToken: "sk-ant-oat-xyz",
          refreshToken: "rt-xyz",
          expiresAt: 1800000000000,
        },
      }),
    );
    expect(res).toHaveLength(1);
    expect(res[0].sourceFormat).toBe("session");
    expect(res[0].provider).toBe("claude");
    expect(res[0].authJson.access_token).toBe("sk-ant-oat-xyz");
    expect(res[0].authJson.refresh_token).toBe("rt-xyz");
    expect(typeof res[0].authJson.expired).toBe("string");
  });

  it("converts Codex CLI auth.json session format", () => {
    const res = parseAndConvertAuthJson(
      JSON.stringify({
        tokens: {
          access_token: "eyJ.access",
          refresh_token: "rt_codex",
          id_token: "eyJ.id",
          account_id: "acct_123",
        },
      }),
    );
    expect(res).toHaveLength(1);
    expect(res[0].sourceFormat).toBe("session");
    expect(res[0].provider).toBe("codex");
    expect(res[0].authJson.account_id).toBe("acct_123");
  });

  it("converts Sub2API OAuth batch export", () => {
    const res = parseAndConvertAuthJson(
      JSON.stringify({
        data: {
          accounts: [
            {
              platform: "openai",
              extra: { email: "u1@test.com", chatgpt_account_id: "org-1" },
              credentials: {
                access_token: "at-1",
                refresh_token: "rt-1",
              },
            },
            {
              platform: "anthropic",
              extra: { email: "u2@test.com" },
              credentials: {
                access_token: "at-2",
                refresh_token: "rt-2",
              },
            },
          ],
        },
      }),
    );
    expect(res).toHaveLength(2);
    expect(res[0].sourceFormat).toBe("sub2api");
    expect(res[0].provider).toBe("codex");
    expect(res[0].authJson.email).toBe("u1@test.com");
    expect(res[1].provider).toBe("claude");
    expect(res[1].authJson.email).toBe("u2@test.com");
  });

  it("masks email and account names cleanly", () => {
    expect(maskAccountLabel("alice@example.com")).toBe("al***e@ex***.com");
    expect(maskAccountLabel("account-99")).toBe("ac••••99");
  });
});

describe("Quota Reset Grants & Credits parsers", () => {
  it("parses Claude cedar_ember grants", () => {
    const status = parseClaudeResetProgram({
      cedar_ember: {
        eligible: true,
        grants: [
          {
            id: "grant_1",
            resets_left: 2,
            expires_at: "2027-01-01T00:00:00Z",
          },
        ],
      },
    });
    expect(status.available).toBe(true);
    expect(status.eligible).toBe(true);
    expect(status.grants).toHaveLength(1);
    expect(status.grants[0].resetsLeft).toBe(2);
  });

  it("sorts Codex reset credits by FEFO and marks earliest as recommended", () => {
    const items = parseAndSortCodexResetCredits({
      credits: [
        { id: "c-later", expires_at: "2027-05-01T00:00:00Z", status: "available" },
        { id: "c-used", expires_at: "2026-12-21T00:00:00Z", status: "consumed" },
        { id: "c-soon", expires_at: "2027-01-10T00:00:00Z", status: "available" },
      ],
    });
    expect(items).toHaveLength(2);
    expect(items[0].id).toBe("c-soon");
    expect(items[0].recommended).toBe(true);
    expect(items[1].id).toBe("c-later");
    expect(items[1].recommended).toBe(false);
  });
});

describe("Payload rules validation", () => {
  it("validates JSON paths and compiles typed/raw/filter sections", () => {
    expect(isValidPayloadJsonPath("reasoning.effort")).toBe(true);
    expect(isValidPayloadJsonPath("bad path!")).toBe(false);

    const typed = compilePayloadRulesSection("override", [
      {
        models: [{ name: "gpt-5*", protocol: "codex" }],
        params: [
          { path: "reasoning.effort", kind: "string", value: "high" },
          { path: "temperature", kind: "number", value: "0.2" },
          { path: "store", kind: "boolean", value: "false" },
        ],
        filterPaths: "",
      },
    ]);
    expect(typed.ok).toBe(true);
    if (typed.ok) {
      expect(typed.value).toEqual([
        {
          models: [{ name: "gpt-5*", protocol: "codex" }],
          params: {
            "reasoning.effort": "high",
            temperature: 0.2,
            store: false,
          },
        },
      ]);
    }

    const badRaw = compilePayloadRulesSection("default-raw", [
      {
        models: [{ name: "*", protocol: "" }],
        params: [{ path: "thinking", kind: "json", value: "{invalid" }],
        filterPaths: "",
      },
    ]);
    expect(badRaw.ok).toBe(false);

    const filter = compilePayloadRulesSection("filter", [
      {
        models: [{ name: "claude-*", protocol: "claude" }],
        params: [],
        filterPaths: "metadata.user_id, thinking.budget_tokens",
      },
    ]);
    expect(filter.ok).toBe(true);
  });
});

describe("Credential status & anomaly classification", () => {
  it("classifies status categories and anomalies accurately", () => {
    const tosCred = {
      id: "1",
      auth_index: "a1",
      name: "tos.json",
      provider: "claude",
      tos_appeal_url: "https://support.anthropic.com",
    };
    expect(classifyCredentialAnomaly(tosCred)?.kind).toBe("tos_banned");

    const reloginCred = {
      id: "2",
      auth_index: "a2",
      name: "relogin.json",
      provider: "codex",
      requires_sign_in: true,
    };
    expect(getCredentialStatusCategory(reloginCred)).toBe("needs_relogin");
    expect(classifyCredentialAnomaly(reloginCred)?.kind).toBe("needs_relogin");

    const healthyCred = {
      id: "3",
      auth_index: "a3",
      name: "ok.json",
      provider: "claude",
      success: 10,
      failed: 0,
    };
    expect(getCredentialStatusCategory(healthyCred)).toBe("active");
    expect(classifyCredentialAnomaly(healthyCred)).toBeNull();
  });
});
