import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";

import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex items-center gap-1 whitespace-nowrap rounded-full border font-medium transition-colors focus:outline-none focus:ring-2 focus:ring-ring focus:ring-offset-2",
  {
    variants: {
      variant: {
        // Legacy shadcn variants kept for compatibility
        default:
          "border-transparent bg-primary text-primary-foreground hover:bg-primary/80",
        secondary:
          "border-transparent bg-subtle text-fg-2",
        destructive:
          "border-transparent bg-danger-soft text-danger-text",
        outline: "border-border bg-surface text-fg-1",
        // Semantic macOS soft-pill variants
        neutral: "border-transparent bg-subtle text-fg-2",
        action: "border-action-border bg-action-soft text-action-text",
        success: "border-transparent bg-success-soft text-success-text",
        warning: "border-transparent bg-warning-soft text-warning-text",
        danger: "border-transparent bg-danger-soft text-danger-text",
        direct: "border-direct-border bg-direct-soft text-direct-text",
        route: "border-route-border bg-route-soft text-route-text",
        stack: "border-stack-border bg-stack-soft text-stack-text",
      },
      size: {
        sm: "px-1.5 py-0.5 text-badge leading-none",
        md: "px-2.5 py-0.5 text-caption",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "sm",
    },
  },
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLDivElement>,
    VariantProps<typeof badgeVariants> {}

function Badge({ className, variant, size, ...props }: BadgeProps) {
  return (
    <div
      className={cn(badgeVariants({ variant, size }), className)}
      {...props}
    />
  );
}

export { Badge, badgeVariants };
