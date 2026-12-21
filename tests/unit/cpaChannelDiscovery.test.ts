import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  buildChannelInferenceEndpoint,
  buildChannelModelsEndpoint,
  buildClaudeRequestHeaders,
  buildThinkingConfigWithLevels,
  detectDiscoveryCompleteness,
  discoverCpaChannelModels,
  extractThinkingLevels,
  findMissingConfiguredModels,
  normalizeDiscoveredModels,
  removeThinkingLevelsConfig,
  supportsModelDiscovery,
  testCpaChannelConnectivity,
} from "@/lib/cpa/channelDiscovery";

const mocks = vi.hoisted(() => ({
  apiCall: vi.fn(),
}));

vi.mock("@/lib/api/cpaManagement", () => ({
  cpaManagementApi: {
    apiCall: (...args: unknown[]) => mocks.apiCall(...args),
  },
}));

describe("cpa channelDiscovery", () => {
  beforeEach(() => {
    mocks.apiCall.mockReset();
  });

  it("builds protocol-appropriate /models and inference endpoints", () => {
    expect(supportsModelDiscovery("vertex")).toBe(false);
    expect(supportsModelDiscovery("claude")).toBe(true);
    expect(supportsModelDiscovery("openai-compatibility")).toBe(true);

    expect(
      buildChannelModelsEndpoint(
        "openai-compatibility",
        "https://api.deepseek.com/v1/",
      ),
    ).toBe("https://api.deepseek.com/v1/models");
    expect(
      buildChannelModelsEndpoint(
        "openai-compatibility",
        "https://api.deepseek.com/v1/models",
      ),
    ).toBe("https://api.deepseek.com/v1/models");
    expect(buildChannelModelsEndpoint("openai-compatibility", "")).toBe("");

    expect(buildChannelModelsEndpoint("claude", "")).toBe(
      "https://api.anthropic.com/v1/models",
    );
    expect(
      buildChannelModelsEndpoint("claude", "https://relay.example.com/v1"),
    ).toBe("https://relay.example.com/v1/models");

    expect(buildChannelModelsEndpoint("codex", "https://codex.relay.dev")).toBe(
      "https://codex.relay.dev/v1/models",
    );
    expect(buildChannelModelsEndpoint("xai", "")).toBe(
      "https://api.x.ai/v1/models",
    );

    expect(buildChannelModelsEndpoint("gemini", "")).toBe(
      "https://generativelanguage.googleapis.com/v1beta/models",
    );
    expect(
      buildChannelModelsEndpoint(
        "interactions",
        "https://gem.relay.example/v1beta",
      ),
    ).toBe("https://gem.relay.example/v1beta/models");

    expect(buildChannelInferenceEndpoint("claude", "")).toBe(
      "https://api.anthropic.com/v1/messages",
    );
    expect(
      buildChannelInferenceEndpoint("codex", "https://codex.relay.dev/v1"),
    ).toBe("https://codex.relay.dev/v1/responses");
    expect(
      buildChannelInferenceEndpoint(
        "openai-compatibility",
        "https://api.deepseek.com/v1",
      ),
    ).toBe("https://api.deepseek.com/v1/chat/completions");
    expect(
      buildChannelInferenceEndpoint("gemini", "", "models/gemini-2.5-pro"),
    ).toBe(
      "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent",
    );
  });

  it("matches CPA Claude auth header semantics for first-party, custom relay, and OAuth tokens", () => {
    const firstParty = buildClaudeRequestHeaders({
      url: "https://api.anthropic.com/v1/models",
      apiKey: "sk-ant-api03-secret",
      customHeaders: { "anthropic-beta": "should-be-stripped", "X-Org": "a" },
    });
    expect(firstParty["x-api-key"]).toBe("sk-ant-api03-secret");
    expect(firstParty.Authorization).toBeUndefined();
    expect(firstParty["anthropic-version"]).toBe("2023-06-01");
    expect(firstParty["anthropic-beta"]).toBeUndefined();
    expect(firstParty["X-Org"]).toBe("a");

    const customRelay = buildClaudeRequestHeaders({
      url: "https://relay.example.com/v1/models",
      apiKey: "sk-relay-123",
      customHeaders: { "anthropic-beta": "custom-beta" },
    });
    expect(customRelay.Authorization).toBe("Bearer sk-relay-123");
    expect(customRelay["x-api-key"]).toBeUndefined();
    expect(customRelay["anthropic-beta"]).toBe("custom-beta");

    const oauthFirstParty = buildClaudeRequestHeaders({
      url: "https://api.anthropic.com/v1/models",
      apiKey: "sk-ant-oat01-token",
    });
    expect(oauthFirstParty.Authorization).toBe("Bearer sk-ant-oat01-token");
    expect(oauthFirstParty["anthropic-beta"]).toBe("oauth-2025-04-20");
  });

  it("normalizes discovered models without leaking display_name into routing alias", () => {
    const claudeModels = normalizeDiscoveredModels(
      {
        data: [
          {
            id: "claude-sonnet-4-6",
            display_name: "Claude Sonnet 4.6",
            description: "Balanced model",
          },
          {
            id: "claude-sonnet-4-6",
            display_name: "Duplicate",
          },
          {
            name: "claude-opus-4-6",
            alias: "opus",
          },
        ],
        has_more: false,
      },
      "claude",
    );
    expect(claudeModels).toEqual([
      {
        name: "claude-sonnet-4-6",
        displayName: "Claude Sonnet 4.6",
        description: "Balanced model",
      },
      {
        name: "claude-opus-4-6",
        alias: "opus",
      },
    ]);

    const geminiModels = normalizeDiscoveredModels(
      {
        models: [
          { name: "models/gemini-2.5-pro", displayName: "Gemini 2.5 Pro" },
        ],
      },
      "gemini",
    );
    expect(geminiModels).toEqual([
      { name: "gemini-2.5-pro", displayName: "Gemini 2.5 Pro" },
    ]);

    expect(detectDiscoveryCompleteness({ data: [], has_more: false })).toBe(
      "complete",
    );
    expect(detectDiscoveryCompleteness({ data: [], has_more: true })).toBe(
      "partial",
    );
    expect(detectDiscoveryCompleteness({ data: [] })).toBe("unknown");
  });

  it("detects missing configured models safely while respecting partial and multi-credential guards", () => {
    const configured = [
      { id: "r1", name: "gpt-4.1", alias: "" },
      { id: "r2", name: "gpt-retired", alias: "legacy" },
    ];
    const discovered = [{ name: "gpt-4.1" }, { name: "gpt-5" }];

    expect(
      findMissingConfiguredModels({
        bucket: "openai-compatibility",
        configuredModels: configured,
        discoveredModels: discovered,
        completeness: "complete",
      }),
    ).toEqual([{ rowId: "r2", name: "gpt-retired", alias: "legacy" }]);

    expect(
      findMissingConfiguredModels({
        bucket: "openai-compatibility",
        configuredModels: configured,
        discoveredModels: discovered,
        completeness: "partial",
      }),
    ).toEqual([]);

    expect(
      findMissingConfiguredModels({
        bucket: "openai-compatibility",
        configuredModels: configured,
        discoveredModels: discovered,
        completeness: "complete",
        multiCredentialBlocked: true,
      }),
    ).toEqual([]);
  });

  it("fetches Gemini models across nextPageToken pages via CPA api-call with proxy forwarding", async () => {
    mocks.apiCall
      .mockResolvedValueOnce({
        status_code: 200,
        body: JSON.stringify({
          models: [{ name: "models/gemini-2.5-pro" }],
          nextPageToken: "page-2",
        }),
      })
      .mockResolvedValueOnce({
        status_code: 200,
        body: JSON.stringify({
          models: [{ name: "models/gemini-2.5-flash" }],
        }),
      });

    const result = await discoverCpaChannelModels({
      bucket: "gemini",
      baseUrl: "",
      apiKey: "AIza-test",
      proxyUrl: "socks5://127.0.0.1:1080",
      headers: { "X-Custom": "1" },
    });

    expect(result.completeness).toBe("complete");
    expect(result.models.map((m) => m.name)).toEqual([
      "gemini-2.5-pro",
      "gemini-2.5-flash",
    ]);
    expect(mocks.apiCall).toHaveBeenNthCalledWith(1, {
      method: "GET",
      url: "https://generativelanguage.googleapis.com/v1beta/models",
      proxy_url: "socks5://127.0.0.1:1080",
      header: { "X-Custom": "1", "x-goog-api-key": "AIza-test" },
    });
    expect(mocks.apiCall).toHaveBeenNthCalledWith(2, {
      method: "GET",
      url: "https://generativelanguage.googleapis.com/v1beta/models?pageToken=page-2",
      proxy_url: "socks5://127.0.0.1:1080",
      header: { "X-Custom": "1", "x-goog-api-key": "AIza-test" },
    });
  });

  it("runs connectivity tests for both /models and inference probes", async () => {
    mocks.apiCall.mockResolvedValueOnce({
      status_code: 200,
      body: JSON.stringify({ data: [{ id: "deepseek-chat" }] }),
    });
    const modelsProbe = await testCpaChannelConnectivity({
      bucket: "openai-compatibility",
      baseUrl: "https://api.deepseek.com/v1",
      apiKey: "sk-ds-1",
      proxyUrl: "http://127.0.0.1:7890",
      mode: "models",
    });
    expect(modelsProbe.ok).toBe(true);
    expect(modelsProbe.statusCode).toBe(200);
    expect(modelsProbe.message).toContain("1");

    mocks.apiCall.mockResolvedValueOnce({
      status_code: 401,
      body: JSON.stringify({ error: { message: "Invalid API key" } }),
    });
    const inferProbe = await testCpaChannelConnectivity({
      bucket: "codex",
      baseUrl: "https://codex.relay.dev",
      apiKey: "sk-bad",
      mode: "inference",
      model: "gpt-5.3-codex",
    });
    expect(inferProbe.ok).toBe(false);
    expect(inferProbe.statusCode).toBe(401);
    expect(inferProbe.endpoint).toBe("https://codex.relay.dev/v1/responses");
    expect(inferProbe.message).toContain("Invalid API key");
    expect(inferProbe.responseBody).toContain("Invalid API key");
  });

  it("extracts, builds, and clears thinking.levels while preserving unknown levels and extra fields", () => {
    const initial = {
      levels: ["high", "custom-turbo", "low"],
      budget_tokens: 4096,
    };
    const extracted = extractThinkingLevels(initial);
    expect(extracted).toEqual({
      configured: true,
      known: ["high", "low"],
      unknown: ["custom-turbo"],
    });

    const rebuilt = buildThinkingConfigWithLevels(
      initial,
      ["high", "minimal"],
      extracted.unknown,
    );
    expect(rebuilt).toEqual({
      budget_tokens: 4096,
      levels: ["minimal", "high", "custom-turbo"],
    });

    expect(removeThinkingLevelsConfig(rebuilt)).toEqual({
      budget_tokens: 4096,
    });
    expect(removeThinkingLevelsConfig({ levels: ["low"] })).toBeNull();
  });
});
