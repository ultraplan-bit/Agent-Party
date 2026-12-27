import { describe, expect, it } from "vitest";
import {
  locateOpenCodeV2Declaration,
  nativeOpenCodeV2Problem,
} from "@/components/providers/forms/helpers/opencodeV2Config";

describe("native OpenCode V2 provider schema", () => {
  it("accepts current provider and model fields", () => {
    expect(
      nativeOpenCodeV2Problem({
        name: "Acme",
        package: "@opencode/ai/providers/openai-compatible",
        canonical: "openai",
        env: ["ACME_API_KEY"],
        settings: {
          timeout: false,
          headerTimeout: 1000,
          chunkTimeout: 250,
          transport: "websocket",
          encoding: "gzip",
          tls: { cert: "cert", key: "key" },
          cache: { ttl: "5m", warming: true },
        },
        headers: { "X-Tenant": "engineering" },
        body: { metadata: { application: "agent-party" } },
        compatibility: {
          reasoningField: "reasoning_content",
          maxTokensField: "max_tokens",
          streamUsage: false,
        },
        models: {
          coding: {
            modelID: "acme-coding",
            name: "Coding",
            family: "acme-coder",
            package: "custom-package",
            disabled: false,
            settings: {
              reasoningEffort: "high",
              compaction: { type: "summary" },
            },
            headers: { "X-Model": "coding" },
            body: { store: false },
            capabilities: {
              tools: true,
              input: ["text", "image"],
              output: ["text"],
              temperature: true,
              freeform: ["text", "regex"],
              reasoning: {
                supported: true,
                toggle: true,
                effort: ["low", "high"],
              },
            },
            compatibility: {
              reasoningField: "reasoning_content",
              supportsEffortUpdates: true,
            },
            limit: { context: 128000, input: 120000, output: 8192 },
            cost: {
              input: 1,
              output: 2,
              cache: { read: 0.1, write: 0.2 },
              tier: { type: "context", size: 32000 },
            },
            variants: [
              {
                id: "low",
                settings: { reasoningEffort: "low" },
                headers: { "X-Variant": "low" },
                body: { reasoning: { effort: "low" } },
              },
            ],
          },
        },
        extension: { keep: true },
      }),
    ).toBeUndefined();
  });

  it("rejects known fields that do not match the V2 schema", () => {
    for (const config of [
      { package: 3 },
      { env: "ACME_API_KEY" },
      { settings: { transport: "sse" } },
      { settings: { cache: { ttl: "five minutes" } } },
      { compatibility: { supportsEffortUpdates: true } },
      { models: { m: { capabilities: { tools: "yes" } } } },
      {
        models: {
          m: {
            capabilities: { reasoning: { supported: true, effort: "high" } },
          },
        },
      },
      { models: { m: { cost: { input: "1", output: 2 } } } },
      {
        models: {
          m: { variants: [{ id: "low", settings: { cache: { ttl: "5m" } } }] },
        },
      },
    ]) {
      expect(
        nativeOpenCodeV2Problem(config),
        JSON.stringify(config),
      ).toBeTruthy();
    }
  });

  it("locates and updates only the selected provider under a full config", () => {
    const root = {
      model: "first/model",
      providers: {
        first: {
          package: "first-package",
          models: { model: { name: "First" } },
        },
        keep: { package: "keep-package", extension: { untouched: true } },
      },
    };
    const location = locateOpenCodeV2Declaration(root, "first");
    const next = location.update({
      ...location.declaration,
      package: "edited-package",
    });
    expect(next).toEqual({
      model: "first/model",
      providers: {
        first: {
          package: "edited-package",
          models: { model: { name: "First" } },
        },
        keep: { package: "keep-package", extension: { untouched: true } },
      },
    });
  });
});
