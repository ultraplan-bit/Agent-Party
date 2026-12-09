import * as React from "react";
import { cn } from "@/lib/utils";
import { TabUnderline, useSlidingIndicator } from "./sliding-indicator";

/**
 * 下划线页签：页面级导航（换的是整块内容，例如用量页的「请求日志 / 供应商 / …」、
 * OpenClaw 的「供应商 / 工作区 / 配置」）。
 * 分段控件只留给模式和页内筛选，两者别混用。
 */
export interface PageTabItem<T extends string> {
  value: T;
  label: React.ReactNode;
  disabled?: boolean;
  /** 在此页签前绘制视觉分隔线（不计入页签按钮宽度与下划线范围） */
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
   * default：一级页签（36 高、13px）；sm：一级页签下面的二级页签（32 高、12px、
   * 不画整行底线，只在选中项下面画线），两层叠在一起时层级才分得清。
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
    if (event.key === (vertical ? "ArrowDown" : "ArrowRight")) next = (index + 1) % enabled.length;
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
        vertical
          ? "flex flex-col gap-1"
          : small
            ? "flex h-8 items-end gap-3"
            : "flex h-9 items-end gap-4 border-b border-border",
        className,
      )}
    >
      <div
        ref={indicator.ref}
        role="tablist"
        aria-label={rest["aria-label"]}
        aria-orientation={orientation}
        className={cn(
          vertical ? "flex w-full flex-col gap-1" : "relative flex h-full items-end",
          !vertical && (small ? "gap-3" : "gap-4"),
        )}
      >
        {/* 下划线单独一条，切换时滑过去；一级页签压住整行底线 */}
        {!vertical && (
          <TabUnderline
            rect={indicator.rect}
            animate={indicator.animate}
            className={small ? undefined : "-bottom-px"}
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
                    "w-px shrink-0 bg-border",
                    small ? "mb-2 h-3" : "mb-2.5 h-3.5",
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
                  "whitespace-nowrap transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:text-fg-3",
                  vertical
                    ? "min-h-10 rounded-control px-3 py-2 text-start text-body"
                    : "h-full border-b-2 px-0.5",
                  vertical && selected && "bg-primary/10 text-primary",
                  !vertical && (small
                    ? "inline-flex items-center gap-1.5 text-caption"
                    : "-mb-px text-body"),
                  "border-transparent",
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
          <div className="flex h-full items-center">{trailing}</div>
        </>
      )}
    </div>
  );
}
