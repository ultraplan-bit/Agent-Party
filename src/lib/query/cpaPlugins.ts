import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cpaCredentialsQueryKey, cpaResidentQueryKey } from "@/lib/api/cpa";
import {
  cpaManagementApi,
  type CpaHttpMethod,
  type CpaPluginEntry,
} from "@/lib/api/cpaManagement";

export const cpaPluginsQueryKey = ["cpa-plugins"] as const;
export const cpaPluginStoreQueryKey = ["cpa-plugin-store"] as const;
export const cpaPluginConfigQueryKey = (pluginId: string) =>
  ["cpa-plugin-config", pluginId] as const;

export function useCpaPluginsList(enabled = true) {
  return useQuery({
    queryKey: cpaPluginsQueryKey,
    queryFn: cpaManagementApi.listPlugins,
    enabled,
    staleTime: 15_000,
    retry: false,
  });
}

export function useCpaPluginStore(enabled = true) {
  return useQuery({
    queryKey: cpaPluginStoreQueryKey,
    queryFn: () => cpaManagementApi.listPluginStore(false),
    enabled,
    staleTime: 60_000,
    retry: false,
  });
}

export function useRefreshCpaPluginStore() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => cpaManagementApi.listPluginStore(true),
    onSuccess: (data) => {
      client.setQueryData(cpaPluginStoreQueryKey, data);
    },
  });
}

export function useCpaPluginConfig(pluginId: string | null, enabled = true) {
  return useQuery({
    queryKey: cpaPluginConfigQueryKey(pluginId ?? ""),
    queryFn: () => cpaManagementApi.getPluginConfig(pluginId ?? ""),
    enabled: enabled && Boolean(pluginId),
    retry: false,
  });
}

export function useToggleCpaPlugin() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      pluginId,
      enabled,
    }: {
      pluginId: string;
      enabled: boolean;
    }) => cpaManagementApi.setPluginEnabled(pluginId, enabled),
    onSuccess: (_, { pluginId }) => {
      void client.invalidateQueries({ queryKey: cpaPluginsQueryKey });
      void client.invalidateQueries({ queryKey: cpaPluginStoreQueryKey });
      void client.invalidateQueries({
        queryKey: cpaPluginConfigQueryKey(pluginId),
      });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useSaveCpaPluginConfig() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      pluginId,
      config,
    }: {
      pluginId: string;
      config: Record<string, unknown>;
    }) => cpaManagementApi.putPluginConfig(pluginId, config),
    onSuccess: (_, { pluginId }) => {
      void client.invalidateQueries({ queryKey: cpaPluginsQueryKey });
      void client.invalidateQueries({
        queryKey: cpaPluginConfigQueryKey(pluginId),
      });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useInstallCpaStorePlugin() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      pluginId,
      version,
    }: {
      pluginId: string;
      version?: string;
    }) => cpaManagementApi.installPluginFromStore(pluginId, version),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaPluginsQueryKey });
      void client.invalidateQueries({ queryKey: cpaPluginStoreQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      void client.invalidateQueries({ queryKey: cpaResidentQueryKey });
    },
  });
}

export function useDeleteCpaPlugin() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (pluginId: string) => cpaManagementApi.deletePlugin(pluginId),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaPluginsQueryKey });
      void client.invalidateQueries({ queryKey: cpaPluginStoreQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
    },
  });
}

export function useInstallLocalCpaPlugin() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (filePath: string) =>
      cpaManagementApi.installLocalPlugin(filePath),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: cpaPluginsQueryKey });
      void client.invalidateQueries({ queryKey: cpaPluginStoreQueryKey });
      void client.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      void client.invalidateQueries({ queryKey: cpaResidentQueryKey });
    },
  });
}

export function useInvokeCpaPluginRoute() {
  return useMutation({
    mutationFn: ({
      plugin,
      method,
      subpath,
      body,
    }: {
      plugin: Pick<
        CpaPluginEntry,
        "id" | "runtime_generation" | "artifact_sha256"
      >;
      method: CpaHttpMethod;
      subpath: string;
      body?: unknown;
    }) => cpaManagementApi.invokePluginRoute(plugin, method, subpath, body),
  });
}
