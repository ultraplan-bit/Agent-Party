import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, Code2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";

interface RawConfigCollapsibleProps {
  /** Short badge indicating which raw file(s) are edited, e.g. `settings.json` or `config.toml`. */
  fileLabel?: string;
  /** Auto-expands when raw config has a validation error so the user can fix it immediately. */
  hasError?: boolean;
  /** Optional default open state (defaults to false). */
  defaultOpen?: boolean;
  className?: string;
  children: ReactNode;
}

/**
 * Default-collapsed wrapper for raw JSON/TOML/YAML/.env editors at the bottom of provider forms.
 */
export function RawConfigCollapsible({
  fileLabel,
  hasError = false,
  defaultOpen = false,
  className,
  children,
}: RawConfigCollapsibleProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(defaultOpen || hasError);

  useEffect(() => {
    if (hasError) {
      setOpen(true);
    }
  }, [hasError]);

  return (
    <Collapsible
      open={open}
      onOpenChange={setOpen}
      className={cn(
        SURFACE_CARD_CLASS,
        "px-4 py-3",
        hasError && "border-danger-text/50",
        className,
      )}
    >
      <CollapsibleTrigger asChild>
        <Button
          type="button"
          variant={null}
          size="sm"
          className="h-8 w-full justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
        >
          <span className="flex min-w-0 items-center gap-1.5">
            {open ? (
              <ChevronDown className="h-4 w-4 shrink-0" />
            ) : (
              <ChevronRight className="h-4 w-4 shrink-0" />
            )}
            <Code2 className="h-3.5 w-3.5 shrink-0 text-fg-2" />
            <span className="truncate">
              {t("providerForm.rawConfigToggle")}
            </span>
          </span>
          <span className="flex shrink-0 items-center gap-2">
            {hasError && (
              <span className="rounded bg-danger-soft px-1.5 py-0.5 text-caption font-normal text-danger-text">
                {t("providerForm.rawConfigHasError")}
              </span>
            )}
            {fileLabel && (
              <span className="font-mono text-caption font-normal text-fg-3">
                {fileLabel}
              </span>
            )}
          </span>
        </Button>
      </CollapsibleTrigger>
      <CollapsibleContent className="space-y-4 pt-3">
        {children}
      </CollapsibleContent>
    </Collapsible>
  );
}
