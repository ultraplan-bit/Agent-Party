import {
  Check,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Feather,
  Plus,
  Power,
  Search,
} from "lucide-react";
import { AppGlyph } from "@/components/shell/AppGlyph";
import { ProviderIcon } from "@/components/ProviderIcon";
import { cn } from "@/lib/utils";
import type { AppMode } from "@/types/proxy";
import type { PanelApp, PanelRow, PanelTexts, TrayPanelState } from "./api";
import { QuotaBlock } from "./QuotaBlock";

export const ROW_HOVER = "hover:bg-black/[0.06] dark:hover:bg-white/[0.08]";
export const FOCUS_RING =
  "outline-none focus-visible:ring-2 focus-visible:ring-blue-500/60";

// ─── 主面板的应用行 ───────────────────────────────────────────────────────────

// 模式名用主界面的模式色（与 ModeTabs 的 MODE_TONE.text 同一组 token），一眼分出直连 / 本地代理（含聚合状态色）。
const MODE_TEXT: Record<AppMode, string> = {
  direct: "text-direct-text",
  route: "text-route-text",
  stack: "text-stack-text",
};

export function AppRow({
  app,
  texts,
  active,
  side,
  onHover,
  onLeave,
  onOpen,
}: {
  app: PanelApp;
  texts: PanelTexts;
  active: boolean;
  side: "left" | "right";
  onHover: () => void;
  onLeave: () => void;
  onOpen: () => void;
}) {
  const Chevron = side === "left" ? ChevronLeft : ChevronRight;
  return (
    <button
      type="button"
      data-app-row={app.app}
      data-nav="app"
      onMouseEnter={onHover}
      onMouseLeave={onLeave}
      onClick={onOpen}
      className={cn(
        // 图标 | 名称 | 箭头；额度另起一行，从名称列一直铺到箭头下方，进度条才不被箭头那一列挤短
        "grid w-full grid-cols-[auto_minmax(0,1fr)_auto] items-start gap-x-3 rounded-[10px] px-2.5 py-2 text-left",
        FOCUS_RING,
        active ? "bg-blue-500/[0.16]" : ROW_HOVER,
      )}
    >
      <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-black/[0.05] dark:bg-white/[0.08]">
        <AppGlyph app={app.app} size={20} badgeClassName="bg-transparent" />
      </span>
      <span className="min-w-0">
        <span className="flex items-center gap-1.5">
          <span
            className={cn(
              "truncate text-[13.5px] font-semibold",
              active && "text-blue-500",
            )}
          >
            {app.name}
          </span>
          {app.attention && (
            <span className="shrink-0 rounded bg-amber-500/15 px-1 text-[10px] font-medium text-amber-600 dark:text-amber-400">
              {app.attention}
            </span>
          )}
        </span>
        <span className="block truncate text-xs text-muted-foreground">
          {app.addId ? (
            app.addText
          ) : (
            <>
              {app.current && `${app.current} · `}
              <span className={cn("font-medium", MODE_TEXT[app.modeKind])}>
                {app.mode}
              </span>
            </>
          )}
        </span>
      </span>
      {app.addId ? (
        <Plus className="mt-2 h-4 w-4 shrink-0 text-muted-foreground" />
      ) : (
        <Chevron className="mt-2 h-4 w-4 shrink-0 text-muted-foreground" />
      )}
      {app.quota && (
        <span className="col-span-2 col-start-2 min-w-0">
          <QuotaBlock quota={app.quota} texts={texts} />
        </span>
      )}
    </button>
  );
}

// ─── 子面板 ───────────────────────────────────────────────────────────────────

function matches(row: PanelRow, query: string) {
  const haystack = [row.text, row.provider?.name, row.provider?.hint]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  return haystack.includes(query);
}

function SubRow({
  row,
  texts,
  onAction,
}: {
  row: PanelRow;
  texts: PanelTexts;
  onAction: (id: string) => void;
}) {
  if (row.kind === "separator") {
    return (
      <div className="mx-2 my-1 h-px bg-black/[0.08] dark:bg-white/[0.08]" />
    );
  }
  if (row.kind === "label") {
    return (
      <div className="px-3 py-1 text-[11px] text-muted-foreground">
        {row.text}
      </div>
    );
  }
  const provider = row.provider;
  const hint =
    provider?.hint && !row.text.includes(provider.hint) ? provider.hint : null;
  const inUse = row.checked && provider != null;
  return (
    <button
      type="button"
      data-nav="sub"
      disabled={!row.enabled}
      onClick={() => onAction(row.id)}
      className={cn(
        // 图标 | 名称 | 使用中；额度另起一行铺到「使用中」下方，免得被那一列挤窄
        "grid w-full gap-x-2.5 rounded-lg px-2.5 py-1.5 text-left",
        inUse
          ? "grid-cols-[auto_minmax(0,1fr)_auto]"
          : "grid-cols-[auto_minmax(0,1fr)]",
        // 带额度的行高，图标和「使用中」贴着第一行
        provider?.quota ? "items-start" : "items-center",
        FOCUS_RING,
        row.enabled ? ROW_HOVER : "cursor-default opacity-55",
      )}
    >
      <span className="flex h-6 w-6 shrink-0 items-center justify-center">
        {row.checked ? (
          <Check className="h-4 w-4 text-blue-500" strokeWidth={2.5} />
        ) : provider ? (
          <ProviderIcon
            icon={provider.icon ?? undefined}
            name={provider.name}
            color={provider.iconColor ?? undefined}
            size={18}
          />
        ) : null}
      </span>
      <span className="min-w-0">
        <span className="block truncate text-[13px] font-medium">
          {row.text}
        </span>
        {hint && (
          <span className="block truncate text-[11px] text-muted-foreground">
            {hint}
          </span>
        )}
      </span>
      {inUse && (
        <span className="text-[11px] font-medium text-blue-500">
          {texts.inUse}
        </span>
      )}
      {provider?.quota && (
        <span className="min-w-0 [grid-column:2/-1]">
          <QuotaBlock quota={provider.quota} texts={texts} compact />
        </span>
      )}
    </button>
  );
}

export function SubPanel({
  app,
  texts,
  query,
  onQuery,
  onAction,
  searchRef,
}: {
  app: PanelApp;
  texts: PanelTexts;
  query: string;
  onQuery: (value: string) => void;
  onAction: (id: string) => void;
  searchRef: React.RefObject<HTMLInputElement>;
}) {
  const needle = query.trim().toLowerCase();
  // 额度说明已经写在主面板的应用行下面
  const rows = app.rows.filter((row) => !row.id.endsWith(":quota"));
  const shown = needle
    ? rows.filter((row) => row.kind === "provider" && matches(row, needle))
    : rows;
  const providerCount = rows.filter((row) => row.kind === "provider").length;

  return (
    <>
      <div className="shrink-0 px-4 pb-2 pt-3">
        <div className="truncate text-[14px] font-semibold">{app.name}</div>
        <div className="truncate text-xs text-muted-foreground">
          {app.header ?? texts.switchProvider}
        </div>
      </div>
      {providerCount > 4 && (
        <div className="shrink-0 px-3 pb-2">
          <label className="flex items-center gap-2 rounded-lg bg-black/[0.05] px-2.5 py-1.5 dark:bg-white/[0.08]">
            <Search className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
            <input
              ref={searchRef}
              value={query}
              onChange={(event) => onQuery(event.target.value)}
              placeholder={texts.searchPlaceholder}
              className="min-w-0 flex-1 bg-transparent text-[13px] outline-none placeholder:text-muted-foreground"
              autoCorrect="off"
              autoCapitalize="off"
            />
          </label>
        </div>
      )}
      <div className="tp-scroll min-h-0 flex-1 px-1.5 pb-1.5">
        {shown.length === 0 ? (
          <div className="px-3 py-4 text-center text-xs text-muted-foreground">
            {texts.noMatch}
          </div>
        ) : (
          shown.map((row, index) => (
            <SubRow
              key={`${row.id}-${index}`}
              row={row}
              texts={texts}
              onAction={onAction}
            />
          ))
        )}
      </div>
    </>
  );
}

function FooterButton({
  icon,
  text,
  title,
  onClick,
  className,
}: {
  icon: React.ReactNode;
  text: string;
  title?: string;
  onClick: () => void;
  className?: string;
}) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className={cn(
        "flex min-w-0 items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px]",
        FOCUS_RING,
        ROW_HOVER,
        className,
      )}
    >
      <span className="flex h-5 w-5 shrink-0 items-center justify-center text-muted-foreground">
        {icon}
      </span>
      <span className="truncate">{text}</span>
    </button>
  );
}

export function PanelFooter({
  state,
  texts,
  onAction,
}: {
  state: TrayPanelState | null;
  texts: PanelTexts;
  onAction: (id: string) => void;
}) {
  return (
    <div
      data-other-item
      className="shrink-0 border-t border-black/[0.08] px-1.5 py-1.5 dark:border-white/[0.08]"
    >
      {/* 开关要显示当前是否开着，数据到了再出 */}
      {state && (
        <button
          type="button"
          role="switch"
          aria-checked={state.lightweight}
          onClick={() => onAction("lightweight_mode")}
          className={cn(
            "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px]",
            FOCUS_RING,
            ROW_HOVER,
          )}
        >
          <span className="flex h-5 w-5 shrink-0 items-center justify-center text-muted-foreground">
            <Feather className="h-4 w-4" />
          </span>
          <span className="flex-1">{texts.lightweightMode}</span>
          <span
            className={cn(
              "relative h-[18px] w-8 shrink-0 rounded-full transition-colors",
              state.lightweight
                ? "bg-blue-500"
                : "bg-black/15 dark:bg-white/20",
            )}
          >
            <span
              className={cn(
                "absolute top-[2px] h-[14px] w-[14px] rounded-full bg-white shadow transition-[left]",
                state.lightweight ? "left-[16px]" : "left-[2px]",
              )}
            />
          </span>
        </button>
      )}
      <div className="flex">
        <FooterButton
          className="flex-1"
          icon={<ExternalLink className="h-4 w-4" />}
          text={texts.openMain}
          onClick={() => onAction("show_main")}
        />
        <FooterButton
          icon={<Power className="h-4 w-4" />}
          text={texts.quit}
          title={state?.quitHint ?? undefined}
          onClick={() => onAction("quit")}
        />
      </div>
    </div>
  );
}
