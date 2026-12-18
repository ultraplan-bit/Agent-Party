import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  cpaApi,
  cpaCoreQueryKey,
  cpaCredentialsQueryKey,
  cpaExternalKeysQueryKey,
  cpaResidentQueryKey,
  cpaResidentServerConfigQueryKey,
  cpaRoutingConfigQueryKey,
  type CpaRoutingConfig,
  type CpaServerConfig,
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
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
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
      void client.invalidateQueries({ queryKey: cpaRoutingConfigQueryKey });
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
    mutationFn: (name: string) => cpaApi.createExternalKey(name),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaExternalKeysQueryKey });
    },
  });
}

export function useDeleteCpaExternalKey() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (keyId: string) => cpaApi.deleteExternalKey(keyId),
    onSuccess: (remaining) => {
      client.setQueryData(cpaExternalKeysQueryKey, remaining);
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
    },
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
