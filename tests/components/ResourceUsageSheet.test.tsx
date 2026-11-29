import { useState } from "react";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Profile, ProfileScope } from "@/lib/api/profiles";
import {
  ResourceGlobalToggle,
  ResourceUsageSheet,
} from "@/components/resources/ResourceUsageSheet";

const mocks = vi.hoisted(() => ({
  profiles: [] as Profile[],
  pending: false,
  error: false,
  query: vi.fn(),
  retry: vi.fn(),
}));

vi.mock("@/lib/query/profiles", () => ({
  useProfilesQuery: () => {
    mocks.query();
    return {
      data: { profiles: mocks.profiles },
      isPending: mocks.pending,
      isError: mocks.error,
      refetch: mocks.retry,
    };
  },
}));
vi.mock("@/components/profiles/ProfileEditPanel", () => ({
  ProfileEditPanel: ({
    profile,
    scope,
    initialTab,
    onClose,
  }: {
    profile: Profile;
    scope: ProfileScope;
    initialTab: string;
    onClose: () => void;
  }) => (
    <div data-testid="profile-editor">
      {profile.id} {scope} {profile.target} {initialTab}
      <button onClick={onClose}>Return to usage</button>
    </div>
  ),
}));

function profile(
  id: string,
  scope: ProfileScope,
  target: Profile["target"],
): Profile {
  const empty = { claude: null, codex: null, "claude-desktop": null };
  return {
    id,
    name: id,
    target,
    payload: {
      providers: empty,
      skills: { ...empty, [scope]: ["resource"] },
      mcp: { ...empty, [scope]: ["resource"] },
      prompts: { ...empty, [scope]: "resource" },
    },
  };
}

beforeEach(() => {
  mocks.profiles = [
    profile("Claude global", "claude", "global"),
    profile("Claude project", "claude", "project"),
    profile("Codex project", "codex", "project"),
    profile("Hidden Agent", "claude-desktop", "global"),
  ];
  mocks.pending = false;
  mocks.error = false;
});

describe("resource usage", () => {
  it.each(["skill", "mcp", "prompt"] as const)(
    "shows %s references independently of global deployment",
    (kind) => {
      const toggle = vi.fn();
      render(
        <ResourceUsageSheet
          resource={{ kind, id: "resource", name: "Guizang" }}
          apps={["claude", "codex"]}
          open
          onOpenChange={vi.fn()}
        >
          <ResourceGlobalToggle app="claude" enabled onToggle={toggle} />
          <ResourceGlobalToggle
            app="codex"
            enabled={false}
            onToggle={vi.fn()}
          />
        </ResourceUsageSheet>,
      );
      const references = screen.getByRole("region", {
        name: "resourceUsage.profileTitle",
      });
      expect(within(references).getByText("Claude global")).toBeVisible();
      expect(within(references).getByText("Claude project")).toBeVisible();
      expect(within(references).getByText("Codex project")).toBeVisible();
      expect(screen.queryByText("Hidden Agent")).not.toBeInTheDocument();
      expect(screen.getByText("resourceUsage.profileHint")).toBeVisible();
      const switches = screen.getAllByRole("switch");
      expect(switches[0]).toBeChecked();
      expect(switches[1]).not.toBeChecked();
      fireEvent.click(switches[0]);
      expect(toggle).toHaveBeenCalledWith(false);
      expect(within(references).getAllByRole("button")).toHaveLength(3);
    },
  );

  it("opens the correct Agent and resource tab, then returns to usage", async () => {
    render(
      <ResourceUsageSheet
        resource={{ kind: "prompt", id: "resource", name: "Guizang" }}
        apps={["claude", "codex"]}
        open
        onOpenChange={vi.fn()}
      >
        <span>Global controls</span>
      </ResourceUsageSheet>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Codex project/ }));
    expect(await screen.findByTestId("profile-editor")).toHaveTextContent(
      "Codex project codex project instructions",
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Return to usage" }));
    expect(
      await screen.findByRole("dialog", { name: "Guizang" }),
    ).toBeVisible();
    expect(screen.queryByTestId("profile-editor")).not.toBeInTheDocument();
  });

  it("does not report no references when loading fails and offers retry", () => {
    mocks.error = true;
    render(
      <ResourceUsageSheet
        resource={{ kind: "skill", id: "resource", name: "Guizang" }}
        apps={["claude"]}
        open
        onOpenChange={vi.fn()}
      >
        <span>Global controls</span>
      </ResourceUsageSheet>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "resourceUsage.referencesFailed",
    );
    expect(
      screen.queryByText("resourceUsage.noReferences"),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));
    expect(mocks.retry).toHaveBeenCalledOnce();
  });

  it("loads references only when opened and restores keyboard focus on close", async () => {
    function Example() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button onClick={() => setOpen(true)}>Usage</button>
          <ResourceUsageSheet
            resource={{ kind: "skill", id: "resource", name: "Guizang" }}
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
    expect(mocks.query).not.toHaveBeenCalled();
    const button = screen.getByRole("button", { name: "Usage" });
    button.focus();
    fireEvent.click(button);
    expect(mocks.query).toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    await waitFor(() => expect(button).toHaveFocus());
  });

  it("blocks close and Profile edits while a global write is pending", () => {
    const close = vi.fn();
    render(
      <ResourceUsageSheet
        resource={{ kind: "skill", id: "resource", name: "Guizang" }}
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
    expect(
      screen.getByRole("button", { name: /Claude project/ }),
    ).toBeDisabled();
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
            resource={{ kind: "prompt", id: "resource", name: "Guizang" }}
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
