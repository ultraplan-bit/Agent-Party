import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { providerLibraryApi, type AppId } from "@/lib/api";
import type { EndpointChanges } from "@/lib/api/providers";
import { proxyKeys } from "@/lib/query/proxy";
import type { ProviderAppBinding, UnifiedProvider } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";

export const unifiedProviderKeys = {
  all: ["unified-providers"] as const,
  references: (id: string) => ["unified-providers", id, "references"] as const,
  bindings: (id: string) => ["unified-providers", id, "bindings"] as const,
};

export function useUnifiedProvidersQuery(enabled = true) {
  return useQuery({
    enabled,
    networkMode: "always",
    queryKey: unifiedProviderKeys.all,
    queryFn: () => providerLibraryApi.getAll(),
  });
}

export function useProviderReferencesQuery(id: string | null, enabled = true) {
  return useQuery({
    enabled: enabled && Boolean(id),
    networkMode: "always",
    refetchOnMount: "always",
    queryKey: unifiedProviderKeys.references(id ?? ""),
    queryFn: () => providerLibraryApi.getReferences(id!),
  });
}

export function useProviderAppBindingsQuery(
  providerId: string | null,
  enabled = true,
) {
  return useQuery({
    enabled: enabled && Boolean(providerId),
    networkMode: "always",
    queryKey: unifiedProviderKeys.bindings(providerId ?? ""),
    queryFn: () => providerLibraryApi.getBindings(providerId!),
  });
}

export function useSaveUnifiedProviderMutation() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    networkMode: "always",
    mutationFn: ({
      provider,
      endpointChanges,
    }: {
      provider: UnifiedProvider;
      endpointChanges?: EndpointChanges;
    }) => providerLibraryApi.save(provider, endpointChanges),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: unifiedProviderKeys.all }),
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
        queryClient.invalidateQueries({ queryKey: ["profiles"] }),
      ]);
      toast.success(t("notifications.updateSuccess"), { closeButton: true });
    },
    onError: (error: Error) => {
      toast.error(extractErrorMessage(error) || t("common.unknown"), {
        closeButton: true,
      });
    },
  });
}

export function useDeleteUnifiedProviderMutation() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    networkMode: "always",
    mutationFn: (id: string) => providerLibraryApi.delete(id),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: unifiedProviderKeys.all }),
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
        queryClient.invalidateQueries({ queryKey: ["profiles"] }),
      ]);
      toast.success(t("notifications.deleteSuccess"), { closeButton: true });
    },
    onError: (error: Error) => {
      toast.error(extractErrorMessage(error) || t("common.unknown"), {
        closeButton: true,
      });
    },
  });
}

export function useSetProviderAppBindingMutation() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    networkMode: "always",
    mutationFn: (binding: ProviderAppBinding) =>
      providerLibraryApi.setBinding(binding),
    onSuccess: async (_, binding) => {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: unifiedProviderKeys.bindings(binding.providerId),
        }),
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
      ]);
    },
    onError: (error: Error) => {
      toast.error(extractErrorMessage(error) || t("common.unknown"), {
        closeButton: true,
      });
    },
  });
}

export function useDetachProviderRuntimeReferenceMutation() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    networkMode: "always",
    mutationFn: async ({
      providerId,
      appTypes,
    }: {
      providerId: string;
      appTypes: string[];
    }) => {
      for (const appType of appTypes) {
        await providerLibraryApi.detachRuntimeReference(providerId, appType);
      }
    },
    onSuccess: async (_, { providerId }) => {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: unifiedProviderKeys.references(providerId),
        }),
        queryClient.invalidateQueries({ queryKey: unifiedProviderKeys.all }),
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
        queryClient.invalidateQueries({ queryKey: ["profiles"] }),
        queryClient.invalidateQueries({ queryKey: proxyKeys.status }),
        queryClient.invalidateQueries({ queryKey: proxyKeys.takeoverStatus }),
      ]);
      toast.success(
        t("providerLibrary.detachedRuntimeReferences", {
          defaultValue: "已解除运行态引用，现在可以删除该供应商",
        }),
        { closeButton: true },
      );
    },
    onError: (error: Error) => {
      toast.error(extractErrorMessage(error) || t("common.unknown"), {
        closeButton: true,
      });
    },
  });
}

export function useDeleteProviderAppBindingMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    networkMode: "always",
    mutationFn: ({
      providerId,
      appType,
    }: {
      providerId: string;
      appType: AppId;
    }) => providerLibraryApi.deleteBinding(providerId, appType),
    onSuccess: async (_, { providerId }) => {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: unifiedProviderKeys.bindings(providerId),
        }),
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
      ]);
    },
  });
}
