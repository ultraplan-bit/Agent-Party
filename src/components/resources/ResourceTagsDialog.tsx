import { useEffect, useMemo, useRef, useState } from "react";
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
import { cn } from "@/lib/utils";
import { normalizeTags } from "./ResourceTagFilterBar";

interface ResourceTagsDialogProps {
  open: boolean;
  resourceName: string;
  initialTags: string[];
  suggestedTags: string[];
  saving?: boolean;
  onSave: (tags: string[]) => Promise<void> | void;
  onClose: () => void;
}

function parseTagInput(raw: string): string[] {
  return normalizeTags(raw.split(/[,，]/));
}

/** 编辑资源（Skill）分类标签的弹窗，支持点选已有标签或输入新增标签。 */
export function ResourceTagsDialog({
  open,
  resourceName,
  initialTags,
  suggestedTags,
  saving = false,
  onSave,
  onClose,
}: ResourceTagsDialogProps) {
  const { t } = useTranslation();
  const normalizedInitialTags = useMemo(
    () => normalizeTags(initialTags),
    [initialTags],
  );
  const initialTagsKey = normalizedInitialTags.join("\u0000");
  const [tags, setTags] = useState<string[]>(() => normalizedInitialTags);
  const [draft, setDraft] = useState("");
  const prevOpenRef = useRef(open);
  const prevInitialKeyRef = useRef(initialTagsKey);

  // Only reset draft/tags when the dialog actually opens or the persisted tag values
  // genuinely change — never when a parent re-render passes a fresh `[]` literal.
  useEffect(() => {
    const justOpened = open && !prevOpenRef.current;
    const initialChanged = initialTagsKey !== prevInitialKeyRef.current;
    prevOpenRef.current = open;
    prevInitialKeyRef.current = initialTagsKey;
    if (justOpened || (open && initialChanged)) {
      setTags(normalizedInitialTags);
      setDraft("");
    }
  }, [open, initialTagsKey, normalizedInitialTags]);

  const addDraftTags = () => {
    const parsed = parseTagInput(draft);
    if (parsed.length === 0) return;
    setTags((prev) => normalizeTags([...prev, ...parsed]));
    setDraft("");
  };

  const toggleTag = (tag: string) => {
    setTags((prev) =>
      prev.includes(tag)
        ? prev.filter((item) => item !== tag)
        : normalizeTags([...prev, tag]),
    );
  };

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    if (saving) return;
    const finalTags = normalizeTags([...tags, ...parseTagInput(draft)]);
    setTags(finalTags);
    setDraft("");
    void onSave(finalTags);
  };

  const suggestions = normalizeTags(suggestedTags);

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
            <DialogTitle>{t("resourceTags.dialogTitle")}</DialogTitle>
            <DialogDescription>
              {t("resourceTags.dialogDescription", { name: resourceName })}
            </DialogDescription>
          </DialogHeader>

          <div className="space-y-4 px-6 py-2">
            <div className="space-y-2">
              <div className="text-caption font-medium text-fg-2">
                {t("resourceTags.currentTags")}
              </div>
              {tags.length > 0 ? (
                <div className="flex flex-wrap gap-1.5">
                  {tags.map((tag) => (
                    <span
                      key={tag}
                      className="inline-flex items-center gap-1 rounded-full border border-action-border bg-action-soft px-2.5 py-0.5 text-caption font-medium text-action-text"
                    >
                      <span>{tag}</span>
                      <button
                        type="button"
                        disabled={saving}
                        aria-label={t("resourceTags.removeTagAria", { tag })}
                        onClick={() => toggleTag(tag)}
                        className="rounded-full p-0.5 hover:bg-surface/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </span>
                  ))}
                </div>
              ) : (
                <p className="text-caption text-fg-3">
                  {t("resourceTags.emptyCurrent")}
                </p>
              )}
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="resource-tag-input"
                className="block text-caption font-medium text-fg-2"
              >
                {t("resourceTags.addInputLabel")}
              </label>
              <div className="flex items-center gap-2">
                <Input
                  id="resource-tag-input"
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
                      addDraftTags();
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  disabled={saving || !draft.trim()}
                  onClick={addDraftTags}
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
                    const active = tags.includes(tag);
                    return (
                      <button
                        key={tag}
                        type="button"
                        disabled={saving}
                        aria-pressed={active}
                        onClick={() => toggleTag(tag)}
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
            <Button type="submit" variant="solid" disabled={saving}>
              {t("common.save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
