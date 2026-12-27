import { describe, expect, it } from "vitest";
import { slugifyProviderKey } from "@/components/providers/forms/helpers/providerFormNormalization";
import { parseProviderPaste } from "@/components/providers/forms/helpers/smartPaste";
import { extractReusableCredentials } from "@/components/providers/forms/helpers/providerReuse";

describe("Phase 1 helpers", () => {
  it("slugifyProviderKey produces clean unique slugs and avoids reserved keys", () => {
    expect(slugifyProviderKey("My DeepSeek Relay")).toBe("my-deepseek-relay");
    expect(slugifyProviderKey("深度求索")).toBe("provider");
    expect(slugifyProviderKey("DeepSeek", ["deepseek"])).toBe("deepseek-2");
    expect(
      slugifyProviderKey("OpenAI", [], (key) => key === "openai"),
    ).toBe("openai-2");
  });

  it("parseProviderPaste parses .env, JSON, and raw URL+Key snippets", () => {
    const envParsed = parseProviderPaste(
      'export ANTHROPIC_BASE_URL="https://api.deepseek.com/anthropic"\nANTHROPIC_AUTH_TOKEN=sk-1234567890abcdef1234\nANTHROPIC_MODEL=deepseek-chat',
    );
    expect(envParsed.baseUrl).toBe("https://api.deepseek.com/anthropic");
    expect(envParsed.apiKey).toBe("sk-1234567890abcdef1234");
    expect(envParsed.model).toBe("deepseek-chat");

    const rawParsed = parseProviderPaste(
      "https://openrouter.ai/api/v1 sk-ant-abcdefghijklmnop",
    );
    expect(rawParsed.baseUrl).toBe("https://openrouter.ai/api/v1");
    expect(rawParsed.apiKey).toBe("sk-ant-abcdefghijklmnop");
  });

  it("extractReusableCredentials extracts third-party credentials and skips official accounts", () => {
    const extracted = extractReusableCredentials("claude", {
      id: "p1",
      name: "DeepSeek",
      category: "third_party",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.deepseek.com/anthropic",
          ANTHROPIC_AUTH_TOKEN: "sk-test-token",
        },
      },
    });
    expect(extracted).toEqual({
      sourceApp: "claude",
      providerId: "p1",
      name: "DeepSeek",
      baseUrl: "https://api.deepseek.com/anthropic",
      apiKey: "sk-test-token",
      websiteUrl: undefined,
    });

    const skippedOfficial = extractReusableCredentials("claude", {
      id: "official",
      name: "Claude Official",
      category: "official",
      settingsConfig: {},
    });
    expect(skippedOfficial).toBeNull();
  });

  it("extracts Grok Build credentials from its saved config.toml", () => {
    const extracted = extractReusableCredentials("grokbuild", {
      id: "grok-relay",
      name: "Grok Relay",
      category: "third_party",
      settingsConfig: {
        config: `[models]\ndefault = "grok-4.7"\n\n[model."grok-4.7"]\nmodel = "grok-4.7"\nbase_url = "https://relay.example.com/v1"\nname = "Grok Relay"\napi_key = "grok-secret"\napi_backend = "responses"\ncontext_window = 500000\n`,
      },
    });

    expect(extracted).toMatchObject({
      sourceApp: "grokbuild",
      providerId: "grok-relay",
      name: "Grok Relay",
      baseUrl: "https://relay.example.com/v1",
      apiKey: "grok-secret",
    });
  });
});
