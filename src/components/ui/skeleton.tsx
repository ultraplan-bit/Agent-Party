import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";

export function Skeleton({ className }: { className?: string }) {
  return (
    <div
      aria-hidden="true"
      className={cn(
        "animate-pulse rounded-control bg-subtle motion-reduce:animate-none",
        className,
      )}
    />
  );
}

interface ListSkeletonProps {
  rows?: number;
  label?: string;
  className?: string;
}

/**
 * Lightweight macOS grouped-list loading placeholder matching SURFACE_CARD_CLASS rows.
 */
export function ListSkeleton({
  rows = 4,
  label,
  className,
}: ListSkeletonProps) {
  return (
    <div
      role="status"
      aria-label={label}
      className={cn(
        SURFACE_CARD_CLASS,
        "divide-y divide-border/70 overflow-hidden",
        className,
      )}
    >
      {Array.from({ length: rows }).map((_, index) => (
        <div key={index} className="flex items-center gap-3 px-4 py-3.5">
          <Skeleton className="h-8 w-8 shrink-0 rounded-control" />
          <div className="min-w-0 flex-1 space-y-2">
            <Skeleton
              className={cn("h-3.5", index % 2 === 0 ? "w-44" : "w-36")}
            />
            <Skeleton
              className={cn("h-3", index % 2 === 0 ? "w-64" : "w-52")}
            />
          </div>
          <Skeleton className="h-6 w-14 shrink-0 rounded-full" />
        </div>
      ))}
      {label ? <span className="sr-only">{label}</span> : null}
    </div>
  );
}
