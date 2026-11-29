import { useState } from "react";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import {
  RepoManagerPanel,
  countRepoSkills,
} from "@/components/skills/RepoManagerPanel";
import type { DiscoverableSkill, SkillRepo } from "@/lib/api/skills";
import { hasUnsavedChanges } from "@/lib/unsavedChanges";

function skill(branch: string, name = "s"): DiscoverableSkill {
  return {
    key: `o/r:${name}`,
    name,
    description: "",
    directory: name,
    repoOwner: "o",
    repoName: "r",
    repoBranch: branch,
  };
}

const repo = (branch: string): SkillRepo => ({
  owner: "o",
  name: "r",
  branch,
  enabled: true,
});

// #9273：发现结果记的是实际下载成功的分支，配置的分支可能是 HEAD 或回落前的分支
describe("countRepoSkills", () => {
  it("counts skills resolved from the default-branch sentinel", () => {
    const skills = [skill("main", "a"), skill("main", "b")];
    expect(countRepoSkills(skills, repo("HEAD"))).toBe(2);
    expect(countRepoSkills(skills, repo("head"))).toBe(2);
    expect(countRepoSkills(skills, repo(""))).toBe(2);
    expect(countRepoSkills([skill("master")], repo("HEAD"))).toBe(1);
  });

  it("counts skills when the configured branch fell back to master", () => {
    expect(countRepoSkills([skill("master")], repo("main"))).toBe(1);
  });

  it("does not count skills from a branch discovery could not have used", () => {
    expect(countRepoSkills([skill("feature")], repo("HEAD"))).toBe(0);
    expect(countRepoSkills([skill("dev")], repo("main"))).toBe(0);
    expect(countRepoSkills([skill("dev")], repo("dev"))).toBe(1);
  });
});

describe("RepoManagerPanel", () => {
  it("manages repositories in the content area and preserves the parent page on return", async () => {
    const onSidebarClick = vi.fn();
    const onToggle = vi.fn().mockResolvedValue(undefined);
    let finishAdd!: () => void;
    const onAdd = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finishAdd = resolve;
        }),
    );

    function SkillsShell() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <nav>
            <button onClick={onSidebarClick}>Sidebar navigation</button>
          </nav>
          <main id="content-area">
            <input aria-label="Skill search" defaultValue="pdf" />
            <button onClick={() => setOpen(true)}>Manage repositories</button>
            {open && (
              <RepoManagerPanel
                repos={[repo("main")]}
                skills={[]}
                onAdd={onAdd}
                onRemove={vi.fn()}
                onToggle={onToggle}
                onClose={() => setOpen(false)}
              />
            )}
          </main>
        </>
      );
    }

    render(<SkillsShell />);
    await userEvent.click(
      screen.getByRole("button", { name: "Manage repositories" }),
    );
    const title = within(screen.getByRole("main")).getByRole("heading", {
      name: "skills.repo.title",
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "Sidebar navigation" }),
    );
    expect(onSidebarClick).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("checkbox"));
    expect(onToggle).toHaveBeenCalledWith(repo("main"), false);
    expect(hasUnsavedChanges()).toBe(false);

    await userEvent.type(
      screen.getByLabelText("skills.repo.url"),
      "https://github.com/new/skills",
    );
    await userEvent.type(
      screen.getByLabelText("skills.repo.branch"),
      "develop",
    );
    await userEvent.click(
      screen.getByRole("button", { name: "skills.repo.add" }),
    );
    expect(onAdd).toHaveBeenCalledWith({
      owner: "new",
      name: "skills",
      branch: "develop",
      enabled: true,
    });
    await userEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(title).toBeInTheDocument();

    await act(async () => finishAdd());
    expect(screen.getByLabelText("skills.repo.url")).toHaveValue("");
    await userEvent.click(screen.getByRole("button", { name: "common.back" }));
    await waitFor(() => expect(title).not.toBeInTheDocument());
    expect(screen.getByRole("textbox", { name: "Skill search" })).toHaveValue(
      "pdf",
    );
  });

  it("shows a read failure instead of zero skills", () => {
    render(
      <RepoManagerPanel
        repos={[repo("main")]}
        skills={[]}
        failures={[
          {
            owner: "O",
            name: "R",
            branch: "main",
            error: JSON.stringify({ code: "DOWNLOAD_TIMEOUT" }),
          },
        ]}
        onAdd={vi.fn()}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("skillsPage.repos.readFailed")).toBeInTheDocument();
    expect(
      screen.queryByText("skills.repo.skillCount"),
    ).not.toBeInTheDocument();
  });
});
