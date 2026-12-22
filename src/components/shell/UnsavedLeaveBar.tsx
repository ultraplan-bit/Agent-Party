import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Loader2, Save, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  discardUnsavedChanges,
  hasSavableUnsavedChanges,
  saveUnsavedChanges,
} from "@/lib/unsavedChanges";

interface UnsavedLeaveBarProps {
  pendingLeave: (() => void) | null;
  onCancel: () => void;
  onProceed: () => void;
}

/**
 * 轻量 macOS 底部浮条：替代打断心流的居中红色警告弹窗。
 * 只有当编辑器存在真实未保存改动且用户点击侧栏切换时才柔和平滑浮起；
 * 支持「继续编辑」「放弃并切换」以及（当编辑器支持时）「保存并切换」。
 */
export function UnsavedLeaveBar({
  pendingLeave,
  onCancel,
  onProceed,
}: UnsavedLeaveBarProps) {
  const { t } = useTranslation();
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!pendingLeave) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !saving) {
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [pendingLeave, saving, onCancel]);

  if (!pendingLeave) return null;

  const canSave = hasSavableUnsavedChanges();

  const handleDiscardAndLeave = () => {
    discardUnsavedChanges();
    onProceed();
  };

  const handleSaveAndLeave = async () => {
    if (saving) return;
    setSaving(true);
    try {
      const ok = await saveUnsavedChanges();
      if (ok) {
        onProceed();
      }
    } finally {
      setSaving(false);
    }
  };

  const bar = (
    <div className="pointer-events-none fixed inset-x-0 bottom-4 z-[110] flex justify-center px-4">
      <div
        role="alertdialog"
        aria-label={t("common.unsavedLeaveTitle")}
        className="macos-popover pointer-events-auto flex w-full max-w-[600px] flex-wrap items-center justify-between gap-3 rounded-panel px-4 py-3 animate-in fade-in-0 slide-in-from-bottom-2 duration-150"
      >
        <div className="flex min-w-0 flex-1 items-center gap-2.5">
          <span
            aria-hidden="true"
            className="h-2 w-2 shrink-0 rounded-full bg-warning"
          />
          <div className="min-w-0">
            <p className="m-0 text-body font-medium text-fg-1">
              {t("common.unsavedLeaveTitle")}
            </p>
            <p className="m-0 truncate text-caption text-fg-2">
              {t("common.unsavedLeaveMessage")}
            </p>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={saving}
            onClick={onCancel}
          >
            {t("common.unsavedLeaveCancel")}
          </Button>
          <Button
            type="button"
            variant="neutral"
            size="compact"
            disabled={saving}
            className="text-danger-text hover:text-danger-text"
            onClick={handleDiscardAndLeave}
          >
            <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
            {t("common.unsavedLeaveConfirm")}
          </Button>
          {canSave && (
            <Button
              type="button"
              variant="solid"
              size="compact"
              disabled={saving}
              onClick={() => void handleSaveAndLeave()}
            >
              {saving ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <Save className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              {t("common.saveAndLeave")}
            </Button>
          )}
        </div>
      </div>
    </div>
  );

  return typeof document !== "undefined"
    ? createPortal(bar, document.body)
    : bar;
}
