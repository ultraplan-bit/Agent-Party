import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cpaCredentialsQueryKey } from "@/lib/api/cpa";
import {
  cpaManagementApi,
  type CpaCredential,
  type CpaCredentialFieldPatch,
  type CpaCredentialModelAlias,
  type CpaOAuthStartOptions,
} from "@/lib/api/cpaManagement";
import {
  fetchCredentialQuota,
  supportsQuotaCheck,
  type CpaQuotaSnapshot,
} from "@/lib/cpa/quota";

export const cpaAuthCredentialsQueryKey = [
  ...cpaCredentialsQueryKey,
  "v8-detail",
] as const;

export const cpaCredentialDetailsQueryKey = (name: string) =>
  ["cpa-credential-details", name] as const;

export const cpaCredentialModelsQueryKey = (name: string) =>
  ["cpa-credential-models", name] as const;

export const cpaCredentialQuotaQueryKey = (authIndex: string) =>
  ["cpa-credential-quota", authIndex] as const;

export const cpaOAuthModelAliasesQueryKey = ["cpa-oauth-model-aliases"] as const;
export const cpaOAuthExcludedModelsQueryKey = [
  "cpa-oauth-excluded-models",
] as const;

export function useCpaCredentialsList(enabled = true) {
  return useQuery({
    queryKey: cpaAuthCredentialsQueryKey,
    queryFn: cpaManagementApi.listCredentials,
    enabled,
    refetchInterval: enabled ? 15_000 : false,
    retry: false,
  });
}

export function useCpaCredentialDetails(name: string | null, enabled = true) {
  return useQuery({
    queryKey: cpaCredentialDetailsQueryKey(name ?? ""),
    queryFn: () => cpaManagementApi.getCredentialDetails(name ?? ""),
    enabled: enabled && Boolean(name),
    retry: false,
  });
}

export function useCpaCredentialModels(name: string | null, enabled = true) {
  return useQuery({
    queryKey: cpaCredentialModelsQueryKey(name ?? ""),
    queryFn: () => cpaManagementApi.getCredentialModels(name ?? ""),
    enabled: enabled && Boolean(name),
    retry: false,
  });
}

export function useCpaCredentialQuota(
  credential: CpaCredential,
  enabled = false,
) {
  const canCheck = supportsQuotaCheck(credential);
  return useQuery<CpaQuotaSnapshot>({
    queryKey: cpaCredentialQuotaQueryKey(credential.auth_index),
    queryFn: () => fetchCredentialQuota(credential),
    enabled: enabled && canCheck,
    staleTime: 5 * 60_000,
    retry: false,
  });
}

export function useFetchCpaCredentialQuota() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (credential: CpaCredential) => fetchCredentialQuota(credential),
    onSuccess: (snapshot, credential) => {
      if (credential.auth_index) {
        client.setQueryData(
          cpaCredentialQuotaQueryKey(credential.auth_index),
          snapshot,
        );
      }
    },
  });
}

export function useRefreshAllCpaQuotas() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (credentials: CpaCredential[]) => {
      const targets = credentials.filter(
        (c) => !c.disabled && supportsQuotaCheck(c),
      );
      const results = await Promise.allSettled(
        targets.map(async (cred) => {
          const snapshot = await fetchCredentialQuota(cred);
          client.setQueryData(
            cpaCredentialQuotaQueryKey(cred.auth_index),
            snapshot,
          );
          return snapshot;
        }),
      );
      return {
        total: targets.length,
        succeeded: results.filter(
          (r) => r.status === "fulfilled" && r.value.status === "ok",
        ).length,
      };
    },
  });
}

export function useStartCpaOAuth() {
  return useMutation({
    mutationFn: (options: CpaOAuthStartOptions) =>
      cpaManagementApi.startOAuthLogin(options),
  });
}

export function useStartCpaSiwcBind() {
  return useMutation({
    mutationFn: (name: string) => cpaManagementApi.startSiwcBind(name),
  });
}

export function useSubmitCpaOAuthCallback() {
  return useMutation({
    mutationFn: cpaManagementApi.submitOAuthCallback,
  });
}

export function useImportCpaVertex() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      filePath,
      location,
    }: {
      filePath: string;
      location?: string;
    }) => cpaManagementApi.importVertexCredential(filePath, location),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useToggleCpaCredential() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      name,
      disabled,
      authIndex,
    }: {
      name: string;
      disabled: boolean;
      authIndex?: string;
    }) => cpaManagementApi.setCredentialDisabled(name, disabled, authIndex),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function usePatchCpaCredentialFields() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      name,
      patch,
    }: {
      name: string;
      patch: CpaCredentialFieldPatch;
    }) => cpaManagementApi.patchCredentialFields(name, patch),
    onSuccess: (_, { name }) => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      void client.invalidateQueries({
        queryKey: cpaCredentialDetailsQueryKey(name),
      });
    },
  });
}

export function useVerifyCpaCredential() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ name, model }: { name: string; model?: string }) =>
      cpaManagementApi.verifyCredential(name, model),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useRefreshCpaCredentials() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => cpaManagementApi.refreshCredentials(),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useResetCpaCooldown() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (authIndex: string) =>
      cpaManagementApi.resetCredentialCooldown(authIndex),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useReleaseCpaSessionAffinity() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (params: { name?: string; authIndex?: string }) =>
      cpaManagementApi.releaseSessionAffinity(params),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useDeleteCpaCredential() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => cpaManagementApi.deleteCredential(name),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useResetCpaPluginQuota() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      pluginId,
      authIndex,
    }: {
      pluginId: string;
      authIndex: string;
    }) => cpaManagementApi.resetPluginQuota(pluginId, authIndex),
    onSuccess: (_, { authIndex }) => {
      void client.invalidateQueries({
        queryKey: cpaCredentialQuotaQueryKey(authIndex),
      });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useCpaOAuthModelAliases(enabled = true) {
  return useQuery({
    queryKey: cpaOAuthModelAliasesQueryKey,
    queryFn: cpaManagementApi.getOAuthModelAliases,
    enabled,
    retry: false,
  });
}

export function useSaveCpaOAuthModelAliases() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      channel,
      aliases,
    }: {
      channel: string;
      aliases: CpaCredentialModelAlias[];
    }) => cpaManagementApi.saveOAuthModelAliases(channel, aliases),
    onSuccess: () => {
      void client.invalidateQueries({
        queryKey: cpaOAuthModelAliasesQueryKey,
      });
    },
  });
}

export function useCpaOAuthExcludedModels(enabled = true) {
  return useQuery({
    queryKey: cpaOAuthExcludedModelsQueryKey,
    queryFn: cpaManagementApi.getOAuthExcludedModels,
    enabled,
    retry: false,
  });
}

export function useSaveCpaOAuthExcludedModels() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      channel,
      models,
    }: {
      channel: string;
      models: string[];
    }) => cpaManagementApi.saveOAuthExcludedModels(channel, models),
    onSuccess: () => {
      void client.invalidateQueries({
        queryKey: cpaOAuthExcludedModelsQueryKey,
      });
    },
  });
}
