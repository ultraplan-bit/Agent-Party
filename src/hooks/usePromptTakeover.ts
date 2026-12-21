import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  promptsApi,
  type AgentPromptTakeoverConfig,
  type AppId,
} from "@/lib/api";
import { promptKeys } from "@/lib/query/prompts";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export const TAKEOVER_SUPPORTED_APPS: ReadonlySet<AppId> = new Set<AppId>([
  "dsh",
  "pi",
  "omp",
  "opencode",
  "codex",
  "workbuddy",
  "claude",
  "grokbuild",
  "kimi",
  "hermes",
  "agy",
]);

export function supportsPromptTakeover(app: AppId): boolean {
  return TAKEOVER_SUPPORTED_APPS.has(app);
}

export function usePromptTakeover(app: AppId, enabled: boolean) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const supported = enabled && supportsPromptTakeover(app);

  const statusQuery = useQuery({
    queryKey: promptKeys.takeover(app),
    queryFn: () => promptsApi.getPromptTakeoverStatus(app),
    enabled: supported,
    networkMode: "always",
    refetchOnWindowFocus: false,
  });

  const updateMutation = useMutation({
    mutationFn: (config: AgentPromptTakeoverConfig) =>
      promptsApi.updatePromptTakeover(app, config),
    onSuccess: (next) => {
      queryClient.setQueryData(promptKeys.takeover(app), next);
      void queryClient.invalidateQueries({ queryKey: promptKeys.target(app) });
      toast.success(
        next.config.enabled
          ? t("prompts.takeover.savedEnabled")
          : t("prompts.takeover.savedDisabled"),
      );
    },
    onError: (error) => {
      toast.error(
        extractErrorMessage(error) || t("prompts.takeover.saveFailed"),
      );
      void queryClient.invalidateQueries({
        queryKey: promptKeys.takeover(app),
      });
    },
  });

  const reapplyMutation = useMutation({
    mutationFn: () => promptsApi.reapplyPromptTakeover(app),
    onSuccess: (next) => {
      queryClient.setQueryData(promptKeys.takeover(app), next);
      toast.success(t("prompts.takeover.reapplied"));
    },
    onError: (error) => {
      toast.error(
        extractErrorMessage(error) || t("prompts.takeover.saveFailed"),
      );
    },
  });

  return {
    supported,
    status: statusQuery.data,
    isLoading: statusQuery.isPending,
    isError: statusQuery.isError,
    refetch: statusQuery.refetch,
    isSaving: updateMutation.isPending || reapplyMutation.isPending,
    update: updateMutation.mutateAsync,
    reapply: reapplyMutation.mutateAsync,
  };
}
