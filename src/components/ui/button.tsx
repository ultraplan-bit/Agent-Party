import * as React from "react";
import { Slot } from "@radix-ui/react-slot";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-control text-body font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
  {
    variants: {
      variant: {
        // 旧变体都映射到 v7 / macOS 样式
        default:
          "border border-transparent bg-action font-semibold text-action-fg shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:bg-action-hover",
        destructive:
          "border border-transparent bg-danger text-white shadow-[inset_0_0.5px_0_rgba(255,255,255,0.2),0_1px_2px_rgba(0,0,0,0.08)] hover:brightness-110",
        outline:
          "border border-border-strong/80 bg-surface text-fg-1 shadow-[0_0.5px_1px_rgba(0,0,0,0.05)] hover:bg-subtle dark:border-white/[0.11] dark:shadow-[inset_0_0.5px_0_rgba(255,255,255,0.08)] disabled:opacity-100 disabled:border-border disabled:bg-transparent disabled:text-fg-3 disabled:shadow-none",
        secondary: "border border-transparent text-fg-1 hover:bg-subtle",
        ghost: "border border-transparent text-fg-2 hover:bg-subtle hover:text-fg-1",
        mcp: "border border-transparent bg-action font-semibold text-action-fg shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:bg-action-hover",
        link: "text-action-text underline-offset-4 hover:underline",
        // ── v7 / macOS：一个视图只有一个实心主按钮，其余用 neutral / quiet ──
        solid:
          "border border-transparent bg-action font-semibold text-action-fg shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:bg-action-hover",
        neutral:
          "border border-border-strong/80 bg-surface text-fg-1 shadow-[0_0.5px_1px_rgba(0,0,0,0.05)] hover:bg-subtle dark:border-white/[0.11] dark:shadow-[inset_0_0.5px_0_rgba(255,255,255,0.08)] disabled:opacity-100 disabled:border-border disabled:bg-transparent disabled:text-fg-3 disabled:shadow-none",
        quiet: "border border-transparent text-fg-1 hover:bg-subtle",
        direct:
          "border border-transparent bg-direct-solid text-direct-on font-semibold shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:brightness-110",
        route:
          "border border-transparent bg-route-solid text-route-on font-semibold shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:brightness-110",
        stack:
          "border border-transparent bg-stack-solid text-stack-on font-semibold shadow-[inset_0_0.5px_0_rgba(255,255,255,0.22),0_1px_2px_rgba(0,0,0,0.08)] hover:brightness-110",
      },
      size: {
        // 旧尺寸都映射到 v7 的三档（docs/design/design-system.html「按钮」）：
        // default = regular（32）、sm = compact（28）、icon = 32 见方，lg 只给少数大按钮（36）
        default:
          "h-control px-3.5 transition-[background-color,filter,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        sm: "h-control-sm px-3 transition-[background-color,filter,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        lg: "h-9 px-4 transition-[background-color,filter,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        icon: "h-control w-control p-0 transition-[background-color,color,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        // v7：compact（卡片、对话框里）/ regular（页头、模式切换）/ 与 compact 同高的图标按钮。
        // 紧凑密度下是 28 / 32，舒适密度下是 32 / 36（--h-control-sm / --h-control）
        // 按下缩一下只给「执行动作」的按钮；打开菜单 / 弹层的触发器（aria-haspopup）不缩，弹层自己有进场动画
        compact:
          "h-control-sm rounded-control px-3 text-body font-medium transition-[background-color,filter,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        regular:
          "h-control rounded-control px-3.5 text-body font-medium transition-[background-color,filter,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
        "icon-compact":
          "h-control-sm w-control-sm rounded-control p-0 text-fg-2 hover:text-fg-1 transition-[background-color,color,scale] active:scale-[0.96] [&[aria-haspopup]]:active:scale-100",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  },
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  asChild?: boolean;
}

const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, asChild = false, ...props }, ref) => {
    const Comp = asChild ? Slot : "button";
    return (
      <Comp
        className={cn(buttonVariants({ variant, size, className }))}
        ref={ref}
        {...props}
      />
    );
  },
);
Button.displayName = "Button";

export { Button, buttonVariants };
