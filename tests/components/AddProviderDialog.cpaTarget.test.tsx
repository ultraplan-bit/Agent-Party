import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import type {
  CpaApiKeysSnapshot,
  ResidentCpaStatus,
  SaveCpaApiKeyGroupInput,
} from "@/lib/api/cpa";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  success: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: mocks.success,
    info: mocks.info,
    warning: mocks.warning,
    error: mocks.error,
  },
}));

vi.mock("@/components/providers/forms/hooks", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/components/providers/forms/hooks")>();
  const signedOut = {
    isAuthenticated: false,
    isStatusSuccess: true,
    isStatusError: false,
    accounts: [],
  };
  return {
    ...actual,
    useCopilotAuth: () => signedOut,
    useCodexOauth: () => signedOut,
    useXaiOauth: () => signedOut,
  };
});

describe("AddProviderDialog - Direct / CPA Gateway target switching", () => {
  const cpaStatus: ResidentCpaStatus = {
    state: "running",
    running: true,
    mode: "local",
    remoteUrl: null,
    capabilities: {
      restart: true,
      repair: true,
      localPluginInstall: true,
      listenConfig: true,
      externalKeys: true,
      localLogFile: true,
    },
    version: "8.1.29",
    host: "127.0.0.1",
    port: 8317,
    configuredHost: "127.0.0.1",
    configuredPort: 8317,
    pid: 1234,
    pluginSupport: true,
    pluginsEnabled: true,
    startedAt: null,
    restartCount: 0,
    lastError: null,
    dataDir: "",
  };

  let snapshot: CpaApiKeysSnapshot;

  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.success.mockReset();
    mocks.info.mockReset();
    mocks.warning.mockReset();
    mocks.error.mockReset();

    snapshot = { etag: '"v1"', groups: [] };

    mocks.invoke.mockImplementation(
      async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case "get_cpa_resident_status":
            return cpaStatus;
          case "get_cpa_api_key_groups":
            return snapshot;
          case "save_cpa_api_key_group": {
            const input = args?.input as SaveCpaApiKeyGroupInput;
            snapshot = {
              etag: '"v2"',
              groups: [
                {
                  bucket: input.group.bucket,
                  index: 0,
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
                },
              ],
            };
            return snapshot;
          }
          case "get_providers":
            return {};
          case "get_current_provider":
            return "";
          case "get_app_mode":
            return {
              mode: "direct",
              attached: false,
              routeProviderId: null,
              directProviderId: null,
            };
          case "get_provider_editor_view":
            return { settings: { env: {} } };
          default:
            return null;
        }
      },
    );
  });

  it("defaults to CPA Gateway when opened from route mode and creates a CPA channel directly", async () => {
    const onOpenChange = vi.fn();
    renderWithQueryClient(
      <AddProviderDialog
        open
        onOpenChange={onOpenChange}
        appId="claude"
        modeView="route"
        onSubmit={vi.fn()}
      />,
    );

    const cpaToggle = await screen.findByRole("button", {
      name: "添加到 CPA 网关（路由共用）",
    });
    expect(cpaToggle).toHaveAttribute("aria-pressed", "true");

    // Pick custom connection in UnifiedPresetCatalog
    fireEvent.click(screen.getByText("自定义连接"));

    const nameInput = await screen.findByLabelText("分组名称");
    fireEvent.change(nameInput, { target: { value: "gateway-relay" } });
    fireEvent.change(screen.getByLabelText("API Key #1"), {
      target: { value: "sk-ant-cpa-001" },
    });

    fireEvent.click(screen.getByRole("button", { name: "创建 CPA 渠道" }));

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_cpa_api_key_group",
        expect.objectContaining({
          input: expect.objectContaining({
            target: null,
            group: expect.objectContaining({
              bucket: "claude",
              name: "gateway-relay",
              keys: [expect.objectContaining({ apiKey: "sk-ant-cpa-001" })],
            }),
          }),
        }),
      ),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("auto-switches from Claude direct mode to CPA Gateway when smart paste detects an OpenAI protocol snippet", async () => {
    renderWithQueryClient(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="claude"
        modeView="direct"
        onSubmit={vi.fn()}
      />,
    );

    const directToggle = await screen.findByRole("button", {
      name: /添加到 Claude.*直连/,
    });
    expect(directToggle).toHaveAttribute("aria-pressed", "true");

    const quickPaste = await screen.findByPlaceholderText(
      "providerForm.smartPasteQuickBarPlaceholder",
    );
    fireEvent.paste(quickPaste, {
      clipboardData: {
        getData: () =>
          [
            "OPENAI_API_BASE=https://openai.relay.example/v1/chat/completions",
            "OPENAI_API_KEY=sk-openai-relay-1234567890123456",
            "MODEL=gpt-5.4",
          ].join("\n"),
      },
    });

    // Automatically redirected to CPA target and prefilled the CPA channel form
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "添加到 CPA 网关（路由共用）" }),
      ).toHaveAttribute("aria-pressed", "true");
    });
    expect(
      await screen.findByDisplayValue("https://openai.relay.example/v1"),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("API Key #1")).toHaveValue(
      "sk-openai-relay-1234567890123456",
    );
    expect(mocks.info).toHaveBeenCalled();
  });
});
