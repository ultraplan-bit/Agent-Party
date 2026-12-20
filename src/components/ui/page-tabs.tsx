import * as React from "react";
import { cn } from "@/lib/utils";
import { SegmentThumb, useSlidingIndicator } from "./sliding-indicator";

/**
 * 页面级导航页签（macOS 风格滑动胶囊分段栏）：
 * 取代传统的 Web 底边下划线，减少顶部横向线条堆叠，同时保留完整 tablist / 键盘方向键语义。
 */
export interface PageTabItem<T extends string> {
  value: T;
  label: React.ReactNode;
  disabled?: boolean;
  /** 在此页签前绘制视觉分隔线（不计入页签按钮宽度与滑块范围） */
  dividerBefore?: boolean;
}

export interface PageTabsProps<T extends string> {
  items: PageTabItem<T>[];
  value: T;
  onValueChange: (value: T) => void;
  "aria-label": string;
  /** 页签行右侧的附加内容（筛选、操作按钮） */
  trailing?: React.ReactNode;
  /** 给 tab 按钮生成 id，方便 tabpanel 用 aria-labelledby 指回来 */
  idPrefix?: string;
  /** 与 tabpanel 关联时传入 */
  controls?: string;
  /**
   * default：一级页签（macOS 浅灰轨道 + 浮起白底滑块）；
   * sm：二级页签（更轻量的紧凑胶囊，无外轨背景）。
   */
  size?: "default" | "sm";
  orientation?: "horizontal" | "vertical";
  className?: string;
}

export function PageTabs<T extends string>({
  items,
  value,
  onValueChange,
  trailing,
  idPrefix,
  controls,
  size = "default",
  orientation = "horizontal",
  className,
  ...rest
}: PageTabsProps<T>) {
  const small = size === "sm";
  const vertical = orientation === "vertical";
  const refs = React.useRef<Partial<Record<T, HTMLButtonElement | null>>>({});
  const enabled = items.filter((item) => !item.disabled);
  const indicator = useSlidingIndicator<HTMLDivElement>(
    '[aria-selected="true"]',
    value,
  );

  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    const index = enabled.findIndex((item) => item.value === value);
    let next = -1;
    if (event.key === (vertical ? "ArrowDown" : "ArrowRight"))
      next = (index + 1) % enabled.length;
    else if (event.key === (vertical ? "ArrowUp" : "ArrowLeft"))
      next = (index - 1 + enabled.length) % enabled.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = enabled.length - 1;
    if (next < 0) return;
    event.preventDefault();
    const target = enabled[next].value;
    onValueChange(target);
    refs.current[target]?.focus();
  };

  return (
    <div
      className={cn(
        vertical ? "flex flex-col gap-1" : "flex flex-wrap items-center gap-3",
        className,
      )}
    >
      <div
        ref={indicator.ref}
        role="tablist"
        aria-label={rest["aria-label"]}
        aria-orientation={orientation}
        className={cn(
          vertical
            ? "flex w-full flex-col gap-1"
            : small
              ? "relative inline-flex items-center gap-1"
              : "relative inline-flex max-w-full items-center gap-0.5 overflow-x-auto rounded-[9px] bg-subtle p-[3px] no-scrollbar",
        )}
      >
        {!vertical && (
          <SegmentThumb
            rect={indicator.rect}
            animate={indicator.animate}
            className={small ? "rounded-[6px]" : "rounded-[6.5px]"}
          />
        )}
        {items.map((item) => {
          const selected = item.value === value;
          return (
            <React.Fragment key={item.value}>
              {item.dividerBefore && (
                <span
                  aria-hidden="true"
                  className={cn(
                    "mx-1 w-px shrink-0 bg-border-strong/60",
                    small ? "h-3" : "h-3.5",
                  )}
                />
              )}
              <button
                ref={(element) => {
                  refs.current[item.value] = element;
                }}
                type="button"
                role="tab"
                id={idPrefix ? `${idPrefix}-${item.value}` : undefined}
                aria-selected={selected}
                aria-controls={controls}
                tabIndex={selected ? 0 : -1}
                disabled={item.disabled}
                onClick={() => onValueChange(item.value)}
                onKeyDown={onKeyDown}
                className={cn(
                  "relative whitespace-nowrap transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:text-fg-3",
                  vertical
                    ? "min-h-10 rounded-control px-3 py-2 text-start text-body"
                    : small
                      ? "inline-flex h-7 items-center gap-1.5 rounded-[6px] px-2.5 text-caption"
                      : "inline-flex h-7 items-center gap-1.5 rounded-[6.5px] px-3 text-body",
                  vertical && selected && "bg-selected font-medium text-fg-1",
                  selected
                    ? "font-semibold text-fg-1"
                    : "font-medium text-fg-2 hover:text-fg-1",
                )}
              >
                {item.label}
              </button>
            </React.Fragment>
          );
        })}
      </div>
      {trailing && (
        <>
          <div className="flex-1" />
          <div className="flex items-center">{trailing}</div>
        </>
      )}
    </div>
  );
}
