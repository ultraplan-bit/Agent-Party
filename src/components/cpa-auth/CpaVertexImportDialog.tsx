import { useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { FileJson, FolderOpen, Loader2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useImportCpaVertex } from "@/lib/query/cpaAuth";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaVertexImportDialogProps {
  isOpen: boolean;
  onClose: () => void;
}

export function CpaVertexImportDialog({
  isOpen,
  onClose,
}: CpaVertexImportDialogProps) {
  const { t } = useTranslation();
  const importVertex = useImportCpaVertex();

  const [filePath, setFilePath] = useState("");
  const [location, setLocation] = useState("us-central1");

  const handleBrowse = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (typeof selected === "string" && selected.trim()) {
        setFilePath(selected);
      }
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleSubmit = async () => {
    if (!filePath.trim()) return;
    try {
      const res = await importVertex.mutateAsync({
        filePath: filePath.trim(),
        location: location.trim() || "us-central1",
      });
      toast.success(
        t("cpaAuth.vertex.importSuccess", {
          project: res.project_id || "",
        }),
      );
      setFilePath("");
      onClose();
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.vertex.importFailed"),
      );
    }
  };

  return (
    <Dialog
      open={isOpen}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !importVertex.isPending) {
          onClose();
        }
      }}
    >
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <FileJson className="h-4 w-4 text-fg-2" />
            {t("cpaAuth.vertex.title")}
          </DialogTitle>
          <DialogDescription>
            {t("cpaAuth.vertex.description")}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4 px-6 py-2">
          <div className="space-y-1.5">
            <label className="text-caption font-medium text-fg-2">
              {t("cpaAuth.vertex.fileLabel")}
            </label>
            <div className="flex items-center gap-2">
              <Input
                value={filePath}
                onChange={(e) => setFilePath(e.target.value)}
                placeholder={t("cpaAuth.vertex.filePlaceholder")}
                className="h-8 flex-1 font-mono text-xs"
                disabled={importVertex.isPending}
              />
              <Button
                variant="neutral"
                size="compact"
                disabled={importVertex.isPending}
                onClick={() => void handleBrowse()}
              >
                <FolderOpen className="h-3.5 w-3.5" />
                {t("cpaAuth.vertex.browse")}
              </Button>
            </div>
          </div>

          <div className="space-y-1.5">
            <label className="text-caption font-medium text-fg-2">
              {t("cpaAuth.vertex.locationLabel")}
            </label>
            <Input
              value={location}
              onChange={(e) => setLocation(e.target.value)}
              placeholder="us-central1"
              className="h-8 font-mono text-xs"
              disabled={importVertex.isPending}
            />
            <p className="m-0 text-caption text-fg-3">
              {t("cpaAuth.vertex.locationHint")}
            </p>
          </div>
        </div>

        <DialogFooter>
          <Button
            variant="neutral"
            size="regular"
            disabled={importVertex.isPending}
            onClick={onClose}
          >
            {t("common.cancel")}
          </Button>
          <Button
            variant="solid"
            size="regular"
            disabled={!filePath.trim() || importVertex.isPending}
            onClick={() => void handleSubmit()}
          >
            {importVertex.isPending && (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            )}
            {t("cpaAuth.vertex.importButton")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
