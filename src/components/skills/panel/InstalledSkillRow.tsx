import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowUpCircle,
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  Loader2,
  MoreHorizontal,
  Tag,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  PointerContextMenu,
  type ContextMenuItemDef,
  type ContextMenuPosition,
} from "@/components/ui/pointer-context-menu";
import { Switch } from "@/components/ui/switch";
import { useCopyFeedback } from "@/hooks/useCopyFeedback";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { ResourceTagEditor } from "@/components/resources/ResourceTagFilterBar";
import { type InstalledSkill } from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import type { AppIdWith } from "@/config/appSpecs";
import { cn } from "@/lib/utils";
import { WriteFailure, failKey } from "./types";
interface InstalledRowProps {
  skill: InstalledSkill;
  first: boolean;
  agentApp?: AppIdWith<"skills">;
  libraryOnly?: boolean;
  appIds: AppId[];
  batchMode: boolean;
  checked: boolean;
  hasUpdate: boolean;
  missing?: boolean;
  isUpdating: boolean;
  highlighted: boolean;
  /** 闪烁结束后清掉，下次跳到同一行还能再闪 */
  onHighlightDone: () => void;
  fails: Record<string, WriteFailure>;
  disabled: boolean;
  sourceText: string;
  onPick: (checked: boolean, shiftKey?: boolean) => void;
  onToggleAgent?: (enabled: boolean) => void;
  onUsage: () => void;
  onOpenSource: () => void;
  onFixSync: () => void;
  onUpdate: () => void;
  onOpenDocs: () => void;
  onCopyName: () => void;
  onOpenDir: () => void;
  activeTags?: string[];
  onToggleTag?: (tag: string) => void;
  onEditTags: () => void;
  onUninstall: () => void;
}

export function InstalledRow({
  skill,
  first,
  agentApp,
  libraryOnly = false,
  appIds,
  batchMode,
  checked,
  hasUpdate,
  missing = false,
  isUpdating,
  highlighted,
  onHighlightDone,
  fails,
  disabled,
  sourceText,
  onPick,
  onToggleAgent,
  onUsage,
  onOpenSource,
  onFixSync,
  onUpdate,
  onOpenDocs,
  onCopyName,
  onOpenDir,
  activeTags = [],
  onToggleTag,
  onEditTags,
  onUninstall,
}: InstalledRowProps) {
  const { t } = useTranslation();
  const { copied, markCopied } = useCopyFeedback();
  const [contextPos, setContextPos] = useState<ContextMenuPosition | null>(null);
  const failedApp = appIds.find((app) => fails[failKey(skill.id, app)]);
  const failure = failedApp ? fails[failKey(skill.id, failedApp)] : undefined;
  const failId = `sk-fail-${skill.id}`;
  const hasRepo = Boolean(skill.repoOwner && skill.repoName);

  const handleCopyNameClick = () => {
    markCopied();
    onCopyName();
  };

  const contextItems = useMemo<ContextMenuItemDef[]>(() => {
    const items: ContextMenuItemDef[] = [];
    if (hasUpdate) {
      items.push({
        key: "update",
        label: t("skills.update"),
        icon: <ArrowUpCircle className="h-3.5 w-3.5" />,
        disabled: disabled || isUpdating,
        onSelect: onUpdate,
      });
    }
    if (agentApp && onToggleAgent) {
      const enabled = Boolean(skill.apps[agentApp]);
      items.push({
        key: "toggle",
        label: enabled
          ? t("resourceUsage.disableGlobal")
          : t("resourceUsage.enableGlobal"),
        disabled,
        onSelect: () => onToggleAgent(!enabled),
      });
    }
    items.push(
      {
        key: "copy",
        label: t("common.copy"),
        icon: <Copy className="h-3.5 w-3.5" />,
        onSelect: handleCopyNameClick,
      },
      {
        key: "tags",
        label: t("resourceTags.editTags"),
        icon: <Tag className="h-3.5 w-3.5" />,
        disabled,
        onSelect: onEditTags,
      },
    );
    if (skill.readmeUrl || hasRepo) {
      items.push({
        key: "docs",
        label: t("mcpPage.openDocs"),
        icon: <ExternalLink className="h-3.5 w-3.5" />,
        onSelect: onOpenDocs,
      });
    }
    items.push(
      {
        key: "dir",
        label: t("skillsPage.openDir"),
        icon: <FolderOpen className="h-3.5 w-3.5" />,
        onSelect: onOpenDir,
      },
      { key: "sep-del", type: "separator" },
      {
        key: "uninstall",
        label: t("skillsPage.uninstallEllipsis"),
        icon: <Trash2 className="h-3.5 w-3.5" />,
        danger: true,
        disabled,
        onSelect: onUninstall,
      },
    );
    return items;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    hasUpdate,
    disabled,
    isUpdating,
    agentApp,
    skill.apps,
    skill.readmeUrl,
    hasRepo,
    t,
  ]);

  return (
    <li
      id={`sk-row-${skill.id}`}
      tabIndex={-1}
      onContextMenu={(event) => {
        const target = event.target as HTMLElement | null;
        if (target?.closest("input, textarea")) return;
        event.preventDefault();
        setContextPos({ x: event.clientX, y: event.clientY });
      }}
      className={cn(
        "group relative flex min-h-14 items-center py-1.5 pe-2 outline-none transition-colors duration-150 hover:bg-subtle",
        !first && "border-t border-border",
        contextPos && "bg-subtle",
        // 黄色垫在内容下面的一层，靠它的透明度闪
        highlighted &&
          "isolate before:pointer-events-none before:absolute before:inset-0 before:-z-10 before:bg-warning-soft before:opacity-0 before:content-[''] before:animate-row-flash motion-reduce:before:animate-row-fade",
      )}
      onAnimationEnd={(event) => {
        if (highlighted && event.target === event.currentTarget) {
          onHighlightDone();
        }
      }}
    >
      <div
        className={cn(
          "flex min-w-0 flex-1 items-center self-stretch bg-surface ps-2 transition-colors duration-150 group-hover:bg-subtle",
          highlighted &&
            "isolate before:pointer-events-none before:absolute before:inset-0 before:-z-10 before:bg-warning-soft before:opacity-0 before:content-[''] before:animate-row-flash motion-reduce:before:animate-row-fade",
        )}
      >
        {batchMode && (
          <span className="flex w-6 shrink-0 justify-center">
            <input
              type="checkbox"
              className="ui-checkbox"
              disabled={disabled}
              aria-label={t("skillsPage.selectAria", { name: skill.name })}
              checked={checked}
              onClick={(event) => {
                if (event.shiftKey) {
                  event.preventDefault();
                  onPick(!checked, true);
                }
              }}
              onChange={(event) => onPick(event.target.checked, false)}
            />
          </span>
        )}
        <div className="ms-2 flex min-w-0 flex-1 flex-col pe-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <button
              type="button"
              onClick={handleCopyNameClick}
              className="inline-flex min-w-0 cursor-copy items-center gap-1 truncate text-start text-body font-medium hover:text-fg-1 hover:underline hover:underline-offset-[3px]"
            >
              <span className="truncate">{skill.name}</span>
              {copied && (
                <Check
                  aria-hidden="true"
                  className="h-3.5 w-3.5 shrink-0 text-success-text animate-in zoom-in-75 duration-150"
                  strokeWidth={2.25}
                />
              )}
            </button>
            {hasRepo ? (
              <button
                type="button"
                onClick={onOpenSource}
                title={sourceText}
                className="min-w-0 shrink truncate font-mono text-caption text-fg-3 hover:text-fg-1 hover:underline hover:underline-offset-[3px]"
              >
                {sourceText}
              </button>
            ) : (
              <span className="shrink-0 text-caption text-fg-3">
                {sourceText}
              </span>
            )}
            {missing && (
              <span className="shrink-0 rounded-full bg-warning-soft px-1.5 py-0.5 text-[11px] font-medium text-warning-text">
                {t("skillsPage.missing.badge")}
              </span>
            )}
            {/* 「可更新」本身就是更新按钮，不用再去「⋯」里找 */}
            {hasUpdate && (
              <HoverTip content={t("skills.update")}>
                <button
                  type="button"
                  aria-label={t("skillsPage.rowUpdateAria", {
                    name: skill.name,
                  })}
                  disabled={disabled || isUpdating}
                  onClick={onUpdate}
                  className="inline-flex h-[18px] shrink-0 items-center gap-0.5 whitespace-nowrap rounded-full border border-transparent bg-warning-soft px-1.5 text-badge font-medium text-warning-text transition-colors duration-150 hover:border-warning focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-60"
                >
                  {isUpdating ? (
                    <Loader2 className="h-3 w-3 animate-spin" />
                  ) : (
                    <ArrowUpCircle className="h-3 w-3" strokeWidth={2} />
                  )}
                  {t("skills.updateAvailable")}
                </button>
              </HoverTip>
            )}
            <ResourceTagEditor
              tags={skill.tags}
              activeTags={activeTags}
              onToggleTag={onToggleTag}
              onEditTags={onEditTags}
              disabled={disabled}
              className="shrink-0"
            />
          </div>
          {/* 写入失败时整行第二行换成失败原因：接在描述后面会先被截掉 */}
          {failure && failedApp ? (
            <div className="flex min-w-0 whitespace-nowrap text-caption text-warning-text">
              <span
                id={failId}
                className="min-w-0 truncate"
                title={failure.error}
              >
                {t("skillsPage.rowFail", {
                  app: APP_DISPLAY_NAME[failedApp],
                  error: failure.error,
                })}
              </span>
              <span aria-hidden="true" className="shrink-0">
                &nbsp;·&nbsp;
              </span>
              <button
                type="button"
                aria-describedby={failId}
                onClick={onFixSync}
                className="shrink-0 underline underline-offset-[3px]"
              >
                {t("skillsPage.fixSync")}
              </button>
            </div>
          ) : (
            <div className="flex min-w-0 whitespace-nowrap text-caption text-fg-2">
              {skill.description && (
                <span className="min-w-0 truncate" title={skill.description}>
                  {skill.description}
                </span>
              )}
            </div>
          )}
        </div>
      </div>
      {agentApp && onToggleAgent ? (
        <div className="flex shrink-0 items-center pe-1">
          <Switch
            checked={Boolean(skill.apps[agentApp])}
            disabled={disabled}
            aria-label={t("agentWorkspace.toggleForAgent", {
              name: skill.name,
              app: APP_DISPLAY_NAME[agentApp],
            })}
            onCheckedChange={onToggleAgent}
          />
        </div>
      ) : !libraryOnly ? (
        <Button
          type="button"
          variant="quiet"
          size="compact"
          className="shrink-0"
          disabled={disabled}
          aria-label={t("resourceUsage.buttonAria", { name: skill.name })}
          onClick={onUsage}
        >
          {t("resourceUsage.button")}
        </Button>
      ) : null}
      {/* 行尾「⋯」：更新已经是第一行的「可更新」徽标，这里放打开文档、打开目录和单个卸载 */}
      <div className="flex w-10 shrink-0 justify-end">
        <DropdownMenu>
          <HoverTip content={t("common.more")}>
            <DropdownMenuTrigger asChild>
              <Button
                type="button"
                variant="quiet"
                size="icon-compact"
                aria-label={t("skillsPage.rowMoreAria", { name: skill.name })}
                disabled={disabled}
              >
                <MoreHorizontal
                  className="h-[15px] w-[15px]"
                  strokeWidth={1.5}
                />
              </Button>
            </DropdownMenuTrigger>
          </HoverTip>
          <DropdownMenuContent align="end" className="min-w-[180px]">
            <DropdownMenuItem onSelect={onEditTags}>
              {t("resourceTags.editTags")}
            </DropdownMenuItem>
            {(skill.readmeUrl || hasRepo) && (
              <DropdownMenuItem onSelect={onOpenDocs}>
                {t("mcpPage.openDocs")}
              </DropdownMenuItem>
            )}
            <DropdownMenuItem onSelect={onOpenDir}>
              {t("skillsPage.openDir")}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              className="text-danger-text focus:text-danger-text"
              onSelect={onUninstall}
            >
              {t("skillsPage.uninstallEllipsis")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      <PointerContextMenu
        open={contextPos !== null}
        position={contextPos}
        items={contextItems}
        onClose={() => setContextPos(null)}
        ariaLabel={skill.name}
      />
    </li>
  );
}
