import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  cpaApi,
  cpaCoreQueryKey,
  cpaDiagnosticsQueryKey,
  cpaProviderHealthQueryKey,
  cpaResidentQueryKey,
  cpaResidentServerConfigQueryKey,
  cpaRoutingPolicyQueryKey,
  universalGatewayQueryKey,
  type CpaRoutingPolicy,
  type CpaServerConfig,
  type UniversalGatewayConfig,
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
    refetchInterval: enabled ? 10_000 : false,
    retry: false,
  });
}

export function useRestartCpaResident() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: cpaApi.restartResident,
    onSuccess: (data) => {
      client.setQueryData(cpaResidentQueryKey, data);
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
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
    onSuccess: (status, config) => {
      client.setQueryData(cpaResidentQueryKey, status);
      client.setQueryData(cpaResidentServerConfigQueryKey, {
        listenAddress: status.configuredHost || config.listenAddress,
        listenPort: status.configuredPort || config.listenPort,
      });
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
    },
  });
}

export function useCpaDiagnostics(enabled = true) {
  return useQuery({
    queryKey: cpaDiagnosticsQueryKey,
    queryFn: cpaApi.diagnostics,
    enabled,
    refetchInterval: enabled ? 10_000 : false,
    retry: false,
  });
}

export function useCpaRoutingPolicy(appType: string, enabled = true) {
  return useQuery({
    queryKey: cpaRoutingPolicyQueryKey(appType),
    queryFn: () => cpaApi.getRoutingPolicy(appType),
    enabled: enabled && Boolean(appType),
    retry: false,
  });
}

export function useSetCpaRoutingPolicy() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      appType,
      policy,
    }: {
      appType: string;
      policy: CpaRoutingPolicy;
    }) => cpaApi.setRoutingPolicy(appType, policy),
    onSuccess: (saved, { appType }) => {
      client.setQueryData(cpaRoutingPolicyQueryKey(appType), saved);
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
    },
  });
}

export function useCpaProviderHealth(namespace: string, enabled = true) {
  return useQuery({
    queryKey: cpaProviderHealthQueryKey(namespace),
    queryFn: () => cpaApi.providerHealth(namespace),
    enabled: enabled && Boolean(namespace),
    refetchInterval: enabled ? 10_000 : false,
    retry: false,
  });
}

export function useResetCpaProviderCooldown() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      namespace,
      providerId,
    }: {
      namespace: string;
      providerId: string;
    }) => cpaApi.resetProviderCooldown(namespace, providerId),
    onSuccess: (_res, { namespace }) => {
      void client.invalidateQueries({
        queryKey: cpaProviderHealthQueryKey(namespace),
      });
    },
  });
}

export function useRestartCpaKernel() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (namespace: string) => cpaApi.restartKernel(namespace),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
    },
  });
}

export function useReinstallCpaCore() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: cpaApi.reinstall,
    onSuccess: (data) => {
      client.setQueryData(cpaCoreQueryKey, data);
      void client.invalidateQueries({ queryKey: cpaResidentQueryKey });
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
    },
  });
}

export function useUniversalGatewayConfig(enabled = true) {
  return useQuery({
    queryKey: universalGatewayQueryKey,
    queryFn: cpaApi.getUniversalGatewayConfig,
    enabled,
    retry: false,
  });
}

export function useSaveUniversalGatewayConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (config: UniversalGatewayConfig) =>
      cpaApi.saveUniversalGatewayConfig(config),
    onSuccess: (saved) => {
      client.setQueryData(universalGatewayQueryKey, saved);
      void client.invalidateQueries({ queryKey: cpaDiagnosticsQueryKey });
    },
  });
}

export function useCreateUniversalGatewayKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => cpaApi.createUniversalGatewayKey(name),
    onSuccess: (created) => {
      client.setQueryData<UniversalGatewayConfig>(
        universalGatewayQueryKey,
        (current) =>
          current
            ? {
                ...current,
                apiKeys: [
                  ...current.apiKeys.filter((key) => key.id !== created.id),
                  created,
                ],
              }
            : current,
      );
      return client.invalidateQueries({ queryKey: universalGatewayQueryKey });
    },
  });
}

export function useDeleteUniversalGatewayKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (keyId: string) => cpaApi.deleteUniversalGatewayKey(keyId),
    onSuccess: (saved) => {
      client.setQueryData(universalGatewayQueryKey, saved);
    },
  });
}

export function useToggleUniversalGatewayKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ keyId, enabled }: { keyId: string; enabled: boolean }) =>
      cpaApi.toggleUniversalGatewayKey(keyId, enabled),
    onSuccess: (saved) => {
      client.setQueryData(universalGatewayQueryKey, saved);
    },
  });
}
