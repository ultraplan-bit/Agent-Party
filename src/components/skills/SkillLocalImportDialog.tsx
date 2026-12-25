import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import type {
  LocalScannedSkill,
  LocalSkillImportItem,
  SkillApps,
} from "@/lib/api/skills";
import { cn } from "@/lib/utils";
import { MatrixSearch, NeutralBadge } from "@/components/mcp/AppMatrix";
import {
  CHECKBOX_CLASS,
  MiniSegmented,
  V7Dialog,
} from "@/components/mcp/formBits";
import { APP_IDS_WITH } from "@/config/appSpecs";

/** Pi 与 Oh My Pi 的启用状态由各自原生 skills 目录决定，导入时不勾选 */
const NATIVE_DIR_APPS: AppId[] = ["pi", "omp"];
const IMPORT_APP_IDS = APP_IDS_WITH.skills.filter(
  (app) => !NATIVE_DIR_APPS.includes(app),
);

interface SkillLocalImportDialogProps {
  folderPath: string;
  skills: LocalScannedSkill[];
  visibleAppIds: AppId[];
  defaultApps?: AppId[];
  libraryOnly?: boolean;
  isImporting: boolean;
  onImport: (items: LocalSkillImportItem[]) => void;
  onClose: () => void;
}

function buildSkillApps(selected: Set<AppId>): SkillApps {
  return {
    claude: selected.has("claude"),
    codex: selected.has("codex"),
    gemini: selected.has("gemini"),
    grokbuild: selected.has("grokbuild"),
    opencode: selected.has("opencode"),
    openclaw: false,
    hermes: selected.has("hermes"),
    pi: false,
    omp: false,
    mcode: selected.has("mcode"),
    kimi: selected.has("kimi"),
    dsh: selected.has("dsh"),
    workbuddy: selected.has("workbuddy"),
    codebuddy: selected.has("codebuddy"),
    agy: selected.has("agy"),
    copilot: selected.has("copilot"),
  };
}

/**
 * 「从本地文件夹导入 Skills」弹窗：展示扫描出的 Skill 列表（单目录 / Agent 目录 / 项目目录），
 * 支持搜索、同名跳过或覆盖（覆盖前自动备份）、以及选择启用到的应用。
 */
export function SkillLocalImportDialog({
  folderPath,
  skills,
  visibleAppIds,
  defaultApps = [],
  libraryOnly = false,
  isImporting,
  onImport,
  onClose,
}: SkillLocalImportDialogProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Set<string>>(() => {
    const initial = new Set<string>();
    for (const skill of skills) {
      if (!skill.alreadyInstalled) initial.add(skill.path);
    }
    return initial;
  });
  const [overwritePaths, setOverwritePaths] = useState<Set<string>>(
    () => new Set(),
  );

  const appChoices = IMPORT_APP_IDS.filter(
    (app) => !libraryOnly && visibleAppIds.includes(app),
  );
  const [apps, setApps] = useState<Set<AppId>>(
    () =>
      new Set(
        defaultApps.filter((app) => (appChoices as AppId[]).includes(app)),
      ),
  );

  const normalized = query.trim().toLowerCase();
  const visible = skills.filter(
    (skill) =>
      !normalized ||
      [skill.name, skill.directory, skill.sourceLabel, skill.description ?? ""].some(
        (value) => value.toLowerCase().includes(normalized),
      ),
  );

  const toggle = (path: string, checked: boolean, exists: boolean) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (checked) next.add(path);
      else next.delete(path);
      return next;
    });
    if (exists) {
      setOverwritePaths((prev) => {
        const next = new Set(prev);
        if (checked) next.add(path);
        else next.delete(path);
        return next;
      });
    }
  };

  const selectAll = () => {
    const next = new Set<string>();
    const nextOver = new Set<string>(overwritePaths);
    for (const skill of skills) {
      if (!skill.alreadyInstalled) next.add(skill.path);
    }
    if (next.size === 0) {
      for (const skill of skills) {
        next.add(skill.path);
        if (skill.alreadyInstalled) nextOver.add(skill.path);
      }
      setOverwritePaths(nextOver);
    }
    setSelected(next);
  };

  const selectNone = () => {
    setSelected(new Set());
    setOverwritePaths(new Set());
  };

  const chosen = skills.filter((skill) => selected.has(skill.path));
  const overwriteCount = chosen.filter(
    (skill) => skill.alreadyInstalled && overwritePaths.has(skill.path),
  ).length;
  const newCount = chosen.length - overwriteCount;

  const submit = () => {
    const enabledSet = new Set<AppId>(appChoices.filter((app) => apps.has(app)));
    const skillApps = buildSkillApps(enabledSet);
    onImport(
      chosen.map((skill) => ({
        sourcePath: skill.path,
        directory: skill.directory,
        overwrite: skill.alreadyInstalled && overwritePaths.has(skill.path),
        apps: skillApps,
      })),
    );
  };

  return (
    <V7Dialog
      open
      width={600}
      onOpenChange={(open) => {
        if (!open && !isImporting) onClose();
      }}
    >
      <div className="flex shrink-0 flex-col gap-1">
        <DialogTitle className="text-section">
          {t("skillsPage.localImport.title")}
        </DialogTitle>
        <DialogDescription className="truncate text-caption text-fg-2" title={folderPath}>
          {t("skillsPage.localImport.lead", {
            count: skills.length,
            path: folderPath,
          })}
        </DialogDescription>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <MatrixSearch
          className="flex-1"
          value={query}
          onValueChange={setQuery}
          placeholder={t("skillsPage.import.searchPlaceholder")}
          ariaLabel={t("skillsPage.import.searchAria")}
        />
        <Button type="button" variant="quiet" size="compact" onClick={selectAll}>
          {t("skillsPage.import.selectAll")}
        </Button>
        <Button type="button" variant="quiet" size="compact" onClick={selectNone}>
          {t("skillsPage.import.selectNone")}
        </Button>
      </div>

      <ul className="m-0 max-h-[240px] min-h-0 list-none overflow-y-auto rounded-panel border border-border p-0">
        {visible.map((skill, index) => {
          const id = `sk-local-imp-${index}`;
          const isChecked = selected.has(skill.path);
          const isOver = skill.alreadyInstalled && overwritePaths.has(skill.path);
          const showDir =
            skill.directory.toLowerCase() !== skill.name.toLowerCase();
          return (
            <li
              key={skill.path}
              className={cn(
                "flex items-center gap-2.5 py-2 pe-3 ps-3.5",
                index > 0 && "border-t border-border",
              )}
            >
              <input
                id={id}
                type="checkbox"
                className={CHECKBOX_CLASS}
                checked={isChecked}
                onChange={(event) =>
                  toggle(skill.path, event.target.checked, skill.alreadyInstalled)
                }
              />
              <label htmlFor={id} className="flex min-w-0 flex-1 flex-col">
                <span className="flex min-w-0 items-center gap-1.5">
                  <span className="truncate text-body font-medium">
                    {skill.name}
                  </span>
                  {showDir && (
                    <span className="truncate font-mono text-caption text-fg-3">
                      {skill.directory}
                    </span>
                  )}
                  <NeutralBadge mono>{skill.sourceLabel}</NeutralBadge>
                </span>
                {skill.description && (
                  <span className="truncate text-caption text-fg-2" title={skill.path}>
                    {skill.description}
                  </span>
                )}
              </label>
              {skill.alreadyInstalled ? (
                <MiniSegmented
                  label={t("mcpPage.drawer.batchExistsGroup", {
                    name: skill.name,
                  })}
                  items={[
                    { value: "skip", label: t("mcpPage.drawer.batchSkip") },
                    { value: "over", label: t("mcpPage.drawer.batchOverwrite") },
                  ]}
                  value={isChecked && isOver ? "over" : "skip"}
                  onValueChange={(value) => {
                    toggle(skill.path, value === "over", true);
                  }}
                />
              ) : (
                <span className="shrink-0 whitespace-nowrap text-caption text-fg-3">
                  {t("mcpPage.drawer.batchNew")}
                </span>
              )}
            </li>
          );
        })}
      </ul>

      {!libraryOnly && appChoices.length > 0 && (
        <section className="flex shrink-0 flex-col gap-2">
          <div className="flex items-baseline justify-between gap-2">
            <h3 className="m-0 text-body font-semibold">
              {t("skillsPage.import.appsTitle")}
            </h3>
            <span className="text-caption text-fg-3">
              {t("mcpPage.localImport.appsHint")}
            </span>
          </div>
          <div className="grid grid-cols-2 gap-x-4 gap-y-2">
            {appChoices.map((app) => (
              <label
                key={app}
                className="flex h-6 cursor-pointer items-center gap-2 text-body"
              >
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={apps.has(app)}
                  onChange={(event) =>
                    setApps((prev) => {
                      const next = new Set(prev);
                      if (event.target.checked) next.add(app);
                      else next.delete(app);
                      return next;
                    })
                  }
                />
                <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
                <span className="truncate">{APP_DISPLAY_NAME[app]}</span>
              </label>
            ))}
          </div>
        </section>
      )}

      <div className="flex shrink-0 justify-end gap-2 pt-1">
        <Button
          type="button"
          variant="neutral"
          size="regular"
          disabled={isImporting}
          onClick={onClose}
        >
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          variant="solid"
          size="regular"
          disabled={chosen.length === 0 || isImporting}
          onClick={submit}
        >
          {overwriteCount > 0
            ? t("skillsPage.localImport.submitReplace", {
                count: newCount,
                replaced: overwriteCount,
              })
            : t("skillsPage.import.submit", { count: chosen.length })}
        </Button>
      </div>
    </V7Dialog>
  );
}
