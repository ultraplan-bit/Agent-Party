import { CheckSquare, Pencil, Plus, Tag, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface TagCount {
  tag: string;
  count: number;
}

/** 去除首尾空白、过滤空值并按出现顺序去重。 */
export function normalizeTags(tags?: readonly string[]): string[] {
  if (!tags || tags.length === 0) return [];
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of tags) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    result.push(trimmed);
  }
  return result;
}

/** 汇总所有条目的标签与对应数量，按标签名稳定排序。 */
export function collectTagCounts(
  items: ReadonlyArray<{ tags?: readonly string[] }>,
): TagCount[] {
  const counts = new Map<string, number>();
  for (const item of items) {
    for (const tag of normalizeTags(item.tags)) {
      counts.set(tag, (counts.get(tag) ?? 0) + 1);
    }
  }
  return [...counts.entries()]
    .map(([tag, count]) => ({ tag, count }))
    .sort((a, b) => a.tag.localeCompare(b.tag));
}

/** 多标签筛选（OR 语义）：未选标签时全部匹配；选中多个标签时命中任一即显示。 */
export function matchesSelectedTags(
  itemTags: readonly string[] | undefined,
  selectedTags: readonly string[],
): boolean {
  if (selectedTags.length === 0) return true;
  const normalized = normalizeTags(itemTags);
  if (normalized.length === 0) return false;
  return selectedTags.some((tag) => normalized.includes(tag));
}

interface ResourceTagFilterBarProps {
  tags: TagCount[];
  selectedTags: string[];
  onToggleTag: (tag: string) => void;
  onClearTags: () => void;
  enableLabel?: string;
  disableLabel?: string;
  onEnableAll?: () => void;
  onDisableAll?: () => void;
  /** Number of items currently matching the active tag/search filter. */
  matchedCount?: number;
  /** One-click enter batch mode and pre-select all matched items. */
  onSelectMatched?: () => void;
  selectMatchedLabel?: string;
  actionsDisabled?: boolean;
  enableDisabled?: boolean;
  disableDisabled?: boolean;
  compact?: boolean;
  className?: string;
}

/**
 * 统一的资源多标签筛选栏：
 * - 展示所有可用标签胶囊及条目数，支持多选；
 * - 选中标签后可按需展示「全选当前标签项 (N)」「一键启用本类 / 一键停用本类」操作按钮。
 */
export function ResourceTagFilterBar({
  tags,
  selectedTags,
  onToggleTag,
  onClearTags,
  enableLabel,
  disableLabel,
  onEnableAll,
  onDisableAll,
  matchedCount,
  onSelectMatched,
  selectMatchedLabel,
  actionsDisabled = false,
  enableDisabled = false,
  disableDisabled = false,
  compact = false,
  className,
}: ResourceTagFilterBarProps) {
  const { t } = useTranslation();

  if (tags.length === 0) return null;

  const hasSelection = selectedTags.length > 0;
  const showSelectMatched =
    hasSelection && Boolean(onSelectMatched) && (matchedCount ?? 0) > 0;
  const showQuickActions =
    hasSelection &&
    (showSelectMatched || Boolean(onEnableAll) || Boolean(onDisableAll));

  return (
    <div
      role="region"
      aria-label={t("resourceTags.filterAria")}
      className={cn(
        "flex flex-wrap items-center gap-1.5",
        compact ? "mb-3" : "shrink-0 px-6 pb-2",
        className,
      )}
    >
      <Tag
        className="me-0.5 h-3.5 w-3.5 shrink-0 text-fg-3"
        aria-hidden="true"
      />
      <button
        type="button"
        aria-pressed={!hasSelection}
        onClick={onClearTags}
        className={cn(
          "inline-flex h-6 shrink-0 items-center rounded-full border px-2 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
          !hasSelection
            ? "border-action-border bg-action-soft font-medium text-action-text"
            : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
        )}
      >
        {t("resourceTags.all")}
      </button>

      {tags.map(({ tag, count }) => {
        const active = selectedTags.includes(tag);
        return (
          <button
            key={tag}
            type="button"
            aria-pressed={active}
            onClick={() => onToggleTag(tag)}
            className={cn(
              "inline-flex h-6 shrink-0 items-center gap-1 rounded-full border px-2 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              active
                ? "border-action-border bg-action-soft font-medium text-action-text"
                : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
            )}
          >
            <span className="max-w-[140px] truncate">{tag}</span>
            <span className="tabular-nums opacity-75">{count}</span>
          </button>
        );
      })}

      {hasSelection && (
        <button
          type="button"
          onClick={onClearTags}
          aria-label={t("resourceTags.clear")}
          className="inline-flex h-6 shrink-0 items-center gap-0.5 rounded-full px-1.5 text-caption text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <X className="h-3 w-3" />
          {t("resourceTags.clear")}
        </button>
      )}

      {showQuickActions && (
        <div className="ms-auto flex flex-wrap items-center gap-1.5">
          {showSelectMatched && onSelectMatched && (
            <Button
              type="button"
              variant="neutral"
              size="compact"
              disabled={actionsDisabled}
              onClick={onSelectMatched}
            >
              <CheckSquare className="h-3.5 w-3.5" aria-hidden="true" />
              {selectMatchedLabel ??
                t("resourceTags.selectAllTagged", {
                  count: matchedCount ?? 0,
                })}
            </Button>
          )}
          {onEnableAll && (
            <Button
              type="button"
              variant="neutral"
              size="compact"
              disabled={actionsDisabled || enableDisabled}
              onClick={onEnableAll}
            >
              {enableLabel ?? t("resourceTags.enableMatched")}
            </Button>
          )}
          {onDisableAll && (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={actionsDisabled || disableDisabled}
              onClick={onDisableAll}
            >
              {disableLabel ?? t("resourceTags.disableMatched")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

interface ResourceTagEditorProps {
  tags?: readonly string[];
  activeTags?: readonly string[];
  onToggleTag?: (tag: string) => void;
  onEditTags: () => void;
  disabled?: boolean;
  className?: string;
}

/**
 * 行内标签区：始终显示一个可见的「标签 / 编辑标签」按钮，避免标签功能只藏在
 * 更多菜单里。已有标签时同时展示可点击筛选的徽章。
 */
export function ResourceTagEditor({
  tags,
  activeTags = [],
  onToggleTag,
  onEditTags,
  disabled = false,
  className,
}: ResourceTagEditorProps) {
  const { t } = useTranslation();
  const normalized = normalizeTags(tags);
  const label =
    normalized.length > 0
      ? t("resourceTags.editTags")
      : t("resourceTags.addTags");

  return (
    <span className={cn("inline-flex min-w-0 items-center gap-1", className)}>
      <ResourceTagBadges
        tags={normalized}
        activeTags={activeTags}
        onToggleTag={onToggleTag}
      />
      <button
        type="button"
        disabled={disabled}
        aria-label={label}
        title={label}
        onClick={(event) => {
          event.stopPropagation();
          onEditTags();
        }}
        className="inline-flex h-5 shrink-0 items-center gap-0.5 rounded-full border border-dashed border-border px-1.5 text-badge text-fg-3 transition-colors hover:border-action-border hover:bg-action-soft hover:text-action-text focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-60"
      >
        {normalized.length > 0 ? (
          <Pencil className="h-2.5 w-2.5" aria-hidden="true" />
        ) : (
          <Plus className="h-2.5 w-2.5" aria-hidden="true" />
        )}
        {label}
      </button>
    </span>
  );
}

interface ResourceTagBadgesProps {
  tags?: readonly string[];
  activeTags?: readonly string[];
  onToggleTag?: (tag: string) => void;
  className?: string;
}

/** 行内展示的紧凑标签胶囊；传入 `onToggleTag` 时点击即可快速切换筛选。 */
export function ResourceTagBadges({
  tags,
  activeTags = [],
  onToggleTag,
  className,
}: ResourceTagBadgesProps) {
  const normalized = normalizeTags(tags);
  if (normalized.length === 0) return null;

  return (
    <span className={cn("inline-flex flex-wrap items-center gap-1", className)}>
      {normalized.map((tag) => {
        const active = activeTags.includes(tag);
        const pillClass = cn(
          "inline-flex max-w-[120px] items-center truncate rounded-full border px-1.5 py-0.5 text-badge leading-none",
          active
            ? "border-action-border bg-action-soft font-medium text-action-text"
            : "border-border bg-subtle/80 text-fg-2",
        );
        if (onToggleTag) {
          return (
            <button
              key={tag}
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                onToggleTag(tag);
              }}
              className={cn(
                pillClass,
                "transition-colors hover:border-action-border hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              )}
              title={tag}
            >
              {tag}
            </button>
          );
        }
        return (
          <span key={tag} className={pillClass} title={tag}>
            {tag}
          </span>
        );
      })}
    </span>
  );
}
