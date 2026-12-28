import type { ComponentProps } from "react";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { webcrypto } from "node:crypto";
import { FormProvider, useForm } from "react-hook-form";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { renderWithQueryClient as render } from "../utils/testQueryClient";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";

vi.mock("@/lib/api/model-fetch", () => ({
  fetchModelsForConfig: vi.fn(),
  modelFetchRequestHeaders: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
vi.mock("sonner", () => ({
  toast: { error: vi.fn(), success: vi.fn(), info: vi.fn() },
}));
vi.mock("@/components/providers/forms/shared", async (importOriginal) => {
  const actual =
    await importOriginal<
      typeof import("@/components/providers/forms/shared")
    >();
  return {
    ...actual,
    ModelDropdown: ({ models }: { models: FetchedModel[] }) => (
      <output data-testid="model-options">
        {models.map((model) => model.id).join(",")}
      </output>
    ),
  };
});

type Props = ComponentProps<typeof CodexFormFields>;

function pendingModels() {
  let resolve!: (models: FetchedModel[]) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<FetchedModel[]>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function advertisedModel(id = "model-1"): FetchedModel {
  return {
    id,
    ownedBy: "vendor",
  };
}

function makeProps(): Props {
  return {
    codexApiKey: "test-key",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    shouldShowSpeedTest: false,
    codexBaseUrl: "https://example.com/v1",
    onBaseUrlChange: vi.fn(),
    isFullUrl: false,
    onFullUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    codexModel: "model-1",
    onModelChange: vi.fn(),
    apiFormat: "openai_chat",
    onApiFormatChange: vi.fn(),
    anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
    onAnthropicAuthFieldChange: vi.fn(),
    impersonateClaudeCode: false,
    onImpersonateClaudeCodeChange: vi.fn(),
    maxOutputTokens: "",
    onMaxOutputTokensChange: vi.fn(),
    promptCacheRouting: "auto",
    onPromptCacheRoutingChange: vi.fn(),
    catalogModels: [],
    onCatalogModelsChange: vi.fn(),
    speedTestEndpoints: [],
    customUserAgent: "",
    onCustomUserAgentChange: vi.fn(),
    localProxyHeadersOverride: "",
    onLocalProxyHeadersOverrideChange: vi.fn(),
    localProxyBodyOverride: "",
    onLocalProxyBodyOverrideChange: vi.fn(),
  };
}

function Harness(props: Props) {
  const form = useForm();
  return (
    <FormProvider {...form}>
      <CodexFormFields {...props} />
    </FormProvider>
  );
}

// 拉到列表后按钮改叫「选择模型」，模型行旁边出现直接选择下拉。
const fetchButton = () =>
  screen.getAllByRole("button", {
    name: /^providerForm\.(fetchModels|modelPicker\.title)$/,
    hidden: true,
  })[0];

describe("Codex model-fetch lifecycle", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    localStorage.clear();
    vi.stubGlobal("crypto", webcrypto);
    vi.spyOn(console, "warn").mockImplementation(() => {});
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("loads config models through the existing provider route", async () => {
    const pending = pendingModels();
    vi.mocked(fetchModelsForConfig).mockReturnValue(pending.promise);
    const props = makeProps();
    render(<Harness {...props} />);

    fireEvent.click(fetchButton());
    expect(fetchButton()).toBeDisabled();
    expect(fetchModelsForConfig).toHaveBeenCalledTimes(1);
    expect(fetchModelsForConfig).toHaveBeenCalledWith(
      props.codexBaseUrl,
      "test-key",
      false,
      undefined,
      "",
      { requestHeaders: undefined },
    );

    await act(async () => pending.resolve([advertisedModel()]));
    await waitFor(() => expect(fetchButton()).toBeEnabled());
    expect(screen.getByTestId("model-options")).toHaveTextContent("model-1");
    expect(
      screen.queryByRole("region", {
        name: "providerForm.modelPicker.title",
      }),
    ).toBeNull();
    expect(toast.success).not.toHaveBeenCalled();
    expect(showFetchModelsError).not.toHaveBeenCalled();
    expect(props.onCatalogModelsChange).not.toHaveBeenCalled();
  });

  it("restores fetched model candidates after the provider form is reopened", async () => {
    const props = makeProps();
    vi.mocked(fetchModelsForConfig).mockResolvedValue([advertisedModel()]);
    const firstView = render(<Harness {...props} />);

    fireEvent.click(fetchButton());
    await waitFor(() =>
      expect(screen.getByTestId("model-options")).toHaveTextContent("model-1"),
    );
    await waitFor(() => expect(localStorage.length).toBe(1));
    firstView.unmount();

    render(<Harness {...props} />);
    await waitFor(() =>
      expect(screen.getByTestId("model-options")).toHaveTextContent("model-1"),
    );
    expect(fetchModelsForConfig).toHaveBeenCalledTimes(1);
  });

  it("keeps the empty-list notification", async () => {
    vi.mocked(fetchModelsForConfig).mockResolvedValue([]);
    render(<Harness {...makeProps()} />);
    fireEvent.click(fetchButton());

    await waitFor(() =>
      expect(toast.info).toHaveBeenCalledWith("providerForm.fetchModelsEmpty"),
    );
    expect(screen.getByRole("button", { name: "common.retry" })).toBeEnabled();
    expect(
      screen.getByText("providerForm.fetchModelsManualHint"),
    ).toBeVisible();
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("reports failures and releases loading state", async () => {
    const error = new Error("model-list unavailable");
    vi.mocked(fetchModelsForConfig).mockRejectedValue(error);
    render(<Harness {...makeProps()} />);
    fireEvent.click(fetchButton());

    await waitFor(() =>
      expect(showFetchModelsError).toHaveBeenCalledWith(
        error,
        expect.any(Function),
      ),
    );
    expect(screen.getByRole("button", { name: "common.retry" })).toBeEnabled();
    expect(
      screen.getByText("providerForm.fetchModelsManualHint"),
    ).toBeVisible();
    expect(toast.success).not.toHaveBeenCalled();
    expect(console.warn).toHaveBeenCalledWith("[ModelFetch] Failed:", error);
  });

  it("keeps the typed model on failure and exposes the row dropdown on retry", async () => {
    const props = { ...makeProps(), codexModel: "typed-model" };
    vi.mocked(fetchModelsForConfig)
      .mockRejectedValueOnce(new Error("HTTP 404"))
      .mockResolvedValueOnce([advertisedModel()]);
    render(<Harness {...props} />);
    fireEvent.click(fetchButton());
    const retry = await screen.findByRole("button", { name: "common.retry" });
    expect(screen.getByLabelText("实际请求模型")).toHaveValue("typed-model");
    expect(screen.getByRole("button", { name: "手动添加" })).toBeEnabled();
    fireEvent.click(retry);
    await waitFor(() =>
      expect(screen.getByTestId("model-options")).toHaveTextContent("model-1"),
    );
    expect(
      screen.queryByRole("region", {
        name: "providerForm.modelPicker.title",
      }),
    ).toBeNull();
    expect(fetchModelsForConfig).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("providerForm.fetchModelsManualHint")).toBeNull();
    expect(props.onModelChange).not.toHaveBeenCalled();
    expect(props.onCatalogModelsChange).not.toHaveBeenCalled();
  });

  it("clears the hint when the connection changes without a second request", async () => {
    const props = makeProps();
    vi.mocked(fetchModelsForConfig).mockResolvedValueOnce([]);
    const view = render(<Harness {...props} />);
    fireEvent.click(fetchButton());
    await screen.findByText("providerForm.fetchModelsManualHint");
    view.rerender(
      <Harness {...props} codexBaseUrl="https://other.example/v1" />,
    );
    expect(screen.queryByText("providerForm.fetchModelsManualHint")).toBeNull();
    expect(fetchButton()).toBeEnabled();
    expect(fetchModelsForConfig).toHaveBeenCalledTimes(1);
  });

  it("ignores stale results after the request identity changes", async () => {
    const pending = pendingModels();
    vi.mocked(fetchModelsForConfig).mockReturnValue(pending.promise);
    const props = makeProps();
    const view = render(<Harness {...props} />);
    fireEvent.click(fetchButton());
    view.rerender(
      <Harness {...props} codexBaseUrl="https://other.example/v1" />,
    );

    await act(async () => pending.resolve([advertisedModel()]));
    await waitFor(() => expect(fetchButton()).toBeEnabled());
    expect(screen.queryByTestId("model-options")).not.toBeInTheDocument();
    expect(props.onCatalogModelsChange).not.toHaveBeenCalled();
    expect(toast.success).not.toHaveBeenCalled();
  });
});
