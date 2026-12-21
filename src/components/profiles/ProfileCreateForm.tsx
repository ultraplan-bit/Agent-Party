import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, FolderCog } from "lucide-react";
import { useUnsavedChanges } from "@/lib/unsavedChanges";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { settingsApi } from "@/lib/api";
import {
  useCreateProfileMutation,
  useImportProjectProfileMutation,
} from "@/lib/query/profiles";
import type { Profile, ProfileScope, ProfileTarget } from "@/lib/api/profiles";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { PAGE_MAX_WIDTH, SURFACE_CARD_CLASS } from "@/lib/layout";
import { isTextEditableTarget } from "@/utils/domUtils";
import { extractErrorMessage } from "@/utils/errorUtils";

type Source = "blank" | "current" | "project";

export interface ProfileCreateContext {
  scope: ProfileScope;
  target: ProfileTarget;
  /** Preselected folder when the user is looking at a project. */
  projectPath?: string;
}

interface ProfileCreateFormProps extends ProfileCreateContext {
  onClose: () => void;
  onCreated: (profile: Profile, projectPath?: string) => void;
}

export function useProfileCreation() {
  const [creating, setCreating] = useState<ProfileCreateContext | null>(null);
  const createButtonRef = useRef<HTMLButtonElement>(null);
  const cancelCreation = () => {
    setCreating(null);
    requestAnimationFrame(() => createButtonRef.current?.focus());
  };
  return { creating, setCreating, createButtonRef, cancelCreation };
}

/** Creation opens the editor; providers, models, resources and instructions are configured inside the Profile. */
export function ProfileCreateForm({
  scope,
  target,
  projectPath: initialProjectPath,
  onClose,
  onCreated,
}: ProfileCreateFormProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const sourceName = useId();
  const [name, setName] = useState("");
  const [source, setSource] = useState<Source>("blank");
  const [projectPath, setProjectPath] = useState(initialProjectPath ?? "");
  const createMutation = useCreateProfileMutation();
  const importMutation = useImportProjectProfileMutation();
  const pending = createMutation.isPending || importMutation.isPending;
  // Enter and the button can both submit before the pending state re-renders.
  const submitting = useRef(false);
  const sources: Source[] =
    target === "global" || scope === "claude-desktop"
      ? ["blank", "current"]
      : ["blank", "current", "project"];
  const ready =
    Boolean(name.trim()) && (source !== "project" || Boolean(projectPath));
  useUnsavedChanges(Boolean(name.trim()) || source !== "blank", onClose);

  const submit = () => {
    if (!ready || submitting.current) return;
    submitting.current = true;
    const onSettled = () => {
      submitting.current = false;
    };
    // Keep navigation local to this form if the user leaves during a write.
    if (source === "project") {
      importMutation.mutate(
        { name: name.trim(), scope, projectPath },
        {
          onSuccess: ({ profile }) => onCreated(profile, projectPath),
          onSettled,
        },
      );
    } else {
      createMutation.mutate(
        { name: name.trim(), scope, source, target },
        {
          onSuccess: (profile) => onCreated(profile, initialProjectPath),
          onSettled,
        },
      );
    }
  };

  const pickProjectPath = async () => {
    try {
      const picked = await settingsApi.pickDirectory(projectPath || undefined);
      if (picked !== null) setProjectPath(picked);
    } catch (error) {
      toast.error(
        t("profiles.projectPath.pickFailed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    }
  };

  return (
    <form
      aria-labelledby={titleId}
      className={cn("mx-auto w-full min-w-0 space-y-5", PAGE_MAX_WIDTH.settings)}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          event.defaultPrevented ||
          event.nativeEvent.isComposing ||
          isTextEditableTarget(event.target)
        ) {
          return;
        }
        event.preventDefault();
        if (!pending) onClose();
      }}
    >
      <div className="space-y-1.5">
        <div className="flex min-w-0 items-center gap-2">
          <Button
            type="button"
            variant="quiet"
            size="icon-compact"
            className="-ms-1.5 shrink-0"
            aria-label={t("common.back")}
            onClick={onClose}
            disabled={pending}
          >
            <ChevronLeft className="h-4 w-4" />
          </Button>
          <h2 id={titleId} className="shrink-0 text-title">
            {t("profiles.createFromCurrent")}
          </h2>
          <span className="text-body text-fg-2">
            {t(`profiles.target.${target}`)}
          </span>
        </div>
        <p className="text-body text-fg-2">
          {t(
            target === "global"
              ? "profiles.createGlobalDescription"
              : "profiles.createProjectDescription",
          )}
        </p>
      </div>
      <label className="block space-y-2 text-body font-medium">
        <span>{t("profiles.editor.name")}</span>
        <Input
          value={name}
          onChange={(event) => setName(event.target.value)}
          aria-label={t("profiles.editor.name")}
          placeholder={t("profiles.namePlaceholder")}
          disabled={pending}
          autoFocus
        />
      </label>
      <fieldset className="min-w-0 space-y-2" disabled={pending}>
        <legend className="text-body font-medium">
          {t("profiles.createSource.label")}
        </legend>
        {sources.map((value) => (
          <label
            key={value}
            className={cn(
              "flex cursor-pointer items-start gap-3 px-4 py-3 text-body transition-colors hover:border-border-strong has-[:checked]:border-action has-[:checked]:bg-action-soft",
              SURFACE_CARD_CLASS,
            )}
          >
            <input
              type="radio"
              className="mt-0.5 shrink-0 accent-action"
              name={sourceName}
              checked={source === value}
              onChange={() => setSource(value)}
            />
            <span className="min-w-0">
              <span className="block font-medium">
                {t(`profiles.createSource.${value}`)}
              </span>
              <span className="mt-0.5 block text-xs text-fg-2">
                {t(`profiles.createSource.${value}Hint`)}
              </span>
            </span>
          </label>
        ))}
      </fieldset>
      {source === "project" && (
        <div className="space-y-1.5">
          <span className="text-xs text-fg-2">
            {t("profiles.projectPath.label")}
          </span>
          <div className="flex min-w-0 items-center gap-2">
            <Input
              aria-label={t("profiles.projectPath.label")}
              value={projectPath}
              readOnly
              placeholder={t("profiles.projectPath.placeholder")}
              className="min-w-0 flex-1"
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="shrink-0"
              onClick={pickProjectPath}
              disabled={pending}
            >
              <FolderCog className="mr-1.5 h-4 w-4" />
              {t("profiles.projectPath.pick")}
            </Button>
          </div>
        </div>
      )}
      <div className="flex flex-wrap justify-end gap-2 border-t border-border pt-4">
        <Button
          type="button"
          variant="outline"
          onClick={onClose}
          disabled={pending}
        >
          {t("common.cancel")}
        </Button>
        <Button type="submit" disabled={!ready || pending}>
          {t("profiles.createAndEdit")}
        </Button>
      </div>
    </form>
  );
}
