import { useEffect, useMemo, useState } from "react";
import { Plus, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { cn } from "@/lib/utils";
import { collectTagCounts, normalizeTags } from "./ResourceTagFilterBar";

export type BatchTagMode = "add" | "remove";

/** 对单个条目的标签列表执行批量追加或批量移除，并返回新标签及是否发生变更。 */
export function applyBatchTagOperation(
  currentTags: readonly string[] | undefined,
  mode: BatchTagMode,
  targetTags: readonly string[],
): { nextTags: string[]; changed: boolean } {
  const before = normalizeTags(currentTags);
  const targets = normalizeTags(targetTags);
  if (targets.length === 0) {
    return { nextTags: before, changed: false };
  }
  let nextTags: string[];
  if (mode === "add") {
    nextTags = normalizeTags([...before, ...targets]);
  } else {
    const removeSet = new Set(targets);
    nextTags = before.filter((tag) => !removeSet.has(tag));
  }
  const changed =
    before.length !== nextTags.length ||
    before.some((tag, index) => tag !== nextTags[index]);
  return { nextTags, changed };
}

function parseTagInput(raw: string): string[] {
  return normalizeTags(raw.split(/[,，]/));
}

interface BatchResourceTagsDialogProps {
  open: boolean;
  selectedCount: number;
  selectedItemsTags: ReadonlyArray<readonly string[] | undefined>;
  suggestedTags: string[];
  saving?: boolean;
  onApply: (mode: BatchTagMode, tags: string[]) => Promise<void> | void;
  onClose: () => void;
}

/** 批量管理资源标签弹窗：支持为已选条目批量追加标签或批量移除标签。 */
export function BatchResourceTagsDialog({
  open,
  selectedCount,
  selectedItemsTags,
  suggestedTags,
  saving = false,
  onApply,
  onClose,
}: BatchResourceTagsDialogProps) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<BatchTagMode>("add");
  const [tagsToAdd, setTagsToAdd] = useState<string[]>([]);
  const [tagsToRemove, setTagsToRemove] = useState<string[]>([]);
  const [draft, setDraft] = useState("");

  useEffect(() => {
    if (open) {
      setMode("add");
      setTagsToAdd([]);
      setTagsToRemove([]);
      setDraft("");
    }
  }, [open]);

  const suggestions = useMemo(
    () => normalizeTags(suggestedTags),
    [suggestedTags],
  );

  const removableCounts = useMemo(
    () => collectTagCounts(selectedItemsTags.map((tags) => ({ tags }))),
    [selectedItemsTags],
  );

  const commitDraftToAdd = () => {
    const parsed = parseTagInput(draft);
    if (parsed.length === 0) return;
    setTagsToAdd((prev) => normalizeTags([...prev, ...parsed]));
    setDraft("");
  };

  const toggleAddTag = (tag: string) => {
    setTagsToAdd((prev) =>
      prev.includes(tag)
        ? prev.filter((item) => item !== tag)
        : normalizeTags([...prev, tag]),
    );
  };

  const toggleRemoveTag = (tag: string) => {
    setTagsToRemove((prev) =>
      prev.includes(tag)
        ? prev.filter((item) => item !== tag)
        : normalizeTags([...prev, tag]),
    );
  };

  const effectiveTags =
    mode === "add"
      ? normalizeTags([...tagsToAdd, ...parseTagInput(draft)])
      : normalizeTags(tagsToRemove);

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    if (saving || effectiveTags.length === 0) return;
    if (mode === "add") {
      setTagsToAdd(effectiveTags);
      setDraft("");
    }
    void onApply(mode, effectiveTags);
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !saving) onClose();
      }}
    >
      <DialogContent className="max-w-md">
        <form onSubmit={handleSubmit}>
          <DialogHeader>
            <DialogTitle>{t("resourceTags.batchDialogTitle")}</DialogTitle>
            <DialogDescription>
              {t("resourceTags.batchDialogDescription", {
                count: selectedCount,
              })}
            </DialogDescription>
          </DialogHeader>

          <div className="space-y-4 px-6 py-2">
            <SegmentedControl<BatchTagMode>
              size="sm"
              aria-label={t("resourceTags.batchModeAria")}
              value={mode}
              onValueChange={(nextMode) => {
                if (!saving) setMode(nextMode);
              }}
              items={[
                { value: "add", label: t("resourceTags.batchAddTab") },
                { value: "remove", label: t("resourceTags.batchRemoveTab") },
              ]}
            />

            {mode === "add" ? (
              <>
                <div className="space-y-2">
                  <div className="text-caption font-medium text-fg-2">
                    {t("resourceTags.batchPendingAdd")}
                  </div>
                  {tagsToAdd.length > 0 ? (
                    <div className="flex flex-wrap gap-1.5">
                      {tagsToAdd.map((tag) => (
                        <span
                          key={tag}
                          className="inline-flex items-center gap-1 rounded-full border border-action-border bg-action-soft px-2.5 py-0.5 text-caption font-medium text-action-text"
                        >
                          <span>{tag}</span>
                          <button
                            type="button"
                            disabled={saving}
                            aria-label={t("resourceTags.removeTagAria", {
                              tag,
                            })}
                            onClick={() => toggleAddTag(tag)}
                            className="rounded-full p-0.5 hover:bg-surface/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          >
                            <X className="h-3 w-3" />
                          </button>
                        </span>
                      ))}
                    </div>
                  ) : (
                    <p className="text-caption text-fg-3">
                      {t("resourceTags.batchPendingAddEmpty")}
                    </p>
                  )}
                </div>

                <div className="space-y-1.5">
                  <label
                    htmlFor="batch-resource-tag-input"
                    className="block text-caption font-medium text-fg-2"
                  >
                    {t("resourceTags.addInputLabel")}
                  </label>
                  <div className="flex items-center gap-2">
                    <Input
                      id="batch-resource-tag-input"
                      value={draft}
                      disabled={saving}
                      placeholder={t("resourceTags.addInputPlaceholder")}
                      onChange={(event) => setDraft(event.target.value)}
                      onKeyDown={(event) => {
                        if (
                          event.key === "Enter" &&
                          !event.nativeEvent.isComposing &&
                          draft.trim()
                        ) {
                          event.preventDefault();
                          commitDraftToAdd();
                        }
                      }}
                    />
                    <Button
                      type="button"
                      variant="neutral"
                      size="regular"
                      disabled={saving || !draft.trim()}
                      onClick={commitDraftToAdd}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      {t("common.add")}
                    </Button>
                  </div>
                </div>

                {suggestions.length > 0 && (
                  <div className="space-y-2">
                    <div className="text-caption font-medium text-fg-2">
                      {t("resourceTags.existingTags")}
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {suggestions.map((tag) => {
                        const active = tagsToAdd.includes(tag);
                        return (
                          <button
                            key={tag}
                            type="button"
                            disabled={saving}
                            aria-pressed={active}
                            onClick={() => toggleAddTag(tag)}
                            className={cn(
                              "inline-flex h-6 items-center rounded-full border px-2 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                              active
                                ? "border-action-border bg-action-soft font-medium text-action-text"
                                : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                            )}
                          >
                            {tag}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </>
            ) : (
              <div className="space-y-2">
                <div className="text-caption font-medium text-fg-2">
                  {t("resourceTags.batchRemoveHint")}
                </div>
                {removableCounts.length > 0 ? (
                  <div className="flex flex-wrap gap-1.5">
                    {removableCounts.map(({ tag, count }) => {
                      const active = tagsToRemove.includes(tag);
                      return (
                        <button
                          key={tag}
                          type="button"
                          disabled={saving}
                          aria-pressed={active}
                          onClick={() => toggleRemoveTag(tag)}
                          className={cn(
                            "inline-flex h-6 items-center gap-1 rounded-full border px-2 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                            active
                              ? "border-danger-border bg-danger-soft font-medium text-danger-text"
                              : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                          )}
                        >
                          <span>{tag}</span>
                          <span className="tabular-nums opacity-75">
                            {count}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                ) : (
                  <p className="text-caption text-fg-3">
                    {t("resourceTags.batchRemoveEmpty")}
                  </p>
                )}
              </div>
            )}
          </div>

          <DialogFooter>
            <Button
              type="button"
              variant="quiet"
              disabled={saving}
              onClick={onClose}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="submit"
              variant="solid"
              disabled={saving || effectiveTags.length === 0}
            >
              {mode === "add"
                ? t("resourceTags.batchAddSubmit")
                : t("resourceTags.batchRemoveSubmit")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
