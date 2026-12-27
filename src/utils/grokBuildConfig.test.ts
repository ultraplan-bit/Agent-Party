import { describe, expect, it } from "vitest";
import { parse as parseToml } from "smol-toml";
import {
  buildGrokBuildConfig,
  extractGrokBuildBaseUrl,
  GROK_BUILD_DEFAULT_API_BACKEND,
  parseGrokBuildConfig,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
} from "./grokBuildConfig";

describe("Grok Build config", () => {
  it("uses the current Grok CLI default backend and validates the official enum", () => {
    expect(GROK_BUILD_DEFAULT_API_BACKEND).toBe("chat_completions");
    const config = buildGrokBuildConfig({
      model: "grok-4.5",
      baseUrl: "https://relay.example.com/v1",
      name: "Relay",
      apiKey: "secret",
      apiBackend: GROK_BUILD_DEFAULT_API_BACKEND,
      contextWindow: 500000,
    });
    expect(config).not.toContain("api_backend");
    expect(validateGrokBuildConfig(config)).toBeNull();
    for (const apiBackend of [
      "chat_completions",
      "responses",
      "messages",
    ] as const) {
      const updated = updateGrokBuildConfig(config, {
        ...parseGrokBuildConfig(config),
        apiBackend,
      });
      expect(validateGrokBuildConfig(updated)).toBeNull();
      expect(parseGrokBuildConfig(updated).apiBackend).toBe(apiBackend);
    }
    const invalid = updateGrokBuildConfig(config, {
      ...parseGrokBuildConfig(config),
      apiBackend: "unknown" as "chat_completions",
    });
    expect(validateGrokBuildConfig(invalid)).toContain("api_backend must be");
  });

  it("builds the expected provider TOML", () => {
    const config = buildGrokBuildConfig({
      model: "grok-4.5",
      baseUrl: "https://relay.example.com/v1",
      name: 'Relay "A"',
      apiKey: "secret",
      apiBackend: "responses",
      contextWindow: 500000,
    });
    const parsed = parseToml(config) as any;

    expect(parsed.models.default).toBe("grok-4.5");
    expect(parsed.model["grok-4.5"]).toEqual({
      model: "grok-4.5",
      base_url: "https://relay.example.com/v1",
      name: 'Relay "A"',
      api_key: "secret",
      api_backend: "responses",
      context_window: 500000,
    });
    expect(config).toContain('[model."grok-4.5"]');
  });

  it("reads values back from a generated config", () => {
    const config = buildGrokBuildConfig({
      model: "custom-model",
      upstreamModel: "upstream-model",
      baseUrl: "https://api.example.com",
      name: "Custom",
      apiKey: "key",
      envKey: undefined,
      apiBackend: "responses",
      contextWindow: 320000,
      extraHeaders: undefined,
      envHttpHeaders: undefined,
      maxCompletionTokens: undefined,
      reasoningEfforts: [],
      maxRetries: undefined,
      inferenceIdleTimeoutSecs: undefined,
      temperature: undefined,
      topP: undefined,
    });

    expect(parseGrokBuildConfig(config)).toEqual({
      model: "custom-model",
      upstreamModel: "upstream-model",
      baseUrl: "https://api.example.com",
      name: "Custom",
      apiKey: "key",
      envKey: undefined,
      apiBackend: "responses",
      contextWindow: 320000,
      extraHeaders: undefined,
      envHttpHeaders: undefined,
      maxCompletionTokens: undefined,
      reasoningEfforts: [],
      maxRetries: undefined,
      inferenceIdleTimeoutSecs: undefined,
      temperature: undefined,
      topP: undefined,
    });
    expect(extractGrokBuildBaseUrl(config)).toBe("https://api.example.com");
  });

  it("accepts env_key credentials without adding an empty api_key", () => {
    const config = `[models]
default = "env-profile"

[model."env-profile"]
model = "grok-4.5"
base_url = "https://api.example.com/v1"
name = "Env Relay"
env_key = "XAI_API_KEY"
api_backend = "responses"
context_window = 500000
`;

    expect(validateGrokBuildConfig(config)).toBeNull();
    expect(parseGrokBuildConfig(config).envKey).toBe("XAI_API_KEY");

    const updated = updateGrokBuildConfig(config, {
      ...parseGrokBuildConfig(config),
      baseUrl: "https://updated.example.com/v1",
    });
    const parsed = parseToml(updated) as any;
    expect(parsed.model["env-profile"].env_key).toBe("XAI_API_KEY");
    expect(parsed.model["env-profile"]).not.toHaveProperty("api_key");
  });

  it("round-trips optional native headers, reasoning, retry and sampling fields", () => {
    const config = buildGrokBuildConfig({
      model: "custom-model",
      upstreamModel: "upstream-model",
      baseUrl: "https://api.example.com/v1",
      name: "Custom",
      apiKey: "",
      envKey: ["PRIMARY_KEY", "FALLBACK_KEY"],
      apiBackend: "messages",
      contextWindow: 200000,
      extraHeaders: { "anthropic-version": "2023-06-01" },
      envHttpHeaders: { "x-tenant": "TENANT_TOKEN" },
      maxCompletionTokens: 8192,
      reasoningEfforts: [
        { id: "deep", value: "high", label: "Deep", default: true },
        {
          id: "fast",
          value: "low",
          label: "Fast",
          description: "Lower latency",
        },
      ],
      maxRetries: 4,
      inferenceIdleTimeoutSecs: 120,
      temperature: 0.4,
      topP: 0.9,
    });
    expect(validateGrokBuildConfig(config)).toBeNull();
    expect(parseGrokBuildConfig(config)).toMatchObject({
      envKey: ["PRIMARY_KEY", "FALLBACK_KEY"],
      apiBackend: "messages",
      extraHeaders: { "anthropic-version": "2023-06-01" },
      envHttpHeaders: { "x-tenant": "TENANT_TOKEN" },
      maxCompletionTokens: 8192,
      reasoningEfforts: [
        { id: "deep", value: "high", label: "Deep", default: true },
        {
          id: "fast",
          value: "low",
          label: "Fast",
          description: "Lower latency",
        },
      ],
      maxRetries: 4,
      inferenceIdleTimeoutSecs: 120,
      temperature: 0.4,
      topP: 0.9,
    });
  });

  it("removes cleared optional native fields while retaining unknown model fields", () => {
    const original = `models.default = "relay"\n\n[model.relay]\nmodel = "upstream"\nbase_url = "https://api.example.com/v1"\nname = "Relay"\napi_key = "secret"\napi_backend = "messages"\ncontext_window = 200000\nmax_retries = 3\ncustom_extension = "keep"\n`;
    const updated = updateGrokBuildConfig(original, {
      ...parseGrokBuildConfig(original),
      apiBackend: GROK_BUILD_DEFAULT_API_BACKEND,
      maxRetries: undefined,
    });
    const parsed = parseToml(updated) as any;
    expect(parsed.model.relay).not.toHaveProperty("api_backend");
    expect(parsed.model.relay).not.toHaveProperty("max_retries");
    expect(parsed.model.relay.custom_extension).toBe("keep");
  });

  it("reports malformed, incomplete, and invalid-window configs", () => {
    expect(validateGrokBuildConfig("")).toBe("config.toml must not be empty");
    expect(validateGrokBuildConfig("[models")).not.toBeNull();
    expect(validateGrokBuildConfig('[models]\ndefault = "missing"\n')).toBe(
      "Missing [models] default model table",
    );

    const missingCredentials = buildGrokBuildConfig({
      model: "grok-4.5",
      baseUrl: "https://api.example.com/v1",
      name: "Relay",
      apiKey: "",
      apiBackend: "responses",
      contextWindow: 500000,
    });
    expect(validateGrokBuildConfig(missingCredentials)).toBe(
      "Missing api_key or env_key",
    );

    const invalidWindow = missingCredentials.replace(
      "context_window = 500000",
      "context_window = 0",
    );
    expect(validateGrokBuildConfig(invalidWindow)).toBe(
      "Missing api_key or env_key",
    );
    expect(
      validateGrokBuildConfig(
        invalidWindow.replace(
          'name = "Relay"',
          'name = "Relay"\napi_key = "secret"',
        ),
      ),
    ).toBe("context_window must be a positive integer");
  });

  it("renames the selected profile without leaving the old table behind", () => {
    const original = buildGrokBuildConfig({
      model: "old-profile",
      upstreamModel: "grok-upstream",
      baseUrl: "https://api.example.com/v1",
      name: "Relay",
      apiKey: "secret",
      apiBackend: "responses",
      contextWindow: 500000,
    });

    const renamed = updateGrokBuildConfig(original, {
      ...parseGrokBuildConfig(original),
      model: "new-profile",
    });
    const parsed = parseToml(renamed) as any;

    expect(parsed.models.default).toBe("new-profile");
    expect(parsed.model["new-profile"].model).toBe("grok-upstream");
    expect(parsed.model).not.toHaveProperty("old-profile");
  });
});
