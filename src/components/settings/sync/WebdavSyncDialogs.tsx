import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { formatDate } from "./syncSettings";
import type { WebdavSync } from "./useWebdavSync";
export function WebdavSyncDialogs({
  webdav,
}: {
  webdav: Pick<
    WebdavSync,
    | "dialogType"
    | "remoteInfo"
    | "closeDialog"
    | "handleUploadConfirm"
    | "handleDownloadConfirm"
    | "currentRemotePath"
    | "remoteDbCompatDisplay"
  >;
}) {
  const { t } = useTranslation();
  const {
    dialogType,
    remoteInfo,
    closeDialog,
    handleUploadConfirm,
    handleDownloadConfirm,
    currentRemotePath,
    remoteDbCompatDisplay,
  } = webdav;
  return (
    <>
      {/* ─── WebDAV Upload confirmation dialog ───────────── */}
      <Dialog
        open={dialogType === "upload"}
        onOpenChange={(open) => {
          if (!open) closeDialog();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.webdavSync.confirmUpload.title")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                <p>{t("settings.webdavSync.confirmUpload.content")}</p>
                <ul className="list-disc pl-5 space-y-1 text-fg-2">
                  <li>{t("settings.webdavSync.confirmUpload.dbItem")}</li>
                  <li>{t("settings.webdavSync.confirmUpload.skillsItem")}</li>
                </ul>
                <p className="text-fg-2">
                  {t("settings.webdavSync.confirmUpload.targetPath")}
                  {":"}
                  <code className="ml-1 text-xs bg-subtle px-1.5 py-0.5 rounded">
                    {currentRemotePath}
                  </code>
                </p>
                {remoteInfo && (
                  <div className="rounded-lg border border-border bg-subtle p-3 space-y-2">
                    <p className="text-xs font-medium text-fg-1">
                      {t("settings.webdavSync.confirmUpload.existingData")}
                    </p>
                    <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-fg-2">
                      <dt className="font-medium text-fg-1">
                        {t("settings.webdavSync.confirmUpload.deviceName")}
                      </dt>
                      <dd>
                        <code className="bg-subtle px-1.5 py-0.5 rounded">
                          {remoteInfo.deviceName}
                        </code>
                      </dd>
                      <dt className="font-medium text-fg-1">
                        {t("settings.webdavSync.confirmUpload.createdAt")}
                      </dt>
                      <dd>{formatDate(remoteInfo.createdAt)}</dd>
                      <dt className="font-medium text-fg-1">
                        {t("settings.webdavSync.confirmUpload.path")}
                      </dt>
                      <dd>
                        <code className="bg-subtle px-1.5 py-0.5 rounded">
                          {remoteInfo.remotePath}
                        </code>
                      </dd>
                      {remoteDbCompatDisplay && (
                        <>
                          <dt className="font-medium text-fg-1">
                            {t("settings.webdavSync.confirmUpload.dbCompat")}
                          </dt>
                          <dd>{remoteDbCompatDisplay}</dd>
                        </>
                      )}
                    </dl>
                  </div>
                )}
                {remoteInfo && (
                  <p className="text-destructive font-medium">
                    {t("settings.webdavSync.confirmUpload.warning")}
                  </p>
                )}
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={closeDialog}>
              {t("common.cancel")}
            </Button>
            <Button variant="destructive" onClick={handleUploadConfirm}>
              {t("settings.webdavSync.confirmUpload.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* ─── WebDAV Download confirmation dialog ─────────── */}
      <Dialog
        open={dialogType === "download"}
        onOpenChange={(open) => {
          if (!open) closeDialog();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.webdavSync.confirmDownload.title")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                {remoteInfo && (
                  <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-fg-2">
                    <dt className="font-medium text-fg-1">
                      {t("settings.webdavSync.confirmDownload.deviceName")}
                    </dt>
                    <dd>
                      <code className="text-xs bg-subtle px-1.5 py-0.5 rounded">
                        {remoteInfo.deviceName}
                      </code>
                    </dd>
                    <dt className="font-medium text-fg-1">
                      {t("settings.webdavSync.confirmDownload.createdAt")}
                    </dt>
                    <dd>{formatDate(remoteInfo.createdAt)}</dd>
                    <dt className="font-medium text-fg-1">
                      {t("settings.webdavSync.confirmDownload.path")}
                    </dt>
                    <dd>
                      <code className="text-xs bg-subtle px-1.5 py-0.5 rounded">
                        {remoteInfo.remotePath}
                      </code>
                    </dd>
                    {remoteDbCompatDisplay && (
                      <>
                        <dt className="font-medium text-fg-1">
                          {t("settings.webdavSync.confirmDownload.dbCompat")}
                        </dt>
                        <dd>{remoteDbCompatDisplay}</dd>
                      </>
                    )}
                    <dt className="font-medium text-fg-1">
                      {t("settings.webdavSync.confirmDownload.artifacts")}
                    </dt>
                    <dd>{remoteInfo.artifacts.join(",")}</dd>
                  </dl>
                )}
                <p className="text-destructive font-medium">
                  {t("settings.webdavSync.confirmDownload.warning")}
                </p>
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={closeDialog}>
              {t("common.cancel")}
            </Button>
            <Button variant="destructive" onClick={handleDownloadConfirm}>
              {t("settings.webdavSync.confirmDownload.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
