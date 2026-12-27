import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { providersApi } from "@/lib/api";
import type { ProviderCategory } from "@/types";
import {
  useOmoModelSource,
  useOpencodeFormState,
  useOmoDraftState,
  useOpenclawFormState,
  useHermesFormState,
} from "../hooks";

import { isNativeOpencodeConfig } from "../helpers/opencodeFormUtils";
import { nativeOpenCodeV2ConfigIsValid } from "../helpers/opencodeV2Config";
import { useOpenClawLiveProviderIds } from "@/hooks/useOpenClaw";
import { useHermesLiveProviderIds } from "@/hooks/useHermes";
import type { ProviderFormProps } from "../providerFormTypes";
import type { UseFormReturn } from "react-hook-form";

interface Options
  extends Pick<ProviderFormProps, "appId" | "initialData" | "providerId"> {
  isEditMode: boolean;
  isAnyOmoCategory: boolean;
  category: ProviderCategory | undefined;
  form: UseFormReturn<ProviderFormData>;
  handleSettingsConfigChange: (config: string) => void;
  getSettingsConfig: () => string;
}
export function useAdditiveProviderForm({
  appId,
  initialData,
  providerId,
  isEditMode,
  isAnyOmoCategory,
  category,
  form,
  handleSettingsConfigChange,
  getSettingsConfig,
}: Options) {
  // ── Extracted hooks: OpenCode / OMO / OpenClaw ─────────────────────

  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    existingOpencodeKeys,
  } = useOmoModelSource({ isOmoCategory: isAnyOmoCategory, providerId });

  const {
    data: opencodeLiveProviderIds = [],
    isLoading: isOpencodeLiveProviderIdsLoading,
    isSuccess: isOpencodeLiveProviderIdsSuccess,
  } = useQuery({
    queryKey: ["opencodeLiveProviderIds"],
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: appId === "opencode" && !isAnyOmoCategory,
  });

  const opencodeForm = useOpencodeFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: handleSettingsConfigChange,
    getSettingsConfig,
  });
  const isNativeOpencode =
    appId === "opencode" &&
    !isAnyOmoCategory &&
    isNativeOpencodeConfig(
      form.watch("settingsConfig"),
      initialData?.meta?.opencodeConfigFormat,
    );
  const isNativeOpencodeConfigValid =
    !isNativeOpencode ||
    nativeOpenCodeV2ConfigIsValid(
      form.watch("settingsConfig"),
      opencodeForm.opencodeProviderKey || providerId || "",
    );
  const isExistingNativeOpencodeKey =
    isNativeOpencode && providerId === opencodeForm.opencodeProviderKey;
  // Keep existing IDs, including legacy V1 deep-link IDs, without renaming live references.
  const isOpencodeProviderKeyInvalid =
    opencodeForm.opencodeProviderKey.trim() !== "" &&
    !isExistingNativeOpencodeKey &&
    !(isEditMode && providerId === opencodeForm.opencodeProviderKey) &&
    !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(opencodeForm.opencodeProviderKey);

  const keepsOpencodeProviderId =
    isEditMode &&
    !!providerId &&
    opencodeForm.opencodeProviderKey === providerId;
  const canKeepExistingOpencodeOverride =
    keepsOpencodeProviderId &&
    isOpencodeLiveProviderIdsSuccess &&
    opencodeLiveProviderIds.includes(opencodeForm.opencodeProviderKey);
  // Unlike V1, no older version copied native rows without their definition
  // (copies now require one), so a stored native row keeping its ID may stay
  // package-less after removal from the live config.
  const canInheritOpencodeDefinition =
    canKeepExistingOpencodeOverride ||
    (keepsOpencodeProviderId &&
      initialData?.meta?.opencodeConfigFormat === "v2");

  const initialOmoSettings =
    appId === "opencode" &&
    (initialData?.category === "omo" || initialData?.category === "omo-slim")
      ? (initialData.settingsConfig as Record<string, unknown> | undefined)
      : undefined;

  const omoDraft = useOmoDraftState({
    initialOmoSettings,
    isEditMode,
    appId,
    category,
  });

  const openclawForm = useOpenclawFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: handleSettingsConfigChange,
    getSettingsConfig,
  });
  const {
    data: openclawLiveProviderIds = [],
    isLoading: isOpenclawLiveProviderIdsLoading,
  } = useOpenClawLiveProviderIds(appId === "openclaw");

  const hermesForm = useHermesFormState({
    initialData,
    appId,
    providerId,
    onSettingsConfigChange: handleSettingsConfigChange,
    getSettingsConfig,
  });
  const {
    data: hermesLiveProviderIds = [],
    isLoading: isHermesLiveProviderIdsLoading,
  } = useHermesLiveProviderIds(appId === "hermes");

  const additiveExistingProviderKeys = useMemo(() => {
    if (appId === "opencode" && !isAnyOmoCategory) {
      return Array.from(
        new Set(
          [...existingOpencodeKeys, ...opencodeLiveProviderIds].filter(
            (key) => key !== providerId,
          ),
        ),
      );
    }

    if (appId === "openclaw") {
      return Array.from(
        new Set(
          [
            ...openclawForm.existingOpenclawKeys,
            ...openclawLiveProviderIds,
          ].filter((key) => key !== providerId),
        ),
      );
    }

    if (appId === "hermes") {
      return Array.from(
        new Set(
          [...hermesForm.existingHermesKeys, ...hermesLiveProviderIds].filter(
            (key) => key !== providerId,
          ),
        ),
      );
    }

    return [];
  }, [
    appId,
    existingOpencodeKeys,
    hermesForm.existingHermesKeys,
    hermesLiveProviderIds,
    isAnyOmoCategory,
    openclawForm.existingOpenclawKeys,
    openclawLiveProviderIds,
    opencodeLiveProviderIds,
    providerId,
  ]);

  const isProviderKeyLockStateLoading = useMemo(() => {
    if (!isEditMode) return false;
    if (appId === "opencode" && !isAnyOmoCategory) {
      return isOpencodeLiveProviderIdsLoading;
    }
    if (appId === "openclaw") {
      return isOpenclawLiveProviderIdsLoading;
    }
    if (appId === "hermes") {
      return isHermesLiveProviderIdsLoading;
    }
    return false;
  }, [
    appId,
    isAnyOmoCategory,
    isEditMode,
    isHermesLiveProviderIdsLoading,
    isOpenclawLiveProviderIdsLoading,
    isOpencodeLiveProviderIdsLoading,
  ]);

  const isProviderKeyLocked = useMemo(() => {
    if (!isEditMode || !providerId) return false;
    if (appId === "opencode" && !isAnyOmoCategory) {
      return opencodeLiveProviderIds.includes(providerId);
    }
    if (appId === "openclaw") {
      return openclawLiveProviderIds.includes(providerId);
    }
    if (appId === "hermes") {
      return hermesLiveProviderIds.includes(providerId);
    }
    return false;
  }, [
    appId,
    hermesLiveProviderIds,
    isAnyOmoCategory,
    isEditMode,
    openclawLiveProviderIds,
    opencodeLiveProviderIds,
    providerId,
  ]);

  return {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    opencodeForm,
    isNativeOpencode,
    isNativeOpencodeConfigValid,
    isOpencodeProviderKeyInvalid,
    canKeepExistingOpencodeOverride,
    canInheritOpencodeDefinition,
    omoDraft,
    openclawForm,
    hermesForm,
    additiveExistingProviderKeys,
    isProviderKeyLockStateLoading,
    isProviderKeyLocked,
  };
}
