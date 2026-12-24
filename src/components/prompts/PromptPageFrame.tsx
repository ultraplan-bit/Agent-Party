import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  BookOpen,
  Check,
  ChevronDown,
  MoreHorizontal,
  Plus,
} from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { HoverTip } from "@/components/ui/hover-tip";
import type { AppId } from "@/lib/api";
import { SearchField } from "@/components/ui/search-field";
import { cn } from "@/lib/utils";
import { WORKSPACE_FRAME_CLASS } from "@/lib/layout";
import { renderSegs } from "./promptUtils";

export const promptMenuContentClass =
  "min-w-[200px] rounded-panel border border-border bg-surface p-1 text-fg-1 shadow-v7-md";
export const promptMenuItemClass =
  "min-h-8 rounded-control px-2.5 py-1.5 text-body text-fg-1 focus:bg-subtle focus:text-fg-1 data-[disabled]:opacity-100";

export interface PromptMoreItem {
  key: string;
  label: ReactNode;
  onSelect: () => void;
  /** 不能点时写原因（菜单里的原因写成看得见的第二行） */
  reason?: string;
}

interface PromptPageFrameProps {
  app: AppId;
  apps: AppId[];
  onAppChange: (app: AppId) => void;
  /** Embedded inside AgentPage's Prompts tab: omit duplicate AppPageHeader. */
  embedded?: boolean;
  /** Pure shared library mode: hide Agent picker and target file line. */
  libraryOnly?: boolean;
  /** Optional custom header title (defaults to nav.prompts). */
  headerTitle?: string;
  /** 有未保存的抽屉 / 正在写入时不能换应用 */
  appSwitchDisabled?: boolean;
  /** 当前应用的条数（列表里现成的，不另外查） */
  count: number;
  help: { title: string; text: string };
  primary?: { label: string; onClick: () => void; disabled?: boolean } | null;
  moreItems: PromptMoreItem[];
  /** 应用下拉右边的附加控件（Pi 的三段分段） */
  segments?: ReactNode;
  /** 页面顶部导航页签（如 提示词库 / 发现与导入） */
  topTabs?: ReactNode;
  /** 工具栏中搜索框旁的附加按钮（如 批量） */
  toolbarExtra?: ReactNode;
  /** 隐藏工具栏行（如切换到「发现与导入」视图时） */
  hideToolbar?: boolean;
  target?: { label: string; path: string; meta?: string } | null;
  search?: {
    value: string;
    onChange: (value: string) => void;
    placeholder: string;
    ariaLabel: string;
    /** 搜索时读给屏幕阅读器的结果数 */
    resultCount?: number;
    width?: number;
  } | null;
  notices?: ReactNode;
  children: ReactNode;
}

/** 提示词全局页 / Agent 提示词页签的页头 + 工具行。 */
export function PromptPageFrame({
  app,
  apps,
  onAppChange,
  embedded = false,
  libraryOnly = false,
  headerTitle,
  appSwitchDisabled = false,
  count,
  help,
  primary,
  moreItems,
  segments,
  topTabs,
  toolbarExtra,
  hideToolbar = false,
  target,
  search,
  notices,
  children,
}: PromptPageFrameProps) {
  const { t } = useTranslation();

  const actionsBlock = (
    <>
      {primary ? (
        <Button
          variant="solid"
          size={embedded ? "compact" : "regular"}
          disabled={primary.disabled}
          onClick={primary.onClick}
        >
          <Plus className={embedded ? "h-3.5 w-3.5" : "h-4 w-4"} />
          {primary.label}
        </Button>
      ) : null}
      <DropdownMenu>
        <HoverTip content={t("common.more")}>
          <DropdownMenuTrigger asChild>
            <Button
              variant="quiet"
              size="icon-compact"
              className="h-8 w-8"
              aria-label={t("prompts.moreActions")}
            >
              <MoreHorizontal className="h-4 w-4" />
            </Button>
          </DropdownMenuTrigger>
        </HoverTip>
        <DropdownMenuContent
          align="end"
          className={cn(promptMenuContentClass, "w-[300px]")}
        >
          {moreItems.map((item) => (
            <DropdownMenuItem
              key={item.key}
              disabled={Boolean(item.reason)}
              onSelect={item.onSelect}
              className={cn(
                promptMenuItemClass,
                "flex-col items-start gap-0",
                item.reason && "text-fg-3",
              )}
            >
              <span>{item.label}</span>
              {item.reason ? (
                <span className="text-caption text-fg-2">
                  {renderSegs(item.reason)}
                </span>
              ) : null}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  );

  return (
    <>
      {!embedded && (
        <AppPageHeader
          icon={<BookOpen className="h-[18px] w-[18px]" strokeWidth={1.75} />}
          title={headerTitle ?? t("nav.prompts")}
          titleExtra={
            <HelpTip title={help.title}>{renderSegs(help.text)}</HelpTip>
          }
          actions={actionsBlock}
        />
      )}

      <div
        className={cn(WORKSPACE_FRAME_CLASS, "flex min-h-0 flex-1 flex-col")}
      >
        {!embedded && (
          <div className="px-6 pt-2 text-caption text-fg-2">
            {t("prompts.library.title")} · {count}
          </div>
        )}
        {topTabs ? <div className="shrink-0 px-6 py-1.5">{topTabs}</div> : null}
        {!hideToolbar && (
          <div
            className={cn(
              "flex min-h-14 shrink-0 flex-wrap items-center gap-3 px-6 py-2",
              embedded ? "pt-3" : "mt-0.5",
            )}
          >
            {!embedded &&
              !libraryOnly &&
              (apps.includes(app) ? (
                <PromptAppPicker
                  app={app}
                  apps={apps}
                  disabled={appSwitchDisabled}
                  onAppChange={onAppChange}
                />
              ) : (
                <span className="text-body text-fg-2">
                  {t("common.noAvailableAgents")}
                </span>
              ))}
            {segments}
            {target ? (
              <span
                title={`${target.label} ${target.path}${target.meta ?? ""}`}
                className="min-w-0 shrink truncate text-caption text-fg-2"
              >
                {target.label}{" "}
                <code className="font-mono text-caption text-fg-1">
                  {target.path}
                </code>
                {target.meta}
              </span>
            ) : null}
            <div className="flex-1" />
            {search ? <PromptSearch {...search} /> : null}
            {toolbarExtra}
            {embedded ? actionsBlock : null}
          </div>
        )}

        {notices ? (
          <div role="status" className="flex shrink-0 flex-col gap-2 px-6 pb-3">
            {notices}
          </div>
        ) : (
          <div role="status" className="sr-only" />
        )}

        <div className="flex min-h-0 flex-1 flex-col px-6 pb-5">{children}</div>
      </div>
    </>
  );
}

function PromptSearch({
  value,
  onChange,
  placeholder,
  ariaLabel,
  resultCount,
  width = 220,
}: NonNullable<PromptPageFrameProps["search"]>) {
  const { t } = useTranslation();
  const hasQuery = value.trim().length > 0;
  return (
    <div className="relative shrink-0" style={{ width }}>
      <SearchField
        value={value}
        onValueChange={onChange}
        clearLabel={t("prompts.clearSearch")}
        aria-label={ariaLabel}
        placeholder={placeholder}
        autoComplete="off"
      />
      <span role="status" className="sr-only">
        {hasQuery && resultCount !== undefined
          ? t("prompts.searchFound", { count: resultCount })
          : ""}
      </span>
    </div>
  );
}

function PromptAppPicker({
  app,
  apps,
  disabled,
  onAppChange,
}: {
  app: AppId;
  apps: AppId[];
  disabled: boolean;
  onAppChange: (app: AppId) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          variant="neutral"
          size="regular"
          disabled={disabled}
          className="shrink-0 gap-2 pe-2 ps-2.5"
        >
          <span className="sr-only">{t("prompts.library.targetAgent")}</span>
          <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
          <span>{APP_DISPLAY_NAME[app]}</span>

          <ChevronDown
            aria-hidden="true"
            className="h-3.5 w-3.5 shrink-0 text-fg-2"
          />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        aria-label={t("prompts.library.targetAgent")}
        className="flex w-[300px] flex-col rounded-panel border-border bg-surface p-1 shadow-v7-md"
      >
        {apps.map((id) => {
          const selected = id === app;
          return (
            <button
              key={id}
              type="button"
              aria-pressed={selected}
              onClick={() => {
                setOpen(false);
                if (!selected) onAppChange(id);
              }}
              className={cn(
                "flex min-h-8 w-full items-center gap-2 rounded-control pe-2 ps-2.5 text-left text-body text-fg-1 transition-colors hover:bg-subtle",
                selected ? "font-medium" : "font-normal",
              )}
            >
              <AppGlyph app={id} size={16} badgeClassName="bg-surface" />
              <span className="min-w-0 flex-1 truncate">
                {APP_DISPLAY_NAME[id]}
              </span>
              <Check
                aria-hidden="true"
                strokeWidth={1.5}
                className={cn(
                  "h-3.5 w-3.5 shrink-0",
                  selected ? "visible" : "invisible",
                )}
              />
            </button>
          );
        })}
        <div aria-hidden="true" className="mx-1.5 my-1 h-px bg-border" />
        <p className="m-0 px-2.5 pb-1.5 pt-1 text-caption text-fg-2">
          {t("prompts.library.targetHint")}
        </p>
      </PopoverContent>
    </Popover>
  );
}
