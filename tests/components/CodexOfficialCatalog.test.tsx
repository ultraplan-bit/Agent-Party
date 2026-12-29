import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import { serializeProviderFormConfig } from "@/components/providers/forms/helpers/providerFormSerialization";
import { Form } from "@/components/ui/form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { CodexCatalogModel } from "@/types";

vi.mock("@/hooks/useModelMetadataFill", () => ({
  useModelMetadataFill: () => () => {},
}));

const catalogModels: CodexCatalogModel[] = [
  {
    model: "gpt-6.1-sol",
    displayName: "GPT 6.1 Sol",
    contextWindow: 272000,
    reasoningLevels: ["low", "medium", "high", "xhigh", "max", "ultra"],
  },
];

function FormShell({ children }: PropsWithChildren) {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
}

describe("official Codex supplier model catalog", () => {
  it("shows and edits the catalog fields in the supplier connection form", async () => {
    const onCatalogModelsChange = vi.fn();
    render(
      <FormShell>
        <CodexFormFields
          category="official"
          variant="connections"
          codexApiKey=""
          onApiKeyChange={vi.fn()}
          shouldShowApiKeyLink={false}
          websiteUrl=""
          codexBaseUrl="https://api.example.com"
          onBaseUrlChange={vi.fn()}
          isFullUrl={false}
          onFullUrlChange={vi.fn()}
          isEndpointModalOpen={false}
          onEndpointModalToggle={vi.fn()}
          autoSelect={false}
          onAutoSelectChange={vi.fn()}
          codexModel="gpt-6.1-sol"
          onModelChange={vi.fn()}
          apiFormat="openai_responses"
          onApiFormatChange={vi.fn()}
          anthropicAuthField="ANTHROPIC_AUTH_TOKEN"
          onAnthropicAuthFieldChange={vi.fn()}
          impersonateClaudeCode={false}
          onImpersonateClaudeCodeChange={vi.fn()}
          maxOutputTokens=""
          onMaxOutputTokensChange={vi.fn()}
          promptCacheRouting="auto"
          onPromptCacheRoutingChange={vi.fn()}
          speedTestEndpoints={[]}
          customUserAgent=""
          onCustomUserAgentChange={vi.fn()}
          localProxyHeadersOverride=""
          onLocalProxyHeadersOverrideChange={vi.fn()}
          localProxyBodyOverride=""
          onLocalProxyBodyOverrideChange={vi.fn()}
          shouldShowSpeedTest={false}
          catalogModels={catalogModels}
          onCatalogModelsChange={onCatalogModelsChange}
        />
      </FormShell>,
    );

    expect(screen.getByLabelText("菜单显示名")).toHaveValue("GPT 6.1 Sol");
    expect(screen.getByLabelText("实际请求模型")).toHaveValue("gpt-6.1-sol");
    expect(screen.getByRole("spinbutton", { name: "上下文窗口" })).toHaveValue(
      272000,
    );
    expect(screen.getByText("low → ultra")).toBeInTheDocument();

    const contextWindowPreset = screen.getByRole("button", {
      name: "上下文窗口预设",
    });
    fireEvent.keyDown(contextWindowPreset, {
      key: "ArrowDown",
      code: "ArrowDown",
    });
    fireEvent.click(
      await screen.findByRole("menuitemradio", { name: /256K.*262,144/ }),
    );
    expect(screen.getByRole("spinbutton", { name: "上下文窗口" })).toHaveValue(
      262144,
    );

    fireEvent.change(screen.getByLabelText("菜单显示名"), {
      target: { value: "Sol 6.1" },
    });
    await waitFor(() =>
      expect(onCatalogModelsChange).toHaveBeenLastCalledWith([
        expect.objectContaining({
          model: "gpt-6.1-sol",
          displayName: "Sol 6.1",
        }),
      ]),
    );
  });

  it("shows the current default model as an editable row when the catalog is empty", () => {
    render(
      <FormShell>
        <CodexFormFields
          category="third_party"
          variant="classic"
          codexApiKey=""
          onApiKeyChange={vi.fn()}
          shouldShowApiKeyLink={false}
          websiteUrl=""
          codexBaseUrl="https://api.example.com"
          onBaseUrlChange={vi.fn()}
          isFullUrl={false}
          onFullUrlChange={vi.fn()}
          isEndpointModalOpen={false}
          onEndpointModalToggle={vi.fn()}
          autoSelect={false}
          onAutoSelectChange={vi.fn()}
          codexModel="gpt-6.3-astra"
          onModelChange={vi.fn()}
          apiFormat="openai_responses"
          onApiFormatChange={vi.fn()}
          anthropicAuthField="ANTHROPIC_AUTH_TOKEN"
          onAnthropicAuthFieldChange={vi.fn()}
          impersonateClaudeCode={false}
          onImpersonateClaudeCodeChange={vi.fn()}
          maxOutputTokens=""
          onMaxOutputTokensChange={vi.fn()}
          promptCacheRouting="auto"
          onPromptCacheRoutingChange={vi.fn()}
          speedTestEndpoints={[]}
          customUserAgent=""
          onCustomUserAgentChange={vi.fn()}
          localProxyHeadersOverride=""
          onLocalProxyHeadersOverrideChange={vi.fn()}
          localProxyBodyOverride=""
          onLocalProxyBodyOverrideChange={vi.fn()}
          shouldShowSpeedTest={false}
          catalogModels={[]}
          onCatalogModelsChange={vi.fn()}
        />
      </FormShell>,
    );

    expect(screen.getByLabelText("菜单显示名")).toHaveValue("gpt-6.3-astra");
    expect(screen.getByLabelText("实际请求模型")).toHaveValue("gpt-6.3-astra");
    expect(
      (
        screen.getByRole("spinbutton", {
          name: "上下文窗口",
        }) as HTMLInputElement
      ).value,
    ).toBe("");
    expect(screen.getByText("Not set")).toBeInTheDocument();
  });

  it("persists official supplier model catalogs in provider settings", () => {
    const result = serializeProviderFormConfig(
      { settingsConfig: "{}" } as ProviderFormData,
      {
        appId: "codex",
        category: "official",
        codexAuth: "{}",
        codexConfig: "model = 'gpt-6.1-sol'",
        codexCatalogModels: catalogModels,
        codexAutoReviewModel: "",
        codexOfficialSpeedTiers: false,
        envStringToObj: () => ({}),
        geminiEnv: "",
        geminiConfig: "",
        omoDraft: {} as never,
      },
    );

    expect(JSON.parse(result).modelCatalog.models).toEqual(catalogModels);
  });
});
