import { describe, expect, it } from "vitest";
import type { ProviderFormData } from "@/lib/schemas/provider";
import {
  serializeProviderFormConfig,
  type ProviderFormSerializationOptions,
} from "@/components/providers/forms/helpers/providerFormSerialization";

function serializeConfig(config: string): string {
  const options: ProviderFormSerializationOptions = {
    appId: "codex",
    category: "third_party",
    codexAuth: "{}",
    codexConfig: config,
    codexCatalogModels: [],
    codexAutoReviewModel: "",
    codexOfficialSpeedTiers: false,
    envStringToObj: () => ({}),
    geminiEnv: "",
    geminiConfig: "",
    omoDraft: {
      omoAgents: {},
      omoCategories: {},
      omoOtherFieldsStr: "",
    },
  };
  return JSON.parse(
    serializeProviderFormConfig(
      { settingsConfig: "{}" } as ProviderFormData,
      options,
    ),
  ).config;
}

describe("Codex provider form serialization", () => {
  it("keeps an omitted optional wire_api omitted", () => {
    const result = serializeConfig(
      `model_provider = "custom"\n\n[model_providers.custom]\nname = "Example"\n`,
    );
    expect(result).not.toContain("wire_api");
  });

  it("normalizes an existing legacy wire_api to the supported Responses value", () => {
    const result = serializeConfig(
      `model_provider = "custom"\n\n[model_providers.custom]\nname = "Example"\nwire_api = "chat"\n`,
    );
    expect(result).toContain('wire_api = "responses"');
    expect(result).not.toContain('wire_api = "chat"');
  });
});
