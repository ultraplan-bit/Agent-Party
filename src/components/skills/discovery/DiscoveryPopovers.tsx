import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import type {
  DiscoverableSkill,
  SkillRepo,
  SkillRepoFailure,
} from "@/lib/api/skills";
import { skillErrorReason } from "@/lib/errors/skillErrorParser";
import { cn } from "@/lib/utils";
import { CHECKBOX_CLASS } from "@/components/mcp/formBits";
import { countRepoSkills } from "../RepoManagerPanel";
import { repoFailureKey } from "../repoFailures";
import { APP_IDS_WITH } from "@/config/appSpecs";

const POPOVER_CLASS =
  "z-[110] rounded-panel border border-border bg-surface p-1 text-fg-1 shadow-v7-md outline-none";

// ─── 「安装到」控件（单 Agent 页内直接勾选切换；多 Agent 时用弹层多选） ───
export function InstallToPopover({
  label,
  fullLabel,
  visibleAppIds,
  targets,
  onChange,
}: {
  label: string;
  fullLabel: string;
  visibleAppIds: AppId[];
  targets: AppId[];
  onChange: (apps: AppId[]) => void;
}) {
  const { t } = useTranslation();
  const apps = APP_IDS_WITH.skills.filter((app) => visibleAppIds.includes(app));
  if (apps.length === 1) {
    const singleApp = apps[0];
    const enabled = targets.includes(singleApp);
    const appName = APP_DISPLAY_NAME[singleApp];
    return (
      <div className="flex shrink-0 items-center gap-0.5">
        <label className="flex h-7 shrink-0 cursor-pointer items-center gap-2 rounded-control px-2 text-body text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1">
          <input
            type="checkbox"
            className={CHECKBOX_CLASS}
            checked={enabled}
            onChange={(event) =>
              onChange(event.target.checked ? [singleApp] : [])
            }
          />
          <AppGlyph app={singleApp} size={15} badgeClassName="bg-surface" />
          <span className="whitespace-nowrap">
            {t("skillsPage.installTo.enableInApp", { app: appName })}
          </span>
        </label>
        <HelpTip title={t("skillsPage.installTo.singleAppHelpTitle")}>
          {t("skillsPage.installTo.singleAppHelp", { app: appName })}
        </HelpTip>
      </div>
    );
  }
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          title={fullLabel}
          className="min-w-0 shrink pe-2.5"
        >
          <span className="min-w-0 truncate">
            {t("skillsPage.installTo.prefix")}
            {label}
          </span>
          <ChevronDown className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        sideOffset={6}
        collisionPadding={8}
        className={cn(POPOVER_CLASS, "flex w-[280px] flex-col gap-2.5 p-3")}
      >
        <div className="flex items-center gap-0.5">
          <h3 className="m-0 text-caption font-semibold text-fg-2">
            {t("skillsPage.installTo.title")}
          </h3>
          <HelpTip title={t("skillsPage.installTo.helpTitle")}>
            {t("skillsPage.installTo.help")}
          </HelpTip>
        </div>
        <label className="flex cursor-pointer items-center gap-2 text-body">
          <input
            type="checkbox"
            className={CHECKBOX_CLASS}
            checked={targets.length === 0}
            onChange={() => onChange([])}
          />
          {t("skillsPage.installTo.libraryOnly")}
        </label>
        <p className="m-0 text-caption text-fg-2">
          {t("skillsPage.installTo.libraryOnlyHint")}
        </p>
        <div className="grid grid-cols-2 gap-x-3 gap-y-2">
          {apps.map((app) => {
            const checked = targets.includes(app);
            return (
              <label
                key={app}
                className="flex h-6 cursor-pointer items-center gap-2 text-body"
              >
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={checked}
                  onChange={(event) => {
                    const next = event.target.checked
                      ? [...targets, app]
                      : targets.filter((item) => item !== app);
                    onChange(next);
                  }}
                />
                <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
                <span className="truncate">{APP_DISPLAY_NAME[app]}</span>
              </label>
            );
          })}
        </div>
      </PopoverContent>
    </Popover>
  );
}

// ─── 「仓库」弹层：勾掉即停用 ────────────────────────────────────────────
export function RepoPopover({
  repos,
  discoverable,
  failures,
  onToggle,
  onManage,
}: {
  repos: SkillRepo[];
  discoverable: DiscoverableSkill[];
  failures: SkillRepoFailure[];
  onToggle: (repo: SkillRepo, enabled: boolean) => Promise<void>;
  onManage: () => void;
}) {
  const { t } = useTranslation();
  const failureByRepo = new Map(
    failures.map((failure) => [repoFailureKey(failure), failure]),
  );
  const [open, setOpen] = useState(false);
  const enabled = repos.filter((repo) => repo.enabled).length;
  const label =
    enabled === repos.length
      ? t("skillsPage.repos.buttonAll")
      : t("skillsPage.repos.buttonSome", {
          count: enabled,
          total: repos.length,
        });
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="quiet"
          size="compact"
          className="pe-1.5 ps-2.5 text-fg-2"
        >
          {label}
          <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        sideOffset={6}
        collisionPadding={8}
        aria-label={t("skillsPage.repos.popoverAria")}
        className={cn(POPOVER_CLASS, "flex w-[300px] flex-col")}
      >
        <div className="flex max-h-[280px] flex-col overflow-y-auto">
          {repos.map((repo) => {
            const id = `${repo.owner}/${repo.name}`;
            const failure = repo.enabled
              ? failureByRepo.get(repoFailureKey(repo))
              : undefined;
            return (
              <label
                key={id}
                className="flex min-h-8 cursor-pointer items-center gap-2 rounded-control px-2 py-1 transition-colors hover:bg-subtle"
              >
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={repo.enabled}
                  aria-label={t("skillsPage.repos.enableAria", { repo: id })}
                  onChange={(event) =>
                    void onToggle(repo, event.target.checked)
                  }
                />
                <span className="min-w-0 flex-1 truncate font-mono text-caption">
                  {id}
                </span>
                <span className="shrink-0 text-caption text-fg-3">
                  {repo.branch || "main"}
                </span>
                {failure ? (
                  <span
                    className="shrink-0 text-right text-caption text-warning-text"
                    title={skillErrorReason(failure.error, t)}
                  >
                    {t("skillsPage.repos.readFailed")}
                  </span>
                ) : (
                  <span className="w-12 shrink-0 text-right text-caption tabular-nums text-fg-2">
                    {repo.enabled
                      ? countRepoSkills(discoverable, repo)
                      : t("skillsPage.repos.disabledShort")}
                  </span>
                )}
              </label>
            );
          })}
        </div>
        <div aria-hidden="true" className="mx-1.5 my-1 h-px bg-border" />
        <button
          type="button"
          onClick={() => {
            setOpen(false);
            onManage();
          }}
          className="flex h-8 items-center rounded-control px-2.5 text-left text-body transition-colors hover:bg-subtle"
        >
          {t("skillsPage.repos.manage")}
        </button>
      </PopoverContent>
    </Popover>
  );
}
