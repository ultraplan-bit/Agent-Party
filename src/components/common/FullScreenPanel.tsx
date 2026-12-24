import React from "react";
import { createPortal } from "react-dom";
import { motion, AnimatePresence, useReducedMotion } from "framer-motion";
import { ChevronLeft } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  AppPageHeader,
  ModalDragStrip,
  WindowControlsContext,
} from "@/components/shell/AppPageHeader";
import {
  FULL_SCREEN_PANEL_ATTRIBUTE,
  isTextEditableTarget,
} from "@/utils/domUtils";
import { useUnsavedChangesTracker } from "@/lib/unsavedChanges";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { DialogPortalContainerContext } from "@/components/ui/dialog";

interface FullScreenPanelProps {
  isOpen: boolean;
  title: string;
  /** 标题后的灰字（应用名） */
  subtitle?: React.ReactNode;
  /** 返回按钮的读屏文字，默认「返回」 */
  backLabel?: string;
  /** 页头右侧 */
  actions?: React.ReactNode;
  onClose: () => void;
  children: React.ReactNode;
  footer?: React.ReactNode;
  /** Defaults to a full content-area page; dialogs keep the parent page visible. */
  presentation?: "page" | "dialog";
  /** Render content and footer in the current page instead of a portal panel. */
  inline?: boolean;
  /** Defaults to no motion to avoid revealing the underlying page during panel transitions. */
  motionPreset?: "none" | "slide-from-right";
  /**
   * 覆盖内容区滚动容器的内边距/间距类。默认 `px-6 py-6 space-y-6`。
   * 通过 `cn`(twMerge) 合并，传入如 `pt-3` 只覆盖顶部内边距，其余保持默认。
   */
  contentClassName?: string;
  /**
   * 编辑表单：用户改过内容后，从侧栏、托盘、⌘, 离开当前页前会先确认。
   * 只给编辑页打开；授权中心、测速这类页面不需要。
   */
  trackUnsavedChanges?: boolean;
}

/** 外壳里的内容区（App 的 <main id="content-area">）：二级页只盖住它，侧栏留着 */
const CONTENT_AREA_ID = "content-area";

let bodyScrollLockCount = 0;
let bodyOverflowBeforeFirstLock: string | null = null;

const lockBodyScroll = () => {
  if (bodyScrollLockCount === 0) {
    bodyOverflowBeforeFirstLock = document.body.style.overflow;
    document.body.style.overflow = "hidden";
  }
  bodyScrollLockCount += 1;
};

const unlockBodyScroll = () => {
  bodyScrollLockCount = Math.max(0, bodyScrollLockCount - 1);
  if (bodyScrollLockCount === 0) {
    document.body.style.overflow = bodyOverflowBeforeFirstLock ?? "";
    bodyOverflowBeforeFirstLock = null;
  }
};

/**
 * 打开着的面板，后打开的在最后。二级页里再开二级页（定价 → 编辑定价、编辑供应商 → 测速）时
 * 每层都在 window 上挂了 ESC 监听，stopPropagation 拦不住同一目标上的其他监听，
 * 所以只让栈顶那层响应，一次 ESC 只退一层。
 */
interface OpenPanel {
  panel: HTMLDivElement;
  host: HTMLElement | null;
  covered: Map<HTMLElement, string | null>;
}

const openPanelStack: OpenPanel[] = [];

function restoreCoveredContent(entry: OpenPanel) {
  for (const [element, inert] of entry.covered) {
    if (inert === null) element.removeAttribute("inert");
    else element.setAttribute("inert", inert);
  }
  entry.covered.clear();
}

/** 只让内容区最上层页面可交互，侧栏和 body 上的菜单/确认框不受影响。 */
function updateCoveredContent() {
  const topByHost = new Map<HTMLElement, OpenPanel>();
  for (const entry of openPanelStack) {
    restoreCoveredContent(entry);
    if (entry.host) topByHost.set(entry.host, entry);
  }
  for (const [host, entry] of topByHost) {
    for (const child of host.children) {
      if (!(child instanceof HTMLElement) || child === entry.panel) continue;
      entry.covered.set(child, child.getAttribute("inert"));
      child.setAttribute("inert", "");
    }
  }
}

/**
 * Reusable full-screen panel component
 * Handles portal rendering, header with back button, and footer
 * Uses solid theme colors without transparency
 */
export const FullScreenPanel: React.FC<FullScreenPanelProps> = ({
  isOpen,
  title,
  subtitle,
  backLabel,
  actions,
  onClose,
  children,
  footer,
  presentation = "page",
  inline = false,
  contentClassName,
  motionPreset = "none",
  trackUnsavedChanges = false,
}) => {
  // 面板关掉后组件可能还挂着：只在打开时登记，关掉即撤销
  const unsavedChangesHandlers = useUnsavedChangesTracker(
    trackUnsavedChanges && isOpen,
  );
  const { t } = useTranslation();
  const [dialogPortalContainer, setDialogPortalContainer] = React.useState<
    HTMLDivElement | undefined
  >();
  const isDialog = presentation === "dialog";
  const prefersReducedMotion = useReducedMotion();
  const disableMotion = motionPreset === "none" || prefersReducedMotion;
  const shouldSlideFromRight =
    motionPreset === "slide-from-right" && !prefersReducedMotion;
  const panelRef = React.useRef<HTMLDivElement>(null);
  // 在提交 autoFocus 子控件之前记住入口；effect 开始时焦点可能已在新表单里。
  const previousFocus = React.useMemo(() => {
    if (!isOpen || typeof document === "undefined") return null;
    const active = document.activeElement;
    // 菜单项选中后会卸载，应回到仍在父页中的菜单按钮。
    const triggerId = active
      ?.closest('[role="menu"]')
      ?.getAttribute("aria-labelledby");
    return (triggerId && document.getElementById(triggerId)) || active;
  }, [isOpen]);

  React.useEffect(() => {
    if (!isOpen) return;

    lockBodyScroll();
    return unlockBodyScroll;
  }, [isOpen]);

  // ESC 键关闭面板
  const onCloseRef = React.useRef(onClose);

  React.useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  React.useEffect(() => {
    const panel = panelRef.current;
    if (!isOpen || !panel) return;
    const host =
      panel.parentElement?.id === CONTENT_AREA_ID ? panel.parentElement : null;
    const entry: OpenPanel = { panel, host, covered: new Map() };
    openPanelStack.push(entry);
    panel.removeAttribute("inert");
    updateCoveredContent();
    // 表单自己的 autoFocus 优先，仍要登记关闭后的焦点恢复。
    if (!panel.contains(document.activeElement)) {
      panel.focus({ preventScroll: true });
    }
    // 底页加载完成或提示条变化后，新出现的内容也不能进入 Tab 顺序。
    const observer = host ? new MutationObserver(updateCoveredContent) : null;
    if (host) observer?.observe(host, { childList: true });

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // 上面还叠着别的面板：交给最上面那层
        if (openPanelStack[openPanelStack.length - 1] !== entry) {
          return;
        }

        // 子组件（例如 Radix 的 Select/Dialog/Dropdown）如果已经消费了 ESC，就不要再关闭整个面板
        if (event.defaultPrevented) {
          return;
        }

        if (isTextEditableTarget(event.target)) {
          return; // 让输入框自己处理 ESC（比如清空、失焦等）
        }

        event.stopPropagation(); // 阻止事件继续冒泡到 window，避免触发 App.tsx 的全局监听
        onCloseRef.current();
      }
    };

    // 使用冒泡阶段监听，让子组件（如 Radix UI）优先处理 ESC
    window.addEventListener("keydown", handleKeyDown, false);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, false);
      observer?.disconnect();
      const shouldRestoreFocus =
        panel.contains(document.activeElement) ||
        document.activeElement === document.body;
      restoreCoveredContent(entry);
      const index = openPanelStack.indexOf(entry);
      if (index >= 0) openPanelStack.splice(index, 1);
      // AnimatePresence 退场期间仍在 DOM 的页面不再接收键盘操作。
      panel.setAttribute("inert", "");
      updateCoveredContent();
      if (
        shouldRestoreFocus &&
        previousFocus instanceof HTMLElement &&
        previousFocus.isConnected &&
        !previousFocus.closest("[inert]")
      ) {
        previousFocus.focus({ preventScroll: true });
      }
    };
  }, [isOpen, previousFocus]);

  if (inline) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <DialogPortalContainerContext.Provider value={dialogPortalContainer}>
          <div
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
            {...unsavedChangesHandlers}
          >
            <div className={cn("w-full space-y-6 px-6 py-6", contentClassName)}>
              {children}
            </div>
          </div>
          {footer && (
            <div className="shrink-0 border-t border-border bg-surface">
              <div
                className={cn(
                  WORKSPACE_CONTAINER_CLASS,
                  "flex min-h-14 flex-wrap items-center justify-end gap-2 py-2",
                )}
              >
                {footer}
              </div>
            </div>
          )}
          <div
            ref={(element) => setDialogPortalContainer(element ?? undefined)}
            className="pointer-events-none fixed inset-0 z-[70]"
          />
        </DialogPortalContainerContext.Provider>
      </div>
    );
  }

  const host =
    typeof document !== "undefined"
      ? document.getElementById(CONTENT_AREA_ID)
      : null;

  return createPortal(
    <AnimatePresence>
      {isOpen && (
        <motion.div
          {...{ [FULL_SCREEN_PANEL_ATTRIBUTE]: "" }}
          ref={panelRef}
          role={isDialog ? "dialog" : "region"}
          aria-modal={isDialog || undefined}
          aria-label={title}
          tabIndex={-1}
          initial={
            disableMotion
              ? false
              : shouldSlideFromRight
                ? { x: "100%" }
                : { opacity: 0 }
          }
          animate={shouldSlideFromRight ? { x: 0 } : { opacity: 1 }}
          exit={
            disableMotion
              ? { opacity: 1 }
              : shouldSlideFromRight
                ? { x: "100%" }
                : { opacity: 0 }
          }
          transition={
            shouldSlideFromRight
              ? { duration: 0.26, ease: [0.22, 1, 0.36, 1] }
              : { duration: disableMotion ? 0 : 0.2 }
          }
          className={cn(
            isDialog
              ? "absolute inset-0 z-[60] flex items-center justify-center bg-overlay backdrop-blur-[2px] p-5 outline-none"
              : "inset-0 z-[60] flex flex-col bg-app outline-none",
            host ? "absolute" : "fixed",
          )}
        >
          <DialogPortalContainerContext.Provider value={dialogPortalContainer}>
            {isDialog && <ModalDragStrip />}
            <div
              className={cn(
                "relative flex min-h-0 flex-col",
                isDialog
                  ? "max-h-[85vh] w-[90vw] max-w-[860px] overflow-hidden rounded-dialog border border-black/[0.08] bg-surface shadow-v7-lg dark:border-white/[0.11]"
                  : "h-full w-full",
              )}
            >
              {isDialog ? (
                <WindowControlsContext.Provider value={null}>
                  <AppPageHeader
                    variant="app"
                    title={title}
                    truncateTitle
                    subtitle={subtitle}
                    actions={actions}
                    disableDrag
                    leading={
                      <HoverTip content={backLabel ?? t("common.back")}>
                        <Button
                          type="button"
                          variant="quiet"
                          size="icon-compact"
                          className="h-8 w-8"
                          onClick={onClose}
                          aria-label={backLabel ?? t("common.back")}
                        >
                          <ChevronLeft className="h-4 w-4" strokeWidth={1.5} />
                        </Button>
                      </HoverTip>
                    }
                    className="rounded-t-dialog bg-surface"
                  />
                </WindowControlsContext.Provider>
              ) : (
                <AppPageHeader
                  variant="app"
                  title={title}
                  truncateTitle
                  subtitle={subtitle}
                  actions={actions}
                  leading={
                    <HoverTip content={backLabel ?? t("common.back")}>
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        className="h-8 w-8"
                        onClick={onClose}
                        aria-label={backLabel ?? t("common.back")}
                      >
                        <ChevronLeft className="h-4 w-4" strokeWidth={1.5} />
                      </Button>
                    </HoverTip>
                  }
                />
              )}

              <div
                className={cn(
                  "min-h-0 overflow-y-auto",
                  isDialog ? "flex-auto" : "flex-1 scroll-stable",
                )}
              >
                <div
                  className={cn("w-full space-y-6 px-6 py-6", contentClassName)}
                  {...unsavedChangesHandlers}
                >
                  {children}
                </div>
              </div>

              {footer && (
                <div className="flex min-h-14 shrink-0 flex-wrap items-center justify-end gap-2 border-t border-border bg-surface px-6 py-2">
                  {footer}
                </div>
              )}
              {isDialog && (
                <div
                  ref={(element) =>
                    setDialogPortalContainer(element ?? undefined)
                  }
                  className="pointer-events-none fixed inset-0 z-[70]"
                />
              )}
            </div>
          </DialogPortalContainerContext.Provider>
        </motion.div>
      )}
    </AnimatePresence>,
    host ?? document.body,
  );
};
