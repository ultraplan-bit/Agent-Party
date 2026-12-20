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
});
