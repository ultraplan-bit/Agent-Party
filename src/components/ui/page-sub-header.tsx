import type { ReactNode } from "react";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";

interface PageSubHeaderProps {
  children: ReactNode;
  bordered?: boolean;
  className?: string;
  innerClassName?: string;
}

/**
 * 统一的页面级页签行外壳：确保全站 PageTabs 的水平对齐、高度与底部分隔线完全一致。
 */
export function PageSubHeader({
  children,
  bordered = true,
  className,
  innerClassName,
}: PageSubHeaderProps) {
  return (
    <div
      className={cn(
        "shrink-0",
        bordered && "border-b border-border/55",
        className,
      )}
    >
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "py-1.5", innerClassName)}>
        {children}
      </div>
    </div>
  );
}
