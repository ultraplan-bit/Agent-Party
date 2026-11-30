import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { WebdavSync } from "./useWebdavSync";
import type { S3Sync } from "./useS3Sync";
export function SyncSettingsConfirmations({
  webdav,
  s3,
}: {
  webdav: Pick<
    WebdavSync,
    | "showAutoSyncConfirm"
    | "setShowAutoSyncConfirm"
    | "showClearConfirm"
    | "setShowClearConfirm"
    | "handleAutoSyncConfirm"
    | "handleClearConfirm"
  >;
  s3: Pick<
    S3Sync,
    "showS3ClearConfirm" | "setShowS3ClearConfirm" | "handleS3ClearConfirm"
  >;
}) {
  const { t } = useTranslation();
  const {
    showAutoSyncConfirm,
    setShowAutoSyncConfirm,
    showClearConfirm,
    setShowClearConfirm,
    handleAutoSyncConfirm,
    handleClearConfirm,
  } = webdav;
  const { showS3ClearConfirm, setShowS3ClearConfirm, handleS3ClearConfirm } =
    s3;
  return (
    <>
      {/* ─── Auto-sync confirmation dialog ────────────────── */}
      <ConfirmDialog
        isOpen={showAutoSyncConfirm}
        variant="info"
        title={t("confirm.autoSync.title")}
        message={t("confirm.autoSync.message")}
        confirmText={t("confirm.autoSync.confirm")}
        onConfirm={() => void handleAutoSyncConfirm()}
        onCancel={() => setShowAutoSyncConfirm(false)}
      />

      {/* ─── Clear WebDAV config confirmation dialog ──────── */}
      <ConfirmDialog
        isOpen={showClearConfirm}
        variant="destructive"
        title={t("settings.webdavSync.clearConfirm.title")}
        message={t("settings.webdavSync.clearConfirm.message")}
        confirmText={t("settings.webdavSync.clearConfirm.confirm")}
        onConfirm={() => void handleClearConfirm()}
        onCancel={() => setShowClearConfirm(false)}
      />

      {/* ─── Clear S3 config confirmation dialog ──────────── */}
      <ConfirmDialog
        isOpen={showS3ClearConfirm}
        variant="destructive"
        title={t("settings.s3Sync.clearConfirm.title")}
        message={t("settings.s3Sync.clearConfirm.message")}
        confirmText={t("settings.s3Sync.clearConfirm.confirm")}
        onConfirm={() => void handleS3ClearConfirm()}
        onCancel={() => setShowS3ClearConfirm(false)}
      />
    </>
  );
}
