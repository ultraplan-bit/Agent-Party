import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ResourceTagEditor,
  ResourceTagFilterBar,
  collectTagCounts,
  matchesSelectedTags,
  normalizeTags,
} from "@/components/resources/ResourceTagFilterBar";
import { filterPromptEntries } from "@/components/prompts/PromptLibrary";
import { ResourceTagsDialog } from "@/components/resources/ResourceTagsDialog";
import {
  BatchResourceTagsDialog,
  applyBatchTagOperation,
} from "@/components/resources/BatchResourceTagsDialog";
import { ProfileResourcesSection } from "@/components/profiles/sections/ProfileResourcesSection";
import type { Profile, ProfileConfig } from "@/lib/api/profiles";

describe("ResourceTag helpers", () => {
  it("normalizes, counts, and matches multi-tag selections", () => {
    expect(normalizeTags([" frontend ", "", "docs", "frontend"])).toEqual([
      "frontend",
      "docs",
    ]);
    expect(
      collectTagCounts([
        { tags: ["docs", "frontend"] },
        { tags: ["frontend", "backend"] },
        { tags: [] },
      ]),
    ).toEqual([
      { tag: "backend", count: 1 },
      { tag: "docs", count: 1 },
      { tag: "frontend", count: 2 },
    ]);
    expect(matchesSelectedTags(["docs"], [])).toBe(true);
    expect(matchesSelectedTags(["docs"], ["frontend"])).toBe(false);
    expect(matchesSelectedTags(["docs"], ["frontend", "docs"])).toBe(true);
  });
});

describe("ResourceTagEditor", () => {
  it("always exposes a visible add/edit button", () => {
    const onEditTags = vi.fn();
    const { rerender } = render(
      <ResourceTagEditor tags={[]} onEditTags={onEditTags} />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.addTags" }),
    );
    expect(onEditTags).toHaveBeenCalledTimes(1);

    rerender(<ResourceTagEditor tags={["docs"]} onEditTags={onEditTags} />);
    expect(screen.getByText("docs")).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.editTags" }),
    );
    expect(onEditTags).toHaveBeenCalledTimes(2);
  });
});

describe("filterPromptEntries", () => {
  const entries = [
    ["a", { id: "a", name: "Alpha", content: "one", tags: ["docs"] }],
    ["b", { id: "b", name: "Beta", content: "two", tags: ["frontend"] }],
  ] as Array<
    [string, { id: string; name: string; content: string; tags: string[] }]
  >;

  it("filters by selected tags and searches tag names", () => {
    expect(
      filterPromptEntries(entries, "", ["docs"]).map(([id]) => id),
    ).toEqual(["a"]);
    expect(
      filterPromptEntries(entries, "frontend", []).map(([id]) => id),
    ).toEqual(["b"]);
  });
});

describe("ResourceTagFilterBar", () => {
  it("filters by multiple tags and invokes quick enable/disable actions", () => {
    const onToggleTag = vi.fn();
    const onClearTags = vi.fn();
    const onEnableAll = vi.fn();
    const onDisableAll = vi.fn();

    const { rerender } = render(
      <ResourceTagFilterBar
        tags={[
          { tag: "docs", count: 2 },
          { tag: "frontend", count: 3 },
        ]}
        selectedTags={[]}
        onToggleTag={onToggleTag}
        onClearTags={onClearTags}
        onEnableAll={onEnableAll}
        onDisableAll={onDisableAll}
      />,
    );

    // Quick actions stay hidden until at least one tag is selected
    expect(
      screen.queryByRole("button", { name: "resourceTags.enableMatched" }),
    ).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /docs/ }));
    expect(onToggleTag).toHaveBeenCalledWith("docs");

    rerender(
      <ResourceTagFilterBar
        tags={[
          { tag: "docs", count: 2 },
          { tag: "frontend", count: 3 },
        ]}
        selectedTags={["docs"]}
        onToggleTag={onToggleTag}
        onClearTags={onClearTags}
        onEnableAll={onEnableAll}
        onDisableAll={onDisableAll}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.enableMatched" }),
    );
    expect(onEnableAll).toHaveBeenCalledTimes(1);

    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.disableMatched" }),
    );
    expect(onDisableAll).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "resourceTags.clear" }));
    expect(onClearTags).toHaveBeenCalledTimes(1);
  });
});

describe("ResourceTagsDialog", () => {
  it("adds typed tags, toggles existing suggestions, and commits uncommitted input on save", () => {
    const onSave = vi.fn();
    render(
      <ResourceTagsDialog
        open
        resourceName="React Skill"
        initialTags={["frontend"]}
        suggestedTags={["frontend", "docs", "testing"]}
        onSave={onSave}
        onClose={vi.fn()}
      />,
    );

    // Toggle suggested tag "docs"
    fireEvent.click(screen.getByRole("button", { name: "docs" }));

    // Type comma-separated tags and save directly without pressing Enter
    const input = screen.getByLabelText("resourceTags.addInputLabel");
    fireEvent.change(input, { target: { value: "ui, perf" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    expect(onSave).toHaveBeenCalledWith(["frontend", "docs", "ui", "perf"]);
  });

  it("preserves in-progress tags and draft when parent re-renders with a fresh empty initialTags array", () => {
    const onSave = vi.fn();
    const { rerender } = render(
      <ResourceTagsDialog
        open
        resourceName="pptx"
        initialTags={[]}
        suggestedTags={["docs"]}
        onSave={onSave}
        onClose={vi.fn()}
      />,
    );

    const input = screen.getByLabelText("resourceTags.addInputLabel");
    fireEvent.change(input, { target: { value: "office" } });
    fireEvent.click(screen.getByRole("button", { name: "common.add" }));
    fireEvent.change(input, { target: { value: "slides" } });

    // Simulate parent re-render passing a brand-new `[]` reference (e.g. `skill.tags ?? []`)
    rerender(
      <ResourceTagsDialog
        open
        resourceName="pptx"
        initialTags={[]}
        suggestedTags={["docs"]}
        onSave={onSave}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("office")).toBeInTheDocument();
    expect((input as HTMLInputElement).value).toBe("slides");

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(onSave).toHaveBeenCalledWith(["office", "slides"]);
  });
});

describe("ProfileResourcesSection tag filtering & batch select", () => {
  function Harness() {
    const [config, setConfig] = useState<ProfileConfig>({
      providerId: "p1",
      model: "",
      modelSettings: {},
      modelCatalog: null,
      mcpIds: [],
      skillIds: [],
      promptId: null,
    });
    const [search, setSearch] = useState("");
    const profile: Profile = {
      id: "prof-1",
      name: "Work",
      target: "global",
      createdAt: 1,
      updatedAt: 1,
      payload: {
        providers: { claude: "p1", codex: null, "claude-desktop": null },
        mcp: { claude: [], codex: null, "claude-desktop": null },
        skills: { claude: [], codex: null, "claude-desktop": null },
        prompts: { claude: null, codex: null, "claude-desktop": null },
      },
    };
    return (
      <>
        <div data-testid="selected-mcps">{config.mcpIds.join(",")}</div>
        <ProfileResourcesSection
          hidden={false}
          profile={profile}
          scope="claude"
          project={false}
          config={config}
          setConfig={setConfig}
          resourceSearch={search}
          setResourceSearch={setSearch}
          resources={[
            {
              key: "mcpIds",
              kind: "mcp",
              label: "MCP",
              available: [
                { id: "m1", name: "Context7", tags: ["docs"] },
                { id: "m2", name: "Fetch", tags: ["docs", "web"] },
                { id: "m3", name: "Postgres", tags: ["db"] },
              ],
            },
          ]}
          toggleResource={(key, id, checked) =>
            setConfig((current) => ({
              ...current,
              [key]: checked
                ? [...new Set([...current[key], id])]
                : current[key].filter((item) => item !== id),
            }))
          }
        />
      </>
    );
  }

  it("filters resources by tag and selects/deselects all matched resources in one click", () => {
    render(<Harness />);

    expect(screen.getByText("Postgres")).toBeInTheDocument();

    // Filter by "docs"
    fireEvent.click(screen.getByRole("button", { name: /^docs\s*2$/ }));
    expect(screen.getByText("Context7")).toBeInTheDocument();
    expect(screen.getByText("Fetch")).toBeInTheDocument();
    expect(screen.queryByText("Postgres")).toBeNull();

    // One-click select matching
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.selectMatchedCount" }),
    );
    expect(screen.getByTestId("selected-mcps").textContent).toBe("m1,m2");

    // One-click deselect matching
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.deselectMatchedCount" }),
    );
    expect(screen.getByTestId("selected-mcps").textContent).toBe("");
  });
});

describe("BatchResourceTagsDialog & applyBatchTagOperation", () => {
  it("computes batch add and remove tag updates deterministically", () => {
    expect(
      applyBatchTagOperation(["docs", "web"], "add", ["web", "api"]),
    ).toEqual({
      nextTags: ["docs", "web", "api"],
      changed: true,
    });
    expect(applyBatchTagOperation(["docs"], "add", ["docs"])).toEqual({
      nextTags: ["docs"],
      changed: false,
    });
    expect(
      applyBatchTagOperation(["docs", "web", "api"], "remove", ["web", "none"]),
    ).toEqual({
      nextTags: ["docs", "api"],
      changed: true,
    });
    expect(applyBatchTagOperation(["docs"], "remove", ["missing"])).toEqual({
      nextTags: ["docs"],
      changed: false,
    });
  });

  it("supports batch adding and batch removing tags via dialog", () => {
    const onApply = vi.fn();
    render(
      <BatchResourceTagsDialog
        open
        selectedCount={2}
        selectedItemsTags={[["docs", "web"], ["docs"]]}
        suggestedTags={["docs", "web", "backend"]}
        onApply={onApply}
        onClose={vi.fn()}
      />,
    );

    // Add mode: pick suggestion + type new tag
    fireEvent.click(screen.getByRole("button", { name: "backend" }));
    fireEvent.change(screen.getByLabelText("resourceTags.addInputLabel"), {
      target: { value: "core" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.batchAddSubmit" }),
    );
    expect(onApply).toHaveBeenCalledWith("add", ["backend", "core"]);

    // Switch to remove mode and remove "docs"
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.batchRemoveTab" }),
    );
    fireEvent.click(screen.getByRole("button", { name: /^docs\s*2$/ }));
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.batchRemoveSubmit" }),
    );
    expect(onApply).toHaveBeenLastCalledWith("remove", ["docs"]);
  });

  it("exposes one-click select all tagged items in ResourceTagFilterBar", () => {
    const onSelectMatched = vi.fn();
    render(
      <ResourceTagFilterBar
        tags={[{ tag: "docs", count: 2 }]}
        selectedTags={["docs"]}
        onToggleTag={vi.fn()}
        onClearTags={vi.fn()}
        matchedCount={2}
        onSelectMatched={onSelectMatched}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.selectAllTagged" }),
    );
    expect(onSelectMatched).toHaveBeenCalledTimes(1);
  });
});
