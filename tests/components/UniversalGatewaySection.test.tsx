import { QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { UniversalGatewaySection } from "@/components/settings/UniversalGatewaySection";
import type { UniversalGatewayConfig } from "@/lib/api/cpa";

const mocks = vi.hoisted(() => ({
  getUniversalGatewayConfig: vi.fn(),
  saveUniversalGatewayConfig: vi.fn(),
  createUniversalGatewayKey: vi.fn(),
  deleteUniversalGatewayKey: vi.fn(),
  toggleUniversalGatewayKey: vi.fn(),
  status: vi.fn().mockResolvedValue({
    installed: true,
    bundled: true,
    version: "8.1.29",
    path: "/bin/cpa",
    platformSupported: true,
  }),
  reinstall: vi.fn(),
}));

vi.mock("@/lib/api/cpa", () => ({
  cpaApi: mocks,
  cpaCoreQueryKey: ["cpa-core-status"],
  cpaResidentQueryKey: ["cpa-resident-status"],
  cpaDiagnosticsQueryKey: ["cpa-diagnostics"],
  universalGatewayQueryKey: ["universal-gateway-config"],
}));

vi.mock("@/lib/query", () => ({
  providersQueryOptions: (app: string) => ({
    queryKey: ["providers", app],
    queryFn: async () =>
      app === "claude"
        ? {
            providers: {
              p1: {
                id: "p1",
                name: "Anthropic Official",
                category: "official",
                settingsConfig: {},
              },
            },
          }
        : { providers: {} },
  }),
}));

const initialConfig: UniversalGatewayConfig = {
  enabled: false,
  strategy: "fill-first",
  maxRetries: 2,
  maxRetryInterval: 0,
  publishedProviders: [],
  apiKeys: [],
};
const clientKey = {
  id: "k1",
  name: "Cursor",
  key: "ap-gw-0123456789abcdef0123456789abcdef",
  enabled: true,
  createdAt: "2026-12-03T00:00:00Z",
};
let storedConfig: UniversalGatewayConfig;

function show() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <UniversalGatewaySection proxyOrigin="http://127.0.0.1:15721" />
    </QueryClientProvider>,
  );
}

describe("UniversalGatewaySection", () => {
  beforeEach(() => {
    storedConfig = { ...initialConfig, publishedProviders: [], apiKeys: [] };
    mocks.getUniversalGatewayConfig
      .mockReset()
      .mockImplementation(async () => storedConfig);
    mocks.saveUniversalGatewayConfig
      .mockReset()
      .mockImplementation(async (cfg: UniversalGatewayConfig) => {
        storedConfig = cfg;
        return cfg;
      });
    mocks.createUniversalGatewayKey.mockReset().mockImplementation(async () => {
      storedConfig = { ...storedConfig, apiKeys: [clientKey] };
      return clientKey;
    });
    mocks.deleteUniversalGatewayKey.mockReset().mockImplementation(async () => {
      storedConfig = { ...storedConfig, apiKeys: [] };
      return storedConfig;
    });
    mocks.toggleUniversalGatewayKey
      .mockReset()
      .mockImplementation(async (_id: string, enabled: boolean) => {
        storedConfig = {
          ...storedConfig,
          apiKeys: [{ ...clientKey, enabled }],
        };
        return storedConfig;
      });
  });

  it("displays endpoints, lets users publish providers, and creates client API keys", async () => {
    show();
    expect(
      (await screen.findAllByText("http://127.0.0.1:15721/gateway/v1")).length,
    ).toBeGreaterThanOrEqual(1);
    expect(
      screen.getByText("http://127.0.0.1:15721/gateway"),
    ).toBeInTheDocument();

    const checkbox = await screen.findByRole("checkbox", {
      name: /Anthropic Official/,
    });
    fireEvent.click(checkbox);
    const saveBtn = screen.getByRole("button", { name: "common.save" });
    fireEvent.click(saveBtn);
    await waitFor(() =>
      expect(mocks.saveUniversalGatewayConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          publishedProviders: [
            { appType: "claude", providerId: "p1", aliasPrefix: null },
          ],
        }),
      ),
    );

    const keyInput = screen.getByPlaceholderText(
      "universalGateway.keyNamePlaceholder",
    );
    fireEvent.change(keyInput, { target: { value: "Cursor" } });
    fireEvent.click(
      screen.getByRole("button", { name: "universalGateway.createKey" }),
    );
    await waitFor(() =>
      expect(mocks.createUniversalGatewayKey).toHaveBeenCalledWith("Cursor"),
    );
  });

  it.each(["create", "toggle", "delete"] as const)(
    "preserves unsaved provider settings and saves current keys after %s",
    async (operation) => {
      if (operation !== "create") storedConfig.apiKeys = [clientKey];
      show();
      const checkbox = await screen.findByRole("checkbox", {
        name: /Anthropic Official/,
      });
      fireEvent.click(checkbox);
      fireEvent.change(
        screen.getByPlaceholderText("universalGateway.prefixPlaceholder"),
        { target: { value: "anth" } },
      );
      fireEvent.click(
        screen.getByRole("button", { name: "cpaPolicy.strategyRoundRobin" }),
      );

      if (operation === "create") {
        fireEvent.change(
          screen.getByPlaceholderText("universalGateway.keyNamePlaceholder"),
          { target: { value: "Cursor" } },
        );
        fireEvent.click(
          screen.getByRole("button", { name: "universalGateway.createKey" }),
        );
        expect(
          await screen.findByRole("switch", { name: "Cursor" }),
        ).toBeInTheDocument();
      } else if (operation === "toggle") {
        fireEvent.click(screen.getByRole("switch", { name: "Cursor" }));
        await waitFor(() =>
          expect(
            screen.getByRole("switch", { name: "Cursor" }),
          ).not.toBeChecked(),
        );
      } else {
        fireEvent.click(
          screen.getByRole("button", { name: "common.delete Cursor" }),
        );
        await waitFor(() =>
          expect(screen.queryByRole("switch", { name: "Cursor" })).toBeNull(),
        );
      }

      const saveButton = screen.getByRole("button", { name: "common.save" });
      await waitFor(() => expect(saveButton).toBeEnabled());
      expect(checkbox).toBeChecked();
      expect(
        screen.getByPlaceholderText("universalGateway.prefixPlaceholder"),
      ).toHaveValue("anth");
      expect(
        screen.getByRole("button", { name: "cpaPolicy.strategyRoundRobin" }),
      ).toHaveAttribute("aria-pressed", "true");
      const currentKeys = storedConfig.apiKeys;
      fireEvent.click(saveButton);
      await waitFor(() =>
        expect(mocks.saveUniversalGatewayConfig).toHaveBeenCalledWith({
          ...initialConfig,
          strategy: "round-robin",
          publishedProviders: [
            { appType: "claude", providerId: "p1", aliasPrefix: "anth" },
          ],
          apiKeys: currentKeys,
        }),
      );
      await waitFor(() => expect(saveButton).toBeDisabled());
    },
  );

  it("waits for the created key to refresh before allowing a settings save", async () => {
    show();
    fireEvent.click(
      await screen.findByRole("checkbox", { name: /Anthropic Official/ }),
    );
    let finishRefresh!: (config: UniversalGatewayConfig) => void;
    mocks.getUniversalGatewayConfig.mockImplementationOnce(
      () => new Promise((resolve) => (finishRefresh = resolve)),
    );
    fireEvent.change(
      screen.getByPlaceholderText("universalGateway.keyNamePlaceholder"),
      { target: { value: "Cursor" } },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "universalGateway.createKey" }),
    );
    await waitFor(() =>
      expect(mocks.getUniversalGatewayConfig).toHaveBeenCalledTimes(2),
    );
    const saveButton = screen.getByRole("button", { name: "common.save" });
    expect(saveButton).toBeDisabled();
    await act(async () => finishRefresh(storedConfig));
    await waitFor(() => expect(saveButton).toBeEnabled());
    fireEvent.click(saveButton);
    await waitFor(() =>
      expect(mocks.saveUniversalGatewayConfig).toHaveBeenCalledWith(
        expect.objectContaining({ apiKeys: [clientKey] }),
      ),
    );
  });

  it("keeps a newly created key when the config refresh fails before saving edits", async () => {
    show();
    const checkbox = await screen.findByRole("checkbox", {
      name: /Anthropic Official/,
    });
    fireEvent.click(checkbox);
    mocks.getUniversalGatewayConfig.mockRejectedValueOnce(
      new Error("Configuration read failed"),
    );
    fireEvent.change(
      screen.getByPlaceholderText("universalGateway.keyNamePlaceholder"),
      { target: { value: "Cursor" } },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "universalGateway.createKey" }),
    );
    await waitFor(() =>
      expect(mocks.getUniversalGatewayConfig).toHaveBeenCalledTimes(2),
    );
    const saveButton = screen.getByRole("button", { name: "common.save" });
    await waitFor(() => expect(saveButton).toBeEnabled());
    expect(screen.getByRole("switch", { name: "Cursor" })).toBeChecked();
    expect(checkbox).toBeChecked();
    fireEvent.click(saveButton);
    await waitFor(() =>
      expect(mocks.saveUniversalGatewayConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          apiKeys: [clientKey],
          publishedProviders: [
            { appType: "claude", providerId: "p1", aliasPrefix: null },
          ],
        }),
      ),
    );
  });
});
