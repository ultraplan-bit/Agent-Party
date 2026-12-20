import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cpaCredentialsQueryKey, cpaResidentQueryKey } from "@/lib/api/cpa";
import {
  cpaManagementApi,
  type CpaHttpMethod,
  type CpaPluginEntry,
  type CpaPluginExtensionManifest,
} from "@/lib/api/cpaManagement";

export const cpaPluginsQueryKey = ["cpa-plugins"] as const;
export const cpaPluginStoreQueryKey = ["cpa-plugin-store"] as const;
export const cpaPluginManifestsQueryKey = ["cpa-plugin-manifests"] as const;
export const cpaPluginConfigQueryKey = (pluginId: string) =>
  ["cpa-plugin-config", pluginId] as const;

export function useCpaPluginManifests(
  plugins: CpaPluginEntry[],
  enabled = true,
) {
  const activeKey = plugins
    .filter((p) => p.effective_enabled && p.registered && p.runtime_generation != null)
    .map((p) => `${p.id}@${p.runtime_generation}`)
    .sort()
    .join(",");

  return useQuery<Record<string, CpaPluginExtensionManifest>>({
    queryKey: [...cpaPluginManifestsQueryKey, activeKey],
    queryFn: async () => {
      const targets = plugins.filter(
        (p) => p.effective_enabled && p.registered && p.runtime_generation != null,
      );
      const out: Record<string, CpaPluginExtensionManifest> = {};
      await Promise.allSettled(
        targets.map(async (plugin) => {
          const manifest =
            await cpaManagementApi.fetchPluginExtensionManifest(plugin);
          if (manifest) {
            out[plugin.id] = manifest;
          }
        }),
      );
      return out;
    },
    enabled: enabled && activeKey.length > 0,
    staleTime: 30_000,
    retry: false,
  });
}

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
      sourceId,
    }: {
      pluginId: string;
      version?: string;
      sourceId?: string;
    }) => cpaManagementApi.installPluginFromStore(pluginId, version, sourceId),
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
