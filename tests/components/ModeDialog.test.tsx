import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import type { Provider } from "@/types";
import { ModeDialog } from "@/components/providers/mode/ModeDialog";
import { CPA_MANAGED_ROUTE_ID } from "@/lib/api/cpa";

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

describe("ModeDialog enter CPA Gateway", () => {
  it("confirms entering CPA Gateway directly without requiring local providers", async () => {
    const props = renderDialog({
      state: { kind: "enter" },
      active: "direct",
      providers: [],
      directId: null,
      eligibleIds: [],
      defaultPick: null,
      cpaTarget: { isRemote: true, endpoint: "https://cpa.remote.example" },
    });

    expect(
      screen.getByText("将 Claude Code 接入远程 CPA 网关？"),
    ).toBeInTheDocument();
    expect(screen.getByText("https://cpa.remote.example")).toBeInTheDocument();
    const confirm = screen.getByRole("button", { name: "接入远程 CPA" });
    expect(confirm).not.toBeDisabled();
    fireEvent.click(confirm);

    await waitFor(() =>
      expect(props.onEnter).toHaveBeenCalledWith(CPA_MANAGED_ROUTE_ID),
    );
    expect(props.onClose).toHaveBeenCalled();
  });

  it("enables Local Proxy directly from the needsRoute dialog", async () => {
    const props = renderDialog({
      state: { kind: "needsRoute", providerId: "kimi", reason: "openai_chat" },
      active: "direct",
    });

    fireEvent.click(
      screen.getByRole("button", { name: "mode.dialog.routeAndUse" }),
    );
    await waitFor(() => expect(props.onEnter).toHaveBeenCalledWith("kimi"));
    expect(props.onClose).toHaveBeenCalled();
  });

  it("explains empty providers and disables entering proxy for Claude Desktop", () => {
    renderDialog({
      app: "claude-desktop",
      state: { kind: "enter" },
      active: "direct",
      providers: [],
      directId: null,
      eligibleIds: [],
      defaultPick: null,
    });

    expect(screen.getByText("mode.dialog.noEligibleEmpty")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();
  });

  it("explains when all providers are blocked from routing for Claude Desktop", () => {
    renderDialog({
      app: "claude-desktop",
      state: { kind: "enter" },
      active: "direct",
      providers: [provider("official", "Claude Official")],
      directId: "official",
      eligibleIds: [],
      defaultPick: "official",
    });

    expect(
      screen.getByText("mode.dialog.noEligibleAllBlocked"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();
  });

  it("syncs default selection when eligible providers arrive after the dialog opens for Claude Desktop", async () => {
    const onEnter = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
    const state = { kind: "enter" as const };
    const baseProps: ComponentProps<typeof ModeDialog> = {
      app: "claude-desktop",
      state,
      active: "direct",
      providers: [],
      directId: null,
      eligibleIds: [],
      defaultPick: null,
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
