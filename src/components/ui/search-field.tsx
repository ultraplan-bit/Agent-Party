import * as React from "react";
import { Loader2, Search, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import { HoverTip } from "@/components/ui/hover-tip";
import { isPrimaryMod } from "@/lib/platform";
import { cn } from "@/lib/utils";

export interface SearchFieldProps
  extends Omit<
    React.InputHTMLAttributes<HTMLInputElement>,
    "value" | "onChange" | "type"
  > {
  value: string;
  onValueChange: (value: string) => void;
  /** 清除按钮的名字（悬停提示 + aria-label） */
  clearLabel: string;
  /** 外层容器（定宽、外边距）；输入框本身的样式跟 Input 走 */
  containerClassName?: string;
  /** 正在查询：放大镜换成转圈 */
  busy?: boolean;
  /** 注册 ⌘F / Ctrl+F 聚焦此搜索框（页内主搜索用，避免与弹窗/阅读页冲突） */
  pageShortcut?: boolean;
}

/**
 * 搜索框（docs/design/design-system.html「输入」）：高 32、圆角 6、左侧 14px 放大镜，
 * 有字时右侧出现清除按钮；Esc 先清空，空了才交给外层（关抽屉 / 对话框）。
 */
export const SearchField = React.forwardRef<HTMLInputElement, SearchFieldProps>(
  (
    {
      value,
      onValueChange,
      clearLabel,
      containerClassName,
      busy = false,
      pageShortcut = false,
      className,
      onKeyDown,
      ...props
    },
    ref,
  ) => {
    const inputRef = React.useRef<HTMLInputElement>(null);
    React.useImperativeHandle(ref, () => inputRef.current as HTMLInputElement);

    React.useEffect(() => {
      if (!pageShortcut) return;
      const onGlobalKeyDown = (event: KeyboardEvent) => {
        if (event.defaultPrevented) return;
        if (
          !isPrimaryMod(event) ||
          event.altKey ||
          event.shiftKey ||
          event.key.toLowerCase() !== "f"
        ) {
          return;
        }
        const input = inputRef.current;
        if (!input || input.disabled) return;
        // Skip if hidden (e.g. inactive tab kept mounted with display:none)
        if (input.offsetParent === null) return;
        // Skip if a modal dialog is currently open outside this input
        const openModal = document.querySelector(
          '[role="dialog"][aria-modal="true"]',
        );
        if (openModal && !openModal.contains(input)) return;
        event.preventDefault();
        input.focus();
        input.select();
      };
      window.addEventListener("keydown", onGlobalKeyDown);
      return () => window.removeEventListener("keydown", onGlobalKeyDown);
    }, [pageShortcut]);
    return (
      <div
        role="search"
        data-search-input
        className={cn("relative min-w-0", containerClassName)}
      >
        {busy ? (
          <Loader2
            aria-hidden="true"
            strokeWidth={1.5}
            className="pointer-events-none absolute start-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 animate-spin text-fg-3 motion-reduce:animate-none"
          />
        ) : (
          <Search
            aria-hidden="true"
            strokeWidth={1.5}
            className="pointer-events-none absolute start-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-3"
          />
        )}
        <Input
          ref={inputRef}
          type="text"
          value={value}
          onChange={(event) => onValueChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape" && value) {
              event.stopPropagation();
              event.preventDefault();
              onValueChange("");
              return;
            }
            onKeyDown?.(event);
          }}
          spellCheck={false}
          aria-busy={busy || undefined}
          className={cn("pe-8 ps-8", className)}
          {...props}
        />
        {value && (
          <HoverTip content={clearLabel}>
            <button
              type="button"
              onClick={() => {
                onValueChange("");
                inputRef.current?.focus();
              }}
              aria-label={clearLabel}
              className="absolute end-1 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-control text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1"
            >
              <X aria-hidden="true" className="h-3.5 w-3.5" strokeWidth={1.5} />
            </button>
          </HoverTip>
        )}
      </div>
    );
  },
);
SearchField.displayName = "SearchField";
