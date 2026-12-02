import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import type { RemoteSnapshotInfo, S3SyncSettings } from "@/types";
import {
  S3_PRESETS,
  resolveS3Preset,
  ActionState,
  DialogType,
} from "./syncSettings";
export function useS3Sync(s3Config: S3SyncSettings | undefined) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  // ─── S3 form state ─────────────────────────────────────────
  // Keep the saved preset id so an explicit choice (MinIO, whose endpoint cannot
  // be inferred) survives reopening the page; fall back to the endpoint for
  // configs saved before the preset was persisted (#6663).
  const [s3Preset, setS3Preset] = useState(() => resolveS3Preset(s3Config));
  const [s3Region, setS3Region] = useState(s3Config?.region ?? "");
  const [s3Bucket, setS3Bucket] = useState(s3Config?.bucket ?? "");
  const [s3AccessKeyId, setS3AccessKeyId] = useState(
    s3Config?.accessKeyId ?? "",
  );
  const [s3SecretAccessKey, setS3SecretAccessKey] = useState(
    s3Config?.secretAccessKey ?? "",
  );
  const [s3Endpoint, setS3Endpoint] = useState(s3Config?.endpoint ?? "");
  const [s3RemoteRoot, setS3RemoteRoot] = useState(
    s3Config?.remoteRoot ?? "agent-party-sync",
  );
  const [s3Profile, setS3Profile] = useState(s3Config?.profile ?? "default");
  const [s3AutoSync, setS3AutoSync] = useState(s3Config?.autoSync ?? false);
  const [s3Enabled, setS3Enabled] = useState(s3Config?.enabled ?? false);
  const [s3SecretTouched, setS3SecretTouched] = useState(false);
  const [s3Dirty, setS3Dirty] = useState(false);
  const [s3JustSaved, setS3JustSaved] = useState(false);
  const s3JustSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const [s3ActionState, setS3ActionState] = useState<ActionState>("idle");
  const [s3DialogType, setS3DialogType] = useState<DialogType>(null);
  const [s3RemoteInfo, setS3RemoteInfo] = useState<RemoteSnapshotInfo | null>(
    null,
  );

  const activeS3Preset = S3_PRESETS.find((p) => p.id === s3Preset);
  const [showS3ClearConfirm, setShowS3ClearConfirm] = useState(false);
  const awaitingClearedS3ConfigRef = useRef(false);
  const closeS3Dialog = useCallback(() => {
    setS3DialogType(null);
    setS3RemoteInfo(null);
  }, []);
  // Sync S3 form when s3Config is loaded/updated from backend
  useEffect(() => {
    if (!s3Config) {
      awaitingClearedS3ConfigRef.current = false;
      return;
    }
    if (s3Dirty || awaitingClearedS3ConfigRef.current) return;
    setS3Region(s3Config.region ?? "");
    setS3Bucket(s3Config.bucket ?? "");
    setS3AccessKeyId(s3Config.accessKeyId ?? "");
    setS3SecretAccessKey(s3Config.secretAccessKey ?? "");
    setS3Endpoint(s3Config.endpoint ?? "");
    setS3Preset(resolveS3Preset(s3Config));
    setS3RemoteRoot(s3Config.remoteRoot ?? "agent-party-sync");
    setS3Profile(s3Config.profile ?? "default");
    setS3AutoSync(s3Config.autoSync ?? false);
    setS3Enabled(s3Config.enabled ?? false);
    setS3SecretTouched(false);
  }, [s3Config, s3Dirty]);
  const markS3Dirty = useCallback(() => {
    setS3Dirty(true);
    setS3JustSaved(false);
    if (s3JustSavedTimerRef.current) {
      clearTimeout(s3JustSavedTimerRef.current);
      s3JustSavedTimerRef.current = null;
    }
  }, []);

  const handleS3PresetChange = useCallback(
    (id: string) => {
      setS3Preset(id);
      markS3Dirty();
    },
    [markS3Dirty],
  );

  const buildS3Settings = useCallback((): S3SyncSettings => {
    return {
      enabled: s3Enabled,
      autoSync: s3AutoSync,
      region: s3Region.trim(),
      bucket: s3Bucket.trim(),
      accessKeyId: s3AccessKeyId.trim(),
      secretAccessKey: s3SecretAccessKey,
      endpoint: s3Endpoint.trim() || undefined,
      remoteRoot: s3RemoteRoot.trim() || "agent-party-sync",
      profile: s3Profile.trim() || "default",
      preset: s3Preset,
    };
  }, [
    s3Enabled,
    s3AutoSync,
    s3Region,
    s3Bucket,
    s3AccessKeyId,
    s3SecretAccessKey,
    s3Endpoint,
    s3RemoteRoot,
    s3Profile,
    s3Preset,
  ]);

  // ─── S3 Handlers ──────────────────────────────────────────

  const handleS3Test = useCallback(async () => {
    const s3Settings = buildS3Settings();
    if (!s3Settings.bucket) {
      toast.error(t("settings.s3Sync.missingBucket"));
      return;
    }
    setS3ActionState("testing");
    try {
      await settingsApi.s3TestConnection(s3Settings, !s3SecretTouched);
      toast.success(t("settings.s3Sync.testSuccess"));
    } catch (error) {
      toast.error(
        t("settings.s3Sync.testFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [buildS3Settings, s3SecretTouched, t]);

  const handleS3Save = useCallback(async () => {
    const s3Settings = buildS3Settings();
    if (!s3Settings.bucket) {
      toast.error(t("settings.s3Sync.missingBucket"));
      return;
    }
    setS3ActionState("saving");
    awaitingClearedS3ConfigRef.current = false;
    try {
      await settingsApi.s3SyncSaveSettings(s3Settings, s3SecretTouched);
      setS3Dirty(false);
      setS3SecretTouched(false);
      setS3JustSaved(true);
      if (s3JustSavedTimerRef.current)
        clearTimeout(s3JustSavedTimerRef.current);
      s3JustSavedTimerRef.current = setTimeout(() => {
        setS3JustSaved(false);
        s3JustSavedTimerRef.current = null;
      }, 2000);
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.saveFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
      setS3ActionState("idle");
      return;
    }

    // Auto-test connection after save
    setS3ActionState("testing");
    try {
      await settingsApi.s3TestConnection(s3Settings, true);
      toast.success(t("settings.s3Sync.saveAndTestSuccess"));
    } catch (error) {
      toast.warning(
        t("settings.s3Sync.saveAndTestFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [buildS3Settings, s3SecretTouched, queryClient, t]);

  /** Forget the saved S3 config on this device; remote data is kept. */
  const handleS3ClearConfirm = useCallback(async () => {
    setShowS3ClearConfirm(false);
    setS3ActionState("clearing");
    try {
      await settingsApi.s3SyncClearSettings();
      awaitingClearedS3ConfigRef.current = true;
      setS3Preset("aws-s3");
      setS3Region("");
      setS3Bucket("");
      setS3AccessKeyId("");
      setS3SecretAccessKey("");
      setS3Endpoint("");
      setS3RemoteRoot("agent-party-sync");
      setS3Profile("default");
      setS3AutoSync(false);
      setS3Enabled(false);
      setS3Dirty(false);
      setS3SecretTouched(false);
      setS3JustSaved(false);
      await queryClient.invalidateQueries();
      toast.success(t("settings.s3Sync.clearSuccess"));
    } catch (error) {
      toast.error(
        t("settings.s3Sync.clearFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [queryClient, t]);

  const handleS3UploadClick = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    setS3ActionState("fetching_remote");
    try {
      const info = await settingsApi.s3SyncFetchRemoteInfo();
      if ("empty" in info) {
        setS3RemoteInfo(null);
      } else {
        setS3RemoteInfo(info);
      }
      setS3DialogType("upload");
    } catch {
      setS3RemoteInfo(null);
      toast.error(t("settings.s3Sync.fetchRemoteFailed"));
      setS3ActionState("idle");
      return;
    }
    setS3ActionState("idle");
  }, [s3Dirty, t]);

  const handleS3UploadConfirm = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    closeS3Dialog();
    setS3ActionState("uploading");
    try {
      await settingsApi.s3SyncUpload();
      toast.success(t("settings.s3Sync.uploadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.uploadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [closeS3Dialog, s3Dirty, queryClient, t]);

  const handleS3DownloadClick = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    setS3ActionState("fetching_remote");
    try {
      const info = await settingsApi.s3SyncFetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t("settings.s3Sync.noRemoteData"));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t("settings.s3Sync.incompatibleVersion", {
            version: info.version,
          }),
        );
        return;
      }
      setS3RemoteInfo(info);
      setS3DialogType("download");
    } catch (error) {
      toast.error(
        t("settings.s3Sync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [s3Dirty, t]);

  const handleS3DownloadConfirm = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    closeS3Dialog();
    setS3ActionState("downloading");
    try {
      await settingsApi.s3SyncDownload();
      toast.success(t("settings.s3Sync.downloadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      setS3ActionState("idle");
    }
  }, [closeS3Dialog, s3Dirty, queryClient, t]);
  const isS3Loading = s3ActionState !== "idle";
  const hasS3SavedConfig = Boolean(
    s3Config?.bucket?.trim() && s3Config?.accessKeyId?.trim(),
  );
  const currentS3RemotePath = `${s3Bucket.trim() || "bucket"}/${s3RemoteRoot.trim() || "agent-party-sync"}/v3/db-v7/${s3Profile.trim() || "default"}`;
  const s3LastSyncAt = s3Config?.status?.lastSyncAt;
  const s3LastSyncDisplay = s3LastSyncAt
    ? new Date(s3LastSyncAt * 1000).toLocaleString()
    : null;
  const s3LastError = s3Config?.status?.lastError?.trim();
  const s3ShowAutoSyncError =
    !!s3LastError && s3Config?.status?.lastErrorSource === "auto";
  return {
    s3Preset,
    setS3Preset,
    s3Region,
    setS3Region,
    s3Bucket,
    setS3Bucket,
    s3AccessKeyId,
    setS3AccessKeyId,
    s3SecretAccessKey,
    setS3SecretAccessKey,
    s3Endpoint,
    setS3Endpoint,
    s3RemoteRoot,
    setS3RemoteRoot,
    s3Profile,
    setS3Profile,
    s3AutoSync,
    setS3AutoSync,
    s3Enabled,
    setS3Enabled,
    s3SecretTouched,
    setS3SecretTouched,
    s3Dirty,
    setS3Dirty,
    s3JustSaved,
    setS3JustSaved,
    s3JustSavedTimerRef,
    s3ActionState,
    setS3ActionState,
    s3DialogType,
    setS3DialogType,
    s3RemoteInfo,
    setS3RemoteInfo,
    activeS3Preset,
    showS3ClearConfirm,
    setShowS3ClearConfirm,
    awaitingClearedS3ConfigRef,
    closeS3Dialog,
    markS3Dirty,
    handleS3PresetChange,
    buildS3Settings,
    handleS3Test,
    handleS3Save,
    handleS3ClearConfirm,
    handleS3UploadClick,
    handleS3UploadConfirm,
    handleS3DownloadClick,
    handleS3DownloadConfirm,
    isS3Loading,
    hasS3SavedConfig,
    currentS3RemotePath,
    s3LastSyncAt,
    s3LastSyncDisplay,
    s3LastError,
    s3ShowAutoSyncError,
  };
}
export type S3Sync = ReturnType<typeof useS3Sync>;
