import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { proxyKeys } from "@/lib/query/proxy";
import {
  cpaApi,
  cpaAccessApiKeysQueryKey,
  cpaAgentRouteConfigQueryKey,
  cpaApiKeyGroupsQueryKey,
  cpaCoreQueryKey,
  cpaCredentialDiagnosticsQueryKey,
  cpaCredentialsQueryKey,
  cpaExternalKeysQueryKey,
  cpaFullConfigQueryKey,
  cpaModelsQueryKey,
  cpaResidentQueryKey,
  cpaResidentServerConfigQueryKey,
  cpaRoutingConfigQueryKey,
  type CpaAgentRouteConfig,
  type CpaApiKeyGroupTarget,
  type CpaDownloadSource,
  type CpaRoutingConfig,
  type CpaServerConfig,
  type SaveCpaApiKeyGroupInput,
} from "@/lib/api/cpa";

export function useCpaCoreStatus(enabled = true) {
  return useQuery({
    queryKey: cpaCoreQueryKey,
    queryFn: cpaApi.status,
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

export function useCpaResidentStatus(enabled = true) {
  return useQuery({
    queryKey: cpaResidentQueryKey,
    queryFn: cpaApi.residentStatus,
    enabled,
    refetchInterval: enabled
      ? (query) => {
          const data = query.state.data;
          if (!data || data.state === "starting") return 1500;
          return data.running ? 10_000 : 5000;
        }
      : false,
    placeholderData: (previousData) => previousData,
    retry: false,
  });
}

export function useRestartCpaResident() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: cpaApi.restartResident,
    onSuccess: (data) => {
      client.setQueryData(cpaResidentQueryKey, data);
      void client.invalidateQueries({ queryKey: proxyKeys.status });
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      void client.invalidateQueries({ queryKey: cpaApiKeyGroupsQueryKey });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useCpaResidentServerConfig(enabled = true) {
  return useQuery({
    queryKey: cpaResidentServerConfigQueryKey,
    queryFn: cpaApi.getResidentServerConfig,
    enabled,
    retry: false,
  });
}

export function useSetCpaResidentServerConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (config: CpaServerConfig) =>
      cpaApi.setResidentServerConfig(config),
    onSuccess: (status) => {
      client.setQueryData(cpaResidentQueryKey, status);
      void client.invalidateQueries({ queryKey: proxyKeys.status });
      void client.invalidateQueries({
        queryKey: cpaResidentServerConfigQueryKey,
      });
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      void client.invalidateQueries({ queryKey: cpaApiKeyGroupsQueryKey });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useTestCpaRemoteConnection() {
  return useMutation({
    mutationFn: ({
      managementUrl,
      managementKey,
    }: {
      managementUrl: string;
      managementKey: string;
    }) => cpaApi.testRemoteConnection(managementUrl, managementKey),
  });
}

export function useSyncCpaProviderPool() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => cpaApi.syncProviderPool(),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaApiKeyGroupsQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useCpaApiKeyGroups(enabled = true) {
  return useQuery({
    queryKey: cpaApiKeyGroupsQueryKey,
    queryFn: cpaApi.listApiKeyGroups,
    enabled,
    retry: false,
  });
}

export function useSaveCpaApiKeyGroup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: SaveCpaApiKeyGroupInput) =>
      cpaApi.saveApiKeyGroup(input),
    onSuccess: (snapshot) => {
      client.setQueryData(cpaApiKeyGroupsQueryKey, snapshot);
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useDeleteCpaApiKeyGroup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (target: CpaApiKeyGroupTarget) =>
      cpaApi.deleteApiKeyGroup(target),
    onSuccess: (snapshot) => {
      client.setQueryData(cpaApiKeyGroupsQueryKey, snapshot);
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useToggleCpaApiKeyGroup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      target,
      disabled,
    }: {
      target: CpaApiKeyGroupTarget;
      disabled: boolean;
    }) => cpaApi.toggleApiKeyGroup(target, disabled),
    onSuccess: (snapshot) => {
      client.setQueryData(cpaApiKeyGroupsQueryKey, snapshot);
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useCpaModels(enabled = true) {
  return useQuery({
    queryKey: cpaModelsQueryKey,
    queryFn: cpaApi.listModels,
    enabled,
    staleTime: 15_000,
    retry: false,
  });
}

export function useCpaAgentRouteConfig(appType: string, enabled = true) {
  return useQuery({
    queryKey: cpaAgentRouteConfigQueryKey(appType),
    queryFn: () => cpaApi.getAgentRouteConfig(appType),
    enabled,
    retry: false,
  });
}

export function useSetCpaAgentRouteConfig(appType: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (config: CpaAgentRouteConfig) =>
      cpaApi.setAgentRouteConfig(appType, config),
    onSuccess: (saved) => {
      client.setQueryData(cpaAgentRouteConfigQueryKey(appType), saved);
    },
  });
}

export function useSyncCpaGatewayProvider(appType: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (config: CpaAgentRouteConfig) =>
      cpaApi.syncGatewayProvider(appType, config),
    onSuccess: (saved) => {
      client.setQueryData(cpaAgentRouteConfigQueryKey(appType), saved);
      void client.invalidateQueries({ queryKey: ["providers", appType] });
      void client.invalidateQueries({ queryKey: ["openclaw"] });
      void client.invalidateQueries({ queryKey: ["hermes"] });
      void client.invalidateQueries({ queryKey: ["pi"] });
      void client.invalidateQueries({ queryKey: ["omp"] });
    },
  });
}

export function useRemoveCpaGatewayProvider(appType: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => cpaApi.removeGatewayProvider(appType),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["providers", appType] });
      void client.invalidateQueries({ queryKey: ["openclaw"] });
      void client.invalidateQueries({ queryKey: ["hermes"] });
      void client.invalidateQueries({ queryKey: ["pi"] });
      void client.invalidateQueries({ queryKey: ["omp"] });
    },
  });
}

export function useCpaFullConfig(enabled = true) {
  return useQuery({
    queryKey: cpaFullConfigQueryKey,
    queryFn: cpaApi.getFullConfig,
    enabled,
    retry: false,
  });
}

export function usePatchCpaConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (patch: Record<string, unknown>) => cpaApi.patchConfig(patch),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaApiKeyGroupsQueryKey });
    },
  });
}

export function usePutCpaFullConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      config,
      etag,
    }: {
      config: Record<string, unknown>;
      etag?: string | null;
    }) => cpaApi.putFullConfig(config, etag),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaApiKeyGroupsQueryKey });
    },
  });
}

export function useCpaCredentialDiagnostics(
  providerId: string | null,
  enabled = true,
) {
  return useQuery({
    queryKey: cpaCredentialDiagnosticsQueryKey(providerId ?? ""),
    queryFn: () => cpaApi.getCredentialDiagnostics(providerId ?? "", 25),
    enabled: enabled && Boolean(providerId),
    retry: false,
  });
}

export function useReinstallCpaCore() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: cpaApi.reinstall,
    onSuccess: (data) => {
      client.setQueryData(cpaCoreQueryKey, data);
      void client.invalidateQueries({ queryKey: cpaResidentQueryKey });
      void client.invalidateQueries({ queryKey: proxyKeys.status });
    },
  });
}

export function useCheckLatestCpaCore() {
  return useMutation({
    mutationFn: (source?: CpaDownloadSource) => cpaApi.checkLatestCore(source),
  });
}

export function useListCpaCoreVersions() {
  return useMutation({
    mutationFn: (source?: CpaDownloadSource) => cpaApi.listCoreVersions(source),
  });
}

export function useInstallCpaCoreVersion() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      version,
      source,
    }: {
      version: string;
      source?: CpaDownloadSource;
    }) => cpaApi.installCoreVersion(version, source),
    onSuccess: (data) => {
      client.setQueryData(cpaCoreQueryKey, data);
      void client.invalidateQueries({ queryKey: cpaResidentQueryKey });
      void client.invalidateQueries({ queryKey: proxyKeys.status });
      void client.invalidateQueries({ queryKey: cpaModelsQueryKey });
    },
  });
}

export function useCpaRoutingConfig(enabled = true) {
  return useQuery({
    queryKey: cpaRoutingConfigQueryKey,
    queryFn: cpaApi.getRoutingConfig,
    enabled,
    retry: false,
  });
}

export function useUpdateCpaRoutingConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (patch: CpaRoutingConfig) => cpaApi.updateRoutingConfig(patch),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
    },
  });
}

export function useCpaExternalKeys(enabled = true) {
  return useQuery({
    queryKey: cpaExternalKeysQueryKey,
    queryFn: cpaApi.listExternalKeys,
    enabled,
    retry: false,
  });
}

export function useCreateCpaExternalKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (
      input: string | { name: string; key?: string | null },
    ) =>
      typeof input === "string"
        ? cpaApi.createExternalKey(input)
        : cpaApi.createExternalKey(input.name, input.key),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaExternalKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaAccessApiKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useUpdateCpaExternalKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      keyId,
      name,
      key,
    }: {
      keyId: string;
      name: string;
      key?: string | null;
    }) => cpaApi.updateExternalKey(keyId, name, key),
    onSuccess: (updated) => {
      client.setQueryData(cpaExternalKeysQueryKey, updated);
      void client.invalidateQueries({ queryKey: cpaAccessApiKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useDeleteCpaExternalKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (keyId: string) => cpaApi.deleteExternalKey(keyId),
    onSuccess: (remaining) => {
      client.setQueryData(cpaExternalKeysQueryKey, remaining);
      void client.invalidateQueries({ queryKey: cpaAccessApiKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useToggleCpaExternalKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ keyId, enabled }: { keyId: string; enabled: boolean }) =>
      cpaApi.toggleExternalKey(keyId, enabled),
    onSuccess: (updated) => {
      client.setQueryData(cpaExternalKeysQueryKey, updated);
      void client.invalidateQueries({ queryKey: cpaAccessApiKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useCpaAccessApiKeys(enabled = true) {
  return useQuery({
    queryKey: cpaAccessApiKeysQueryKey,
    queryFn: cpaApi.listAccessApiKeys,
    enabled,
    retry: false,
  });
}

export function useReplaceCpaAccessApiKeys() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      keys,
      etag,
    }: {
      keys: string[];
      etag?: string | null;
    }) => cpaApi.replaceAccessApiKeys(keys, etag),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaAccessApiKeysQueryKey });
      void client.invalidateQueries({ queryKey: cpaFullConfigQueryKey });
    },
  });
}

export function useResetAllCpaCooldowns() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => cpaApi.resetAllCooldowns(),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useReleaseAllCpaSessionAffinity() {
  return useMutation({
    mutationFn: () => cpaApi.releaseAllSessionAffinity(),
  });
}

export function useCpaCredentials(enabled = true) {
  return useQuery({
    queryKey: cpaCredentialsQueryKey,
    queryFn: cpaApi.listCredentials,
    enabled,
    refetchInterval: enabled ? 15_000 : false,
    retry: false,
  });
}

export function useResetCpaCredentialCooldown() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (authIndex: string) =>
      cpaApi.resetCredentialCooldown(authIndex),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}
