import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";

export interface ContextMenuItemDef {
  key: string;
  type?: "item" | "separator" | "label";
  label?: string;
  description?: string;
  shortcut?: string;
  icon?: React.ReactNode;
  danger?: boolean;
  disabled?: boolean;
  onSelect?: () => void;
  submenu?: ContextMenuItemDef[];
}

export interface ContextMenuPosition {
  x: number;
  y: number;
}

interface PointerContextMenuProps {
  open: boolean;
  position: ContextMenuPosition | null;
  items: ContextMenuItemDef[];
  onClose: () => void;
  ariaLabel?: string;
}

const VIEWPORT_MARGIN = 8;

/**
 * 跟手指针定位的 macOS 风格上下文菜单：
 * - 真正弹出在鼠标右键位置，靠近窗口右/下边缘时自动翻转；
 * - 支持子菜单、快捷键提示、禁用原因与键盘上下/Enter/Esc 操作。
 */
export function PointerContextMenu({
  open,
  position,
  items,
  onClose,
  ariaLabel,
}: PointerContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [coords, setCoords] = useState<ContextMenuPosition | null>(position);
  const [activeIndex, setActiveIndex] = useState(-1);
  const [openSubKey, setOpenSubKey] = useState<string | null>(null);

  const visibleItems = items.filter((item, idx, arr) => {
    if (item.type !== "separator") return true;
    // 清理首尾和连续分隔线
    const prev = arr[idx - 1];
    const next = arr[idx + 1];
    return Boolean(prev && next && prev.type !== "separator");
  });

  useEffect(() => {
    if (open) {
      setCoords(position);
      setActiveIndex(-1);
      setOpenSubKey(null);
    }
  }, [open, position]);

  useLayoutEffect(() => {
    if (!open || !position || !menuRef.current) return;
    const rect = menuRef.current.getBoundingClientRect();
    const maxX = Math.max(
      VIEWPORT_MARGIN,
      window.innerWidth - rect.width - VIEWPORT_MARGIN,
    );
    const maxY = Math.max(
      VIEWPORT_MARGIN,
      window.innerHeight - rect.height - VIEWPORT_MARGIN,
    );
    setCoords({
      x: Math.min(Math.max(position.x, VIEWPORT_MARGIN), maxX),
      y: Math.min(Math.max(position.y, VIEWPORT_MARGIN), maxY),
    });
  }, [open, position, visibleItems.length]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      if (
        menuRef.current &&
        event.target instanceof Node &&
        menuRef.current.contains(event.target)
      ) {
        return;
      }
      onClose();
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      }
      const selectable = visibleItems
        .map((item, index) => ({ item, index }))
        .filter(
          ({ item }) =>
            (!item.type || item.type === "item") && !item.disabled,
        );
      if (selectable.length === 0) return;

      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const curPos = selectable.findIndex((s) => s.index === activeIndex);
        const delta = event.key === "ArrowDown" ? 1 : -1;
        const nextPos =
          curPos < 0
            ? delta > 0
              ? 0
              : selectable.length - 1
            : (curPos + delta + selectable.length) % selectable.length;
        setActiveIndex(selectable[nextPos].index);
        return;
      }
      if (event.key === "Enter" && activeIndex >= 0) {
        const active = visibleItems[activeIndex];
        if (active && !active.disabled && active.onSelect) {
          event.preventDefault();
          onClose();
          active.onSelect();
        }
      }
    };
    const handleScrollOrResize = () => onClose();

    window.addEventListener("pointerdown", handlePointerDown, true);
    window.addEventListener("keydown", handleKeyDown, true);
    window.addEventListener("resize", handleScrollOrResize);
    window.addEventListener("scroll", handleScrollOrResize, true);
    return () => {
      window.removeEventListener("pointerdown", handlePointerDown, true);
      window.removeEventListener("keydown", handleKeyDown, true);
      window.removeEventListener("resize", handleScrollOrResize);
      window.removeEventListener("scroll", handleScrollOrResize, true);
    };
  }, [open, onClose, visibleItems, activeIndex]);

  if (!open || !coords || visibleItems.length === 0) return null;

  const content = (
    <div
      ref={menuRef}
      role="menu"
      aria-label={ariaLabel}
      style={{ left: coords.x, top: coords.y }}
      onContextMenu={(event) => event.preventDefault()}
      className="macos-popover fixed z-[140] min-w-[196px] max-w-[280px] rounded-[10px] p-1 text-fg-1 animate-in fade-in-0 zoom-in-95 duration-100"
    >
      {visibleItems.map((item, index) => {
        if (item.type === "separator") {
          return (
            <div
              key={item.key}
              role="separator"
              className="-mx-1 my-1 h-px bg-border"
            />
          );
        }
        if (item.type === "label") {
          return (
            <div
              key={item.key}
              className="px-2 py-1 text-caption font-medium text-fg-3"
            >
              {item.label}
            </div>
          );
        }
        const hasSubmenu = Boolean(item.submenu && item.submenu.length > 0);
        const subOpen = hasSubmenu && openSubKey === item.key;

        return (
          <div
            key={item.key}
            className="relative"
            onMouseEnter={() => {
              setActiveIndex(index);
              setOpenSubKey(hasSubmenu && !item.disabled ? item.key : null);
            }}
          >
            <button
              type="button"
              role="menuitem"
              disabled={item.disabled}
              onClick={() => {
                if (item.disabled || hasSubmenu) return;
                onClose();
                item.onSelect?.();
              }}
              className={cn(
                "flex w-full cursor-default select-none items-center gap-2 rounded-[6px] px-2 py-1.5 text-start text-body outline-none transition-colors",
                activeIndex === index && !item.disabled && "bg-subtle",
                item.danger
                  ? "text-danger-text hover:bg-danger-soft"
                  : "text-fg-1 hover:bg-subtle",
                item.disabled && "pointer-events-none opacity-45",
              )}
            >
              {item.icon && (
                <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center text-fg-2">
                  {item.icon}
                </span>
              )}
              <span className="min-w-0 flex-1">
                <span className="block truncate">{item.label}</span>
                {item.description && (
                  <span className="block truncate text-caption text-fg-3">
                    {item.description}
                  </span>
                )}
              </span>
              {item.shortcut && !hasSubmenu && (
                <kbd className="ms-2 shrink-0 font-sans text-[11px] text-fg-3">
                  {item.shortcut}
                </kbd>
              )}
              {hasSubmenu && (
                <ChevronRight
                  aria-hidden="true"
                  className="ms-auto h-3.5 w-3.5 shrink-0 text-fg-3"
                />
              )}
            </button>

            {subOpen && item.submenu && (
              <SubmenuPanel items={item.submenu} onClose={onClose} />
            )}
          </div>
        );
      })}
    </div>
  );

  return typeof document !== "undefined"
    ? createPortal(content, document.body)
    : content;
}

function SubmenuPanel({
  items,
  onClose,
}: {
  items: ContextMenuItemDef[];
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [flipLeft, setFlipLeft] = useState(false);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.right > window.innerWidth - VIEWPORT_MARGIN) {
      setFlipLeft(true);
    }
  }, []);

  return (
    <div
      ref={ref}
      role="menu"
      className={cn(
        "macos-popover absolute top-0 z-[141] max-h-72 min-w-[200px] max-w-[280px] overflow-y-auto rounded-[10px] p-1 text-fg-1 animate-in fade-in-0 duration-75",
        flipLeft ? "end-full me-1" : "start-full ms-1",
      )}
    >
      {items.map((sub) => {
        if (sub.type === "separator") {
          return (
            <div
              key={sub.key}
              role="separator"
              className="-mx-1 my-1 h-px bg-border"
            />
          );
        }
        if (sub.type === "label") {
          return (
            <div
              key={sub.key}
              className="px-2 py-1 text-caption font-medium text-fg-3"
            >
              {sub.label}
            </div>
          );
        }
        return (
          <button
            key={sub.key}
            type="button"
            role="menuitem"
            disabled={sub.disabled}
            onClick={() => {
              if (sub.disabled) return;
              onClose();
              sub.onSelect?.();
            }}
            className={cn(
              "flex w-full cursor-default select-none items-center gap-2 rounded-[6px] px-2 py-1.5 text-start text-body outline-none transition-colors hover:bg-subtle",
              sub.danger && "text-danger-text",
              sub.disabled && "pointer-events-none opacity-45",
            )}
          >
            {sub.icon && (
              <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center text-fg-2">
                {sub.icon}
              </span>
            )}
            <span className="min-w-0 flex-1">
              <span className="block truncate">{sub.label}</span>
              {sub.description && (
                <span className="block truncate font-mono text-caption text-fg-3">
                  {sub.description}
                </span>
              )}
            </span>
          </button>
        );
      })}
    </div>
  );
}
