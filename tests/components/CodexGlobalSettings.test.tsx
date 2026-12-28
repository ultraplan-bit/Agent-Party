import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodexGlobalSettingsPanel } from "@/components/settings/CodexGlobalSettings";

const api = vi.hoisted(() => ({
  get: vi.fn(),
  set: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  settingsApi: {
    getCodexGlobalSettings: api.get,
    setCodexGlobalSettings: api.set,
  },
}));

describe("CodexGlobalSettingsPanel", () => {
  beforeEach(() => {
    api.get.mockReset();
    api.set.mockReset();
    api.get.mockResolvedValue({
      approvalPolicy: "on-request",
      sandboxMode: "workspace-write",
      personality: "friendly",
      serviceTier: "fast",
      agentsEnabled: true,
      maxConcurrentThreadsPerSession: 4,
      legacyMaxThreads: 2,
      features: { test_feature: true, local_thread_store_compression: true },
    });
    api.set.mockImplementation(async () => ({
      approvalPolicy: "on-request",
      sandboxMode: "workspace-write",
      personality: "friendly",
      serviceTier: "fast",
      agentsEnabled: true,
      maxConcurrentThreadsPerSession: 4,
      legacyMaxThreads: 2,
      features: { test_feature: false, local_thread_store_compression: true },
    }));
  });

  it("loads user-level runtime fields and patches feature values by path", async () => {
    render(<CodexGlobalSettingsPanel codexConfigDir="/home/user/.codex" />);

    const feature = await screen.findByRole("switch", { name: "test_feature" });
    for (const name of [
      "settings.codexGlobal.approvalPolicy",
      "settings.codexGlobal.sandboxMode",
      "settings.codexGlobal.personality",
      "settings.codexGlobal.serviceTier",
      "settings.codexGlobal.agentsEnabled",
      "settings.codexGlobal.maxConcurrentThreads",
      "settings.codexGlobal.featureFlagTitle",
    ]) {
      expect(screen.getByRole("button", { name })).toHaveAttribute(
        "aria-describedby",
      );
    }

    expect(feature).toHaveAttribute("aria-checked", "true");
    expect(
      screen.queryByRole("switch", { name: "local_thread_store_compression" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText("settings.codexGlobal.legacyMaxThreads", {
        exact: false,
      }),
    ).toBeInTheDocument();

    fireEvent.click(feature);
    await waitFor(() =>
      expect(api.set).toHaveBeenCalledWith([
        { path: ["features", "test_feature"], value: false },
      ]),
    );
  });

  it("leaves granular approval policies untouched for advanced TOML editing", async () => {
    api.get.mockResolvedValue({
      approvalPolicyRawToml: "{ reject = { mcp = true } }",
      features: {},
    });
    render(<CodexGlobalSettingsPanel />);

    const select = await screen.findByRole("combobox", {
      name: "settings.codexGlobal.approvalPolicy",
    });
    expect(select).toBeDisabled();
    expect(
      screen.getByText("settings.codexGlobal.advancedApprovalPolicy"),
    ).toBeInTheDocument();
    expect(api.set).not.toHaveBeenCalled();
  });

  it("adds a custom boolean feature without submitting provider or project fields", async () => {
    render(<CodexGlobalSettingsPanel />);
    await screen.findByRole("combobox", {
      name: "settings.codexGlobal.approvalPolicy",
    });
    expect(
      screen.getByRole("button", { name: "settings.codexGlobal.addFeature" }),
    ).toHaveAttribute("aria-describedby");

    fireEvent.change(
      screen.getByRole("textbox", { name: "settings.codexGlobal.featureKey" }),
      {
        target: { value: "new_feature" },
      },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.add" }));

    await waitFor(() =>
      expect(api.set).toHaveBeenCalledWith([
        { path: ["features", "new_feature"], value: true },
      ]),
    );
  });

  it("commits the agent concurrency number only after the user finishes editing", async () => {
    render(<CodexGlobalSettingsPanel />);
    const input = await screen.findByRole("spinbutton", {
      name: "settings.codexGlobal.maxConcurrentThreads",
    });

    fireEvent.change(input, { target: { value: "8" } });
    expect(api.set).not.toHaveBeenCalled();

    fireEvent.blur(input);
    await waitFor(() =>
      expect(api.set).toHaveBeenCalledWith([
        {
          path: ["agents", "max_concurrent_threads_per_session"],
          value: 8,
        },
      ]),
    );
  });
});
