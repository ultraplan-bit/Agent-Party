import { useId, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { promptsApi, type PiPromptTemplate } from "@/lib/api/prompts";
import {
  getPiPromptTemplateDescription,
  setPiPromptTemplateDescription,
  stripPiPromptTemplateDescription,
} from "@/lib/piPromptTemplate";
import { isValidPiPromptTemplateSlug } from "@/lib/piPromptSlug";
import { cn } from "@/lib/utils";
import { FieldError, promptFieldClass } from "../PromptFormPanel";
import {
  charCount,
  formatSize,
  renderSegs,
  showPromptToast,
  utf8Bytes,
} from "../promptUtils";
import {
  PI_PROMPT_SAVE_MUTATION_KEY,
  showMutationError,
} from "./piPromptResources";
import { PromptDrawer } from "./PromptDrawer";

const SAVE_TO_PREFIX = "~/.pi/agent/prompts/";

interface PiPromptTemplateEditorProps {
  available: boolean;
  template?: PiPromptTemplate;
  existingSlugs: Set<string>;
  onClose: () => void;
  onChanged: () => Promise<void>;
}

export function PiPromptTemplateEditor({
  available,
  template,
  existingSlugs,
  onClose,
  onChanged,
}: PiPromptTemplateEditorProps) {
  const { t } = useTranslation();
  const baseId = useId();
  const initialDescription = getPiPromptTemplateDescription(
    template?.content ?? "",
  );
  const initialContent = stripPiPromptTemplateDescription(
    template?.content ?? "",
  );
  const [slug, setSlug] = useState(template?.slug ?? "");
  const [description, setDescription] = useState(initialDescription ?? "");
  const [content, setContent] = useState(initialContent);
  const [attempted, setAttempted] = useState(false);
  const slugRef = useRef<HTMLInputElement>(null);
  const isCreate = !template;
  const normalizedSlug = slug.trim();
  const slugIsValid = isValidPiPromptTemplateSlug(normalizedSlug);
  const slugChanged = normalizedSlug !== template?.slug;
  const slugAlreadyExists =
    normalizedSlug.length > 0 &&
    slugChanged &&
    existingSlugs.has(normalizedSlug);
  const templateContentChanged =
    description !== (initialDescription ?? "") || content !== initialContent;
  const changed = isCreate || slugChanged || templateContentChanged;
  const serializedContent = templateContentChanged
    ? setPiPromptTemplateDescription(content, description)
    : (template?.content ?? content);

  const slugError = !normalizedSlug
    ? t("pi.prompts.templateSlugRequired")
    : !slugIsValid
      ? t("pi.prompts.templateSlugInvalid")
      : slugAlreadyExists
        ? t("pi.prompts.templateSlugExists", { slug: normalizedSlug })
        : "";
  const showSlugError = attempted && Boolean(slugError);
  // 合法时预告保存位置；编辑时改了名，写明保存会把命令改名
  const slugHint =
    slugError || !normalizedSlug
      ? ""
      : !isCreate && slugChanged
        ? t("pi.prompts.templateRename", {
            from: template.slug,
            to: normalizedSlug,
          })
        : t("pi.prompts.templateSaveTo", {
            path: `${SAVE_TO_PREFIX}${normalizedSlug}.md`,
          });

  const save = useMutation({
    mutationKey: PI_PROMPT_SAVE_MUTATION_KEY,
    mutationFn: () =>
      promptsApi.upsertPiPromptTemplate(
        normalizedSlug,
        template?.revision ?? "missing",
        serializedContent,
        template?.slug,
      ),
    onSuccess: async (saved) => {
      await onChanged();
      showPromptToast(t, {
        title: isCreate
          ? t("pi.prompts.templateCreated", { slug: saved.slug })
          : t("pi.prompts.templateSaved", { slug: saved.slug }),
        description: t("pi.prompts.reloadNotice"),
      });
      onClose();
    },
    onError: (error) =>
      showMutationError(error, t("pi.prompts.templateSaveFailed")),
  });

  const busy = save.isPending;
  const requestSave = () => {
    if (!available || busy) return;
    if (slugError) {
      setAttempted(true);
      slugRef.current?.focus();
      return;
    }
    if (!changed) {
      onClose();
      return;
    }
    save.mutate();
  };

  const slugHintId = `${baseId}-slug-hint`;
  const helpId = `${baseId}-help`;

  return (
    <PromptDrawer
      title={
        isCreate
          ? t("pi.prompts.newTemplate")
          : t("pi.prompts.editTemplate", { slug: template.slug })
      }
      description={t("pi.prompts.templatesDescription")}
      onClose={onClose}
      busy={busy}
      footer={
        <>
          <div className="flex-1" />
          <Button
            type="button"
            variant="neutral"
            size="regular"
            onClick={onClose}
            disabled={busy}
          >
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="solid"
            size="regular"
            disabled={busy || !available}
            onClick={requestSave}
          >
            {save.isPending && (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
            )}
            {isCreate ? t("pi.prompts.createTemplate") : t("common.save")}
          </Button>
        </>
      }
    >
      {!available && (
        <p role="status" className="text-body text-fg-2">
          {t("common.noAvailableAgentsHint")}
        </p>
      )}
      <div className="flex shrink-0 flex-col gap-1.5">
        <label
          htmlFor={`${baseId}-slug`}
          className="text-body font-medium text-fg-1"
        >
          {t("pi.prompts.templateCommand")}
          <span aria-hidden="true" className="ms-0.5 text-danger-text">
            *
          </span>
          <span className="sr-only">{t("prompts.requiredMark")}</span>
        </label>
        <div className="relative">
          <span
            aria-hidden="true"
            className="pointer-events-none absolute left-[11px] top-1.5 font-mono text-caption leading-5 text-fg-2"
          >
            /
          </span>
          <input
            ref={slugRef}
            id={`${baseId}-slug`}
            type="text"
            value={slug}
            onChange={(event) => setSlug(event.target.value)}
            disabled={busy}
            placeholder={t("pi.prompts.templateSlug")}
            aria-required="true"
            aria-invalid={showSlugError}
            aria-describedby={
              showSlugError || slugHint ? slugHintId : undefined
            }
            autoComplete="off"
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            className={cn(
              promptFieldClass,
              "h-8 ps-[19px] font-mono text-caption",
            )}
          />
        </div>
        {showSlugError ? (
          <FieldError id={slugHintId}>{slugError}</FieldError>
        ) : slugHint ? (
          <span id={slugHintId} className="text-caption text-fg-2">
            {renderSegs(slugHint)}
          </span>
        ) : null}
      </div>

      <div className="flex shrink-0 flex-col gap-1.5">
        <label
          htmlFor={`${baseId}-desc`}
          className="text-body font-medium text-fg-1"
        >
          {t("pi.prompts.templateDescription")}
        </label>
        <input
          id={`${baseId}-desc`}
          type="text"
          value={description}
          onChange={(event) => setDescription(event.target.value)}
          disabled={busy}
          placeholder={t("pi.prompts.templateDescriptionPlaceholder")}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          className={cn(promptFieldClass, "h-8")}
        />
      </div>

      <div className="flex min-h-[220px] flex-1 flex-col gap-1.5">
        <div className="flex items-center gap-0.5">
          <label
            htmlFor={`${baseId}-body`}
            className="text-body font-medium text-fg-1"
          >
            {t("pi.prompts.templateContent")}
          </label>
          <HelpTip title={t("pi.prompts.templateSyntax")}>
            <span id={helpId}>
              {renderSegs(t("pi.prompts.templateSyntaxDescription"))}
            </span>
          </HelpTip>
        </div>
        <textarea
          id={`${baseId}-body`}
          value={content}
          onChange={(event) => setContent(event.target.value)}
          disabled={busy}
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          placeholder={t("pi.prompts.templateContentPlaceholder")}
          className={cn(
            promptFieldClass,
            "min-h-[180px] flex-1 resize-none px-3 py-2.5 font-mono text-caption leading-[18px]",
          )}
        />
        <span className="ms-auto whitespace-nowrap text-caption tabular-nums text-fg-2">
          {t("prompts.charCount", {
            chars: charCount(content).toLocaleString(),
            size: formatSize(utf8Bytes(content)),
          })}
        </span>
      </div>
    </PromptDrawer>
  );
}
