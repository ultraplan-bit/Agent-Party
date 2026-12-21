import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  InlineModelConnectivityTest,
  ModelConnectivityTestDialog,
} from "@/components/providers/ModelConnectivityTest";
import { extractProviderModelTestContext } from "@/utils/modelConnectivity";
import type { Provider } from "@/types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

beforeEach(() => {
  invoke.mockReset();
});

describe("InlineModelConnectivityTest", () => {
  it("expands, offers protocol-matched presets, lets user edit prompt, and shows reply preview", async () => {
    invoke.mockResolvedValueOnce({
      success: true,
      httpStatus: 200,
      ttfbMs: 210,
      totalMs: 340,
      endpointUrl: "https://relay.example/v1/messages",
      protocol: "anthropic",
      preset: "claude_code",
      model: "claude-sonnet-4-6",
      replyPreview: "OK!",
      testedAt: 1700000000,
    });

    render(
      <InlineModelConnectivityTest
        target={{
          protocol: "anthropic",
          baseUrl: "https://relay.example",
          apiKey: "sk-ant-demo",
          authScheme: "bearer",
          defaultModel: "claude-sonnet-4-6",
        }}
        scopeKey="claude:relay"
      />,
    );

    // Collapsed by default without duplicate action button
    expect(
      screen.queryByRole("button", { name: "modelTest.runTest" }),
    ).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "modelTest.title" }));

    const modelInput = screen.getByLabelText("modelTest.modelLabel");
    expect(modelInput).toHaveValue("claude-sonnet-4-6");

    const presetSelect = screen.getByLabelText("modelTest.presetLabel");
    // Anthropic only shows standard + claude_code presets
    const optionValues = Array.from(
      presetSelect.querySelectorAll("option"),
    ).map((opt) => opt.getAttribute("value"));
    expect(optionValues).toEqual(["standard", "claude_code"]);

    fireEvent.change(presetSelect, { target: { value: "claude_code" } });
    fireEvent.change(screen.getByLabelText("modelTest.promptLabel"), {
      target: { value: "Respond with ping" },
    });

    fireEvent.click(screen.getByRole("button", { name: "modelTest.runTest" }));

    expect(await screen.findByText("OK!")).toBeVisible();
    expect(screen.getByText("modelTest.success")).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("test_model_connectivity", {
      request: expect.objectContaining({
        protocol: "anthropic",
        baseUrl: "https://relay.example",
        apiKey: "sk-ant-demo",
        authScheme: "bearer",
        model: "claude-sonnet-4-6",
        preset: "claude_code",
        prompt: "Respond with ping",
      }),
    });
  });

  it("shows upstream error details on failure and disables button when credentials missing", async () => {
    const { rerender } = render(
      <InlineModelConnectivityTest
        target={{
          protocol: "openai_chat",
          baseUrl: "https://api.example.com/v1",
          apiKey: "",
          defaultModel: "gpt-4o",
        }}
        scopeKey="openai:demo"
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "modelTest.title" }));
    expect(
      screen.getByRole("button", { name: "modelTest.runTest" }),
    ).toBeDisabled();
    expect(screen.getByText("modelTest.apiKeyRequired")).toBeVisible();

    rerender(
      <InlineModelConnectivityTest
        target={{
          protocol: "openai_chat",
          baseUrl: "https://api.example.com/v1",
          apiKey: "sk-bad",
          defaultModel: "gpt-4o",
        }}
        scopeKey="openai:demo"
      />,
    );

    invoke.mockResolvedValueOnce({
      success: false,
      httpStatus: 403,
      ttfbMs: 95,
      totalMs: 110,
      endpointUrl: "https://api.example.com/v1/chat/completions",
      protocol: "openai_chat",
      preset: "standard",
      model: "gpt-4o",
      errorMessage: "HTTP 403: Client not allowed",
      testedAt: 1700000001,
    });

    fireEvent.click(screen.getByRole("button", { name: "modelTest.runTest" }));
    expect(
      await screen.findByText("HTTP 403: Client not allowed"),
    ).toBeVisible();
    expect(screen.getByText("modelTest.failed")).toBeVisible();
  });
});

describe("ModelConnectivityTestDialog", () => {
  it("invokes test_provider_model_connectivity for a saved Codex provider", async () => {
    invoke.mockResolvedValueOnce({
      success: true,
      httpStatus: 200,
      ttfbMs: 180,
      totalMs: 260,
      endpointUrl: "https://relay.example/v1/responses",
      protocol: "openai_responses",
      preset: "codex_cli",
      model: "gpt-5.4",
      replyPreview: "OK",
      testedAt: 1700000002,
    });

    const provider: Provider = {
      id: "codex-relay",
      name: "Codex Relay",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk-test" },
        config:
          'model = "gpt-5.4"\nmodel_provider = "custom"\n[model_providers.custom]\nbase_url = "https://relay.example/v1"\nwire_api = "responses"',
      },
    };

    const onOpenChange = vi.fn();
    render(
      <ModelConnectivityTestDialog
        open
        onOpenChange={onOpenChange}
        appId="codex"
        provider={provider}
      />,
    );

    expect(screen.getByLabelText("modelTest.modelLabel")).toHaveValue(
      "gpt-5.4",
    );
    fireEvent.change(screen.getByLabelText("modelTest.presetLabel"), {
      target: { value: "codex_cli" },
    });
    fireEvent.change(screen.getByLabelText("modelTest.promptLabel"), {
      target: { value: "1+1=?" },
    });
    fireEvent.click(screen.getByRole("button", { name: "modelTest.runTest" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("test_provider_model_connectivity", {
        appType: "codex",
        providerId: "codex-relay",
        model: "gpt-5.4",
        preset: "codex_cli",
        prompt: "1+1=?",
      }),
    );
    expect(await screen.findByText("OK")).toBeVisible();

    // Verify mouse-accessible close controls exist and dismiss the drawer
    const closeButtons = screen.getAllByRole("button", { name: "common.close" });
    expect(closeButtons.length).toBeGreaterThanOrEqual(1);
    fireEvent.click(closeButtons[0]);
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("lets the user pick among multiple configured models and displays tested endpoint URL", async () => {
    invoke.mockResolvedValueOnce({
      success: true,
      httpStatus: 200,
      ttfbMs: 120,
      totalMs: 190,
      endpointUrl: "https://haloplove.eu.cc/v1/chat/completions",
      protocol: "openai_chat",
      preset: "standard",
      model: "deepseek-reasoner",
      replyPreview: "OK",
      testedAt: 1700000003,
    });

    const provider: Provider = {
      id: "cpa-gateway",
      name: "CPA Gateway",
      category: "custom",
      settingsConfig: {
        api: "openai-completions",
        baseUrl: "https://haloplove.eu.cc/v1",
        apiKey: "sk-cpa",
        models: [
          { id: "deepseek-flash", name: "deepseek-flash" },
          { id: "deepseek-reasoner", name: "deepseek-reasoner" },
        ],
      },
    };

    render(
      <ModelConnectivityTestDialog
        open
        onOpenChange={vi.fn()}
        appId="pi"
        provider={provider}
      />,
    );

    expect(screen.getByLabelText("modelTest.modelLabel")).toHaveValue(
      "deepseek-flash",
    );
    fireEvent.click(screen.getByRole("button", { name: "deepseek-reasoner" }));
    expect(screen.getByLabelText("modelTest.modelLabel")).toHaveValue(
      "deepseek-reasoner",
    );

    fireEvent.click(screen.getByRole("button", { name: "modelTest.runTest" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("test_provider_model_connectivity", {
        appType: "pi",
        providerId: "cpa-gateway",
        model: "deepseek-reasoner",
        preset: "standard",
        prompt: "Reply with OK.",
      }),
    );
    expect(
      await screen.findByText(
        "openai_chat · https://haloplove.eu.cc/v1/chat/completions",
      ),
    ).toBeVisible();
  });
});

describe("extractProviderModelTestContext", () => {
  it("extracts protocol, default model, and available models across all agent schemas", () => {
    const dshCtx = extractProviderModelTestContext("dsh", {
      id: "cpa-gateway",
      name: "CPA Gateway",
      settingsConfig: {
        api: "openai-completions",
        options: { baseURL: "https://cpa.example/v1", apiKey: "sk-1" },
        models: {
          "deepseek-chat": { name: "DeepSeek Chat" },
          "deepseek-reasoner": { name: "DeepSeek Reasoner" },
        },
      },
    });
    expect(dshCtx).toEqual({
      protocol: "openai_chat",
      defaultModel: "deepseek-chat",
      defaultPreset: "standard",
      availableModels: ["deepseek-chat", "deepseek-reasoner"],
    });

    const hermesCtx = extractProviderModelTestContext("hermes", {
      id: "cpa-gateway",
      name: "CPA Gateway",
      settingsConfig: {
        api_mode: "chat_completions",
        base_url: "https://cpa.example/v1",
        api_key: "sk-1",
        models: [{ id: "deepseek-flash" }],
      },
    });
    expect(hermesCtx.defaultModel).toBe("deepseek-flash");
    expect(hermesCtx.availableModels).toEqual(["deepseek-flash"]);

    const kimiCtx = extractProviderModelTestContext("kimi", {
      id: "k1",
      name: "Kimi",
      settingsConfig: {
        provider: { type: "anthropic", base_url: "https://kimi.example", api_key: "sk-k" },
        models: { "k1/m1": { model: "kimi-k2", max_context_size: 262144 } },
      },
    });
    expect(kimiCtx.protocol).toBe("anthropic");
    expect(kimiCtx.defaultModel).toBe("kimi-k2");

    const copilotCtx = extractProviderModelTestContext("copilot", {
      id: "cp1",
      name: "Copilot BYOK",
      settingsConfig: {
        provider: { type: "openai", wireApi: "responses", baseUrl: "https://byok.example/v1", apiKey: "sk-cp" },
        models: [{ id: "gpt-5.4" }],
      },
    });
    expect(copilotCtx.protocol).toBe("openai_responses");
    expect(copilotCtx.defaultModel).toBe("gpt-5.4");

    const grokCtx = extractProviderModelTestContext("grokbuild", {
      id: "gr1",
      name: "Grok",
      settingsConfig: {
        config: 'model = "grok-4.7"\napi_backend = "responses"\n',
      },
    });
    expect(grokCtx.protocol).toBe("openai_responses");
    expect(grokCtx.defaultModel).toBe("grok-4.7");
    expect(grokCtx.defaultPreset).toBe("codex_cli");
  });
});
