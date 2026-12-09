import { useState } from "react";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProfileResourcesSection } from "@/components/profiles/sections/ProfileResourcesSection";
import { ProfileInstructionsSection } from "@/components/profiles/sections/ProfileInstructionsSection";
import { mcpApi } from "@/lib/api/mcp";
import { promptsApi, type Prompt } from "@/lib/api/prompts";
import { skillsApi, type InstalledSkill } from "@/lib/api/skills";
import { profilesApi, type Profile, type ProfileConfig } from "@/lib/api/profiles";
import { renderWithQueryClient } from "../utils/testQueryClient";

vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 56,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 56 })),
  }),
}));

const initial: ProfileConfig = { providerId: "provider", model: "unsaved-model", modelSettings: {}, modelCatalog: null, mcpIds: ["existing"], skillIds: [], promptId: null };
const profile = { id: "draft", name: "Draft", payload: { mcp: { claude: [] }, skills: { claude: [] } } } as unknown as Profile;
const skill = { id: "library-skill", name: "Skill", directory: "test-skill", apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false, pi: false }, installedAt: 1, updatedAt: 1 } as InstalledSkill;
const blocked = vi.fn();
function Harness({ instructions = false, prompt }: { instructions?: boolean; prompt?: Prompt }) {
  const [config, setConfig] = useState({ ...initial, promptId: prompt?.id ?? null });
  return <>
    <output data-testid="draft">{JSON.stringify(config)}</output>
    {instructions ? <ProfileInstructionsSection hidden={false} config={config} setConfig={setConfig} prompts={prompt ? { [prompt.id]: prompt } : {}} selectedPrompt={prompt} selectClass="" onInteractionBlockedChange={blocked} /> :
      <ProfileResourcesSection hidden={false} profile={profile} scope="claude" project={false} config={config} setConfig={setConfig} resourceSearch="" setResourceSearch={() => {}} resources={[{ key: "mcpIds", kind: "mcp", label: "MCP", available: [] }, { key: "skillIds", kind: "skills", label: "Skills", available: [] }]} toggleResource={() => {}} onInteractionBlockedChange={blocked} />}
  </>;
}
const draft = () => JSON.parse(screen.getByTestId("draft").textContent!);

beforeEach(() => {
  vi.restoreAllMocks();
  vi.spyOn(mcpApi, "getAllServers").mockResolvedValue({});
  vi.spyOn(mcpApi, "upsertUnifiedServer").mockResolvedValue();
  vi.spyOn(mcpApi, "toggleApp").mockResolvedValue();
  vi.spyOn(profilesApi, "saveConfig").mockResolvedValue(undefined as never);
  vi.spyOn(promptsApi, "getPrompts").mockResolvedValue({});
  vi.spyOn(promptsApi, "upsertPrompt").mockResolvedValue();
  vi.spyOn(promptsApi, "getPromptRepos").mockResolvedValue([]);
  vi.spyOn(promptsApi, "importPromptsBatch").mockResolvedValue({ imported: 1, skipped: 0, overwritten: 0 });
  vi.spyOn(promptsApi, "applyPrompt").mockResolvedValue(undefined as never);
  vi.spyOn(skillsApi, "getInstalled").mockResolvedValue([]);
  vi.spyOn(skillsApi, "toggleApp").mockResolvedValue(true);
  vi.spyOn(skillsApi, "getRepos").mockResolvedValue([{ owner: "test", name: "skills", branch: "main", enabled: true }]);
  vi.spyOn(skillsApi, "discoverAvailable").mockResolvedValue({ skills: [{ key: "skill", name: "Skill", directory: "test-skill", description: "Test skill", repoOwner: "test", repoName: "skills", repoBranch: "main" }], failures: [] });
  vi.spyOn(skillsApi, "installUnified").mockResolvedValue(skill);
  vi.spyOn(skillsApi, "openZipFileDialog").mockResolvedValue("C:/skills.zip");
  vi.spyOn(skillsApi, "installFromZip").mockResolvedValue({ installed: [skill], skipped: [] });
  vi.spyOn(skillsApi, "scanUnmanaged").mockResolvedValue([{ directory: "local", name: "Local Skill", path: "C:/local", foundIn: ["claude"] }]);
  vi.spyOn(skillsApi, "importFromApps").mockResolvedValue([skill]);
});

describe("profile resource dialogs", () => {
  it("saves a new MCP only to the library and appends it to the existing draft", async () => {
    renderWithQueryClient(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: "New MCP" }));
    const name = await screen.findByRole("textbox", { name: /mcpPage.drawer.name.*mcpPage.drawer.required/ });
    fireEvent.change(name, { target: { value: "new-server" } });
    fireEvent.change(screen.getByRole("textbox", { name: /mcpPage.drawer.command.*mcpPage.drawer.required/ }), { target: { value: "uvx" } });
    fireEvent.click(screen.getByRole("button", { name: "common.add" }));
    await waitFor(() => expect(draft().mcpIds).toEqual(["existing", "new-server"]));
    const saved = vi.mocked(mcpApi.upsertUnifiedServer).mock.calls[0][0];
    expect(Object.values(saved.apps).every((enabled) => enabled === false)).toBe(true);
    expect(draft().model).toBe("unsaved-model");
    expect(mcpApi.toggleApp).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
    await waitFor(() => expect(blocked).toHaveBeenLastCalledWith(false));
  });

  it("confirms dirty MCP Escape in a child layer and restores focus after discard", async () => {
    renderWithQueryClient(<Harness />);
    const trigger = screen.getByRole("button", { name: "New MCP" });
    trigger.focus();
    fireEvent.click(trigger);
    fireEvent.change(await screen.findByRole("textbox", { name: /mcpPage.drawer.name.*mcpPage.drawer.required/ }), { target: { value: "draft-server" } });
    await userEvent.keyboard("{Escape}");
    const confirm = await screen.findByRole("dialog", { name: "prompts.library.discardTitle" });
    expect(confirm.parentElement).toHaveClass("z-[60]");
    expect(confirm).toHaveStyle({ zIndex: "60" });
    fireEvent.click(within(confirm).getByRole("button", { name: "prompts.library.keepEditing" }));
    expect(screen.getByRole("textbox", { name: /mcpPage.drawer.name.*mcpPage.drawer.required/ })).toHaveValue("draft-server");
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    fireEvent.click(screen.getByRole("button", { name: "prompts.library.discard" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(trigger).toHaveFocus();
    expect(mcpApi.upsertUnifiedServer).not.toHaveBeenCalled();
  });

  it("rejects batch overwrite of shared MCP resources", async () => {
    vi.mocked(mcpApi.getAllServers).mockResolvedValue({ existing: { id: "existing", name: "Existing", server: { command: "old" }, apps: { claude: true } } as never });
    renderWithQueryClient(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: "New MCP" }));
    fireEvent.change(await screen.findByLabelText("mcpPage.drawer.paste"), { target: { value: JSON.stringify({ mcpServers: { existing: { command: "new" }, another: { command: "new" } } }) } });
    fireEvent.click(await screen.findByRole("button", { name: "mcpPage.drawer.batchOverwrite" }));
    fireEvent.click(screen.getByRole("button", { name: /mcpPage.drawer.addManyReplace/ }));
    await waitFor(() => expect(screen.getByLabelText("mcpPage.drawer.paste")).toBeInTheDocument());
    expect(mcpApi.upsertUnifiedServer).not.toHaveBeenCalled();
    expect(draft().mcpIds).toEqual(["existing"]);
  });

  it("creates and selects a prompt copy while preserving the shared original", async () => {
    const original = { id: "original", name: "Shared prompt", content: "Original body" };
    renderWithQueryClient(<Harness instructions prompt={original} />);
    fireEvent.click(screen.getByRole("button", { name: "Edit a copy" }));
    fireEvent.change(screen.getByLabelText("prompts.content"), { target: { value: "Profile body" } });
    fireEvent.click(screen.getByRole("button", { name: "prompts.addSubmit" }));
    await waitFor(() => expect(promptsApi.upsertPrompt).toHaveBeenCalledOnce());
    const [id, saved] = vi.mocked(promptsApi.upsertPrompt).mock.calls[0];
    expect(id).not.toBe(original.id);
    expect(saved.content).toBe("Profile body");
    expect(original.content).toBe("Original body");
    expect(draft().promptId).toBe(id);
    expect(draft().model).toBe("unsaved-model");
    expect(promptsApi.applyPrompt).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
  });

  it("imports a discovered prompt with a fresh ID and selects it in the draft", async () => {
    renderWithQueryClient(<Harness instructions />);
    fireEvent.click(screen.getByRole("button", { name: "Market" }));
    fireEvent.click((await screen.findAllByRole("button", { name: "prompts.discover.importOne" }))[0]);
    await waitFor(() => expect(promptsApi.importPromptsBatch).toHaveBeenCalledOnce());
    const [items, strategy] = vi.mocked(promptsApi.importPromptsBatch).mock.calls[0];
    expect(items[0].id).toMatch(/^[\da-f-]{36}$/i);
    expect(strategy).toBe("skip");
    expect(draft().promptId).toBe(items[0].id);
    expect(promptsApi.applyPrompt).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
  });

  it("imports Skill ZIPs without choosing any Agent and selects new IDs", async () => {
    renderWithQueryClient(<Harness />);
    fireEvent.click(screen.getAllByRole("button", { name: "Import" })[1]);
    fireEvent.click(screen.getByRole("button", { name: "Import ZIP" }));
    await waitFor(() => expect(skillsApi.installFromZip).toHaveBeenCalledWith("C:/skills.zip", null));
    await waitFor(() => expect(draft().skillIds).toEqual([skill.id]));
    expect(skillsApi.toggleApp).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
  });

  it("imports local Skills with every application flag disabled", async () => {
    renderWithQueryClient(<Harness />);
    fireEvent.click(screen.getAllByRole("button", { name: "Import" })[1]);
    fireEvent.click(screen.getByRole("button", { name: "Import local Skills" }));
    const dialog = await screen.findByRole("dialog", { name: "skillsPage.import.title" });
    fireEvent.click(within(dialog).getByRole("button", { name: "skillsPage.import.submit" }));
    await waitFor(() => expect(skillsApi.importFromApps).toHaveBeenCalledOnce());
    const payload = vi.mocked(skillsApi.importFromApps).mock.calls[0][0];
    expect(Object.values(payload[0].apps).every((value) => value === false)).toBe(true);
    expect(draft().skillIds).toEqual([skill.id]);
    expect(skillsApi.toggleApp).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
  });

  it("installs from the Skill market into the library and draft only", async () => {
    renderWithQueryClient(<Harness />);
    fireEvent.click(screen.getAllByRole("button", { name: "Market" })[1]);
    fireEvent.click(await screen.findByRole("button", { name: "skillsPage.discover.installAria" }));
    await waitFor(() => expect(skillsApi.installUnified).toHaveBeenCalledWith(expect.objectContaining({ key: "skill" }), null));
    await waitFor(() => expect(draft().skillIds).toEqual([skill.id]));
    expect(screen.queryByRole("button", { name: /skillsPage.installTo.button/ })).not.toBeInTheDocument();
    expect(skillsApi.toggleApp).not.toHaveBeenCalled();
    expect(profilesApi.saveConfig).not.toHaveBeenCalled();
  });
});
