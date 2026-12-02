import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import type { RemoteSnapshotInfo, WebDavSyncSettings } from "@/types";
import {
  WEBDAV_PRESETS,
  detectPreset,
  formatDbCompatVersion,
  buildPasswordPreservationKey,
  ActionState,
  DialogType,
  WebdavSyncSectionProps,
} from "./syncSettings";
export function useWebdavSync({
  config,
  settings,
  onAutoSave,
}: Pick<WebdavSyncSectionProps, "config" | "settings" | "onAutoSave">) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [actionState, setActionState] = useState<ActionState>("idle");
  const [dirty, setDirty] = useState(false);
  const [passwordTouched, setPasswordTouched] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const justSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingPasswordPreservationRef = useRef<{
    key: string;
    password: string;
  } | null>(null);
  // Local form state — credentials are only persisted on explicit "Save".
  const [form, setForm] = useState(() => ({
    baseUrl: config?.baseUrl ?? "",
    username: config?.username ?? "",
    password: config?.password ?? "",
    remoteRoot: config?.remoteRoot ?? "agent-party-sync",
    profile: config?.profile ?? "default",
    autoSync: config?.autoSync ?? false,
  }));
  // Preset selector — derived from initial URL, updated on user selection
  const [presetId, setPresetId] = useState(() =>
    detectPreset(config?.baseUrl ?? ""),
  );

  const activePreset = WEBDAV_PRESETS.find((p) => p.id === presetId);

  // Confirmation dialog state
  const [dialogType, setDialogType] = useState<DialogType>(null);
  const [remoteInfo, setRemoteInfo] = useState<RemoteSnapshotInfo | null>(null);
  const [showAutoSyncConfirm, setShowAutoSyncConfirm] = useState(false);
  const [showClearConfirm, setShowClearConfirm] = useState(false);
  // Set while a cleared config is still on its way down from the parent, so
  // the sync effect below does not refill the form from the stale `config`.
  const awaitingClearedConfigRef = useRef(false);
  const closeDialog = useCallback(() => {
    setDialogType(null);
    setRemoteInfo(null);
  }, []);
  // Sync form when config is loaded/updated from backend, but not while user is editing
  useEffect(() => {
    if (!config) {
      awaitingClearedConfigRef.current = false;
      return;
    }
    if (dirty || awaitingClearedConfigRef.current) return;
    setForm(() => {
      const nextBaseUrl = config.baseUrl ?? "";
      const nextUsername = config.username ?? "";
      const nextRemoteRoot = config.remoteRoot ?? "agent-party-sync";
      const nextProfile = config.profile ?? "default";
      const nextKey = buildPasswordPreservationKey({
        baseUrl: nextBaseUrl,
        username: nextUsername,
        remoteRoot: nextRemoteRoot,
        profile: nextProfile,
      });
      const shouldPreserveRedactedPassword =
        !config.password &&
        pendingPasswordPreservationRef.current?.key === nextKey &&
        !!pendingPasswordPreservationRef.current.password;

      const nextPassword = shouldPreserveRedactedPassword
        ? pendingPasswordPreservationRef.current!.password
        : (config.password ?? "");

      pendingPasswordPreservationRef.current = null;

      return {
        baseUrl: nextBaseUrl,
        username: nextUsername,
        password: nextPassword,
        remoteRoot: nextRemoteRoot,
        profile: nextProfile,
        autoSync: config.autoSync ?? false,
      };
    });
    setPasswordTouched(false);
    setPresetId(detectPreset(config.baseUrl ?? ""));
  }, [config, dirty]);
  const updateField = useCallback((field: keyof typeof form, value: string) => {
    setForm((prev) => ({ ...prev, [field]: value }));
    if (field === "password") {
      setPasswordTouched(true);
    }
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, []);

  const handlePresetChange = useCallback((id: string) => {
    setPresetId(id);
    const preset = WEBDAV_PRESETS.find((p) => p.id === id);
    if (preset?.baseUrl) {
      setForm((prev) => ({ ...prev, baseUrl: preset.baseUrl }));
      setDirty(true);
      setJustSaved(false);
      if (justSavedTimerRef.current) {
        clearTimeout(justSavedTimerRef.current);
        justSavedTimerRef.current = null;
      }
    }
  }, []);

  // When user edits the URL, check if it still matches the current preset on blur
  const handleBaseUrlBlur = useCallback(() => {
    if (presetId === "custom") return;
    const detected = detectPreset(form.baseUrl);
    if (detected !== presetId) {
      setPresetId("custom");
    }
  }, [form.baseUrl, presetId]);

  const handleAutoSyncChange = useCallback(
    (checked: boolean) => {
      if (checked && !settings?.autoSyncConfirmed) {
        setShowAutoSyncConfirm(true);
        return;
      }
      setForm((prev) => ({ ...prev, autoSync: checked }));
      setDirty(true);
      setJustSaved(false);
      if (justSavedTimerRef.current) {
        clearTimeout(justSavedTimerRef.current);
        justSavedTimerRef.current = null;
      }
    },
    [settings?.autoSyncConfirmed],
  );

  const handleAutoSyncConfirm = useCallback(async () => {
    setShowAutoSyncConfirm(false);
    await onAutoSave?.({ autoSyncConfirmed: true });
    setForm((prev) => ({ ...prev, autoSync: true }));
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, [onAutoSave]);

  const buildSettings = useCallback((): WebDavSyncSettings | null => {
    const baseUrl = form.baseUrl.trim();
    if (!baseUrl) return null;
    return {
      enabled: true,
      baseUrl,
      username: form.username.trim(),
      // 未重新触碰密码时，提交空值让后端沿用已保存密码，表单里的值仅用于 UI 显示
      password: passwordTouched ? form.password : "",
      remoteRoot: form.remoteRoot.trim() || "agent-party-sync",
      profile: form.profile.trim() || "default",
      autoSync: form.autoSync,
    };
  }, [form, passwordTouched]);

  // ─── Handlers ───────────────────────────────────────────

  const handleTest = useCallback(async () => {
    const settings = buildSettings();
    if (!settings) {
      toast.error(t("settings.webdavSync.missingUrl"));
      return;
    }
    setActionState("testing");
    try {
      await settingsApi.webdavTestConnection(settings, !passwordTouched);
      toast.success(t("settings.webdavSync.testSuccess"));
    } catch (error) {
      toast.error(
        t("settings.webdavSync.testFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [buildSettings, passwordTouched, t]);

  const handleSave = useCallback(async () => {
    const settings = buildSettings();
    if (!settings) {
      toast.error(t("settings.webdavSync.missingUrl"));
      return;
    }
    setActionState("saving");
    awaitingClearedConfigRef.current = false;
    pendingPasswordPreservationRef.current = form.password
      ? {
          key: buildPasswordPreservationKey(settings),
          password: form.password,
        }
      : null;
    try {
      await settingsApi.webdavSyncSaveSettings(settings, passwordTouched);
      setDirty(false);
      setPasswordTouched(false);
      // Show "saved" indicator for 2 seconds
      setJustSaved(true);
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = setTimeout(() => {
        setJustSaved(false);
        justSavedTimerRef.current = null;
      }, 2000);
      await queryClient.invalidateQueries();
    } catch (error) {
      pendingPasswordPreservationRef.current = null;
      toast.error(
        t("settings.webdavSync.saveFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
      setActionState("idle");
      return;
    }

    // Auto-test connection after save
    setActionState("testing");
    try {
      await settingsApi.webdavTestConnection(settings, true);
      toast.success(t("settings.webdavSync.saveAndTestSuccess"));
    } catch (error) {
      toast.warning(
        t("settings.webdavSync.saveAndTestFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [buildSettings, form.password, passwordTouched, queryClient, t]);

  /** Forget the saved WebDAV config on this device; remote data is kept. */
  const handleClearConfirm = useCallback(async () => {
    setShowClearConfirm(false);
    setActionState("clearing");
    try {
      await settingsApi.webdavSyncClearSettings();
      awaitingClearedConfigRef.current = true;
      pendingPasswordPreservationRef.current = null;
      setForm({
        baseUrl: "",
        username: "",
        password: "",
        remoteRoot: "agent-party-sync",
        profile: "default",
        autoSync: false,
      });
      setPresetId(detectPreset(""));
      setDirty(false);
      setPasswordTouched(false);
      setJustSaved(false);
      await queryClient.invalidateQueries();
      toast.success(t("settings.webdavSync.clearSuccess"));
    } catch (error) {
      toast.error(
        t("settings.webdavSync.clearFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [queryClient, t]);

  /** Fetch remote info, then open upload confirmation dialog. */
  const handleUploadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    setActionState("fetching_remote");
    try {
      const info = await settingsApi.webdavSyncFetchRemoteInfo();
      if ("empty" in info) {
        setRemoteInfo(null);
      } else {
        setRemoteInfo(info);
      }
      setDialogType("upload");
    } catch {
      setRemoteInfo(null);
      toast.error(t("settings.webdavSync.fetchRemoteFailed"));
      setActionState("idle");
      return;
    }
    setActionState("idle");
  }, [dirty, t]);

  /** Actually perform the upload after user confirms. */
  const handleUploadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    closeDialog();
    setActionState("uploading");
    try {
      await settingsApi.webdavSyncUpload();
      toast.success(t("settings.webdavSync.uploadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.webdavSync.uploadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [closeDialog, dirty, queryClient, t]);

  /** Fetch remote info, then open download confirmation dialog. */
  const handleDownloadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    setActionState("fetching_remote");
    try {
      const info = await settingsApi.webdavSyncFetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t("settings.webdavSync.noRemoteData"));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t("settings.webdavSync.incompatibleVersion", {
            protocolVersion: info.protocolVersion,
            dbCompatVersion:
              formatDbCompatVersion(info.dbCompatVersion) ??
              t("common.unknown"),
          }),
        );
        return;
      }
      setRemoteInfo(info);
      setDialogType("download");
    } catch (error) {
      toast.error(
        t("settings.webdavSync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [dirty, t]);

  /** Actually perform the download after user confirms. */
  const handleDownloadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    closeDialog();
    setActionState("downloading");
    try {
      await settingsApi.webdavSyncDownload();
      toast.success(t("settings.webdavSync.downloadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.webdavSync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setActionState("idle");
    }
  }, [closeDialog, dirty, queryClient, t]);

  const isLoading = actionState !== "idle";
  const hasSavedConfig = Boolean(
    config?.baseUrl?.trim() && config?.username?.trim(),
  );
  const lastSyncAt = config?.status?.lastSyncAt;
  const lastSyncDisplay = lastSyncAt
    ? new Date(lastSyncAt * 1000).toLocaleString()
    : null;
  const lastError = config?.status?.lastError?.trim();
  const showAutoSyncError =
    !!lastError && config?.status?.lastErrorSource === "auto";
  const currentRemotePath = `/${form.remoteRoot.trim() || "agent-party-sync"}/v3/db-v7/${form.profile.trim() || "default"}`;
  const remoteDbCompatDisplay = formatDbCompatVersion(
    remoteInfo?.dbCompatVersion,
  );
  return {
    actionState,
    setActionState,
    dirty,
    setDirty,
    passwordTouched,
    setPasswordTouched,
    justSaved,
    setJustSaved,
    justSavedTimerRef,
    pendingPasswordPreservationRef,
    form,
    setForm,
    presetId,
    setPresetId,
    activePreset,
    dialogType,
    setDialogType,
    remoteInfo,
    setRemoteInfo,
    showAutoSyncConfirm,
    setShowAutoSyncConfirm,
    showClearConfirm,
    setShowClearConfirm,
    awaitingClearedConfigRef,
    closeDialog,
    updateField,
    handlePresetChange,
    handleBaseUrlBlur,
    handleAutoSyncChange,
    handleAutoSyncConfirm,
    buildSettings,
    handleTest,
    handleSave,
    handleClearConfirm,
    handleUploadClick,
    handleUploadConfirm,
    handleDownloadClick,
    handleDownloadConfirm,
    isLoading,
    hasSavedConfig,
    lastSyncAt,
    lastSyncDisplay,
    lastError,
    showAutoSyncError,
    currentRemotePath,
    remoteDbCompatDisplay,
  };
}
export type WebdavSync = ReturnType<typeof useWebdavSync>;
