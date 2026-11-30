import { useId, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import { promptsApi, type PiPromptFileSnapshot } from "@/lib/api/prompts";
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
  EDITABLE_FILES,
  promptFileKey,
  PI_PROMPT_SAVE_MUTATION_KEY,
  showMutationError,
} from "./piPromptResources";
import { PromptDrawer } from "./PromptDrawer";

export function PiInstructionFileEditor({
  file,
  snapshot,
  onClose,
  onDelete,
  available,
}: {
  file: (typeof EDITABLE_FILES)[number];
  snapshot: PiPromptFileSnapshot;
  onClose: () => void;
  onDelete: (snapshot: PiPromptFileSnapshot) => void;
  available: boolean;
}) {
  const { t } = useTranslation();
  const baseId = useId();
  const queryClient = useQueryClient();
  const [baseSnapshot] = useState(() => snapshot);
  const [draft, setDraft] = useState(baseSnapshot.content);
  const [attempted, setAttempted] = useState(false);
  const [confirmCreate, setConfirmCreate] = useState(false);
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  const queryKey = promptFileKey(file.kind);

  const save = useMutation({
    mutationKey: PI_PROMPT_SAVE_MUTATION_KEY,
    mutationFn: () =>
      promptsApi.replacePiPromptFile(file.kind, baseSnapshot.revision, draft),
    onSuccess: (nextSnapshot) => {
      queryClient.setQueryData<PiPromptFileSnapshot>(queryKey, nextSnapshot);
      showPromptToast(t, {
        title: t("pi.prompts.fileSaved", { filename: file.filename }),
        description: t("pi.prompts.reloadNotice"),
      });
      setConfirmCreate(false);
      onClose();
    },
    onError: async (error) => {
      showMutationError(error, t("pi.prompts.saveFailed"));
      await queryClient.invalidateQueries({ queryKey });
    },
  });

  const busy = save.isPending;
  const blank = !draft.trim();
  const showBlankError = attempted && blank;
  const creatingOverride =
    file.kind === "system_override" && !baseSnapshot.exists;

  const requestSave = () => {
    if (!available || busy) return;
    if (blank) {
      setAttempted(true);
      bodyRef.current?.focus();
      return;
    }
    if (baseSnapshot.exists && draft === baseSnapshot.content) {
      onClose();
      return;
    }
    if (creatingOverride) {
      setConfirmCreate(true);
      return;
    }
    save.mutate();
  };

  const errorId = `${baseId}-error`;
  const countId = `${baseId}-count`;

  return (
    <>
      <PromptDrawer
        title={t(
          baseSnapshot.exists ? "pi.prompts.editFile" : "pi.prompts.createFile",
          { filename: file.filename },
        )}
        description={t(file.descriptionKey)}
        onClose={onClose}
        busy={busy}
        footer={
          <>
            {baseSnapshot.exists ? (
              <Button
                type="button"
                variant="quiet"
                size="regular"
                onClick={() => available && onDelete(baseSnapshot)}
                disabled={busy || !available}
                className="-ms-2.5 text-danger-text"
              >
                {t("pi.prompts.deleteFile")}
              </Button>
            ) : null}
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
              onClick={requestSave}
              disabled={busy || !available}
            >
              {save.isPending && (
                <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
              )}
              {creatingOverride
                ? t("pi.prompts.saveAndConfigureEllipsis")
                : t("common.save")}
            </Button>
          </>
        }
      >
        {!available && (
          <p role="status" className="text-body text-fg-2">
            {t("common.noAvailableAgentsHint")}
          </p>
        )}
        {file.kind === "system_override" ? (
          <div className="flex shrink-0 items-start gap-2.5 rounded-panel bg-warning-soft px-3.5 py-2.5">
            <AlertTriangle
              aria-hidden="true"
              strokeWidth={1.5}
              className="mt-0.5 h-4 w-4 shrink-0 text-warning-text"
            />
            <span className="min-w-0 text-caption leading-5 text-fg-1">
              {renderSegs(t("pi.prompts.systemOverrideWarning"))}
            </span>
          </div>
        ) : null}
        <div className="flex min-h-[220px] flex-1 flex-col gap-1.5">
          <label
            htmlFor={`${baseId}-body`}
            className="text-body font-medium text-fg-1"
          >
            {t("prompts.content")}
          </label>
          <textarea
            ref={bodyRef}
            id={`${baseId}-body`}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            disabled={busy}
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            placeholder={t("pi.prompts.instructionPlaceholder")}
            aria-invalid={showBlankError}
            aria-describedby={
              showBlankError ? `${errorId} ${countId}` : countId
            }
            className={cn(
              promptFieldClass,
              "min-h-[180px] flex-1 resize-none px-3 py-2.5 font-mono text-caption leading-[18px]",
            )}
          />
          <div className="flex items-start gap-3">
            {showBlankError ? (
              <FieldError id={errorId}>
                {t("pi.prompts.blankInstruction")}
              </FieldError>
            ) : null}
            <span
              id={countId}
              className="ms-auto shrink-0 whitespace-nowrap text-caption tabular-nums text-fg-2"
            >
              {t("prompts.charCount", {
                chars: charCount(draft).toLocaleString(),
                size: formatSize(utf8Bytes(draft)),
              })}
            </span>
          </div>
        </div>
      </PromptDrawer>

      <ConfirmDialog
        isOpen={confirmCreate && available}
        title={t("pi.prompts.activateOverrideTitle", {
          filename: file.filename,
        })}
        message={t("pi.prompts.activateOverrideMessage", {
          filename: file.filename,
        })}
        confirmText={t("pi.prompts.saveAndConfigure")}
        variant="info"
        zIndex="top"
        pending={busy}
        onConfirm={() => {
          if (available && !busy) save.mutate();
        }}
        onCancel={() => setConfirmCreate(false)}
      />
    </>
  );
}
