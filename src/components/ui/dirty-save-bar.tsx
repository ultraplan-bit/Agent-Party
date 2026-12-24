import { useEffect } from "react";
import { Loader2, RotateCcw, Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import { isMac, isPrimaryMod } from "@/lib/platform";
import { cn } from "@/lib/utils";

interface DirtySaveBarProps {
  dirty: boolean;
  saving?: boolean;
  disabled?: boolean;
  message: string;
  errorMessage?: string | null;
  resetLabel: string;
  saveLabel: string;
  onReset: () => void;
  onSave: () => void;
  /** Enable Cmd+S / Ctrl+S shortcut while dirty */
  enableShortcut?: boolean;
  className?: string;
}

/**
 * macOS floating frosted dirty-state bar. Appears softly at the bottom when a
 * long form has unsaved edits, pairing Reset + Save with Cmd+S support.
 */
export function DirtySaveBar({
  dirty,
  saving = false,
  disabled = false,
  message,
  errorMessage,
  resetLabel,
  saveLabel,
  onReset,
  onSave,
  enableShortcut = true,
  className,
}: DirtySaveBarProps) {
  useEffect(() => {
    if (!dirty || !enableShortcut || disabled || saving) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        isPrimaryMod(event) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "s"
      ) {
        event.preventDefault();
        onSave();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [dirty, enableShortcut, disabled, saving, onSave]);

  if (!dirty) return null;

  const shortcut = isMac() ? "⌘S" : "Ctrl+S";

  return (
    <div
      role="status"
      aria-live="polite"
      className={cn(
        "macos-popover pointer-events-auto flex flex-wrap items-center justify-between gap-3 rounded-panel px-4 py-2.5 animate-in fade-in-0 slide-in-from-bottom-2 duration-150",
        className,
      )}
    >
      <div className="flex min-w-0 items-center gap-2 text-caption">
        <span
          aria-hidden="true"
          className={cn(
            "h-2 w-2 shrink-0 rounded-full",
            errorMessage ? "bg-danger" : "bg-warning",
          )}
        />
        <span
          className={cn(
            "truncate font-medium",
            errorMessage ? "text-danger-text" : "text-fg-1",
          )}
        >
          {errorMessage || message}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-2">
        <Button
          type="button"
          variant="quiet"
          size="compact"
          disabled={saving}
          onClick={onReset}
        >
          <RotateCcw className="h-3.5 w-3.5" />
          {resetLabel}
        </Button>
        <Button
          type="button"
          variant="solid"
          size="compact"
          disabled={saving || disabled}
          onClick={onSave}
        >
          {saving ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Save className="h-3.5 w-3.5" />
          )}
          {saveLabel}
          {enableShortcut && (
            <kbd className="ms-1 rounded bg-white/15 px-1 py-0.5 font-sans text-[10px] font-medium leading-none opacity-85">
              {shortcut}
            </kbd>
          )}
        </Button>
      </div>
    </div>
  );
}
