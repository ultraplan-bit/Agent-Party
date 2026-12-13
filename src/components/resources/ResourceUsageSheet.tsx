import { useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import type { AppId } from "@/lib/api/types";

interface Props {
  resourceName: string;
  apps: AppId[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  busy?: boolean;
  /** Temporarily yield to a child dialog without losing the original trigger. */
  suspended?: boolean;
  children: ReactNode;
}

export function ResourceUsageSheet({
  resourceName,
  apps,
  open,
  onOpenChange,
  busy = false,
  suspended = false,
  children,
}: Props) {
  const { t } = useTranslation();
  const opener = useRef<HTMLElement | null>(null);

  return (
    <Sheet
      open={open && !suspended}
      onOpenChange={(next) => {
        if (!busy) onOpenChange(next);
      }}
    >
      <SheetContent
        width={440}
        className="motion-reduce:animate-none"
        closeLabel={t("common.close")}
        dismissOnOutsideClick={!busy}
        onOpenAutoFocus={() => {
          if (!opener.current && document.activeElement instanceof HTMLElement)
            opener.current = document.activeElement;
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (!suspended) {
            opener.current?.focus();
            opener.current = null;
          }
        }}
      >
        <SheetHeader>
          <SheetTitle className="break-words">{resourceName}</SheetTitle>
          <SheetDescription>{t("resourceUsage.button")}</SheetDescription>
        </SheetHeader>
        <SheetBody>
          <section
            className="space-y-3"
            aria-label={t("resourceUsage.globalTitle")}
          >
            <div className="space-y-1">
              <h3 className="text-sm font-medium">
                {t("resourceUsage.globalTitle")}
              </h3>
              <p className="text-caption text-fg-2">
                {t("resourceUsage.globalHint")}
              </p>
            </div>
            {apps.length ? (
              children
            ) : (
              <p className="text-sm text-fg-2">
                {t("resourceUsage.noTargets")}
              </p>
            )}
          </section>
        </SheetBody>
      </SheetContent>
    </Sheet>
  );
}

export function ResourceGlobalToggle({
  app,
  enabled,
  onToggle,
  onRetry,
  disabled,
  error,
  note,
}: {
  app: AppId;
  enabled: boolean;
  onToggle: (enabled: boolean) => void;
  onRetry?: () => void;
  disabled?: boolean;
  error?: string;
  note?: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <div className="rounded-panel border border-border px-3 py-2">
      <label className="flex min-h-9 cursor-pointer items-center gap-3">
        <AppGlyph app={app} size={18} />
        <span className="min-w-0 flex-1 text-sm font-medium">
          {APP_DISPLAY_NAME[app]}
        </span>
        <Switch
          checked={enabled}
          disabled={disabled}
          onCheckedChange={onToggle}
          aria-label={t("resourceUsage.globalToggle", {
            app: APP_DISPLAY_NAME[app],
          })}
        />
      </label>
      {note && <div className="mt-1 text-caption text-fg-2">{note}</div>}
      {error && (
        <p
          role="alert"
          className="mt-1 break-words text-caption text-danger-text"
        >
          {error}
        </p>
      )}
      {error && onRetry && (
        <Button
          variant="outline"
          size="sm"
          disabled={disabled}
          onClick={onRetry}
          className="mt-2"
        >
          {t("common.retry")}
        </Button>
      )}
    </div>
  );
}
