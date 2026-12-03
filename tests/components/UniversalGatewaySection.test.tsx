import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
}));

vi.mock("@/lib/api/cpa", () => ({
  cpaApi: mocks,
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

function show() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <UniversalGatewaySection proxyOrigin="http://127.0.0.1:15721" />
    </QueryClientProvider>,
  );
}

describe("UniversalGatewaySection", () => {
  beforeEach(() => {
    mocks.getUniversalGatewayConfig
      .mockReset()
      .mockResolvedValue(initialConfig);
    mocks.saveUniversalGatewayConfig
      .mockReset()
      .mockImplementation(async (cfg: UniversalGatewayConfig) => cfg);
    mocks.createUniversalGatewayKey.mockReset().mockResolvedValue({
      id: "k1",
      name: "Cursor",
      key: "ap-gw-0123456789abcdef0123456789abcdef",
      enabled: true,
      createdAt: "2026-12-03T00:00:00Z",
    });
    mocks.deleteUniversalGatewayKey
      .mockReset()
      .mockResolvedValue(initialConfig);
    mocks.toggleUniversalGatewayKey
      .mockReset()
      .mockResolvedValue(initialConfig);
  });

  it("displays endpoints, lets users publish providers, and creates client API keys", async () => {
    show();
    expect(
      await screen.findByText("http://127.0.0.1:15721/gateway/v1"),
    ).toBeInTheDocument();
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
});
