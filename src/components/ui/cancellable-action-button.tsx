import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, X } from "lucide-react";
import { Button, type ButtonProps } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface CancellableActionButtonProps
  extends Omit<ButtonProps, "onClick" | "children"> {
  /** 进行中时默认显示的标签（如「安装中…」「排队中…」） */
  busyLabel: string;
  /** 悬停/聚焦时显示的取消标签，默认取 common.cancel */
  cancelLabel?: string;
  /** 点击取消后等待后端结束时显示的标签，默认取 common.cancelling */
  cancellingLabel?: string;
  /** 已发起取消、等待后端返回 */
  cancelling?: boolean;
  /** 点击取消回调 */
  onCancel: () => void;
  /** 防双击误触保护期（ms），挂载后经过此时间才响应点击取消，默认 400ms */
  guardMs?: number;
}

/**
 * 进行中可悬停取消的操作按钮：
 * - 默认显示转圈图标 + 进行中文案；
 * - 鼠标悬停或键盘聚焦时平滑切换为「取消」并带轻警示样式（使用 grid 叠层保持宽度零抖动）；
 * - 内置短保护期防止点击「安装」时双击误触取消；
 * - 触发取消后进入禁用态并显示「正在取消…」。
 */
export function CancellableActionButton({
  busyLabel,
  cancelLabel,
  cancellingLabel,
  cancelling = false,
  onCancel,
  guardMs = 400,
  size = "compact",
  variant = "neutral",
  className,
  title,
  "aria-label": ariaLabel,
  ...rest
}: CancellableActionButtonProps) {
  const { t } = useTranslation();
  const [armed, setArmed] = useState(guardMs <= 0);

  useEffect(() => {
    if (guardMs <= 0) {
      setArmed(true);
      return;
    }
    setArmed(false);
    const timer = window.setTimeout(() => setArmed(true), guardMs);
    return () => window.clearTimeout(timer);
  }, [guardMs]);

  const resolvedCancelLabel = cancelLabel ?? t("common.cancel");
  const resolvedCancellingLabel =
    cancellingLabel ??
    t("common.cancelling", { defaultValue: "Cancelling…" });

  if (cancelling) {
    return (
      <Button
        type="button"
        variant={variant}
        size={size}
        disabled
        aria-busy
        className={className}
        aria-label={ariaLabel ?? resolvedCancellingLabel}
        {...rest}
      >
        <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
        {resolvedCancellingLabel}
      </Button>
    );
  }

  return (
    <Button
      type="button"
      variant={variant}
      size={size}
      aria-busy
      aria-label={
        ariaLabel ??
        (armed
          ? `${busyLabel} (${resolvedCancelLabel})`
          : busyLabel)
      }
      title={title ?? (armed ? resolvedCancelLabel : busyLabel)}
      onClick={() => {
        if (!armed) return;
        onCancel();
      }}
      className={cn(
        "group",
        armed &&
          "cursor-pointer hover:border-danger-text/50 hover:bg-danger-soft/70 hover:text-danger-text focus-visible:border-danger-text/50 focus-visible:bg-danger-soft/70 focus-visible:text-danger-text",
        className,
      )}
      {...rest}
    >
      <span className="grid place-items-center">
        <span
          className={cn(
            "col-start-1 row-start-1 inline-flex items-center gap-1.5 transition-opacity",
            armed && "group-hover:opacity-0 group-focus-visible:opacity-0",
          )}
        >
          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          <span>{busyLabel}</span>
        </span>
        <span
          aria-hidden="true"
          className={cn(
            "col-start-1 row-start-1 inline-flex items-center gap-1.5 opacity-0 transition-opacity",
            armed && "group-hover:opacity-100 group-focus-visible:opacity-100",
          )}
        >
          <X className="h-3.5 w-3.5" />
          <span>{resolvedCancelLabel}</span>
        </span>
      </span>
    </Button>
  );
}
