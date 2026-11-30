import { SyncSettingsConfirmations } from "./sync/SyncSettingsConfirmations";
import { useEffect } from "react";
import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { WebdavSyncSectionProps } from "./sync/syncSettings";
import { useWebdavSync } from "./sync/useWebdavSync";
import { useS3Sync } from "./sync/useS3Sync";
import { useSyncBackend } from "./sync/useSyncBackend";
import { WebdavSyncFields } from "./sync/WebdavSyncFields";
import { S3SyncFields } from "./sync/S3SyncFields";
import { WebdavSyncDialogs } from "./sync/WebdavSyncDialogs";
import { S3SyncDialogs } from "./sync/S3SyncDialogs";
export function WebdavSyncSection({
  config,
  s3Config,
  settings,
  onAutoSave,
}: WebdavSyncSectionProps) {
  const { t } = useTranslation();
  const webdav = useWebdavSync({ config, settings, onAutoSave });
  const s3 = useS3Sync(s3Config);
  const {
    syncType,
    handleSyncTypeChange,
    handleMutualExclusionConfirm,
    handleMutualExclusionCancel,
  } = useSyncBackend(config, s3Config, webdav, s3);
  const { isLoading, dialogType, justSavedTimerRef } = webdav;
  const { isS3Loading, s3JustSavedTimerRef } = s3;
  // Cleanup justSaved timer on unmount
  useEffect(() => {
    return () => {
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
      if (s3JustSavedTimerRef.current)
        clearTimeout(s3JustSavedTimerRef.current);
    };
  }, []);
  return (
    <section className="space-y-4">
      <header className="space-y-2">
        <h3 className="text-base font-semibold text-fg-1">
          {t("settings.webdavSync.title")}
        </h3>
      </header>

      {/* ─── Sync type selector ───────────────────────────── */}
      <div className="flex items-center gap-4">
        <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
          {t("settings.syncType.label")}
        </label>
        <Select
          value={syncType}
          onValueChange={handleSyncTypeChange}
          disabled={isLoading || isS3Loading}
        >
          <SelectTrigger className="text-xs flex-1">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="webdav">
              {t("settings.syncType.webdav")}
            </SelectItem>
            <SelectItem value="s3">{t("settings.syncType.s3")}</SelectItem>
          </SelectContent>
        </Select>
      </div>

      {syncType === "webdav" && <WebdavSyncFields webdav={webdav} />}
      {syncType === "s3" && <S3SyncFields s3={s3} />}
      <WebdavSyncDialogs webdav={webdav} />
      <S3SyncDialogs s3={s3} />
      {/* ─── Mutual exclusion confirmation dialog ────────── */}
      <Dialog
        open={dialogType === "mutual_exclusion"}
        onOpenChange={(open) => {
          if (!open) handleMutualExclusionCancel();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.s3Sync.mutualExclusionTitle")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                <p>{t("settings.s3Sync.mutualExclusionMessage")}</p>
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={handleMutualExclusionCancel}>
              {t("common.cancel")}
            </Button>
            <Button variant="solid" onClick={handleMutualExclusionConfirm}>
              {t("common.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <SyncSettingsConfirmations webdav={webdav} s3={s3} />
    </section>
  );
}
