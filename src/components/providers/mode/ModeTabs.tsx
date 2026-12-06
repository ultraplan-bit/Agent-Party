import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";
import { Plug, Route } from "lucide-react";
import type { AppMode } from "@/types/proxy";
import { HelpTip } from "@/components/ui/help-tip";
import {
  SegmentThumb,
  useSlidingIndicator,
} from "@/components/ui/sliding-indicator";
import { cn } from "@/lib/utils";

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
  supportsStack?: boolean;
  pending?: boolean;
  onSelect: (mode: ConnectionMode) => void;
  /** 供应商搜索框挂在状态行右侧（由列表通过 portal 渲染进来） */
  searchSlotRef?: (node: HTMLDivElement | null) => void;
  actions?: ReactNode;
}

/**
 * 二态连接模式切换条（直连 / 本地代理）：点未激活的一侧直接触发切换确认，
 * 不再有「点标签预览 → 点横幅 → 弹窗确认」三段跳。
 */
export function ModeTabs({
  active,
  supportsStack = false,
  pending = false,
  onSelect,
  searchSlotRef,
  actions,
}: ModeTabsProps) {
  const { t } = useTranslation();
  const indicator = useSlidingIndicator<HTMLDivElement>(
    '[aria-pressed="true"]',
    active,
  );

  return (
    <div className="flex min-h-12 shrink-0 flex-wrap items-center gap-3 px-6 pt-3">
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
              {t(`mode.names.${mode}`)}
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
      <HelpTip title={t("mode.help.title")} className="-ms-2">
        <span className="block">{t("mode.help.direct")}</span>
        <span className="block">
          {t(supportsStack ? "mode.help.proxyWithStack" : "mode.help.proxy")}
        </span>
      </HelpTip>

      <div className="flex-1" />
      {searchSlotRef && (
        <div
          ref={searchSlotRef}
          className="flex min-w-0 shrink items-center empty:hidden"
        />
      )}
      <div className="flex shrink-0 items-center gap-2">{actions}</div>
    </div>
  );
}
