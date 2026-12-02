import { useState } from "react";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { SkillsStorageSheet } from "@/components/skills/SkillsStorageSheet";
import { hasUnsavedChanges } from "@/lib/unsavedChanges";

const m = vi.hoisted(() => ({
  settings: {
    skillStorageLocation: "agent_party",
    skillSyncMethod: "auto",
  } as Record<string, string | undefined>,
  installed: [] as { id: string }[],
  updateSettings: vi.fn(),
  autoSaveSettings: vi.fn(),
  resync: vi.fn(),
  migrate: vi.fn(),
  openDir: vi.fn(),
  toastSuccess: vi.fn(),
  toastWarning: vi.fn(),
  toastError: vi.fn(),
  invalidateQueries: vi.fn(),
}));

vi.mock("@tanstack/react-query", async () => {
  const actual = await vi.importActual<typeof import("@tanstack/react-query")>(
    "@tanstack/react-query",
  );
  return {
    ...actual,
    useQueryClient: () => ({
      invalidateQueries: m.invalidateQueries,
    }),
  };
});

vi.mock("sonner", () => ({
  toast: {
    success: m.toastSuccess,
    warning: m.toastWarning,
    error: m.toastError,
  },
}));

vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => ({
    settings: m.settings,
    updateSettings: m.updateSettings,
    autoSaveSettings: m.autoSaveSettings,
  }),
}));

vi.mock("@/components/mcp/useVisibleAppIds", () => ({
  useVisibleAppIds: () => ["claude", "codex"],
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: m.installed }),
  useAgentPartySkillsDir: () => ({ data: "/Users/jason/.agent-party/skills" }),
  useResyncSkillsToApps: () => ({ mutateAsync: m.resync, isPending: false }),
  useIsResyncingSkills: () => false,
}));

vi.mock("@/lib/api/skills", () => ({
  skillsApi: {
    migrateStorage: m.migrate,
    openAgentPartySkillsDir: m.openDir,
  },
}));

const renderDialog = () =>
  render(<SkillsStorageSheet open onOpenChange={vi.fn()} />);

const radio = (name: string | RegExp) => screen.getByRole("radio", { name });

const moveButton = () =>
  screen.getByRole("button", { name: /skills\.storageSheet\.move$/ });

describe("SkillsStorageSheet", () => {
  beforeEach(() => {
    m.settings = {
      skillStorageLocation: "agent_party",
      skillSyncMethod: "auto",
    };
    m.installed = [];
    m.autoSaveSettings.mockResolvedValue(undefined);
    m.invalidateQueries.mockReset().mockResolvedValue(undefined);
  });

  it.each(["auto", "symlink", "copy"] as const)(
    "shows the backend sync method %s as the checked option",
    (method) => {
      m.settings = { ...m.settings, skillSyncMethod: method };
      renderDialog();

      const options = {
        auto: radio("skills.storageSheet.syncAuto"),
        symlink: radio(/skills\.storageSheet\.syncSymlink/),
        copy: radio(/skills\.storageSheet\.syncCopy/),
      };
      for (const [id, element] of Object.entries(options)) {
        if (id === method) expect(element).toBeChecked();
        else expect(element).not.toBeChecked();
      }
    },
  );

  it("treats a missing sync method as automatic, like the backend default", () => {
    m.settings = { skillStorageLocation: "agent_party" };
    renderDialog();

    expect(radio("skills.storageSheet.syncAuto")).toBeChecked();
  });

  it("saves the picked sync method", async () => {
    renderDialog();

    await userEvent.click(radio(/skills\.storageSheet\.syncCopy/));

    expect(m.updateSettings).toHaveBeenCalledWith({ skillSyncMethod: "copy" });
    expect(m.autoSaveSettings).toHaveBeenCalledWith({
      skillSyncMethod: "copy",
    });
  });

  it("shows the real Agent Party folder and opens it", async () => {
    m.openDir.mockResolvedValue(undefined);
    renderDialog();

    expect(screen.getByText("~/.agent-party/skills")).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", {
        name: "skills.storageSheet.openFolderAria",
      }),
    );

    expect(m.openDir).toHaveBeenCalledTimes(1);
  });

  it("keeps move-and-switch unavailable until another location is picked", async () => {
    m.installed = [{ id: "a" }, { id: "b" }];
    renderDialog();

    expect(radio("skills.storageSheet.locationAgentParty")).toBeChecked();
    expect(moveButton()).toBeDisabled();
    // 原因是看得见的一行，按钮用 aria-describedby 指向它
    expect(moveButton()).toHaveAccessibleDescription(
      "skills.storageSheet.moveHint",
    );

    await userEvent.click(moveButton());
    expect(
      screen.queryByText("skills.storageSheet.moveConfirmTitle"),
    ).not.toBeInTheDocument();
    expect(m.migrate).not.toHaveBeenCalled();
  });

  it("confirms before moving Skills to the other location", async () => {
    m.installed = [{ id: "a" }, { id: "b" }];
    m.migrate.mockResolvedValue({
      migratedCount: 2,
      skippedCount: 0,
      errors: [],
    });
    renderDialog();

    await userEvent.click(radio(/skills\.storageSheet\.locationUnified/));
    expect(moveButton()).toBeEnabled();
    await userEvent.click(moveButton());

    expect(
      screen.getByText("skills.storageSheet.moveConfirmTitle"),
    ).toBeInTheDocument();
    expect(m.migrate).not.toHaveBeenCalled();

    await userEvent.click(
      screen.getByRole("button", {
        name: "skills.storageSheet.moveConfirmButton",
      }),
    );

    await waitFor(() => expect(m.migrate).toHaveBeenCalledWith("unified"));
    await waitFor(() =>
      expect(m.updateSettings).toHaveBeenCalledWith({
        skillStorageLocation: "unified",
      }),
    );
    expect(m.invalidateQueries).toHaveBeenCalledWith({
      queryKey: ["settings"],
    });
    expect(m.toastSuccess).toHaveBeenCalledWith(
      "skills.storageSheet.moveDone",
      expect.anything(),
    );
  });

  it("resyncs Skills to every app on demand", async () => {
    m.resync.mockResolvedValue([
      { app: "claude", ok: true, failedSkills: [] },
      { app: "codex", ok: true, failedSkills: [] },
    ]);
    renderDialog();

    expect(
      screen.getByText("skills.storageSheet.resyncHint"),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "skills.storageSheet.resync" }),
    );

    await waitFor(() => expect(m.resync).toHaveBeenCalledTimes(1));
    expect(m.toastSuccess).toHaveBeenCalledWith(
      "skills.storageSheet.resyncDone",
      expect.anything(),
    );
  });

  it("names the apps and Skills that did not sync", async () => {
    m.resync.mockResolvedValue([
      { app: "claude", ok: true, failedSkills: [] },
      {
        app: "codex",
        ok: false,
        failedSkills: [{ directory: "pdf", error: "symlink failed" }],
      },
      {
        app: "hermes",
        ok: false,
        error: "permission denied",
        failedSkills: [],
      },
    ]);
    renderDialog();

    await userEvent.click(
      screen.getByRole("button", { name: "skills.storageSheet.resync" }),
    );

    await waitFor(() => expect(m.toastWarning).toHaveBeenCalledTimes(1));
    const [title, options] = m.toastWarning.mock.calls[0];
    expect(title).toBe("skills.storageSheet.resyncPartial");
    expect(options.description).toContain("Codex");
    expect(options.description).toContain("Hermes: permission denied");
    expect(m.toastSuccess).not.toHaveBeenCalled();
  });

  it("keeps the sidebar usable and returns to the existing Skills page", async () => {
    const onSidebarClick = vi.fn();

    function SkillsShell() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <nav>
            <button onClick={onSidebarClick}>Sidebar navigation</button>
          </nav>
          <main id="content-area">
            <input aria-label="Skill search" defaultValue="pdf" />
            <button onClick={() => setOpen(true)}>Storage settings</button>
            <SkillsStorageSheet open={open} onOpenChange={setOpen} />
          </main>
        </>
      );
    }

    render(<SkillsShell />);
    await userEvent.click(
      screen.getByRole("button", { name: "Storage settings" }),
    );

    expect(
      within(screen.getByRole("main")).getByRole("heading", {
        name: "skills.storageSheet.title",
      }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "Sidebar navigation" }),
    );
    expect(onSidebarClick).toHaveBeenCalledTimes(1);

    await userEvent.click(radio(/skills\.storageSheet\.syncCopy/));
    expect(hasUnsavedChanges()).toBe(false);
    await userEvent.click(screen.getByRole("button", { name: "common.back" }));

    await waitFor(() =>
      expect(
        screen.queryByText("skills.storageSheet.title"),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("textbox", { name: "Skill search" })).toHaveValue(
      "pdf",
    );
  });

  it("blocks returning while a storage move is pending", async () => {
    let finishMove!: (result: {
      migratedCount: number;
      errors: string[];
    }) => void;
    m.migrate.mockImplementation(
      () =>
        new Promise((resolve) => {
          finishMove = resolve;
        }),
    );
    const onOpenChange = vi.fn();
    render(<SkillsStorageSheet open onOpenChange={onOpenChange} />);

    await userEvent.click(radio(/skills\.storageSheet\.locationUnified/));
    await userEvent.click(moveButton());
    await userEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onOpenChange).not.toHaveBeenCalled();

    await act(async () => finishMove({ migratedCount: 0, errors: [] }));
    await userEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
