import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
import type { CpaCoreStatus, CpaDiagnosticsSnapshot } from "@/lib/api/cpa";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  install: vi.fn(),
  uninstall: vi.fn(),
  reinstall: vi.fn(),
  diagnostics: vi.fn(),
  runtimeLogs: vi.fn(),
  restartKernel: vi.fn(),
}));
vi.mock("@/lib/api/cpa", () => ({
  cpaApi: mocks,
  cpaCoreQueryKey: ["cpa-core-status"],
  cpaDiagnosticsQueryKey: ["cpa-diagnostics"],
  cpaRoutingPolicyQueryKey: (app: string) => ["cpa-routing-policy", app],
  cpaProviderHealthQueryKey: (ns: string) => ["cpa-provider-health", ns],
  universalGatewayQueryKey: ["universal-gateway-config"],
}));
vi.mock("@/lib/query/proxy", () => ({
  useProxyStatusQuery: () => ({ data: { running: false } }),
}));

const available: CpaCoreStatus = {
  installed: false,
  version: "8.1.3",
  path: null,
  platformSupported: true,
  target: "windows-x86_64",
};

const emptyDiagnostics: CpaDiagnosticsSnapshot = {
  pendingUsageFiles: 0,
  kernels: [],
};

function show() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <CpaCoreSection />
    </QueryClientProvider>,
  );
}

describe("CPA core installation & diagnostics", () => {
  beforeEach(() => {
    mocks.status.mockReset().mockResolvedValue(available);
    mocks.install.mockReset();
    mocks.uninstall.mockReset().mockResolvedValue(available);
    mocks.reinstall.mockReset();
    mocks.diagnostics.mockReset().mockResolvedValue(emptyDiagnostics);
    mocks.runtimeLogs.mockReset().mockResolvedValue("line 1\nline 2");
    mocks.restartKernel.mockReset().mockResolvedValue(undefined);
  });

  it("only downloads on request and shows the installed path after verification", async () => {
    let finish!: (status: CpaCoreStatus) => void;
    mocks.install.mockReturnValue(
      new Promise<CpaCoreStatus>((resolve) => {
        finish = resolve;
      }),
    );
    show();
    const install = await screen.findByRole("button", {
      name: "cpaCore.install",
    });
    expect(mocks.install).not.toHaveBeenCalled();
    fireEvent.click(install);
    expect(
      await screen.findByRole("button", { name: "cpaCore.installing" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "common.refresh" }),
    ).toBeDisabled();
    finish({
      ...available,
      installed: true,
      path: "C:/data/cpa/bin/8.1.3/cli-proxy-api.exe",
    });
    expect(
      await screen.findByText(
        "C:/data/cpa/bin/8.1.3/cli-proxy-api.exe (windows-x86_64)",
      ),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "cpaCore.install" }),
    ).not.toBeInTheDocument();
    expect(mocks.install).toHaveBeenCalledTimes(1);
  });

  it("preserves an installation error and permits an explicit retry", async () => {
    mocks.install.mockRejectedValue("SHA256 mismatch; nothing was installed");
    show();
    fireEvent.click(
      await screen.findByRole("button", { name: "cpaCore.install" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "SHA256 mismatch",
    );
    expect(
      screen.getByRole("button", { name: "cpaCore.install" }),
    ).toBeEnabled();
    expect(mocks.install).toHaveBeenCalledTimes(1);
  });

  it("does not offer installation on an unsupported platform or failed status read", async () => {
    mocks.status.mockResolvedValue({ ...available, platformSupported: false });
    const view = show();
    expect(await screen.findByText("cpaCore.unsupported")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "cpaCore.install" }),
    ).not.toBeInTheDocument();
    mocks.status.mockRejectedValue("CPA installation checksum does not match");
    fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent("checksum"),
    );
    expect(mocks.install).not.toHaveBeenCalled();
    view.unmount();
  });

  it("renders active kernel diagnostics and sanitized runtime logs", async () => {
    mocks.status.mockResolvedValue({
      ...available,
      installed: true,
      path: "C:/data/cpa/bin/8.1.3/cli-proxy-api.exe",
    });
    mocks.diagnostics.mockResolvedValue({
      pendingUsageFiles: 2,
      kernels: [
        {
          namespace: "claude",
          healthy: true,
          lastError: null,
          providerCount: 2,
          modelCount: 5,
          oauthAccountCount: 1,
          routingStrategy: "round-robin",
          maxRetryInterval: 15,
          startedAt: "2026-12-03T00:00:00Z",
        },
      ],
    });
    show();
    expect(await screen.findByText("claude")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "cpaCore.viewLogs" }));
    expect(await screen.findByText(/line 1/)).toBeInTheDocument();
    expect(mocks.runtimeLogs).toHaveBeenCalledWith("claude", 250);
  });
});
