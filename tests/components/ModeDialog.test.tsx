import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import type { Provider } from "@/types";
import { ModeDialog } from "@/components/providers/mode/ModeDialog";

vi.mock("@/lib/frontendLogger", () => ({ logFrontendInfo: vi.fn() }));

const provider = (id: string, name: string) =>
  ({ id, name, settingsConfig: {} }) as Provider;

const renderDialog = (
  overrides: Partial<ComponentProps<typeof ModeDialog>> = {},
) => {
  const props: ComponentProps<typeof ModeDialog> = {
    app: "claude",
    state: { kind: "exit" },
    active: "route",
    providers: [provider("kimi", "Kimi"), provider("deepseek", "DeepSeek")],
    directId: "kimi",
    eligibleIds: ["kimi", "deepseek"],
    defaultPick: "deepseek",
    onClose: vi.fn(),
    onEnter: vi.fn().mockResolvedValue(undefined),
    onExit: vi.fn().mockResolvedValue(undefined),
    onSwitchDirect: vi.fn(),
    ...overrides,
  };
  render(<ModeDialog {...props} />);
  return props;
};

describe("ModeDialog enter Local Proxy", () => {
  it("confirms entering Local Proxy with the preselected default provider", async () => {
    const props = renderDialog({
      state: { kind: "enter" },
      active: "direct",
      cpaInstall: {
        status: {
          installed: true,
          version: "8.1.3",
          path: "/bin/cpa",
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall: vi.fn(),
      },
    });

    expect(screen.getByText("mode.dialog.proxyTitle")).toBeInTheDocument();
    const confirm = screen.getByRole("button", {
      name: "mode.dialog.confirmProxy",
    });
    expect(confirm).not.toBeDisabled();
    fireEvent.click(confirm);

    await waitFor(() => expect(props.onEnter).toHaveBeenCalledWith("deepseek"));
    expect(props.onClose).toHaveBeenCalled();
  });

  it("installs CPA core and enables Local Proxy in one click when CPA is missing on a supported platform", async () => {
    const onInstall = vi.fn().mockResolvedValue({
      installed: true,
      version: "8.1.3",
      path: "/bin/cpa",
      platformSupported: true,
    });
    const props = renderDialog({
      state: { kind: "enter" },
      active: "direct",
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall,
      },
    });

    expect(screen.getByText("mode.cpaMissing.title")).toBeInTheDocument();
    const installAndEnable = screen.getByRole("button", {
      name: "mode.dialog.installAndEnableProxy",
    });
    expect(installAndEnable).not.toBeDisabled();

    fireEvent.click(installAndEnable);
    await waitFor(() => expect(onInstall).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(props.onEnter).toHaveBeenCalledWith("deepseek"));
    expect(props.onClose).toHaveBeenCalled();
  });

  it("keeps the dialog open and skips entering Local Proxy when CPA installation fails", async () => {
    const onInstall = vi.fn().mockRejectedValue(new Error("download failed"));
    const props = renderDialog({
      state: { kind: "enter" },
      active: "direct",
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall,
      },
    });

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.installAndEnableProxy" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "download failed",
    );
    expect(props.onEnter).not.toHaveBeenCalled();
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it("disables enabling Local Proxy when CPA is missing on an unsupported platform", () => {
    renderDialog({
      state: { kind: "enter" },
      active: "direct",
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: false,
        },
        installing: false,
        error: null,
        onInstall: vi.fn(),
      },
    });

    expect(screen.getByText("cpaCore.unsupported")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();
  });

  it("installs CPA core and enables Local Proxy in one click from the needsRoute dialog", async () => {
    const onInstall = vi.fn().mockResolvedValue({
      installed: true,
      version: "8.1.3",
      path: "/bin/cpa",
      platformSupported: true,
    });
    const props = renderDialog({
      state: { kind: "needsRoute", providerId: "kimi", reason: "openai_chat" },
      active: "direct",
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall,
      },
    });

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.installAndRouteUse" }),
    );
    await waitFor(() => expect(onInstall).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(props.onEnter).toHaveBeenCalledWith("kimi"));
    expect(props.onClose).toHaveBeenCalled();
  });

  it("explains empty providers and still lets the user install CPA core first", async () => {
    const onInstall = vi.fn().mockResolvedValue({
      installed: true,
      version: "8.1.3",
      path: "/bin/cpa",
      platformSupported: true,
    });
    const props = renderDialog({
      state: { kind: "enter" },
      active: "direct",
      providers: [],
      directId: null,
      eligibleIds: [],
      defaultPick: null,
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall,
      },
    });

    expect(screen.getByText("mode.dialog.noEligibleEmpty")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(
      screen.getByText("mode.cpaMissing.bodyInstallOnly"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();

    const installBtn = screen.getByRole("button", { name: "cpaCore.install" });
    expect(installBtn).toBeEnabled();
    fireEvent.click(installBtn);

    await waitFor(() => expect(onInstall).toHaveBeenCalledTimes(1));
    expect(
      await screen.findByText("mode.dialog.cpaInstalledTitle"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("mode.dialog.cpaInstalledBody"),
    ).toBeInTheDocument();
    expect(props.onEnter).not.toHaveBeenCalled();
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it("explains when all providers are blocked from routing and surfaces install errors", async () => {
    const onInstall = vi.fn().mockRejectedValue(new Error("network timeout"));
    renderDialog({
      state: { kind: "enter" },
      active: "direct",
      providers: [provider("official", "Claude Official")],
      directId: "official",
      eligibleIds: [],
      defaultPick: "official",
      cpaInstall: {
        status: {
          installed: false,
          version: "8.1.3",
          path: null,
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall,
      },
    });

    expect(
      screen.getByText("mode.dialog.noEligibleAllBlocked"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "cpaCore.install" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "network timeout",
    );
  });

  it("syncs default selection when eligible providers arrive after the dialog opens", async () => {
    const onEnter = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
    const state = { kind: "enter" as const };
    const baseProps: ComponentProps<typeof ModeDialog> = {
      app: "claude",
      state,
      active: "direct",
      providers: [],
      directId: null,
      eligibleIds: [],
      defaultPick: null,
      cpaInstall: {
        status: {
          installed: true,
          version: "8.1.3",
          path: "/bin/cpa",
          platformSupported: true,
        },
        installing: false,
        error: null,
        onInstall: vi.fn(),
      },
      onClose,
      onEnter,
      onExit: vi.fn().mockResolvedValue(undefined),
      onSwitchDirect: vi.fn(),
    };

    const { rerender } = render(<ModeDialog {...baseProps} />);
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();

    rerender(
      <ModeDialog
        {...baseProps}
        providers={[provider("kimi", "Kimi")]}
        eligibleIds={["kimi"]}
        defaultPick="kimi"
      />,
    );

    const confirm = screen.getByRole("button", {
      name: "mode.dialog.confirmProxy",
    });
    expect(confirm).toBeEnabled();
    fireEvent.click(confirm);
    await waitFor(() => expect(onEnter).toHaveBeenCalledWith("kimi"));
    expect(onClose).toHaveBeenCalled();
  });
});

describe("ModeDialog exit", () => {
  it("asks before going back to direct and closes after confirming", async () => {
    const props = renderDialog();

    expect(screen.getByText("mode.dialog.exitTitle")).toBeInTheDocument();
    expect(props.onExit).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.confirmDirect" }),
    );

    await waitFor(() => expect(props.onClose).toHaveBeenCalled());
    expect(props.onExit).toHaveBeenCalledWith(undefined);
  });

  it("passes the provider to use after going back to direct", async () => {
    const props = renderDialog({
      state: { kind: "exit", useProviderId: "deepseek" },
    });

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.confirmDirect" }),
    );

    await waitFor(() => expect(props.onExit).toHaveBeenCalledWith("deepseek"));
  });

  it("keeps the dialog open and shows the error when leaving fails", async () => {
    const props = renderDialog({
      onExit: vi.fn().mockRejectedValue(new Error("write failed")),
    });

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.confirmDirect" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent("write failed");
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it("gives Claude Desktop its own notes: restart, no file, no failover", () => {
    renderDialog({ app: "claude-desktop" });

    expect(
      screen.getByText("mode.dialog.desktopRouteNoteRestart"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("mode.dialog.desktopExitNoteRouteKept"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("mode.dialog.exitNoteFile"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText("mode.dialog.exitNoteRouteKept"),
    ).not.toBeInTheDocument();
  });

  it("tells Claude Desktop where the aggregated models go when leaving it", () => {
    renderDialog({ app: "claude-desktop", active: "stack" });

    expect(
      screen.getByText("mode.dialog.desktopLeaveStackNote"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("mode.dialog.leaveStackNote"),
    ).not.toBeInTheDocument();
  });

  it("does nothing on cancel", () => {
    const props = renderDialog();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    expect(props.onClose).toHaveBeenCalled();
    expect(props.onExit).not.toHaveBeenCalled();
  });
});
