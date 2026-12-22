import type { ReactNode } from "react";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";

interface EmptyStateProps {
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  /** Framed renders inside a grouped macOS surface card; plain renders directly on the canvas. */
  variant?: "card" | "plain" | "dashed";
  compact?: boolean;
  className?: string;
}

/**
 * Unified macOS-style empty state with icon medallion, clear hierarchy, and optional CTA slot.
 */
export function EmptyState({
  icon,
  title,
  description,
  actions,
  variant = "card",
  compact = false,
  className,
}: EmptyStateProps) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center text-center",
        compact ? "px-5 py-8" : "px-6 py-12",
        variant === "card" && SURFACE_CARD_CLASS,
        variant === "dashed" &&
          "rounded-panel border border-dashed border-border bg-surface/40",
        className,
      )}
    >
      {icon && (
        <div
          aria-hidden="true"
          className={cn(
            "mb-3 flex items-center justify-center rounded-full border border-border/70 bg-subtle text-fg-2",
            compact ? "h-10 w-10" : "h-11 w-11",
          )}
        >
          {icon}
        </div>
      )}
      <h3 className="m-0 text-strong font-semibold text-fg-1">{title}</h3>
      {description && (
        <p className="mt-1.5 max-w-md text-caption leading-relaxed text-fg-2">
          {description}
        </p>
      )}
      {actions && (
        <div className="mt-4 flex flex-wrap items-center justify-center gap-2">
          {actions}
        </div>
      )}
    </div>
  );
}
