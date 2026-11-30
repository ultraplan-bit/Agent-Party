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
import type { S3Sync } from "./useS3Sync";
export function S3SyncDialogs({
  s3,
}: {
  s3: Pick<
    S3Sync,
    | "s3DialogType"
    | "s3RemoteInfo"
    | "closeS3Dialog"
    | "handleS3UploadConfirm"
    | "handleS3DownloadConfirm"
    | "currentS3RemotePath"
  >;
}) {
  const { t } = useTranslation();
  const {
    s3DialogType,
    s3RemoteInfo,
    closeS3Dialog,
    handleS3UploadConfirm,
    handleS3DownloadConfirm,
    currentS3RemotePath,
  } = s3;
  return (
    <>
      {/* ─── S3 Upload confirmation dialog ───────────────── */}
      <Dialog
        open={s3DialogType === "upload"}
        onOpenChange={(open) => {
          if (!open) closeS3Dialog();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.s3Sync.confirmUpload.title")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                <p>{t("settings.s3Sync.confirmUpload.content")}</p>
                <ul className="list-disc pl-5 space-y-1 text-fg-2">
                  <li>{t("settings.s3Sync.confirmUpload.dbItem")}</li>
                  <li>{t("settings.s3Sync.confirmUpload.skillsItem")}</li>
                </ul>
                <p className="text-fg-2">
                  {t("settings.s3Sync.confirmUpload.targetPath")}
                  {":"}
                  <code className="ml-1 text-xs bg-subtle px-1.5 py-0.5 rounded">
                    {currentS3RemotePath}
                  </code>
                </p>
                {s3RemoteInfo && (
                  <div className="rounded-lg border border-border bg-subtle p-3 space-y-2">
                    <p className="text-xs font-medium text-fg-1">
                      {t("settings.s3Sync.confirmUpload.existingData")}
                    </p>
                    <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-xs text-fg-2">
                      <dt className="font-medium text-fg-1">
                        {t("settings.s3Sync.confirmUpload.deviceName")}
                      </dt>
                      <dd>
                        <code className="bg-subtle px-1.5 py-0.5 rounded">
                          {s3RemoteInfo.deviceName}
                        </code>
                      </dd>
                      <dt className="font-medium text-fg-1">
                        {t("settings.s3Sync.confirmUpload.createdAt")}
                      </dt>
                      <dd>{formatDate(s3RemoteInfo.createdAt)}</dd>
                    </dl>
                  </div>
                )}
                {s3RemoteInfo && (
                  <p className="text-destructive font-medium">
                    {t("settings.s3Sync.confirmUpload.warning")}
                  </p>
                )}
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={closeS3Dialog}>
              {t("common.cancel")}
            </Button>
            <Button variant="destructive" onClick={handleS3UploadConfirm}>
              {t("settings.s3Sync.confirmUpload.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* ─── S3 Download confirmation dialog ─────────────── */}
      <Dialog
        open={s3DialogType === "download"}
        onOpenChange={(open) => {
          if (!open) closeS3Dialog();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.s3Sync.confirmDownload.title")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                {s3RemoteInfo && (
                  <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-fg-2">
                    <dt className="font-medium text-fg-1">
                      {t("settings.s3Sync.confirmDownload.deviceName")}
                    </dt>
                    <dd>
                      <code className="text-xs bg-subtle px-1.5 py-0.5 rounded">
                        {s3RemoteInfo.deviceName}
                      </code>
                    </dd>
                    <dt className="font-medium text-fg-1">
                      {t("settings.s3Sync.confirmDownload.createdAt")}
                    </dt>
                    <dd>{formatDate(s3RemoteInfo.createdAt)}</dd>
                    <dt className="font-medium text-fg-1">
                      {t("settings.s3Sync.confirmDownload.artifacts")}
                    </dt>
                    <dd>{s3RemoteInfo.artifacts.join(",")}</dd>
                  </dl>
                )}
                <p className="text-destructive font-medium">
                  {t("settings.s3Sync.confirmDownload.warning")}
                </p>
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={closeS3Dialog}>
              {t("common.cancel")}
            </Button>
            <Button variant="destructive" onClick={handleS3DownloadConfirm}>
              {t("settings.s3Sync.confirmDownload.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
