import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Compass, Download, FileText, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import type { Prompt } from "@/lib/api";
import { matchesSelectedTags } from "@/components/resources/ResourceTagFilterBar";
import PromptListItem from "./PromptListItem";
import {
  firstLine,
  formatSize,
  formatUpdated,
  renderSegs,
  utf8Bytes,
} from "./promptUtils";

interface PromptLibraryProps {
  prompts: Record<string, Prompt>;
  searchQuery: string;
  listLabel: string;
  disabled?: boolean;
  libraryOnly?: boolean;
  batchMode?: boolean;
  selectedIds?: ReadonlySet<string>;
  onToggleSelect?: (id: string, checked: boolean) => void;
  appliedPromptId?: string | null;
  appliedMatchesLibrary?: boolean;
  activeTags?: string[];
  onToggleTag?: (tag: string) => void;
  onApply?: (id: string) => void;
  onClearSearch: () => void;
  onUsage: (id: string) => void;
  onEdit: (id: string) => void;
  onEditTags?: (id: string) => void;
  onDelete: (id: string) => void;
  onCopyContent?: (id: string) => void;
}

export function filterPromptEntries(
  entries: Array<[string, Prompt]>,
  query: string,
  activeTags: readonly string[] = [],
): Array<[string, Prompt]> {
  const normalized = query.trim().toLocaleLowerCase();
  return entries.filter(([recordId, prompt]) => {
    if (!matchesSelectedTags(prompt.tags, activeTags)) return false;
    if (!normalized) return true;
    return [
      recordId,
      prompt.id,
      prompt.name,
      prompt.description,
      prompt.content,
      ...(prompt.tags ?? []),
    ].some((value) => value?.toLocaleLowerCase().includes(normalized));
  });
}

/** 提示库列表（Prompts.dc.html 第 165–190 行）。空库由页面自己画空状态，这里只管有条目时。 */
export function PromptLibrary({
  prompts,
  searchQuery,
  listLabel,
  disabled = false,
  libraryOnly = false,
  batchMode = false,
  selectedIds,
  onToggleSelect,
  appliedPromptId,
  appliedMatchesLibrary = false,
  activeTags = [],
  onToggleTag,
  onApply,
  onClearSearch,
  onUsage,
  onEdit,
  onEditTags,
  onDelete,
  onCopyContent,
}: PromptLibraryProps) {
  const { t, i18n } = useTranslation();
  const entries = useMemo(() => Object.entries(prompts), [prompts]);
  const filtered = useMemo(
    () => filterPromptEntries(entries, searchQuery, activeTags),
    [activeTags, entries, searchQuery],
  );

  if (filtered.length === 0) {
    const hasQuery = searchQuery.trim().length > 0;
    const tagOnly = !hasQuery && activeTags.length > 0;
    return (
      <div
        className={cn(
          "flex flex-col items-center gap-3 px-6 py-10 text-center",
          SURFACE_CARD_CLASS,
        )}
      >
        <span className="text-body text-fg-2">
          {tagOnly
            ? t("resourceTags.noMatches")
            : t("prompts.noSearchResults", { query: searchQuery.trim() })}
        </span>
        <Button variant="neutral" size="compact" onClick={onClearSearch}>
          {tagOnly ? t("resourceTags.clear") : t("prompts.clearSearch")}
        </Button>
      </div>
    );
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto scroll-stable">
      <ul
        aria-label={listLabel}
        className="m-0 grid list-none gap-3 p-0 md:grid-cols-2"
      >
        {filtered.map(([id, prompt]) => {
          const summary =
            prompt.description?.trim() ||
            firstLine(prompt.content) ||
            t("prompts.emptyContent");
          const updated = formatUpdated(t, i18n.language, prompt.updatedAt);
          const meta = [formatSize(utf8Bytes(prompt.content)), updated]
            .filter(Boolean)
            .join(" · ");
          return (
            <PromptListItem
              key={id}
              id={id}
              prompt={prompt}
              summary={summary}
              meta={meta}
              disabled={disabled}
              libraryOnly={libraryOnly}
              batchMode={batchMode}
              checked={Boolean(selectedIds?.has(id))}
              onPick={
                onToggleSelect
                  ? (checked) => onToggleSelect(id, checked)
                  : undefined
              }
              isApplied={appliedPromptId === id && appliedMatchesLibrary}
              onApply={onApply}
              onUsage={onUsage}
              onEdit={onEdit}
              onEditTags={onEditTags ? () => onEditTags(id) : undefined}
              activeTags={activeTags}
              onToggleTag={onToggleTag}
              onDelete={onDelete}
              onCopyContent={onCopyContent}
            />
          );
        })}
      </ul>
    </div>
  );
}

interface PromptEmptyStateProps {
  displayPath: string;
  /** 目标文件现在的内容；null = 文件不存在 */
  fileText: string | null;
  disabled?: boolean;
  onImport: () => void;
  onAdd: () => void;
  onDiscover?: () => void;
}

/**
 * A shared library can start empty even when the selected Agent has a file.
 * Explicit import saves a reusable document without changing that file.
 */
export function PromptEmptyState({
  displayPath,
  fileText,
  disabled = false,
  onImport,
  onAdd,
  onDiscover,
}: PromptEmptyStateProps) {
  const { t } = useTranslation();
  const hasFile = Boolean(fileText?.trim());
  const peek = (fileText ?? "")
    .split("\n")
    .filter((line) => line.trim())
    .slice(0, 2)
    .join("  ");

  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 px-10 pb-10 text-center">
      <h2 className="m-0 text-section text-fg-1">
        {t("prompts.library.emptyTitle")}
      </h2>
      <p className="m-0 max-w-[460px] text-body text-fg-2">
        {renderSegs(t("prompts.library.emptyHint"))}
      </p>
      {hasFile ? (
        <div
          id="prompt-empty-file"
          className="mt-2 flex w-[460px] max-w-full items-start gap-2.5 rounded-panel bg-subtle px-3.5 py-3 text-left"
        >
          <FileText
            aria-hidden="true"
            strokeWidth={1.5}
            className="mt-0.5 h-4 w-4 shrink-0 text-fg-2"
          />
          <div className="flex min-w-0 flex-col">
            <span className="text-body font-medium text-fg-1">
              {renderSegs(
                t("prompts.emptyFile", {
                  path: displayPath,
                  size: formatSize(utf8Bytes(fileText ?? "")),
                }),
              )}
            </span>
            <code
              title={peek}
              className="mt-1 truncate font-mono text-caption text-fg-2"
            >
              {peek}
            </code>
          </div>
        </div>
      ) : null}
      <div className="mt-2 flex flex-wrap justify-center gap-2">
        {hasFile ? (
          <Button
            variant="neutral"
            size="regular"
            aria-describedby="prompt-empty-file"
            disabled={disabled}
            onClick={onImport}
          >
            <Download className="h-3.5 w-3.5" />
            {t("prompts.importExisting")}
          </Button>
        ) : null}
        {onDiscover ? (
          <Button
            variant="neutral"
            size="regular"
            disabled={disabled}
            onClick={onDiscover}
          >
            <Compass className="h-3.5 w-3.5" />
            {t("prompts.discover.tabLabel")}
          </Button>
        ) : null}
        <Button
          variant="neutral"
          size="regular"
          disabled={disabled}
          onClick={onAdd}
        >
          <Plus className="h-3.5 w-3.5" />
          {t("prompts.add")}
        </Button>
      </div>
    </div>
  );
}
