import { useState } from "react";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ResourceGlobalToggle,
  ResourceUsageSheet,
} from "@/components/resources/ResourceUsageSheet";

const useProfilesQuery = vi.hoisted(() => vi.fn());
vi.mock("@/lib/query/profiles", () => ({ useProfilesQuery }));

describe("resource usage", () => {
  it("shows only global deployment controls without loading profiles", () => {
    const toggle = vi.fn();
    render(
      <ResourceUsageSheet
        resourceName="Guizang"
        apps={["claude", "codex"]}
        open
        onOpenChange={vi.fn()}
      >
        <ResourceGlobalToggle app="claude" enabled onToggle={toggle} />
        <ResourceGlobalToggle app="codex" enabled={false} onToggle={vi.fn()} />
      </ResourceUsageSheet>,
    );
    const dialog = within(screen.getByRole("dialog", { name: "Guizang" }));
    const deployment = dialog.getByRole("region", {
      name: "resourceUsage.globalTitle",
    });
    expect(dialog.getAllByRole("region")).toHaveLength(1);
    expect(
      within(deployment).getByText("resourceUsage.globalHint"),
    ).toBeVisible();
    const switches = within(deployment).getAllByRole("switch");
    expect(switches[0]).toBeChecked();
    expect(switches[1]).not.toBeChecked();
    fireEvent.click(switches[0]);
    expect(toggle).toHaveBeenCalledWith(false);
    expect(useProfilesQuery).not.toHaveBeenCalled();
  });

  it("shows an empty state when there are no available Agents", () => {
    render(
      <ResourceUsageSheet
        resourceName="Guizang"
        apps={[]}
        open
        onOpenChange={vi.fn()}
      >
        <ResourceGlobalToggle app="claude" enabled onToggle={vi.fn()} />
      </ResourceUsageSheet>,
    );
    expect(screen.getByText("resourceUsage.noTargets")).toBeVisible();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("offers a retry when a global write fails", () => {
    const retry = vi.fn();
    render(
      <ResourceGlobalToggle
        app="claude"
        enabled={false}
        onToggle={vi.fn()}
        error="Write failed"
        onRetry={retry}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Write failed");
    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));
    expect(retry).toHaveBeenCalledOnce();
  });

  it("restores keyboard focus on close", async () => {
    function Example() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button onClick={() => setOpen(true)}>Usage</button>
          <ResourceUsageSheet
            resourceName="Guizang"
            apps={["claude"]}
            open={open}
            onOpenChange={setOpen}
          >
            <ResourceGlobalToggle
              app="claude"
              enabled={false}
              onToggle={vi.fn()}
            />
          </ResourceUsageSheet>
        </>
      );
    }
    render(<Example />);
    const button = screen.getByRole("button", { name: "Usage" });
    button.focus();
    fireEvent.click(button);
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    await waitFor(() => expect(button).toHaveFocus());
  });

  it("blocks close and disables the switch while a global write is pending", () => {
    const close = vi.fn();
    render(
      <ResourceUsageSheet
        resourceName="Guizang"
        apps={["claude"]}
        open
        onOpenChange={close}
        busy
      >
        <ResourceGlobalToggle
          app="claude"
          enabled
          disabled
          onToggle={vi.fn()}
        />
      </ResourceUsageSheet>,
    );
    expect(screen.getByRole("switch")).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    expect(close).not.toHaveBeenCalled();
  });

  it("keeps the original trigger through a child dialog and restores focus on final close", async () => {
    function Example() {
      const [open, setOpen] = useState(false);
      const [suspended, setSuspended] = useState(false);
      return (
        <>
          <button onClick={() => setOpen(true)}>Usage</button>
          <ResourceUsageSheet
            resourceName="Guizang"
            apps={["claude"]}
            open={open}
            suspended={suspended}
            onOpenChange={setOpen}
          >
            <button onClick={() => setSuspended(true)}>Distribute</button>
          </ResourceUsageSheet>
          {suspended && (
            <button onClick={() => setSuspended(false)}>
              Cancel distribution
            </button>
          )}
        </>
      );
    }
    render(<Example />);
    const trigger = screen.getByRole("button", { name: "Usage" });
    trigger.focus();
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("button", { name: "Distribute" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    const cancel = screen.getByRole("button", { name: "Cancel distribution" });
    cancel.focus();
    fireEvent.click(cancel);
    fireEvent.click(
      await screen.findByRole("button", { name: "common.close" }),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  });
});
