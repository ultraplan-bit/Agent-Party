import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import {
  readCodexProviderConfigFields,
  setCodexProviderConfigField,
} from "@/utils/codexConfigUtils";

const baseConfig = `# Keep the provider card comment
model_provider = "custom"

[model_providers.custom]
name = "Example" # keep provider name comment
wire_api = "responses"
existing_extension = "preserved"

[model_providers.backup]
name = "Backup"
unknown = true
`;

describe("Codex provider native config fields", () => {
  it("reads and writes supported optional fields on the selected provider table", () => {
    let text = baseConfig;
    const values = {
      env_key: "MY_CODEX_KEY",
      env_http_headers: { Authorization: "MY_CODEX_KEY", "X-Org": "ORG_ID" },
      http_headers: { "X-Client": "Agent Party" },
      query_params: { "api-version": "2025-04-01" },
      requires_openai_auth: false,
      request_max_retries: 4,
      stream_max_retries: 2,
      stream_idle_timeout_ms: 180_000,
      supports_websockets: true,
      supports_standalone_web_search: false,
    } as const;

    for (const [field, value] of Object.entries(values) as Array<
      [keyof typeof values, (typeof values)[keyof typeof values]]
    >) {
      text = setCodexProviderConfigField(text, field, value);
    }

    const fields = readCodexProviderConfigFields(text);
    expect(fields).toMatchObject(values);
    expect(fields.name).toBe("Example");
    expect(fields.wire_api).toBe("responses");
    expect(text).toContain("# Keep the provider card comment");
    expect(text).toContain('name = "Example" # keep provider name comment');
    expect(text).toContain('existing_extension = "preserved"');
    expect(text).toContain(
      '[model_providers.backup]\nname = "Backup"\nunknown = true',
    );
  });

  it("removes empty optional values and keeps unrelated config intact", () => {
    const populated = [
      `env_key = "MY_CODEX_KEY"`,
      `requires_openai_auth = true`,
      `request_max_retries = 3`,
      `http_headers = { "X-Client" = "Agent Party" }`,
    ].join("\n");
    let text = baseConfig.replace(
      "\n[model_providers.backup]\n",
      `\n${populated}\n\n[model_providers.backup]\n`,
    );
    expect(readCodexProviderConfigFields(text)).toMatchObject({
      env_key: "MY_CODEX_KEY",
      requires_openai_auth: true,
      request_max_retries: 3,
      http_headers: { "X-Client": "Agent Party" },
    });

    for (const field of [
      "name",
      "env_key",
      "requires_openai_auth",
      "request_max_retries",
      "http_headers",
    ] as const) {
      text = setCodexProviderConfigField(text, field, undefined);
    }

    const parsed = parseToml(text) as Record<string, any>;
    expect(parsed.model_providers.custom).not.toHaveProperty("env_key");
    expect(parsed.model_providers.custom).not.toHaveProperty("name");
    expect(parsed.model_providers.custom).not.toHaveProperty(
      "requires_openai_auth",
    );
    expect(parsed.model_providers.custom).not.toHaveProperty(
      "request_max_retries",
    );
    expect(parsed.model_providers.custom).not.toHaveProperty("http_headers");
    expect(text).toContain("# Keep the provider card comment");
    expect(text).toContain('existing_extension = "preserved"');
  });

  it("updates a map declared as a nested table without losing surrounding comments", () => {
    const text = `model_provider = "custom"
[model_providers.custom]
name = "Example"
[model_providers.custom.http_headers] # retain this comment
Authorization = "OLD_KEY" # keep this value comment
# Keep nested table note
`;

    const updated = setCodexProviderConfigField(text, "http_headers", {
      Authorization: "NEW_KEY",
    });
    expect(readCodexProviderConfigFields(updated).http_headers).toEqual({
      Authorization: "NEW_KEY",
    });
    expect(updated).toContain("# retain this comment");
    expect(updated).toContain("# keep this value comment");
    expect(updated).toContain("# Keep nested table note");
    expect(updated).not.toContain("[model_providers.custom.http_headers]");
  });

  it("only permits the currently supported Responses wire value", () => {
    const unchanged = setCodexProviderConfigField(
      baseConfig,
      "wire_api",
      "chat_completions",
    );
    expect(unchanged).toBe(baseConfig);
    expect(readCodexProviderConfigFields(unchanged).wire_api).toBe("responses");

    const cleared = setCodexProviderConfigField(
      baseConfig,
      "wire_api",
      undefined,
    );
    expect(readCodexProviderConfigFields(cleared).wire_api).toBeUndefined();
  });

  it("does not add provider fields to the built-in OpenAI route", () => {
    const config = `model_provider = "openai"\nmodel = "gpt-5.6"\n`;
    expect(setCodexProviderConfigField(config, "env_key", "MY_CODEX_KEY")).toBe(
      config,
    );
    expect(readCodexProviderConfigFields(config)).toEqual({});
  });
});
