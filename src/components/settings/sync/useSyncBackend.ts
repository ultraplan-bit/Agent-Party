import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";
import { SyncType } from "./syncSettings";
import type { WebdavSync } from "./useWebdavSync";
import type { S3Sync } from "./useS3Sync";
export function useSyncBackend(
  config: WebDavSyncSettings | undefined,
  s3Config: S3SyncSettings | undefined,
  webdav: Pick<WebdavSync, "setDialogType" | "closeDialog">,
  s3: Pick<S3Sync, "setS3AutoSync" | "setS3Enabled">,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { setDialogType, closeDialog } = webdav;
  const { setS3AutoSync, setS3Enabled } = s3;
  // ─── Sync type selector ────────────────────────────────────
  const [syncType, setSyncType] = useState<SyncType>(() =>
    s3Config?.enabled ? "s3" : "webdav",
  );
  const [pendingSyncType, setPendingSyncType] = useState<SyncType | null>(null);

  // Sync the selector when settings load asynchronously
  useEffect(() => {
    if (s3Config?.enabled) {
      setSyncType("s3");
    }
  }, [s3Config?.enabled]);
  const handleSyncTypeChange = useCallback(
    (value: string) => {
      const next = value as SyncType;
      if (next === syncType) return;

      // Check if the "other" type is currently enabled
      const otherEnabled =
        next === "s3"
          ? config?.enabled !== false && Boolean(config?.baseUrl?.trim())
          : s3Config?.enabled === true;

      if (otherEnabled) {
        setPendingSyncType(next);
        setDialogType("mutual_exclusion");
      } else {
        setSyncType(next);
      }
    },
    [syncType, config, s3Config],
  );

  const handleMutualExclusionConfirm = useCallback(async () => {
    if (!pendingSyncType) return;
    closeDialog();
    try {
      if (pendingSyncType === "s3") {
        // Disable WebDAV
        const disabledWebdav: WebDavSyncSettings = {
          ...config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.webdavSyncSaveSettings(disabledWebdav, false);
      } else {
        // Disable S3
        const disabledS3: S3SyncSettings = {
          ...s3Config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.s3SyncSaveSettings(disabledS3, false);
        setS3Enabled(false);
        setS3AutoSync(false);
      }
      await queryClient.invalidateQueries();
      setSyncType(pendingSyncType);
    } catch (error) {
      toast.error(
        t("settings.s3Sync.mutualExclusionFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    }
    setPendingSyncType(null);
  }, [pendingSyncType, closeDialog, config, s3Config, queryClient, t]);

  const handleMutualExclusionCancel = useCallback(() => {
    closeDialog();
    setPendingSyncType(null);
  }, [closeDialog]);
  return {
    syncType,
    handleSyncTypeChange,
    handleMutualExclusionConfirm,
    handleMutualExclusionCancel,
  };
}
