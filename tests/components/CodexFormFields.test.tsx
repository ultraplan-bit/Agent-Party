import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useState } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import { Form } from "@/components/ui/form";
import type { FetchedModel } from "@/lib/api/model-fetch";

const modelFetchApiMock = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  fetchXaiOauthModels: vi.fn(),
  modelFetchRequestHeaders: vi.fn(),
  showFetchModelsError: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", () => ({
  fetchModelsForConfig: modelFetchApiMock.fetchModelsForConfig,
  fetchXaiOauthModels: modelFetchApiMock.fetchXaiOauthModels,
  modelFetchRequestHeaders: modelFetchApiMock.modelFetchRequestHeaders,
  showFetchModelsError: modelFetchApiMock.showFetchModelsError,
}));

vi.mock("@/hooks/useModelMetadataFill", () => ({
  useModelMetadataFill: () => () => {},
}));

type CodexFormFieldsProps = ComponentProps<typeof CodexFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function baseCodexProps(): CodexFormFieldsProps {
  return {
    codexApiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    codexBaseUrl: "https://api.example.com",
    onBaseUrlChange: vi.fn(),
    isFullUrl: false,
    onFullUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    codexModel: "",
    onModelChange: vi.fn(),
    apiFormat: "openai_responses",
    onApiFormatChange: vi.fn(),
    anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
    onAnthropicAuthFieldChange: vi.fn(),
    impersonateClaudeCode: false,
    onImpersonateClaudeCodeChange: vi.fn(),
    maxOutputTokens: "",
    onMaxOutputTokensChange: vi.fn(),
    promptCacheRouting: "auto",
    onPromptCacheRoutingChange: vi.fn(),
    speedTestEndpoints: [],
    customUserAgent: "",
    onCustomUserAgentChange: vi.fn(),
    localProxyHeadersOverride: "",
    onLocalProxyHeadersOverrideChange: vi.fn(),
    localProxyBodyOverride: "",
    onLocalProxyBodyOverrideChange: vi.fn(),
    shouldShowSpeedTest: true,
  };
}

function renderCodexForm() {
  const baseProps = baseCodexProps();

  function Harness() {
    const [baseUrl, setBaseUrl] = useState("https://api.example.com");

    return (
      <FormShell>
        <CodexFormFields
          {...baseProps}
          codexBaseUrl={baseUrl}
          onBaseUrlChange={setBaseUrl}
        />
      </FormShell>
    );
  }

  return render(<Harness />);
}

async function fetchAndSettleModels(models: FetchedModel[]) {
  modelFetchApiMock.fetchModelsForConfig.mockResolvedValueOnce(models);

  fireEvent.click(
    screen.getByRole("button", { name: "providerForm.fetchModels" }),
  );

  await waitFor(() => {
    expect(modelFetchApiMock.fetchModelsForConfig).toHaveBeenCalled();
  });

  return screen.findByRole("button", { name: "Select model" });
}

function changeBaseUrl(value: string) {
  fireEvent.change(document.getElementById("codexBaseUrl")!, {
    target: { value },
  });
}

describe("CodexFormFields connections layout", () => {
  it("shows provider model defaults without Agent behavior fields", () => {
    render(
      <FormShell>
        <CodexFormFields {...baseCodexProps()} variant="connections" />
      </FormShell>,
    );

    expect(document.getElementById("codexDefaultModel")).not.toBeNull();
    expect(document.getElementById("codexAgentMaxThreads")).toBeNull();
    expect(document.getElementById("codex-upstream-format")).toBeNull();
  });

  it("treats the API key as optional when env_key is configured", () => {
    const { rerender } = render(
      <FormShell>
        <CodexFormFields {...baseCodexProps()} hasCodexEnvKey />
      </FormShell>,
    );
    expect(document.getElementById("codexApiKey")).not.toBeRequired();

    rerender(
      <FormShell>
        <CodexFormFields {...baseCodexProps()} hasCodexEnvKey={false} />
      </FormShell>,
    );
    expect(document.getElementById("codexApiKey")).toBeRequired();
  });
});

describe("CodexFormFields model fetch identity", () => {
  beforeEach(() => {
    modelFetchApiMock.fetchModelsForConfig.mockReset();
    modelFetchApiMock.showFetchModelsError.mockReset();
  });

  it("修改 Base URL 后清空已取到的模型列表", async () => {
    renderCodexForm();

    await fetchAndSettleModels([{ id: "model-a", ownedBy: "vendor" }]);
    expect(
      screen.getByRole("button", { name: "Select model" }),
    ).toBeInTheDocument();

    changeBaseUrl("https://other.example.com");

    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Select model" })).toBeNull();
    });
  });

  it("Base URL 在途变更后丢弃旧请求返回的模型", async () => {
    renderCodexForm();

    let resolveFetch!: (models: FetchedModel[]) => void;
    modelFetchApiMock.fetchModelsForConfig.mockImplementationOnce(
      () =>
        new Promise<FetchedModel[]>((resolve) => {
          resolveFetch = resolve;
        }),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await waitFor(() => {
      expect(modelFetchApiMock.fetchModelsForConfig).toHaveBeenCalled();
    });

    changeBaseUrl("https://other.example.com");

    resolveFetch([{ id: "stale-model", ownedBy: "vendor" }]);

    const fetchButton = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    await waitFor(() => {
      expect(fetchButton).toBeEnabled();
    });

    expect(screen.queryByRole("button", { name: "Select model" })).toBeNull();
  });
});
