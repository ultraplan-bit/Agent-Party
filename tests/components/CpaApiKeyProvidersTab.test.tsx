import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UnifiedProviderLibraryPage } from "@/components/providers/library/UnifiedProviderLibraryPage";
import type {
  CpaApiKeysSnapshot,
  CpaServerConfig,
  ResidentCpaStatus,
  SaveCpaApiKeyGroupInput,
} from "@/lib/api/cpa";
import type { UnifiedProvider } from "@/types";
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

describe("UnifiedProviderLibraryPage - CPA Channels Tab", () => {
  let providers: Record<string, UnifiedProvider>;
  let cpaStatus: ResidentCpaStatus;
  let serverConfig: CpaServerConfig;
  let snapshot: CpaApiKeysSnapshot;

  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.success.mockReset();
    mocks.error.mockReset();

    providers = {
      "local-claude": {
        id: "local-claude",
        name: "Local Claude Relay",
        protocol: "anthropic",
        category: "third_party",
        connection: {
          baseUrl: "https://local.relay.example",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-local-1",
            authScheme: "bearer",
          },
          cpaPool: { enabled: true },
        },
        endpoints: {},
      },
    };

    cpaStatus = {
      state: "running",
      running: true,
      mode: "remote",
      remoteUrl: "https://cpa.remote.example",
      capabilities: {
        restart: false,
        repair: false,
        localPluginInstall: false,
        listenConfig: false,
        externalKeys: false,
        localLogFile: false,
      },
      version: "8.1.29",
      host: null,
      port: null,
      configuredHost: "127.0.0.1",
      configuredPort: 8317,
      pid: null,
      pluginSupport: true,
      pluginsEnabled: true,
      startedAt: null,
      restartCount: 0,
      lastError: null,
      dataDir: "",
    };

    serverConfig = {
      mode: "remote",
      listenAddress: "127.0.0.1",
      listenPort: 8317,
      remoteManagementUrl: "https://cpa.remote.example",
      syncProviderPool: false,
      drainUsageQueue: false,
    };

    snapshot = {
      etag: '"v1"',
      groups: [
        {
          bucket: "claude",
          index: 0,
          managedByAp: true,
          apProviderId: "local-claude",
          disabled: false,
          name: "ap:local-claude",
          baseUrl: "https://local.relay.example",
          prefix: "local",
          priority: 1,
          requestRetry: null,
          disableCooling: null,
          proxyUrl: null,
          headers: {},
          models: [{ name: "claude-sonnet-4-6", alias: null }],
          excludedModels: [],
          keys: [{ apiKey: "sk-local-1", weight: 1 }],
        },
        {
          bucket: "openai-compatibility",
          index: 0,
          managedByAp: false,
          apProviderId: null,
          disabled: false,
          name: "remote-deepseek",
          baseUrl: "https://api.deepseek.example/v1",
          prefix: "ds",
          priority: 5,
          requestRetry: 2,
          disableCooling: false,
          proxyUrl: null,
          headers: { "X-Team": "alpha" },
          models: [{ name: "deepseek-chat", alias: "deepseek-chat" }],
          excludedModels: [],
          keys: [
            {
              apiKey: "sk-ds-primary-1234",
              weight: 3,
              proxyUrl: "socks5://127.0.0.1:1080",
            },
            {
              apiKey: "sk-ds-backup-5678",
              weight: 1,
              proxyUrl: null,
            },
          ],
          extra: { "custom-upstream-flag": true },
        },
      ],
    };

    mocks.invoke.mockImplementation(
      async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case "get_unified_providers":
            return structuredClone(providers);
          case "get_provider_references":
            return [];
          case "get_cpa_resident_status":
            return structuredClone(cpaStatus);
          case "get_cpa_resident_server_config":
            return structuredClone(serverConfig);
          case "list_cpa_api_key_groups":
            return structuredClone(snapshot);
          case "save_cpa_api_key_group": {
            const input = args?.input as SaveCpaApiKeyGroupInput;
            const nextGroup = {
              bucket: input.group.bucket,
              index: input.target ? input.target.index : snapshot.groups.length,
              managedByAp: false,
              apProviderId: null,
              disabled: Boolean(input.group.disabled),
              name: input.group.name ?? null,
              baseUrl: input.group.baseUrl ?? null,
              prefix: input.group.prefix ?? null,
              priority: input.group.priority ?? null,
              requestRetry: input.group.requestRetry ?? null,
              disableCooling: input.group.disableCooling ?? null,
              proxyUrl: input.group.proxyUrl ?? null,
              headers: input.group.headers ?? {},
              models: input.group.models ?? [],
              excludedModels: input.group.excludedModels ?? [],
              keys: input.group.keys,
              extra: input.group.extra,
            };
            if (input.target) {
              snapshot = {
                ...snapshot,
                groups: snapshot.groups.map((g) =>
                  g.bucket === input.target?.bucket &&
                  g.index === input.target?.index
                    ? nextGroup
                    : g,
                ),
              };
            } else {
              snapshot = {
                ...snapshot,
                groups: [...snapshot.groups, nextGroup],
              };
            }
            return structuredClone(snapshot);
          }
          case "delete_cpa_api_key_group": {
            const target = args?.target as { bucket: string; index: number };
            snapshot = {
              ...snapshot,
              groups: snapshot.groups.filter(
                (g) => !(g.bucket === target.bucket && g.index === target.index),
              ),
            };
            return structuredClone(snapshot);
          }
          case "toggle_cpa_api_key_group": {
            const target = args?.target as { bucket: string; index: number };
            const disabled = Boolean(args?.disabled);
            snapshot = {
              ...snapshot,
              groups: snapshot.groups.map((g) =>
                g.bucket === target.bucket && g.index === target.index
                  ? { ...g, disabled }
                  : g,
              ),
            };
            return structuredClone(snapshot);
          }
          case "cpa_management_request": {
            const path = String(args?.path ?? "");
            if (path === "/v8/management/requests/api-call") {
              const body = (args?.body ?? {}) as Record<string, unknown>;
              const url = String(body.url ?? "");
              if (url.includes("/models")) {
                return {
                  status: 200,
                  headers: {},
                  body: {
                    status_code: 200,
                    body: JSON.stringify({
                      data: [
                        {
                          id: "claude-sonnet-4-6",
                          display_name: "Claude Sonnet 4.6",
                        },
                        {
                          id: "claude-opus-4-6",
                          display_name: "Claude Opus 4.6",
                        },
                      ],
                      has_more: false,
                    }),
                  },
                };
              }
              return {
                status: 200,
                headers: {},
                body: {
                  status_code: 200,
                  body: JSON.stringify({ id: "msg_1" }),
                },
              };
            }
            throw new Error(`Unexpected management path: ${path}`);
          }
          default:
            throw new Error(`Unexpected command: ${command}`);
        }
      },
    );
  });

  it("displays remote CPA target, protects AP-managed groups as read-only, and jumps to local provider", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    // Switch to CPA Channels tab
    fireEvent.click(await screen.findByRole("tab", { name: "CPA 渠道" }));

    // Remote CPA indicator is shown
    expect(await screen.findByText("https://cpa.remote.example")).toBeVisible();

    const listPane = await screen.findByLabelText("CPA 渠道列表");
    expect(within(listPane).getByText("Local Claude Relay")).toBeVisible();
    expect(within(listPane).getByText("remote-deepseek")).toBeVisible();

    // First item is AP-managed and read-only
    const detailPane = screen.getByLabelText("CPA 渠道详情与编辑");
    expect(within(detailPane).getByText("AP 托管（只读）")).toBeVisible();

    // Jump to local provider switches back to library tab and opens the local provider
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "前往本地编辑" }),
    );

    const localDetail = await screen.findByLabelText("供应商详情与编辑");
    expect(within(localDetail).getByText("Local Claude Relay")).toBeVisible();
  });

  it("validates ap: prefix, saves edits, creates & deletes custom CPA groups, and imports to local library", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    fireEvent.click(await screen.findByRole("tab", { name: "CPA 渠道" }));

    const listPane = await screen.findByLabelText("CPA 渠道列表");
    fireEvent.click(within(listPane).getByText("remote-deepseek"));

    const detailPane = screen.getByLabelText("CPA 渠道详情与编辑");
    expect(
      within(detailPane).getByDisplayValue("https://api.deepseek.example/v1"),
    ).toBeVisible();
    expect(within(detailPane).getByLabelText("API Key #1")).toHaveValue(
      "sk-ds-primary-1234",
    );
    expect(within(detailPane).getByLabelText("API Key #2")).toHaveValue(
      "sk-ds-backup-5678",
    );

    // Rejects ap: prefix locally without calling backend
    const nameInput = within(detailPane).getByLabelText("分组名称");
    fireEvent.change(nameInput, { target: { value: "ap:forbidden" } });
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "保存" }),
    );
    expect(
      await within(detailPane).findByText(
        "分组名称不能以 ap: 开头，该前缀保留给 Agent Party 单向同步使用",
      ),
    ).toBeVisible();
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "save_cpa_api_key_group",
      expect.anything(),
    );

    // Save valid rename while preserving extra fields
    fireEvent.change(nameInput, { target: { value: "remote-deepseek-v2" } });
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "保存" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            target: {
              bucket: "openai-compatibility",
              index: 0,
              originalName: "remote-deepseek",
            },
            group: expect.objectContaining({
              bucket: "openai-compatibility",
              name: "remote-deepseek-v2",
              extra: { "custom-upstream-flag": true },
            }),
          }),
        }),
      ),
    );

    // Create a new custom CPA channel
    const createButtons = screen.getAllByRole("button", {
      name: "新建 CPA 渠道",
    });
    fireEvent.click(createButtons[0]);
    const createDetail = screen.getByLabelText("CPA 渠道详情与编辑");
    fireEvent.change(within(createDetail).getByLabelText("分组名称"), {
      target: { value: "team-claude-custom" },
    });
    fireEvent.change(within(createDetail).getByLabelText("API Key #1"), {
      target: { value: "sk-ant-custom-999" },
    });
    fireEvent.click(
      within(createDetail).getByRole("button", { name: "创建 CPA 渠道" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            target: null,
            group: expect.objectContaining({
              bucket: "claude",
              name: "team-claude-custom",
            }),
          }),
        }),
      ),
    );

    // Select remote-deepseek-v2 and import to local library
    fireEvent.click(within(listPane).getByText("remote-deepseek-v2"));
    const detailForImport = screen.getByLabelText("CPA 渠道详情与编辑");
    fireEvent.click(
      within(detailForImport).getByRole("button", { name: "导入到直连库" }),
    );
    expect(
      await screen.findByDisplayValue("https://api.deepseek.example/v1"),
    ).toBeVisible();

    // Go back to CPA tab, toggle disabled state, filter disabled, and delete
    fireEvent.click(screen.getByRole("tab", { name: "CPA 渠道" }));
    const listAfterReturn = await screen.findByLabelText("CPA 渠道列表");
    fireEvent.click(within(listAfterReturn).getByText("remote-deepseek-v2"));
    const toggleSwitch = within(listAfterReturn).getByRole("switch", {
      name: /remote-deepseek-v2/,
    });
    expect(toggleSwitch).toBeChecked();
    fireEvent.click(toggleSwitch);
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("toggle_cpa_api_key_group", {
        target: {
          bucket: "openai-compatibility",
          index: 0,
          originalName: "remote-deepseek-v2",
        },
        disabled: true,
      }),
    );
    await waitFor(() =>
      expect(within(listAfterReturn).getByText("已禁用 (1)")).toBeVisible(),
    );

    const detailAfterReturn = screen.getByLabelText("CPA 渠道详情与编辑");
    fireEvent.click(
      within(detailAfterReturn).getByRole("button", { name: "common.delete" }),
    );
    const confirmStrip = await within(detailAfterReturn).findByRole("alert");
    fireEvent.click(
      within(confirmStrip).getByRole("button", { name: "common.delete" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("delete_cpa_api_key_group", {
        target: {
          bucket: "openai-compatibility",
          index: 0,
          originalName: "remote-deepseek-v2",
        },
      }),
    );
  });

  it("discovers models from /models during new CPA channel creation, tests connectivity, and saves selected models", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    fireEvent.click(await screen.findByRole("tab", { name: "CPA 渠道" }));
    await screen.findByLabelText("CPA 渠道列表");

    // Open Create CPA Channel form
    fireEvent.click(
      screen.getAllByRole("button", { name: "新建 CPA 渠道" })[0],
    );
    const detailPane = screen.getByLabelText("CPA 渠道详情与编辑");

    fireEvent.change(within(detailPane).getByLabelText("分组名称"), {
      target: { value: "relay-discovered" },
    });
    fireEvent.change(within(detailPane).getByLabelText(/Base URL/), {
      target: { value: "https://relay.claude.example" },
    });
    fireEvent.change(within(detailPane).getByLabelText("API Key #1"), {
      target: { value: "sk-relay-999" },
    });

    // Click "从 /models 获取"
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "从 /models 获取" }),
    );
    const discoveryPanel = await within(detailPane).findByTestId(
      "cpa-model-discovery-panel",
    );

    // Discovered models appear and request used CPA /v8/management/requests/api-call
    expect(
      await within(discoveryPanel).findByText("claude-sonnet-4-6"),
    ).toBeVisible();
    expect(within(discoveryPanel).getByText("claude-opus-4-6")).toBeVisible();
    expect(mocks.invoke).toHaveBeenCalledWith(
      "cpa_management_request",
      expect.objectContaining({
        method: "POST",
        path: "/v8/management/requests/api-call",
        body: expect.objectContaining({
          method: "GET",
          url: "https://relay.claude.example/v1/models",
        }),
      }),
    );

    // Select all visible and apply
    fireEvent.click(
      within(discoveryPanel).getByRole("button", { name: "全选当前" }),
    );
    fireEvent.click(
      within(discoveryPanel).getByRole("button", { name: "添加所选 (2)" }),
    );

    await waitFor(() =>
      expect(
        within(detailPane).queryByTestId("cpa-model-discovery-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(within(detailPane).getByLabelText("Upstream model #1")).toHaveValue(
      "claude-sonnet-4-6",
    );
    expect(within(detailPane).getByLabelText("Upstream model #2")).toHaveValue(
      "claude-opus-4-6",
    );

    // Run connectivity test from draft form
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "测试连通性" }),
    );
    expect(
      await within(detailPane).findByText(/连接成功，获取到 2 个模型/),
    ).toBeVisible();

    // Save channel and verify discovered models are included in payload
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "创建 CPA 渠道" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            target: null,
            group: expect.objectContaining({
              bucket: "claude",
              name: "relay-discovered",
              models: [
                expect.objectContaining({ name: "claude-sonnet-4-6" }),
                expect.objectContaining({ name: "claude-opus-4-6" }),
              ],
            }),
          }),
        }),
      ),
    );
  });

  it("detects missing configured models on edit and saves protocol advanced fields", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    fireEvent.click(await screen.findByRole("tab", { name: "CPA 渠道" }));
    const listPane = await screen.findByLabelText("CPA 渠道列表");

    // Edit existing remote-deepseek (has deepseek-chat configured; mock /models returns claude models)
    fireEvent.click(within(listPane).getByText("remote-deepseek"));
    const detailPane = screen.getByLabelText("CPA 渠道详情与编辑");

    // Remove second key so single-key missing-model detection is enabled
    const removeKeyBtns = within(detailPane).getAllByRole("button", {
      name: "移除 Key",
    });
    fireEvent.click(removeKeyBtns[1]);

    // Open model discovery — deepseek-chat is not returned by upstream, so missing-models panel shows it
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "从 /models 获取" }),
    );
    const missingPanel = await within(detailPane).findByTestId(
      "cpa-missing-models-panel",
    );
    expect(within(missingPanel).getByText("deepseek-chat")).toBeVisible();

    // Select all missing and remove
    fireEvent.click(
      within(missingPanel).getByRole("button", { name: "全选未返回" }),
    );
    fireEvent.click(
      within(missingPanel).getByRole("button", { name: "移除所选 (1)" }),
    );
    await waitFor(() =>
      expect(
        within(detailPane).queryByTestId("cpa-missing-models-panel"),
      ).not.toBeInTheDocument(),
    );

    // Configure test-model on openai-compatibility and save
    fireEvent.change(
      within(detailPane).getByLabelText("默认测试模型 (test-model)"),
      { target: { value: "deepseek-reasoner" } },
    );
    fireEvent.click(
      within(detailPane).getByRole("button", { name: "保存" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            group: expect.objectContaining({
              bucket: "openai-compatibility",
              testModel: "deepseek-reasoner",
              models: [],
            }),
          }),
        }),
      ),
    );
  });

  it("supports smart paste with multi-key splitting and protocol bucket detection when creating a CPA channel", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    const cpaTab = await screen.findByRole("tab", { name: "CPA 渠道" });
    fireEvent.click(cpaTab);

    await screen.findByLabelText("CPA 渠道列表");
    const createButtons = screen.getAllByRole("button", {
      name: "新建 CPA 渠道",
    });
    fireEvent.click(createButtons[0]);

    const detailPane = screen.getByLabelText("CPA 渠道详情与编辑");
    const pasteInput = within(detailPane).getByLabelText("智能粘贴");
    fireEvent.paste(pasteInput, {
      clipboardData: {
        getData: () =>
          [
            "OPENAI_API_BASE=https://relay.multi.example/v1/chat/completions",
            "sk-multi-key-1111111111111111",
            "sk-multi-key-2222222222222222",
            "MODEL=deepseek-v4",
          ].join("\n"),
      },
    });

    expect(
      within(detailPane).getByDisplayValue("https://relay.multi.example/v1"),
    ).toBeInTheDocument();
    expect(within(detailPane).getByLabelText("API Key #1")).toHaveValue(
      "sk-multi-key-1111111111111111",
    );
    expect(within(detailPane).getByLabelText("API Key #2")).toHaveValue(
      "sk-multi-key-2222222222222222",
    );

    fireEvent.click(
      within(detailPane).getByRole("button", { name: "创建 CPA 渠道" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            target: null,
            group: expect.objectContaining({
              bucket: "openai-compatibility",
              baseUrl: "https://relay.multi.example/v1",
              keys: [
                expect.objectContaining({
                  apiKey: "sk-multi-key-1111111111111111",
                }),
                expect.objectContaining({
                  apiKey: "sk-multi-key-2222222222222222",
                }),
              ],
              models: [expect.objectContaining({ name: "deepseek-v4" })],
            }),
          }),
        }),
      ),
    );
  });
});
