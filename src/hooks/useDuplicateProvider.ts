import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { piApi, providersApi, type AppId } from "@/lib/api";
import type { Provider } from "@/types";
import type { useProviderActions } from "@/hooks/useProviderActions";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { hermesKeys } from "@/hooks/useHermes";
import { deepClone } from "@/utils/deepClone";
import { isOfficialAccount } from "@/utils/providerCapabilities";
import {
  COPILOT_PROVIDER_ID_MAX,
  normalizeCopilotProviderId,
} from "@/config/copilotConfig";
import {
  hasOpencodeDefinition,
  isNativeOpencodeConfig,
} from "@/components/providers/forms/helpers/opencodeFormUtils";
import { extractErrorMessage } from "@/utils/errorUtils";
import { toast } from "@/lib/toast";

/** Copies preserve Agent-specific identities without overwriting native providers. */
export function useDuplicateProvider(
  activeApp: AppId,
  providers: Record<string, Provider>,
  addProvider: ReturnType<typeof useProviderActions>["addProvider"],
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const generateUniqueProviderCopyKey = (
    originalKey: string,
    existingKeys: string[],
  ): string => {
    const baseKey = `${originalKey}-copy`;

    if (!existingKeys.includes(baseKey)) {
      return baseKey;
    }

    let counter = 2;
    while (existingKeys.includes(`${baseKey}-${counter}`)) {
      counter++;
    }
    return `${baseKey}-${counter}`;
  };

  const handleDuplicateProvider = async (provider: Provider) => {
    if (
      activeApp === "opencode" &&
      provider.category !== "omo" &&
      provider.category !== "omo-slim"
    ) {
      // A copy gets a new ID, so it cannot inherit a built-in definition.
      // Native V2 declarations name their package in `package`, not `npm`.
      const isNative = isNativeOpencodeConfig(
        JSON.stringify(provider.settingsConfig),
        provider.meta?.opencodeConfigFormat,
      );
      if (
        !hasOpencodeDefinition(
          provider.settingsConfig,
          isNative ? "package" : "npm",
        )
      ) {
        toast.error(
          t(
            isNative
              ? "opencode.duplicateRequiresNativeDefinition"
              : "opencode.duplicateRequiresDefinition",
          ),
        );
        return;
      }
    }

    const newSortIndex =
      provider.sortIndex !== undefined ? provider.sortIndex + 1 : undefined;

    const duplicatedProvider: Omit<Provider, "id" | "createdAt"> & {
      providerKey?: string;
      addToLive?: boolean;
    } = {
      name: `${provider.name} copy`,
      settingsConfig: deepClone(provider.settingsConfig),
      websiteUrl: provider.websiteUrl,
      category: provider.category,
      sortIndex: newSortIndex, // 复制原 sortIndex + 1
      meta: provider.meta ? deepClone(provider.meta) : undefined,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };

    if (
      activeApp === "opencode" ||
      activeApp === "openclaw" ||
      activeApp === "hermes" ||
      activeApp === "pi" ||
      activeApp === "omp"
    ) {
      let liveProviderIds: string[] = [];
      try {
        liveProviderIds =
          activeApp === "opencode"
            ? await queryClient.ensureQueryData({
                queryKey: ["opencodeLiveProviderIds"],
                queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
              })
            : activeApp === "openclaw"
              ? await queryClient.ensureQueryData({
                  queryKey: openclawKeys.liveProviderIds,
                  queryFn: () => providersApi.getOpenClawLiveProviderIds(),
                })
              : activeApp === "hermes"
                ? await queryClient.ensureQueryData({
                    queryKey: hermesKeys.liveProviderIds,
                    queryFn: () => providersApi.getHermesLiveProviderIds(),
                  })
                : (
                    await queryClient.ensureQueryData({
                      queryKey: [activeApp, "currentState"],
                      queryFn: () =>
                        piApi.getCurrentState(
                          activeApp === "omp" ? "omp" : "pi",
                        ),
                    })
                  ).enabledProviderIds;
      } catch (error) {
        console.error(
          "[App] Failed to load live provider IDs for duplication",
          error,
        );
        const errorMessage = extractErrorMessage(error);
        toast.error(
          t("provider.duplicateLiveIdsLoadFailed", {
            defaultValue: "读取配置中的供应商标识失败，请先修复配置后再试",
          }) + (errorMessage ? `: ${errorMessage}` : ""),
        );
        return;
      }
      const existingKeys = Array.from(
        new Set([...Object.keys(providers), ...liveProviderIds]),
      );
      duplicatedProvider.providerKey = generateUniqueProviderCopyKey(
        provider.id,
        existingKeys,
      );
      duplicatedProvider.addToLive = false;
    } else if (
      activeApp === "mcode" ||
      activeApp === "dsh" ||
      activeApp === "kimi"
    ) {
      // The MCode list already includes its live custom nodes; the backend
      // rejects a key that MCode itself owns.
      duplicatedProvider.providerKey = generateUniqueProviderCopyKey(
        provider.id,
        Object.keys(providers),
      );
      if (activeApp === "kimi") {
        const models = duplicatedProvider.settingsConfig.models ?? {};
        duplicatedProvider.settingsConfig.models = Object.fromEntries(
          Object.entries(models).map(([key, value]) => [
            `${duplicatedProvider.providerKey}/${key.startsWith(`${provider.id}/`) ? key.slice(provider.id.length + 1) : key}`,
            {
              ...(value as Record<string, unknown>),
              provider: duplicatedProvider.providerKey,
            },
          ]),
        );
        duplicatedProvider.addToLive = false;
      }
    } else if (activeApp === "workbuddy" || activeApp === "codebuddy") {
      // Model IDs are unique in either Agent's models.json. Keep the copy out
      // of the file until its model list is edited.
      duplicatedProvider.providerKey = generateUniqueProviderCopyKey(
        provider.id,
        Object.keys(providers),
      );
      duplicatedProvider.addToLive = false;
    } else if (activeApp === "copilot") {
      // 自带模型卡的 id 就是 providers.json 里的供应商名，副本另起一个；官方卡仍用随机 id。
      // 副本都先不写进 providers.json（官方卡本来就不写）
      if (!isOfficialAccount(activeApp, provider)) {
        // 后端要求供应商名不超过 64 个字符：给「-copy-N」留出位置再截断
        const base =
          normalizeCopilotProviderId(provider.id).slice(
            0,
            COPILOT_PROVIDER_ID_MAX - "-copy-999".length,
          ) || "copilot";
        duplicatedProvider.providerKey = generateUniqueProviderCopyKey(
          base,
          Object.keys(providers),
        );
      }
      duplicatedProvider.addToLive = false;
    }

    if (provider.sortIndex !== undefined) {
      const updates = Object.values(providers)
        .filter(
          (p) =>
            p.sortIndex !== undefined &&
            p.sortIndex >= newSortIndex! &&
            p.id !== provider.id,
        )
        .map((p) => ({
          id: p.id,
          sortIndex: p.sortIndex! + 1,
        }));

      if (updates.length > 0) {
        try {
          await providersApi.updateSortOrder(updates, activeApp);
        } catch (error) {
          console.error("[App] Failed to update sort order", error);
          toast.error(
            t("provider.sortUpdateFailed", {
              defaultValue: "排序更新失败",
            }),
          );
          return; // 如果排序更新失败，不继续添加
        }
      }
    }

    await addProvider(duplicatedProvider);
  };
  return handleDuplicateProvider;
}
