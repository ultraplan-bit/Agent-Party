import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { Upload } from "lucide-react";

interface FileDropOverlayProps {
  visible: boolean;
  title: string;
  description: string;
  icon?: ReactNode;
}

/**
 * 窗口拖入文件时浮起的克制毛玻璃落点提示层（v7 macOS 风格）。
 */
export function FileDropOverlay({
  visible,
  title,
  description,
  icon,
}: FileDropOverlayProps) {
  if (!visible) return null;

  const overlay = (
    <div
      role="status"
      aria-live="polite"
      className="pointer-events-none fixed inset-0 z-[130] flex items-center justify-center bg-overlay p-8 backdrop-blur-[6px] animate-in fade-in-0 duration-100"
    >
      <div className="macos-popover flex w-full max-w-[420px] flex-col items-center gap-3 rounded-2xl border-2 border-dashed border-action-border px-8 py-9 text-center shadow-v7-lg">
        <div className="flex h-12 w-12 items-center justify-center rounded-full bg-action-soft text-action-text">
          {icon ?? <Upload className="h-6 w-6" strokeWidth={1.75} />}
        </div>
        <div className="space-y-1">
          <p className="m-0 text-section font-semibold text-fg-1">{title}</p>
          <p className="m-0 text-body text-fg-2">{description}</p>
        </div>
      </div>
    </div>
  );

  return typeof document !== "undefined"
    ? createPortal(overlay, document.body)
    : overlay;
}
