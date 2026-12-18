import { describe, expect, it, vi, beforeEach } from "vitest";
import { cpaManagementApi, type CpaCredential } from "@/lib/api/cpaManagement";
import {
  fetchCredentialQuota,
  parseAntigravityQuota,
  parseClaudeQuota,
  parseCodexQuota,
  parseCopilotQuota,
  parseDevinQuota,
  parseKimiQuota,
  parsePluginQuotaResponse,
  supportsQuotaCheck,
} from "@/lib/cpa/quota";

describe("CPA quota parsers & proxied fetch", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("parses Claude OAuth usage windows and extra usage", () => {
    const parsed = parseClaudeQuota({
      five_hour: { utilization: 25, resets_at: "2026-12-18T12:00:00Z" },
      seven_day: { utilization: 60, resets_at: "2026-12-25T00:00:00Z" },
      extra_usage: {
        is_enabled: true,
        monthly_limit: 5000,
        used_credits: 1250,
      },
    });
    expect(parsed.rows).toHaveLength(3);
    expect(parsed.rows[0]).toMatchObject({
      label: "5h Window",
      remainingPercent: 75,
    });
    expect(parsed.rows[1]).toMatchObject({
      label: "7d Window",
      remainingPercent: 40,
    });
    expect(parsed.rows[2]).toMatchObject({
      label: "Extra Usage",
      remainingPercent: 75,
      detail: "$12.50 / $50.00",
    });
  });

  it("parses Codex usage windows and plan type", () => {
    const parsed = parseCodexQuota({
      plan_type: "plus",
      rate_limit: {
        primary_window: { used_percent: 30, reset_after_seconds: 3600 },
        secondary_window: { used_percent: 10 },
      },
      credits: { unlimited: true },
    });
    expect(parsed.plan).toBe("plus");
    expect(parsed.rows.map((r) => [r.label, r.remainingPercent])).toEqual([
      ["Primary Window", 70],
      ["Secondary Window", 90],
      ["Credits", 100],
    ]);
  });

  it("parses Copilot, Antigravity, Kimi, Devin, and Plugin quota payloads", () => {
    const copilot = parseCopilotQuota({
      copilot_plan: "pro",
      quota_snapshots: {
        premium_interactions: {
          percent_remaining: 82.5,
          remaining: 247,
          entitlement: 300,
        },
        chat: { unlimited: true },
      },
    });
    expect(copilot.plan).toBe("pro");
    expect(copilot.rows[0]).toMatchObject({
      label: "Premium Requests",
      remainingPercent: 82.5,
      detail: "247 / 300",
    });

    const agy = parseAntigravityQuota({
      groups: [
        {
          display_name: "Gemini",
          buckets: [{ display_name: "5h", remaining_fraction: 0.65 }],
        },
      ],
    });
    expect(agy.rows[0]).toMatchObject({
      label: "Gemini · 5h",
      remainingPercent: 65,
    });

    const kimi = parseKimiQuota({
      limits: [{ label: "Coding", detail: { limit: 100, used: 20 } }],
    });
    expect(kimi.rows[0]).toMatchObject({
      label: "Coding",
      remainingPercent: 80,
      detail: "20 / 100",
    });

    const devin = parseDevinQuota({
      userStatus: {
        planStatus: {
          planName: "Team",
          dailyQuotaRemainingPercent: 75,
          weeklyQuotaRemainingPercent: 50,
        },
      },
    });
    expect(devin.plan).toBe("Team");
    expect(devin.rows).toHaveLength(2);

    const plugin = parsePluginQuotaResponse({
      plan: "Enterprise",
      windows: [{ name: "Daily", remaining_percent: 90, detail: "900 / 1000" }],
    });
    expect(plugin.plan).toBe("Enterprise");
    expect(plugin.rows[0]).toMatchObject({
      label: "Daily",
      remainingPercent: 90,
      detail: "900 / 1000",
    });
  });

  it("uses CPA requests/api-call with $TOKEN$ placeholder for built-in channels", async () => {
    const apiCallSpy = vi
      .spyOn(cpaManagementApi, "apiCall")
      .mockResolvedValue({
        status_code: 200,
        body: JSON.stringify({
          five_hour: { utilization: 15 },
        }),
      });

    const cred: CpaCredential = {
      id: "claude-1.json",
      auth_index: "idx-claude-1",
      name: "claude-1.json",
      provider: "claude",
    };
    expect(supportsQuotaCheck(cred)).toBe(true);

    const snapshot = await fetchCredentialQuota(cred);
    expect(snapshot.status).toBe("ok");
    expect(snapshot.rows[0].remainingPercent).toBe(85);
    expect(apiCallSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        auth_index: "idx-claude-1",
        method: "GET",
        url: "https://api.anthropic.com/api/oauth/usage",
        header: expect.objectContaining({
          Authorization: "Bearer $TOKEN$",
          "anthropic-beta": "oauth-2025-04-20",
        }),
      }),
    );
  });

  it("routes plugin-owned quota credentials to /v8/management/plugins/<id>/quota", async () => {
    const pluginQuotaSpy = vi
      .spyOn(cpaManagementApi, "fetchPluginQuota")
      .mockResolvedValue({
        plan: "Custom",
        rows: [{ label: "Hourly", remaining_percent: 62 }],
      });

    const cred: CpaCredential = {
      id: "custom-1.json",
      auth_index: "idx-custom-1",
      name: "custom-1.json",
      provider: "acme-plugin",
      supports_quota: true,
      quota_plugin_id: "acme-plugin",
    };

    const snapshot = await fetchCredentialQuota(cred);
    expect(snapshot.status).toBe("ok");
    expect(snapshot.plan).toBe("Custom");
    expect(snapshot.rows[0].remainingPercent).toBe(62);
    expect(pluginQuotaSpy).toHaveBeenCalledWith("acme-plugin", "idx-custom-1");
  });
});
