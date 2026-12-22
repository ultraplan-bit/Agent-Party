import type { ReactNode } from "react";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";

/**
 * Centered comfortable form reading width for full-screen provider add/edit panels,
 * preventing inputs from stretching edge-to-edge on wide displays.
 */
export const PROVIDER_FORM_CONTAINER_CLASS = "mx-auto w-full max-w-[920px]";

/**
 * Unified inset surface for expanded per-model configuration rows inside a model list card.
 */
export const MODEL_DETAIL_PANEL_CLASS =
  "ml-9 grid gap-3.5 rounded-control border border-border/70 bg-subtle/40 p-3.5 sm:grid-cols-2";

interface FormSectionCardProps {
  id?: string;
  tabIndex?: number;
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
  bodyClassName?: string;
}

/**
 * macOS Grouped Surface card for provider forms.
 * Keeps basic info, connection fields, model lists, and collapsible panels visually unified
 * instead of mixing bare fields, left-border indent lines, and isolated bordered boxes.
 */
export function FormSectionCard({
  id,
  tabIndex,
  title,
  description,
  actions,
  children,
  className,
  bodyClassName,
}: FormSectionCardProps) {
  return (
    <section
      id={id}
      tabIndex={tabIndex}
      className={cn(SURFACE_CARD_CLASS, "p-4 outline-none sm:p-5", className)}
    >
      {(title || actions || description) && (
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0 space-y-0.5">
            {title && (
              <div className="flex items-center gap-1.5 text-strong font-medium text-fg-1">
                {title}
              </div>
            )}
            {description && (
              <p className="text-caption text-fg-2">{description}</p>
            )}
          </div>
          {actions && (
            <div className="flex shrink-0 items-center gap-1.5">{actions}</div>
          )}
        </div>
      )}
      <div className={cn("space-y-4", bodyClassName)}>{children}</div>
    </section>
  );
}
