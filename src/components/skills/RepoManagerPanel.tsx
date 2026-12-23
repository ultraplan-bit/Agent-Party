import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ExternalLink, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { HoverTip } from "@/components/ui/hover-tip";
import { settingsApi } from "@/lib/api";
import {
  RECOMMENDED_SKILL_REPOS,
  toSkillRepo,
  type RecommendedSkillRepo,
} from "@/config/recommendedSkillRepos";
import type {
  DiscoverableSkill,
  SkillRepo,
  SkillRepoFailure,
} from "@/lib/api/skills";
import { skillErrorReason } from "@/lib/errors/skillErrorParser";
import { cn } from "@/lib/utils";
import {
  CHECKBOX_CLASS,
  FieldError,
  LABEL_CLASS,
  MONO_FIELD_CLASS,
} from "@/components/mcp/formBits";
import { repoFailureKey } from "./repoFailures";
import {
  RepoTokenSection,
  type RepoTokenSectionProps,
} from "./RepoTokenSection";
import {
  GITHUB_HOST,
  isInsecureRepoUrl,
  parseRepoUrl,
  repoWebUrl,
} from "./repoUrl";

interface RepoManagerPanelProps {
  repos: SkillRepo[];
  skills: DiscoverableSkill[];
  /** 本次发现没读到的仓库：显示「读取失败」而不是「识别到 0 个」 */
  failures?: SkillRepoFailure[];
  onAdd: (repo: SkillRepo) => Promise<void>;
  onRemove: (owner: string, name: string) => Promise<void>;
  /** 勾掉 = 停用（不参与发现），不删除 */
  onToggle?: (repo: SkillRepo, enabled: boolean) => Promise<void>;
  /** 访问令牌区（读私有仓库用）；不传就不显示 */
  tokens?: Omit<RepoTokenSectionProps, "knownHosts">;
  onClose: () => void;
  presentation?: "page" | "dialog";
}

export { parseRepoUrl };

/**
 * 发现结果里的 `repoBranch` 是实际下载成功的分支，不一定等于配置的分支：
 * 后端依次试「配置分支 → main → master」（`HEAD` / 空串表示默认分支，直接从
 * main 开始试，见 `try_repo_branches`）。所以按同一张候选表匹配，否则配成 HEAD
 * 或默认分支是 master 的仓库会显示 0 个（#9273）。
 */
function resolvableBranches(branch: string | undefined): string[] {
  const configured = branch ?? "";
  const branches =
    configured && configured.toUpperCase() !== "HEAD" ? [configured] : [];
  for (const fallback of ["main", "master"]) {
    if (!branches.includes(fallback)) branches.push(fallback);
  }
  return branches;
}

export function countRepoSkills(skills: DiscoverableSkill[], repo: SkillRepo) {
  const branches = resolvableBranches(repo.branch);
  return skills.filter(
    (skill) =>
      skill.repoOwner === repo.owner &&
      skill.repoName === repo.name &&
      branches.includes(skill.repoBranch || "main"),
  ).length;
}

/** 仓库管理：添加、停用、删除 Skill 仓库。 */
export function RepoManagerPanel({
  repos,
  skills,
  failures = [],
  onAdd,
  onRemove,
  onToggle,
  tokens,
  onClose,
  presentation = "page",
}: RepoManagerPanelProps) {
  const { t } = useTranslation();
  const knownHosts = [
    ...new Set(repos.map((repo) => repo.host || GITHUB_HOST)),
  ];
  const failureByRepo = new Map(
    failures.map((failure) => [repoFailureKey(failure), failure]),
  );
  const [repoUrl, setRepoUrl] = useState("");
  const [branch, setBranch] = useState("");
  const [error, setError] = useState("");
  const [adding, setAdding] = useState(false);
  const [addingRecommended, setAddingRecommended] = useState<string | null>(
    null,
  );
  const [confirmedAmbiguousTree, setConfirmedAmbiguousTree] = useState(false);

  const configuredRepoIds = new Set(
    repos.map((r) => `${r.owner}/${r.name}`.toLowerCase()),
  );

  const handleAddRecommended = async (item: RecommendedSkillRepo) => {
    const id = `${item.owner}/${item.name}`;
    if (addingRecommended || configuredRepoIds.has(id.toLowerCase())) return;
    setAddingRecommended(id);
    setError("");
    try {
      await onAdd(toSkillRepo(item));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("skills.repo.addFailed"));
    } finally {
      setAddingRecommended(null);
    }
  };
  const parsed = parseRepoUrl(repoUrl);
  const tree = parsed?.tree;
  const needsConfirmation = !!tree?.tail && !confirmedAmbiguousTree;

  const handleAdd = async () => {
    setError("");
    if (isInsecureRepoUrl(repoUrl)) {
      setError(t("skills.repo.httpsOnly"));
      return;
    }
    if (!parsed || (tree && !branch.trim())) {
      setError(t("skills.repo.invalidUrl"));
      return;
    }
    if (needsConfirmation || adding) return;
    setAdding(true);
    try {
      await onAdd({
        ...(parsed.host ? { host: parsed.host } : {}),
        owner: parsed.owner,
        name: parsed.name,
        branch: branch.trim() || "main",
        enabled: true,
      });
      setRepoUrl("");
      setBranch("");
      setConfirmedAmbiguousTree(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : t("skills.repo.addFailed"));
    } finally {
      setAdding(false);
    }
  };

  const handleOpenRepo = async (repo: SkillRepo) => {
    try {
      await settingsApi.openExternal(repoWebUrl(repo));
    } catch (err) {
      console.error("Failed to open URL:", err);
    }
  };

  return (
    <FullScreenPanel
      presentation={presentation}
      isOpen
      title={t("skills.repo.title")}
      onClose={() => {
        if (!adding) onClose();
      }}
      contentClassName="mx-auto max-w-[780px]"
    >
      <section
        aria-labelledby="sk-repo-add-title"
        className="flex flex-col gap-3"
      >
        <h3
          id="sk-repo-add-title"
          className="m-0 text-body font-semibold text-fg-1"
        >
          {t("skills.addRepo")}
        </h3>
        <div className="flex flex-col gap-1.5">
          <label htmlFor="sk-repo-url" className={LABEL_CLASS}>
            {t("skills.repo.url")}
          </label>
          <input
            id="sk-repo-url"
            className={MONO_FIELD_CLASS}
            placeholder={t("skills.repo.urlPlaceholder")}
            value={repoUrl}
            aria-invalid={Boolean(error)}
            aria-describedby={error ? "sk-repo-error" : undefined}
            autoComplete="off"
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            disabled={adding}
            onChange={(event) => {
              const next = event.target.value;
              const preview = parseRepoUrl(next)?.tree;
              if (preview && preview.branch !== tree?.branch)
                setBranch(preview.branch);
              else if (!preview && tree && branch === tree.branch)
                setBranch("");
              setRepoUrl(next);
              setConfirmedAmbiguousTree(false);
              setError("");
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") void handleAdd();
            }}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <label htmlFor="sk-repo-branch" className={LABEL_CLASS}>
            {t("skills.repo.branch")}
          </label>
          <input
            id="sk-repo-branch"
            className={MONO_FIELD_CLASS}
            placeholder={t("skills.repo.branchPlaceholder")}
            value={branch}
            autoComplete="off"
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            disabled={adding}
            onChange={(event) => {
              setBranch(event.target.value);
              setConfirmedAmbiguousTree(false);
              setError("");
            }}
          />
        </div>
        {parsed && tree && (
          <div className="space-y-2 rounded-panel border border-border bg-subtle p-3 text-xs leading-relaxed text-fg-2">
            <p className="break-all font-mono font-medium text-fg-1">
              {parsed.owner}/{parsed.name} · {branch.trim()}
            </p>
            <p>{t("skills.repo.scopeDetail")}</p>
            {tree.tail && (
              <label className="flex items-start gap-2 text-fg-1">
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={confirmedAmbiguousTree}
                  disabled={adding || !branch.trim()}
                  onChange={(event) =>
                    setConfirmedAmbiguousTree(event.target.checked)
                  }
                />
                {t("skills.repo.confirmBranch")}
              </label>
            )}
          </div>
        )}
        {error && <FieldError id="sk-repo-error">{error}</FieldError>}
        <Button
          type="button"
          variant="neutral"
          size="regular"
          className="self-start"
          disabled={adding || needsConfirmation || (!!tree && !branch.trim())}
          onClick={() => void handleAdd()}
        >
          <Plus className="h-4 w-4" strokeWidth={2} />
          {t("skills.repo.add")}
        </Button>
      </section>

      <section
        aria-labelledby="sk-repo-list-title"
        className="flex flex-col gap-2"
      >
        <h3
          id="sk-repo-list-title"
          className="m-0 text-body font-semibold text-fg-1"
        >
          {t("skills.repo.list")}
        </h3>
        {repos.length === 0 ? (
          <p className="m-0 rounded-panel border border-border px-4 py-6 text-center text-body text-fg-2">
            {t("skills.repo.empty")}
          </p>
        ) : (
          <ul className="m-0 list-none rounded-panel border border-border p-0">
            {repos.map((repo, index) => {
              const id = `${repo.owner}/${repo.name}`;
              const checkboxId = `sk-repo-manage-${index}`;
              const failure = failureByRepo.get(repoFailureKey(repo));
              return (
                <li
                  key={id}
                  className={cn(
                    "flex min-h-12 items-center gap-2.5 py-1.5 pe-2 ps-3.5",
                    index > 0 && "border-t border-border",
                  )}
                >
                  {onToggle && (
                    <input
                      id={checkboxId}
                      type="checkbox"
                      className={CHECKBOX_CLASS}
                      checked={repo.enabled}
                      aria-label={t("skillsPage.repos.enableAria", {
                        repo: id,
                      })}
                      onChange={(event) =>
                        void onToggle(repo, event.target.checked)
                      }
                    />
                  )}
                  <div className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-mono text-caption text-fg-1">
                      {id}
                    </span>
                    <span className="text-caption text-fg-2">
                      {repo.host && repo.host !== GITHUB_HOST
                        ? `${repo.host} · `
                        : ""}
                      {repo.branch || "main"}
                      {" · "}
                      {!repo.enabled ? (
                        t("skillsPage.repos.disabled")
                      ) : failure ? (
                        <span
                          className="text-warning-text"
                          title={skillErrorReason(failure.error, t)}
                        >
                          {t("skillsPage.repos.readFailed")}
                        </span>
                      ) : (
                        t("skills.repo.skillCount", {
                          count: countRepoSkills(skills, repo),
                        })
                      )}
                    </span>
                  </div>
                  <HoverTip content={t("common.view")}>
                    <Button
                      type="button"
                      variant="quiet"
                      size="icon-compact"
                      aria-label={t("skillsPage.repos.openAria", {
                        repo: id,
                      })}
                      onClick={() => void handleOpenRepo(repo)}
                    >
                      <ExternalLink className="h-4 w-4" strokeWidth={1.5} />
                    </Button>
                  </HoverTip>
                  <HoverTip content={t("common.delete")}>
                    <Button
                      type="button"
                      variant="quiet"
                      size="icon-compact"
                      aria-label={t("skillsPage.repos.removeAria", {
                        repo: id,
                      })}
                      className="hover:text-danger-text"
                      onClick={() => void onRemove(repo.owner, repo.name)}
                    >
                      <Trash2 className="h-4 w-4" strokeWidth={1.5} />
                    </Button>
                  </HoverTip>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <section
        aria-labelledby="sk-repo-recommended-title"
        className="flex flex-col gap-2"
      >
        <div className="flex flex-col gap-0.5">
          <h3
            id="sk-repo-recommended-title"
            className="m-0 text-body font-semibold text-fg-1"
          >
            {t("skills.repo.recommendedTitle", {
              defaultValue: "Recommended official repositories",
            })}
          </h3>
          <p className="m-0 text-caption text-fg-2">
            {t("skills.repo.recommendedHint", {
              defaultValue:
                "Add curated official and community SKILL.md repositories on demand.",
            })}
          </p>
        </div>
        <ul className="m-0 list-none rounded-panel border border-border p-0">
          {RECOMMENDED_SKILL_REPOS.map((item, index) => {
            const id = `${item.owner}/${item.name}`;
            const alreadyAdded = configuredRepoIds.has(id.toLowerCase());
            const busy = addingRecommended === id;
            return (
              <li
                key={id}
                className={cn(
                  "flex min-h-12 items-center gap-2.5 py-2 pe-2.5 ps-3.5",
                  index > 0 && "border-t border-border",
                )}
              >
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate font-mono text-caption font-medium text-fg-1">
                    {id}
                  </span>
                  <span className="truncate text-caption text-fg-2">
                    {t(item.descriptionKey, {
                      defaultValue: item.fallbackDescription,
                    })}
                  </span>
                </div>
                <HoverTip content={t("common.view")}>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    aria-label={t("skillsPage.repos.openAria", { repo: id })}
                    onClick={() =>
                      void settingsApi
                        .openExternal(`https://github.com/${id}`)
                        .catch(() => undefined)
                    }
                  >
                    <ExternalLink className="h-4 w-4" strokeWidth={1.5} />
                  </Button>
                </HoverTip>
                {alreadyAdded ? (
                  <span className="inline-flex h-7 items-center gap-1 rounded-full bg-success-soft px-2.5 text-badge font-medium text-success-text">
                    <Check className="h-3 w-3" aria-hidden="true" />
                    {t("skills.repo.added", { defaultValue: "Added" })}
                  </span>
                ) : (
                  <Button
                    type="button"
                    variant="neutral"
                    size="compact"
                    aria-label={t("skills.repo.addRecommendedAria", {
                      repo: id,
                      defaultValue: `Add ${id}`,
                    })}
                    disabled={busy || Boolean(addingRecommended)}
                    onClick={() => void handleAddRecommended(item)}
                  >
                    <Plus className="h-3.5 w-3.5" strokeWidth={2} />
                    {busy ? t("common.loading") : t("skills.repo.add")}
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
      </section>

      {tokens && <RepoTokenSection {...tokens} knownHosts={knownHosts} />}
    </FullScreenPanel>
  );
}
