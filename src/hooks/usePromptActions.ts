import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { promptsApi, type AppId, type Prompt } from "@/lib/api";
import { promptKeys } from "@/lib/query/prompts";
import { extractErrorMessage } from "@/utils/errorUtils";

const EMPTY_PROMPTS: Record<string, Prompt> = {};

/** The library has one identity; changing Agent only changes the target snapshot. */
export function usePromptActions(appId: AppId, available = true) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const writeLock = useRef(false);
  const [pending, setPending] = useState(false);
  const library = useQuery({
    queryKey: promptKeys.list(),
    queryFn: () => promptsApi.getPrompts(),
    networkMode: "always",
  });
  const target = useQuery({
    queryKey: promptKeys.target(appId),
    queryFn: () => promptsApi.getPromptTarget(appId),
    networkMode: "always",
    enabled: available,
  });

  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: promptKeys.all });
    return queryClient.getQueryState(promptKeys.list())?.status !== "error";
  };
  const write = async (
    action: () => Promise<void>,
    changesApplication = false,
  ): Promise<boolean> => {
    if (writeLock.current) return false;
    writeLock.current = true;
    setPending(true);
    try {
      await action();
      try {
        if (!(await refresh())) toast.error(t("prompts.library.refreshFailed"));
      } catch {
        toast.error(t("prompts.library.refreshFailed"));
      }
      return true;
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("prompts.library.writeFailed"),
      );
      return false;
    } finally {
      if (changesApplication) {
        void queryClient.invalidateQueries({ queryKey: ["profiles"] });
      }
      writeLock.current = false;
      setPending(false);
    }
  };

  return {
    prompts: library.data ?? EMPTY_PROMPTS,
    library,
    target,
    pending,
    refresh,
    savePrompt: (id: string, prompt: Prompt) =>
      write(async () => {
        await promptsApi.upsertPrompt(id, prompt);
        queryClient.setQueryData<Record<string, Prompt>>(
          promptKeys.list(),
          (current) => ({ ...current, [id]: prompt }),
        );
      }),
    savePromptsBatch: (entries: Array<{ id: string; prompt: Prompt }>) =>
      entries.length === 0
        ? Promise.resolve(true)
        : write(async () => {
            for (const { id, prompt } of entries) {
              await promptsApi.upsertPrompt(id, prompt);
            }
            queryClient.setQueryData<Record<string, Prompt>>(
              promptKeys.list(),
              (current) => {
                const next = { ...current };
                for (const { id, prompt } of entries) {
                  next[id] = prompt;
                }
                return next;
              },
            );
          }),
    deletePrompt: (id: string) =>
      write(async () => {
        await promptsApi.deletePrompt(id);
        queryClient.setQueryData<Record<string, Prompt>>(
          promptKeys.list(),
          (current) => {
            const next = { ...current };
            delete next[id];
            return next;
          },
        );
      }),
    deletePromptsBatch: (ids: string[]) =>
      ids.length === 0
        ? Promise.resolve(true)
        : write(async () => {
            for (const id of ids) {
              await promptsApi.deletePrompt(id);
            }
            queryClient.setQueryData<Record<string, Prompt>>(
              promptKeys.list(),
              (current) => {
                const next = { ...current };
                for (const id of ids) {
                  delete next[id];
                }
                return next;
              },
            );
          }),
    importFromFile: () =>
      available
        ? write(async () => {
            await promptsApi.importFromFile(appId);
          })
        : Promise.resolve(false),
    applyPrompt: (
      id: string,
      expectedRevision: string,
      expectedContent: string,
    ) =>
      available
        ? write(async () => {
            await promptsApi.applyPrompt(
              appId,
              id,
              expectedRevision,
              expectedContent,
            );
          }, true)
        : Promise.resolve(false),
    removeApplication: (revision: string) =>
      available
        ? write(async () => {
            await promptsApi.removePromptApplication(appId, revision);
          }, true)
        : Promise.resolve(false),
  };
}
