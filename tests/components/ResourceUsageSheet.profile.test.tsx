import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { ResourceUsageSheet } from "@/components/resources/ResourceUsageSheet";
import "@/components/profiles/ProfileEditPanel";
import type { AppId } from "@/lib/api/types";
import type { Profile } from "@/lib/api/profiles";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({ save: vi.fn(), invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@/lib/api", () => ({
  providersApi: { getAll: async () => ({}) },
  promptsApi: {
    getPrompts: async () => ({
      resource: {
        id: "resource",
        name: "Shared instructions",
        content: "Rules",
      },
    }),
  },
}));
vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({
    data: { resource: { id: "resource", name: "Project MCP" } },
  }),
}));
vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: [] }),
}));
vi.mock("@/components/JsonEditor", () => ({ default: () => null }));
vi.mock("@/lib/query/profiles", () => ({
  useProfilesQuery: () => ({ data: { profiles: [profile] } }),
  useApplyProfileMutation: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useDeployProfileToProjectMutation: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSaveProfileConfigMutation: () => useMutation({ mutationFn: mocks.save }),
}));

let profile: Profile;
beforeEach(() => {
  mocks.save.mockReset().mockResolvedValue({});
  mocks.invoke.mockReset().mockResolvedValue({ status: "missing" });
  const empty = { claude: null, codex: null, "claude-desktop": null };
  profile = {
    id: "project",
    name: "Project profile",
    target: "project",
    payload: {
      providers: empty,
      mcp: { ...empty, claude: ["resource"] },
      skills: { ...empty, claude: [] },
      prompts: { ...empty, claude: "resource" },
    },
  };
});

function Example({ apps, kind }: { apps: AppId[]; kind: "mcp" | "prompt" }) {
  const [open, setOpen] = useState(false);
  return (
    <main id="content-area">
      <button onClick={() => setOpen(true)}>Usage</button>
      <ResourceUsageSheet
        resource={{ kind, id: "resource", name: "Shared resource" }}
        apps={apps}
        open={open}
        onOpenChange={setOpen}
      >
        <span>Global deployment</span>
      </ResourceUsageSheet>
    </main>
  );
}

it.each(["mcp", "prompt"] as const)(
  "preserves a %s Profile draft through Agent changes and returns from the real editor to usage",
  async (kind) => {
    const { rerender } = renderWithQueryClient(
      <Example apps={["claude"]} kind={kind} />,
    );
    const trigger = screen.getByRole("button", { name: "Usage" });
    trigger.focus();
    fireEvent.click(trigger);
    fireEvent.click(
      await screen.findByRole("button", { name: /Project profile/ }),
    );
    const tabName =
      kind === "mcp"
        ? "profiles.editor.resourcesTab"
        : "profiles.editor.instructionsTab";
    expect(
      await screen.findByRole("tab", { name: new RegExp(tabName) }),
    ).toHaveAttribute("aria-selected", "true");
    const editor = screen.getByRole("region", {
      name: "profiles.editor.title",
    });
    expect(editor).not.toHaveAttribute("inert");
    if (kind === "mcp") {
      fireEvent.click(screen.getByRole("checkbox", { name: "Project MCP" }));
    } else {
      fireEvent.change(screen.getByLabelText("profiles.editor.prompt"), {
        target: { value: "" },
      });
    }
    rerender(<Example apps={[]} kind={kind} />);
    expect(editor).toBeVisible();
    editor.focus();
    fireEvent.keyDown(editor, { key: "Escape" });
    const confirmation = await screen.findByRole("dialog", {
      name: "common.unsavedLeaveTitle",
    });
    fireEvent.click(
      within(confirmation).getByRole("button", {
        name: "common.unsavedLeaveCancel",
      }),
    );
    expect(editor).toBeVisible();
    rerender(<Example apps={["claude"]} kind={kind} />);
    let finishSave!: () => void;
    mocks.save.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          finishSave = resolve;
        }),
    );
    fireEvent.click(
      within(editor).getByRole("button", { name: "common.save" }),
    );
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(
      within(editor).getByRole("button", { name: "common.cancel" }),
    ).toBeDisabled();
    fireEvent.click(
      within(editor).getByRole("button", { name: "common.back" }),
    );
    expect(editor).toBeVisible();
    await act(async () => finishSave());
    expect(
      await screen.findByRole("dialog", { name: "Shared resource" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("region", { name: "profiles.editor.title" }),
    ).toBeNull();
    expect(mocks.save.mock.calls[0][0]).toMatchObject({
      id: "project",
      scope: "claude",
      config: kind === "mcp" ? { mcpIds: [] } : { promptId: null },
    });
    expect(
      mocks.invoke.mock.calls.every(
        ([command]) => command === "get_profile_connection_status",
      ),
    ).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    await waitFor(() => expect(trigger).toHaveFocus());
    expect(trigger).not.toHaveAttribute("inert");
  },
);
