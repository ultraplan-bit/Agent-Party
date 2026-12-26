import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UnifiedProviderLibraryPage } from "@/components/providers/library/UnifiedProviderLibraryPage";
import type { ProviderReference, UnifiedProvider } from "@/types";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: mocks.success,
    error: mocks.error,
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

describe("UnifiedProviderLibraryPage", () => {
  let providers: Record<string, UnifiedProvider>;
  let referencesById: Record<string, ProviderReference[]>;

  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.success.mockReset();
    mocks.error.mockReset();
    providers = {
      "claude-official": {
        id: "claude-official",
        name: "Claude Official",
        protocol: "official",
        category: "official",
        connection: {
          baseUrl: "",
          isFullUrl: false,
          auth: { type: "native_login" },
          officialApp: "claude",
        },
        endpoints: {},
      },
      "codex-official": {
        id: "codex-official",
        name: "OpenAI Official",
        protocol: "official",
        category: "official",
        connection: {
          baseUrl: "",
          isFullUrl: false,
          auth: { type: "native_login" },
          officialApp: "codex",
        },
        endpoints: {},
      },
      "anthropic-1": {
        id: "anthropic-1",
        name: "Anthropic Relay",
        protocol: "anthropic",
        category: "third_party",
        connection: {
          baseUrl: "https://relay.anthropic.example",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-ant-test",
            authScheme: "bearer",
          },
          defaultModel: "claude-sonnet-4-6",
        },
        endpoints: {
          "https://relay.anthropic.example": {
            url: "https://relay.anthropic.example",
            addedAt: 1,
          },
        },
        notes: "Primary team relay",
      },
      "openai-1": {
        id: "openai-1",
        name: "OpenAI Responses Hub",
        protocol: "openai_responses",
        category: "third_party",
        connection: {
          baseUrl: "https://hub.openai.example/v1",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-openai-test",
            authScheme: "api_key",
          },
        },
        endpoints: {},
      },
    };
    referencesById = {
      "anthropic-1": [
        {
          kind: "project_profile",
          scope: "claude:project",
          label: "Demo Project",
        },
      ],
      "openai-1": [],
    };
    mocks.invoke.mockImplementation(
      async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case "get_unified_providers":
            return structuredClone(providers);
          case "get_provider_references":
            return referencesById[String(args?.id)] ?? [];
          case "save_unified_provider": {
            const next = args?.provider as UnifiedProvider;
            providers[next.id] = structuredClone(next);
            return structuredClone(next);
          }
          case "import_provider_api_interface":
            return undefined;
          case "delete_unified_provider": {
            delete providers[String(args?.id)];
            return true;
          }
          case "detach_provider_runtime_reference": {
            const id = String(args?.providerId);
            const appType = String(args?.appType);
            referencesById[id] = (referencesById[id] ?? []).filter(
              (r) =>
                !(
                  r.scope === appType &&
                  (r.kind === "current_direct" || r.kind === "proxy_route")
                ),
            );
            return true;
          }
          case "get_cpa_resident_status":
            return { running: false, mode: "local" };
          case "get_cpa_resident_server_config":
            return {
              mode: "local",
              listenAddress: "127.0.0.1",
              listenPort: 8317,
            };
          default:
            throw new Error(`Unexpected command: ${command}`);
        }
      },
    );
  });

  it("hides built-in native official seeds, supports master-detail filtering, and protects referenced items inline without dialogs", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    const listPane = await screen.findByLabelText("供应商列表");
    expect(within(listPane).getByText("Anthropic Relay")).toBeVisible();
    expect(within(listPane).getByText("OpenAI Responses Hub")).toBeVisible();

    // Built-in native_login official seeds are excluded from the library view
    expect(screen.queryByText("Claude Official")).toBeNull();
    expect(screen.queryByText("OpenAI Official")).toBeNull();

    // Master-detail right pane shows selected provider details & live references with zero modal dialogs
    const detailPane = screen.getByLabelText("供应商详情与编辑");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(
      within(detailPane).getAllByText("Claude 直连 / 项目直连").length,
    ).toBeGreaterThan(0);
    await waitFor(() =>
      expect(detailPane).toHaveTextContent(
        "项目方案「Demo Project」(claude:project)",
      ),
    );

    // Referenced provider cannot be deleted (inline confirmation)
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "common.delete" }),
    );
    const alert = await within(detailPane).findByRole("alert");
    expect(alert).toHaveTextContent("项目方案「Demo Project」(claude:project)");
    expect(
      within(alert).getByRole("button", { name: "common.delete" }),
    ).toBeDisabled();
    fireEvent.click(
      within(alert).getByRole("button", { name: "common.cancel" }),
    );

    // Filter by protocol & search
    fireEvent.click(
      within(listPane).getByRole("combobox", { name: "按协议筛选" }),
    );
    fireEvent.click(
      await screen.findByRole("option", { name: "OpenAI Responses" }),
    );
    expect(within(listPane).queryByText("Anthropic Relay")).toBeNull();
    expect(within(listPane).getByText("OpenAI Responses Hub")).toBeVisible();

    fireEvent.click(
      within(listPane).getByRole("combobox", { name: "按协议筛选" }),
    );
    fireEvent.click(await screen.findByRole("option", { name: "全部" }));
    fireEvent.change(screen.getByLabelText("provider.searchAriaLabel"), {
      target: { value: "team relay" },
    });
    expect(within(listPane).getByText("Anthropic Relay")).toBeVisible();
    expect(within(listPane).queryByText("OpenAI Responses Hub")).toBeNull();

    // Select unreferenced provider and delete inline
    fireEvent.change(screen.getByLabelText("provider.searchAriaLabel"), {
      target: { value: "OpenAI" },
    });
    fireEvent.click(within(listPane).getByText("OpenAI Responses Hub"));
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "common.delete" }),
    );
    const deleteAlert = await within(detailPane).findByRole("alert");
    const confirmDelete = within(deleteAlert).getByRole("button", {
      name: "common.delete",
    });
    await waitFor(() => expect(confirmDelete).toBeEnabled());
    fireEvent.click(confirmDelete);
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("delete_unified_provider", {
        id: "openai-1",
      }),
    );
  });

  it("creates a custom unified provider in-page via preset catalog without popups", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByLabelText("供应商列表");

    fireEvent.click(screen.getByRole("button", { name: "新建供应商" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.click(screen.getByText("自定义连接"));
    fireEvent.change(screen.getByLabelText("providerForm.supplierName"), {
      target: { value: "Gemini Gateway" },
    });
    fireEvent.click(screen.getByRole("combobox", { name: "上游协议" }));
    fireEvent.click(
      await screen.findByRole("option", { name: "Google Gemini" }),
    );
    fireEvent.change(screen.getByLabelText("providerForm.apiEndpoint"), {
      target: { value: "https://gemini.gateway.example" },
    });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "gem-secret" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_unified_provider",
        expect.objectContaining({
          provider: expect.objectContaining({
            name: "Gemini Gateway",
            protocol: "gemini",
            connection: expect.objectContaining({
              baseUrl: "https://gemini.gateway.example",
              auth: expect.objectContaining({
                type: "static_key",
                secret: "gem-secret",
              }),
            }),
          }),
        }),
      ),
    );
    const listPane = await screen.findByLabelText("供应商列表");
    expect(within(listPane).getByText("Gemini Gateway")).toBeVisible();
  });

  it("saves additional API interfaces with their own protocol, endpoint, auth, and model", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByLabelText("供应商列表");

    fireEvent.click(screen.getByRole("button", { name: "新建供应商" }));
    fireEvent.click(screen.getByText("自定义连接"));
    fireEvent.change(screen.getByLabelText("providerForm.supplierName"), {
      target: { value: "Multi API Relay" },
    });
    fireEvent.change(screen.getByLabelText("providerForm.apiEndpoint"), {
      target: { value: "https://api.primary.example/v1" },
    });
    fireEvent.change(screen.getByLabelText("Auth Token"), {
      target: { value: "primary-key" },
    });

    fireEvent.click(screen.getByRole("button", { name: "添加接口" }));
    fireEvent.change(screen.getByLabelText("接口 1 端点"), {
      target: { value: "https://api.secondary.example/v1" },
    });
    fireEvent.change(screen.getByLabelText("接口 1 默认模型（可选）"), {
      target: { value: "secondary-model" },
    });
    fireEvent.change(screen.getByLabelText("接口 1 API Key / Token"), {
      target: { value: "secondary-key" },
    });
    fireEvent.click(screen.getByRole("button", { name: "添加接口" }));
    fireEvent.click(screen.getByRole("button", { name: "移除接口 2" }));
    expect(screen.queryByLabelText("接口 2 端点")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_unified_provider",
        expect.objectContaining({
          provider: expect.objectContaining({
            name: "Multi API Relay",
            protocol: "anthropic",
            additionalInterfaces: [
              expect.objectContaining({
                id: expect.any(String),
                protocol: "openai_chat",
                connection: expect.objectContaining({
                  baseUrl: "https://api.secondary.example/v1",
                  defaultModel: "secondary-model",
                  auth: {
                    type: "static_key",
                    secret: "secondary-key",
                    authScheme: "bearer",
                  },
                }),
              }),
            ],
          }),
        }),
      ),
    );
  });

  it("imports a selected API interface to one Agent in CPA route mode", async () => {
    const user = userEvent.setup();
    providers["anthropic-1"].additionalInterfaces = [
      {
        id: "chat-api",
        protocol: "openai_chat",
        connection: {
          baseUrl: "https://relay.anthropic.example/chat/v1",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-chat-test",
            authScheme: "bearer",
          },
        },
      },
    ];
    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByLabelText("供应商列表");

    await user.click(
      screen.getByRole("button", { name: "providerLibrary.applyToAgent" }),
    );
    const codexItem = await screen.findByRole("menuitem", { name: /Codex/ });
    await user.hover(codexItem);

    expect(
      await screen.findByRole("menuitem", {
        name: /接口 1.*OpenAI Chat.*直连/,
      }),
    ).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(
      await screen.findByRole("menuitem", {
        name: /接口 1.*OpenAI Chat.*CPA 路由/,
      }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "import_provider_api_interface",
        {
          providerId: "anthropic-1",
          appType: "codex",
          mode: "cpa_route",
          interfaceId: "chat-api",
        },
      ),
    );
  });

  it("creates a provider from a vendor preset with multi-protocol switching and smart paste", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByLabelText("供应商列表");

    // Open catalog and use inline Smart Paste directly (no redundant header CTA or duplicate button)
    fireEvent.click(screen.getByRole("button", { name: "新建供应商" }));
    expect(screen.queryByRole("button", { name: "新建供应商" })).toBeNull();
    expect(screen.queryByRole("button", { name: "智能粘贴" })).toBeNull();
    const pasteBox = screen.getByLabelText("粘贴配置片段");
    fireEvent.change(pasteBox, {
      target: {
        value: `curl https://api.deepseek.com/anthropic/v1/messages -H "x-api-key: sk-deepseek-test-99999999" -d '{"model":"deepseek-flash[1m]"}'`,
      },
    });
    fireEvent.click(screen.getByRole("button", { name: "解析并填充" }));

    // Auto-matched DeepSeek preset with prefilled URL, key, protocol, and protocol switcher
    expect(screen.getByDisplayValue("DeepSeek")).toBeVisible();
    expect(
      screen.getByDisplayValue("https://api.deepseek.com/anthropic"),
    ).toBeVisible();
    expect(screen.getByText(/已智能识别：.*DeepSeek/)).toBeVisible();

    // Multi-protocol switching works inline on the matched preset
    fireEvent.click(screen.getByRole("button", { name: "OpenAI Responses" }));
    expect(screen.getByDisplayValue("https://api.deepseek.com")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Anthropic" }));
    expect(
      screen.getByDisplayValue("https://api.deepseek.com/anthropic"),
    ).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_unified_provider",
        expect.objectContaining({
          provider: expect.objectContaining({
            name: "DeepSeek",
            protocol: "anthropic",
            icon: "deepseek",
            connection: expect.objectContaining({
              baseUrl: "https://api.deepseek.com/anthropic",
              defaultModel: "deepseek-flash[1m]",
              auth: expect.objectContaining({
                type: "static_key",
                secret: "sk-deepseek-test-99999999",
              }),
            }),
          }),
        }),
      ),
    );
  });

  it("shows quick-start empty state when only built-in official seeds exist", async () => {
    providers = {
      "claude-official": providers["claude-official"],
      "codex-official": providers["codex-official"],
    };

    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    expect(await screen.findByText("还没有添加 API 供应商")).toBeVisible();
    expect(screen.queryByText("Claude Official")).toBeNull();
    expect(screen.getByRole("button", { name: /DeepSeek/ })).toBeVisible();
    expect(screen.getByRole("button", { name: /Ollama/ })).toBeVisible();
  });

  it("formats runtime references clearly and allows detaching them inline before deletion", async () => {
    referencesById["anthropic-1"] = [
      {
        kind: "current_direct",
        scope: "claude",
        label: "claude",
      },
    ];

    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByLabelText("供应商列表");

    const detailPane = screen.getByLabelText("供应商详情与编辑");
    await waitFor(() =>
      expect(detailPane).toHaveTextContent("Claude Code · 当前直连"),
    );

    fireEvent.click(
      within(detailPane).getByRole("button", { name: "common.delete" }),
    );
    const alert = await within(detailPane).findByRole("alert");
    expect(alert).toHaveTextContent("Claude Code · 当前直连");
    expect(
      within(alert).getByRole("button", { name: "common.delete" }),
    ).toBeDisabled();

    fireEvent.click(
      within(alert).getByRole("button", { name: "解除运行态引用" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "detach_provider_runtime_reference",
        {
          providerId: "anthropic-1",
          appType: "claude",
        },
      ),
    );

    await waitFor(() =>
      expect(
        within(alert).getByRole("button", { name: "common.delete" }),
      ).toBeEnabled(),
    );
  });

  it("allows deleting providers whose only references are CPA groups cleaned by the backend", async () => {
    referencesById["anthropic-1"] = [
      {
        kind: "cpa_route_group",
        scope: "opencode",
        label: "opencode (chat)",
      },
    ];

    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    const detailPane = await screen.findByLabelText("供应商详情与编辑");
    await waitFor(() =>
      expect(detailPane).toHaveTextContent("CPA 路由分组（删除时自动清理）"),
    );

    fireEvent.click(
      within(detailPane).getByRole("button", { name: "common.delete" }),
    );
    const alert = await within(detailPane).findByRole("alert");
    expect(
      within(alert).getByRole("button", { name: "common.delete" }),
    ).toBeEnabled();
  });

  it("renders only one New CPA Channel button on the CPA Channels tab", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage embedded />);
    await screen.findByLabelText("供应商列表");

    fireEvent.click(screen.getByRole("tab", { name: "CPA 渠道" }));
    const buttons = await screen.findAllByRole("button", {
      name: "新建 CPA 渠道",
    });
    expect(buttons).toHaveLength(1);
  });
});
