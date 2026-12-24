import { useTranslation } from "react-i18next";
import { useState, type ReactNode } from "react";
import { ChevronRight, CircleHelp, Plug, Route } from "lucide-react";
import type { AppMode } from "@/types/proxy";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  SegmentThumb,
  useSlidingIndicator,
} from "@/components/ui/sliding-indicator";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";

export type ConnectionMode = "direct" | "proxy";

const CONNECTION_ICON = { direct: Plug, proxy: Route } as const;
const CONNECTION_MODES: ConnectionMode[] = ["direct", "proxy"];

/** 模式色用于页头状态、tab、侧栏标签、当前卡片和确认按钮。 */
export const MODE_TONE: Record<
  AppMode,
  { soft: string; text: string; dot: string; border: string }
> = {
  direct: {
    soft: "bg-direct-soft",
    text: "text-direct-text",
    dot: "bg-direct",
    border: "border-direct",
  },
  route: {
    soft: "bg-route-soft",
    text: "text-route-text",
    dot: "bg-route",
    border: "border-route",
  },
  stack: {
    soft: "bg-stack-soft",
    text: "text-stack-text",
    dot: "bg-stack",
    border: "border-stack",
  },
};

const CONNECTION_TONE: Record<ConnectionMode, { text: string; dot: string }> = {
  direct: { text: MODE_TONE.direct.text, dot: MODE_TONE.direct.dot },
  proxy: { text: MODE_TONE.route.text, dot: MODE_TONE.route.dot },
};

interface ModeTabsProps {
  active: ConnectionMode;
  proxyLabel?: string;
  supportsStack?: boolean;
  supportsFailover?: boolean;
  pending?: boolean;
  onSelect: (mode: ConnectionMode) => void;
  /** 供应商搜索框挂在状态行右侧（由列表通过 portal 渲染进来） */
  searchSlotRef?: (node: HTMLDivElement | null) => void;
  actions?: ReactNode;
}

/**
 * 二态连接模式切换条（直连 / CPA 网关）：点未激活的一侧直接触发切换确认，
 * 不再有「点标签预览 → 点横幅 → 弹窗确认」三段跳。
 */
export function ModeTabs({
  active,
  proxyLabel,
  supportsStack = false,
  supportsFailover = false,
  pending = false,
  onSelect,
  searchSlotRef,
  actions,
}: ModeTabsProps) {
  const { t } = useTranslation();
  const [choosing, setChoosing] = useState(false);
  const indicator = useSlidingIndicator<HTMLDivElement>(
    '[aria-pressed="true"]',
    active,
  );
  const labelFor = (mode: ConnectionMode) =>
    mode === "proxy" && proxyLabel ? proxyLabel : t(`mode.names.${mode}`);

  return (
    <div
      className={cn(
        WORKSPACE_CONTAINER_CLASS,
        "flex min-h-12 shrink-0 flex-wrap items-center gap-3 pt-3",
      )}
    >
      <div
        ref={indicator.ref}
        role="group"
        aria-label={t("mode.tabsLabel")}
        className="relative inline-flex h-9 shrink-0 items-center gap-0.5 rounded-[10px] bg-subtle p-[3px]"
      >
        <SegmentThumb
          rect={indicator.rect}
          animate={indicator.animate}
          className="rounded-[7px]"
        />
        {CONNECTION_MODES.map((mode) => {
          const Icon = CONNECTION_ICON[mode];
          const isActive = mode === active;
          return (
            <button
              key={mode}
              type="button"
              aria-pressed={isActive}
              disabled={pending}
              onClick={() => {
                if (!isActive) onSelect(mode);
              }}
              className={cn(
                "relative inline-flex h-[30px] min-w-[104px] items-center justify-center gap-1.5 rounded-[7px] px-4 text-body transition-colors duration-150 disabled:opacity-60",
                isActive
                  ? cn(CONNECTION_TONE[mode].text, "font-semibold")
                  : "font-medium text-fg-2 hover:text-fg-1",
              )}
            >
              <Icon
                className="h-3.5 w-3.5"
                strokeWidth={2}
                aria-hidden="true"
              />
              {labelFor(mode)}
              {isActive && (
                <span
                  aria-label={t("mode.active")}
                  role="img"
                  className={cn(
                    "h-1.5 w-1.5 rounded-full",
                    CONNECTION_TONE[mode].dot,
                  )}
                />
              )}
            </button>
          );
        })}
      </div>
      <Popover open={choosing} onOpenChange={setChoosing}>
        <PopoverTrigger className="-ms-1 inline-flex h-8 items-center gap-1 whitespace-nowrap rounded-control px-1 text-caption text-fg-2 hover:bg-subtle hover:text-fg-1">
          <CircleHelp className="size-3.5" aria-hidden />
          {t("mode.help.choose")}
        </PopoverTrigger>
        <PopoverContent
          align="center"
          sideOffset={8}
          aria-label={t("mode.help.title")}
          className="w-[min(380px,calc(100vw-24px))] space-y-1 rounded-panel p-2"
        >
          <h3 className="px-3 py-2 text-sm font-semibold">
            {t("mode.help.title")}
          </h3>
          {CONNECTION_MODES.map((mode) => {
            const Icon = CONNECTION_ICON[mode];
            const current = active === mode;
            return (
              <button
                type="button"
                key={mode}
                disabled={pending || current}
                onClick={() => {
                  setChoosing(false);
                  onSelect(mode);
                }}
                className="flex w-full items-start gap-3 rounded-control p-3 text-start enabled:hover:bg-subtle disabled:bg-subtle"
              >
                <Icon
                  className={cn(
                    "mt-0.5 size-4 shrink-0",
                    CONNECTION_TONE[mode].text,
                  )}
                  aria-hidden
                />
                <span className="min-w-0 flex-1 space-y-1.5">
                  <span className="flex items-center justify-between gap-2 text-sm font-semibold">
                    {labelFor(mode)}
                    {current ? (
                      <span
                        className={cn(
                          "text-xs font-medium",
                          CONNECTION_TONE[mode].text,
                        )}
                      >
                        {t("mode.active")}
                      </span>
                    ) : (
                      <ChevronRight className="size-4 text-fg-2" aria-hidden />
                    )}
                  </span>
                  <span className="block text-xs leading-relaxed text-fg-2">
                    {t(
                      mode === "direct"
                        ? "mode.help.single"
                        : "mode.help.switching",
                    )}
                  </span>
                  {mode === "proxy" && supportsFailover && (
                    <span className="block text-xs leading-relaxed text-fg-2">
                      {t("mode.help.backup")}
                    </span>
                  )}
                  {mode === "proxy" && supportsStack && (
                    <span className="block text-xs leading-relaxed text-fg-2">
                      {t("mode.help.combine")}
                    </span>
                  )}
                </span>
              </button>
            );
          })}
          {supportsFailover && supportsStack && (
            <p className="border-t border-border px-3 py-2 text-xs leading-relaxed text-fg-2">
              {t("mode.localProxy.stackPausesFailover")}
            </p>
          )}
        </PopoverContent>
      </Popover>

      <div className="flex-1" />
      {searchSlotRef && (
        <div
          ref={searchSlotRef}
          className="flex min-w-0 shrink items-center empty:hidden"
        />
      )}
      <div className="flex shrink-0 items-center gap-2 empty:hidden">
        {actions}
      </div>
    </div>
  );
}
