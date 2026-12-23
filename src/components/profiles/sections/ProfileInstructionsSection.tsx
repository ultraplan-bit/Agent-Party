import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Compass, Copy, Download, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { generateUUID } from "@/utils/uuid";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import PromptFormPanel from "@/components/prompts/PromptFormPanel";
import { PromptDiscoverView } from "@/components/prompts/PromptDiscoverView";
import type { ProfileConfig, ProfileScope } from "@/lib/api/profiles";
import {
  promptsApi,
  type Prompt,
  type PromptImportCandidate,
} from "@/lib/api/prompts";
import { promptKeys } from "@/lib/query/prompts";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { ProfileResourceDialog } from "./ProfileResourceDialog";

interface ProfileInstructionsSectionProps {
  hidden: boolean;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
  prompts: Record<string, Prompt>;
  selectedPrompt?: Prompt;
  missingPromptId?: string | null;
  missingPromptName?: string;
  selectClass: string;
  scope?: ProfileScope;
  profileName?: string;
  onInteractionBlockedChange?: (blocked: boolean) => void;
}

/** Select shared instructions, or save a new document/copy into the draft. */
export function ProfileInstructionsSection({
  hidden,
  config,
  setConfig,
  prompts,
  selectedPrompt,
  missingPromptId,
  missingPromptName,
  profileName,
  onInteractionBlockedChange,
}: ProfileInstructionsSectionProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [action, setAction] = useState<
    "new" | "copy" | "market" | "import" | null
  >(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const previouslyOpen = useRef(false);
  const [addedPrompts, setAddedPrompts] = useState<Record<string, Prompt>>({});
  const [busy, setBusy] = useState(false);
  const blocked = action !== null;
  useEffect(() => {
    onInteractionBlockedChange?.(blocked);
    if (previouslyOpen.current && !blocked) triggerRef.current?.focus();
    previouslyOpen.current = blocked;
    return () => onInteractionBlockedChange?.(false);
  }, [blocked, onInteractionBlockedChange]);
  const openAction = (
    next: "new" | "copy" | "market" | "import",
    trigger: HTMLButtonElement,
  ) => {
    triggerRef.current = trigger;
    setAction(next);
  };
  const closeAction = () => setAction(null);
  const available = { ...addedPrompts, ...prompts };
  const currentPrompt = config.promptId
    ? (available[config.promptId] ??
      (selectedPrompt?.id === config.promptId ? selectedPrompt : undefined))
    : undefined;
  const rememberAndSelect = (items: Prompt[]) => {
    if (!items.length) return;
    const entries = Object.fromEntries(items.map((item) => [item.id, item]));
    setAddedPrompts((previous) => ({ ...previous, ...entries }));
    queryClient.setQueryData<Record<string, Prompt>>(
      promptKeys.list(),
      (previous) => ({ ...previous, ...entries }),
    );
    setConfig((current) => ({ ...current, promptId: items[0].id }));
  };
  const savePrompt = async (id: string, prompt: Prompt) => {
    try {
      await promptsApi.upsertPrompt(id, prompt);
      rememberAndSelect([prompt]);
      void queryClient.invalidateQueries({ queryKey: promptKeys.list() });
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("common.error"));
      throw error;
    }
  };
  const importCandidates = async (items: PromptImportCandidate[]) => {
    // Every discovery import gets a fresh ID, preserving every shared original.
    const imported = items.map((item) => ({
      id: generateUUID(),
      name: item.name,
      content: item.content,
      description: item.description,
      tags: item.tags,
    }));
    await promptsApi.importPromptsBatch(imported, "skip");
    rememberAndSelect(imported);
    void queryClient.invalidateQueries({ queryKey: promptKeys.list() });
    toast.success(
      t("profiles.resources.promptsImported", {
        defaultValue:
          "Saved {{count}} prompts to the library and selected the first in this profile draft.",
        count: imported.length,
      }),
    );
  };
  const draftHint = t("profiles.resources.libraryDraftHint", {
    defaultValue:
      "Resources are saved to the shared library and selected only in this profile draft. They take effect when the profile is applied. Cancelling the profile keeps library resources.",
  });
  return (
    <div hidden={hidden} className="space-y-4">
      <div className={cn("space-y-4 p-5", SURFACE_CARD_CLASS)}>
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-[220px] flex-1 space-y-1.5 text-body">
            <span className="block font-medium text-fg-1">
              {t("profiles.editor.prompt")}
            </span>
            <Select
              value={config.promptId ?? "__none__"}
              onValueChange={(value) =>
                setConfig((current) => ({
                  ...current,
                  promptId: value === "__none__" ? null : value,
                }))
              }
            >
              <SelectTrigger aria-label={t("profiles.editor.prompt")}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="__none__">
                  {t("profiles.editor.noPrompt")}
                </SelectItem>
                {missingPromptId && !available[missingPromptId] && (
                  <SelectItem value={missingPromptId}>
                    {missingPromptName
                      ? `${missingPromptName} (${missingPromptId}) · ${t("profiles.editor.unavailable")}`
                      : t("profiles.editor.missing", { id: missingPromptId })}
                  </SelectItem>
                )}
                {Object.values(available).map((prompt) => (
                  <SelectItem key={prompt.id} value={prompt.id}>
                    {prompt.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div
            className="flex flex-wrap items-center gap-1.5"
            data-unsaved-ignore
          >
            {currentPrompt && (
              <Button
                type="button"
                variant="quiet"
                size="compact"
                onClick={(event) => openAction("copy", event.currentTarget)}
              >
                <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                {t("profiles.resources.editPromptCopy", {
                  defaultValue: "Edit a copy",
                })}
              </Button>
            )}
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={(event) => openAction("import", event.currentTarget)}
            >
              <Download className="h-3.5 w-3.5" aria-hidden="true" />
              {t("profiles.resources.import", { defaultValue: "Import" })}
            </Button>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={(event) => openAction("market", event.currentTarget)}
            >
              <Compass className="h-3.5 w-3.5" aria-hidden="true" />
              {t("profiles.resources.market", { defaultValue: "Market" })}
            </Button>
            <Button
              type="button"
              variant="solid"
              size="compact"
              onClick={(event) => openAction("new", event.currentTarget)}
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
              {t("profiles.resources.newPrompt", {
                defaultValue: "New prompt",
              })}
            </Button>
          </div>
        </div>
        <p className="m-0 text-caption leading-relaxed text-fg-2">
          {t("profiles.editor.instructionHint")}
        </p>
      </div>
      {currentPrompt && (
        <pre
          className={cn(
            "max-h-[50vh] overflow-auto whitespace-pre-wrap break-words p-5 font-mono text-xs leading-relaxed text-fg-1",
            SURFACE_CARD_CLASS,
          )}
        >
          {currentPrompt.content}
        </pre>
      )}
      {(action === "new" || action === "copy") && (
        <PromptFormPanel
          presentation="dialog"
          initialData={
            action === "copy" && currentPrompt
              ? {
                  ...currentPrompt,
                  name:
                    t("profiles.resources.promptCopyName", {
                      defaultValue: "{{name}} (copy)",
                      name: currentPrompt.name,
                    }) + (profileName ? ` · ${profileName}` : ""),
                  createdAt: undefined,
                }
              : undefined
          }
          contextHint={
            action === "copy"
              ? t("profiles.resources.promptCopyHint", {
                  defaultValue:
                    "Save a new copy for this profile draft. The original shared prompt and other profiles stay unchanged.",
                })
              : draftHint
          }
          suggestedTags={[
            ...new Set(
              Object.values(available).flatMap((prompt) => prompt.tags ?? []),
            ),
          ]}
          onSave={savePrompt}
          onClose={closeAction}
        />
      )}
      {(action === "market" || action === "import") && (
        <ProfileResourceDialog
          title={t("profiles.resources.promptMarket", {
            defaultValue: "Discover and import prompts",
          })}
          busy={busy}
          onClose={closeAction}
        >
          <div className="flex min-h-0 flex-1 flex-col overflow-auto px-6 pb-5">
            <PromptDiscoverView
              existingPrompts={available}
              initialSource={action === "import" ? "local" : "templates"}
              onImportCandidates={importCandidates}
              onImported={() => {}}
              onBusyChange={setBusy}
            />
          </div>
        </ProfileResourceDialog>
      )}
    </div>
  );
}
