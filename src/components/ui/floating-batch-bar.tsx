import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { cn } from "@/lib/utils";

interface FloatingBatchBarProps {
  visible: boolean;
  label: string;
  hint?: string;
  children: ReactNode;
  className?: string;
}

/**
 * 与 DirtySaveBar / UnsavedLeaveBar 一致的 macOS 底部悬浮毛玻璃批量操作栏。
 */
export function FloatingBatchBar({
  visible,
  label,
  hint,
  children,
  className,
}: FloatingBatchBarProps) {
  if (!visible) return null;

  const bar = (
    <div className="pointer-events-none fixed inset-x-0 bottom-4 z-[95] flex justify-center px-4">
      <div
        role="region"
        aria-label={label}
        className={cn(
          "macos-popover pointer-events-auto flex max-w-[780px] flex-wrap items-center gap-2 rounded-panel px-3.5 py-2 shadow-v7-md animate-in fade-in-0 slide-in-from-bottom-2 duration-150",
          className,
        )}
      >
        <div className="flex items-center gap-2 pe-1">
          <span
            aria-hidden="true"
            className="h-2 w-2 shrink-0 rounded-full bg-action"
          />
          <span className="whitespace-nowrap text-body font-medium tabular-nums text-fg-1">
            {label}
          </span>
          {hint && (
            <span className="hidden whitespace-nowrap text-caption text-fg-3 sm:inline">
              {hint}
            </span>
          )}
        </div>
        <div
          aria-hidden="true"
          className="h-4 w-px shrink-0 bg-border"
        />
        <div className="flex flex-wrap items-center gap-1.5">{children}</div>
      </div>
    </div>
  );

  return typeof document !== "undefined"
    ? createPortal(bar, document.body)
    : bar;
}
