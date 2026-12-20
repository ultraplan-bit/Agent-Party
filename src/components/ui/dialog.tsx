import * as React from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { ModalDragStrip } from "@/components/shell/AppPageHeader";
import { cn } from "@/lib/utils";

const Dialog = DialogPrimitive.Root;

const DialogTrigger = DialogPrimitive.Trigger;

/** Nested dialogs share the current contextual editor's layer. */
export const DialogPortalContainerContext = React.createContext<
  HTMLElement | undefined
>(undefined);

function DialogPortal(
  props: React.ComponentPropsWithoutRef<typeof DialogPrimitive.Portal>,
) {
  const container = React.useContext(DialogPortalContainerContext);
  return <DialogPrimitive.Portal container={container} {...props} />;
}

const DialogClose = DialogPrimitive.Close;

const DialogOverlay = React.forwardRef<
  React.ElementRef<typeof DialogPrimitive.Overlay>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Overlay> & {
    zIndex?: "base" | "nested" | "alert" | "top";
  }
>(({ className, zIndex = "base", style, ...props }, ref) => {
  const container = React.useContext(DialogPortalContainerContext);
  const zIndexMap = {
    base: "z-40",
    nested: "z-50",
    alert: "z-[60]",
    top: "z-[110]",
  };

  return (
    <DialogPrimitive.Overlay
      ref={ref}
      className={cn(
        "fixed inset-0 bg-overlay backdrop-blur-[2px] duration-150 data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0",
        zIndexMap[zIndex],
        className,
      )}
      style={{
        ...style,
        ...(container ? { zIndex: 60, pointerEvents: "auto" } : {}),
      }}
      {...props}
    >
      <ModalDragStrip />
    </DialogPrimitive.Overlay>
  );
});
DialogOverlay.displayName = DialogPrimitive.Overlay.displayName;

const DialogContent = React.forwardRef<
  React.ElementRef<typeof DialogPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Content> & {
    zIndex?: "base" | "nested" | "alert" | "top";
    /** 允许点击遮罩层关闭（默认关闭，保护表单草稿；只读展示类弹窗可设为 true） */
    dismissOnOutsideClick?: boolean;
    /** 在右上角显示关闭按钮（对齐 SheetContent） */
    showCloseButton?: boolean;
    /** 右上角关闭按钮的无障碍标签 */
    closeLabel?: string;
  }
>(
  (
    {
      className,
      children,
      zIndex = "base",
      dismissOnOutsideClick = false,
      showCloseButton = false,
      closeLabel = "Close",
      style,
      onInteractOutside,
      ...props
    },
    ref,
  ) => {
    const container = React.useContext(DialogPortalContainerContext);
    const zIndexMap = {
      base: "z-40",
      nested: "z-50",
      alert: "z-[60]",
      top: "z-[110]",
    };

    return (
      <DialogPortal>
        <DialogOverlay zIndex={zIndex} />
        <DialogPrimitive.Content
          ref={ref}
          className={cn(
            // 用 inset-0 + m-auto 居中，不用 translate(-50%)：内容高度为奇数时 translate 会落在半像素上，
            // 1x 屏（非 Retina 外接显示器）上 WebKit 按半像素重采样，整个弹窗的文字和描边都发虚（#9238）
            // h-fit 下可滚动的正文要用 flex-auto + min-h-0，别用 flex-1：WebKit 会把 flex-basis: 0% 的正文按 0 高计入，
            // 弹窗被压扁（Chromium 内核的 WebView2 不会，所以只有 Windows 看着正常）
            "fixed inset-0 m-auto flex h-fit flex-col w-full max-w-lg max-h-[90vh] border border-black/[0.08] bg-surface text-fg-1 shadow-v7-lg duration-150 macos-ease-out data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95 rounded-dialog dark:border-white/[0.11]",
            zIndexMap[zIndex],
            className,
          )}
          style={{
            ...style,
            ...(container ? { zIndex: 60, pointerEvents: "auto" } : {}),
          }}
          onInteractOutside={(e) => {
            onInteractOutside?.(e);
            if (!dismissOnOutsideClick) {
              e.preventDefault();
            }
          }}
          {...props}
        >
          {children}
          {showCloseButton && (
            <DialogPrimitive.Close
              aria-label={closeLabel}
              className="absolute end-3 top-3 inline-flex h-7 w-7 items-center justify-center rounded-control text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
            >
              <X className="h-4 w-4" strokeWidth={1.5} />
            </DialogPrimitive.Close>
          )}
        </DialogPrimitive.Content>
      </DialogPortal>
    );
  },
);
DialogContent.displayName = DialogPrimitive.Content.displayName;

const DialogHeader = ({
  className,
  ...props
}: React.HTMLAttributes<HTMLDivElement>) => (
  <div
    className={cn(
      "flex flex-shrink-0 flex-col gap-1 px-6 pb-3 pt-5 text-start",
      className,
    )}
    {...props}
  />
);
DialogHeader.displayName = "DialogHeader";

const DialogFooter = ({
  className,
  ...props
}: React.HTMLAttributes<HTMLDivElement>) => (
  <div
    className={cn(
      "flex flex-shrink-0 flex-row items-center justify-end gap-2 px-6 pb-5 pt-3",
      className,
    )}
    {...props}
  />
);
DialogFooter.displayName = "DialogFooter";

const DialogTitle = React.forwardRef<
  React.ElementRef<typeof DialogPrimitive.Title>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Title>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Title
    ref={ref}
    className={cn("text-title font-semibold text-fg-1", className)}
    {...props}
  />
));
DialogTitle.displayName = DialogPrimitive.Title.displayName;

const DialogDescription = React.forwardRef<
  React.ElementRef<typeof DialogPrimitive.Description>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Description>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Description
    ref={ref}
    className={cn("text-sm text-fg-2", className)}
    {...props}
  />
));
DialogDescription.displayName = DialogPrimitive.Description.displayName;

export {
  Dialog,
  DialogTrigger,
  DialogContent,
  DialogHeader,
  DialogFooter,
  DialogTitle,
  DialogDescription,
  DialogClose,
};
