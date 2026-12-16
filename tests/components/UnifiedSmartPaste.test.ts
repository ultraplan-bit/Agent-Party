import { describe, expect, it } from "vitest";
import {
  looksLikeSmartPasteSnippet,
  maskSecret,
  parseUnifiedProviderPaste,
} from "@/components/providers/library/unifiedSmartPaste";

describe("parseUnifiedProviderPaste", () => {
  it("parses curl commands with x-api-key, messages endpoint, and JSON model", () => {
    const raw = `curl https://api.deepseek.com/anthropic/v1/messages \\
      -H "x-api-key: sk-deepseek-1234567890abcdef" \\
      -H "content-type: application/json" \\
      -d '{"model":"deepseek-flash[1m]","max_tokens":1024}'`;

    const parsed = parseUnifiedProviderPaste(raw);
    expect(parsed.sourceFormat).toBe("curl");
    expect(parsed.protocol).toBe("anthropic");
    expect(parsed.authScheme).toBe("api_key");
    expect(parsed.baseUrl).toBe("https://api.deepseek.com/anthropic");
    expect(parsed.apiKey).toBe("sk-deepseek-1234567890abcdef");
    expect(parsed.model).toBe("deepseek-flash[1m]");
    expect(parsed.matchedPreset?.name).toBe("DeepSeek");
  });

  it("parses curl commands targeting OpenAI chat completions with Bearer auth", () => {
    const raw = `curl -X POST "https://relay.example.com/v1/chat/completions" -H "Authorization: Bearer sk-relay-abcdefgh12345678" -d '{"model":"gpt-5"}'`;
    const parsed = parseUnifiedProviderPaste(raw);
    expect(parsed.protocol).toBe("openai_chat");
    expect(parsed.authScheme).toBe("bearer");
    expect(parsed.baseUrl).toBe("https://relay.example.com/v1");
    expect(parsed.apiKey).toBe("sk-relay-abcdefgh12345678");
    expect(parsed.model).toBe("gpt-5");
  });

  it("parses Windows PowerShell $env: and Unix export blocks", () => {
    const raw = `
$env:ANTHROPIC_BASE_URL = "https://open.bigmodel.cn/api/anthropic"
$env:ANTHROPIC_AUTH_TOKEN = "zhipu-token-1234567890"
$env:ANTHROPIC_MODEL = "glm-5.3[1m]"
`;
    const parsed = parseUnifiedProviderPaste(raw);
    expect(parsed.sourceFormat).toBe("env");
    expect(parsed.protocol).toBe("anthropic");
    expect(parsed.authScheme).toBe("bearer");
    expect(parsed.baseUrl).toBe("https://open.bigmodel.cn/api/anthropic");
    expect(parsed.apiKey).toBe("zhipu-token-1234567890");
    expect(parsed.model).toBe("glm-5.3[1m]");
    expect(parsed.matchedPreset?.name).toBe("Zhipu GLM");
  });

  it("parses Codex TOML snippets with wire_api and base_url", () => {
    const raw = `
model = "gpt-5.6-sol"
[model_providers.custom]
name = "My Codex Hub"
base_url = "https://codex.hub.example/v1"
wire_api = "responses"
`;
    const parsed = parseUnifiedProviderPaste(raw);
    expect(parsed.sourceFormat).toBe("toml");
    expect(parsed.name).toBe("My Codex Hub");
    expect(parsed.protocol).toBe("openai_responses");
    expect(parsed.baseUrl).toBe("https://codex.hub.example/v1");
    expect(parsed.model).toBe("gpt-5.6-sol");
  });

  it("extracts multiple URLs into primary baseUrl and extraUrls", () => {
    const raw = `
主线路：https://primary.relay.example/anthropic
备用线路：https://backup1.relay.example/anthropic
备用2：https://backup2.relay.example/anthropic
密钥：sk-ant-1234567890abcdef
模型：claude-sonnet-4-6
`;
    const parsed = parseUnifiedProviderPaste(raw);
    expect(parsed.baseUrl).toBe("https://primary.relay.example/anthropic");
    expect(parsed.extraUrls).toEqual([
      "https://backup1.relay.example/anthropic",
      "https://backup2.relay.example/anthropic",
    ]);
    expect(parsed.apiKey).toBe("sk-ant-1234567890abcdef");
    expect(parsed.protocol).toBe("anthropic");
    expect(parsed.model).toBe("claude-sonnet-4-6");
  });

  it("detects snippet heuristics and masks secrets safely", () => {
    expect(looksLikeSmartPasteSnippet("https://api.openai.com/v1")).toBe(false);
    expect(looksLikeSmartPasteSnippet("sk-1234567890abcdef")).toBe(false);
    expect(
      looksLikeSmartPasteSnippet("curl https://api.openai.com/v1/responses"),
    ).toBe(true);
    expect(
      looksLikeSmartPasteSnippet(
        "export ANTHROPIC_BASE_URL=https://example.com\nexport ANTHROPIC_AUTH_TOKEN=sk-123",
      ),
    ).toBe(true);
    expect(maskSecret("sk-ant-1234567890abcdef")).toBe("sk-ant...cdef");
    expect(maskSecret("short")).toBe("****");
  });
});
