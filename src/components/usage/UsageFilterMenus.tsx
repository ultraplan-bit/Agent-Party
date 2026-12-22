import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Check,
  ChevronDown,
  ChevronRight,
  ListFilter,
  ListTree,
  Search,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useUsageModelOptions } from "@/lib/query/usage";
import { cn } from "@/lib/utils";
import type { UsageDisplaySettings } from "@/types";
import type {
  AppTypeFilter,
  LogStatusFilter,
  UsageRangeSelection,
} from "@/types/usage";
import { fmtInt } from "./format";
import { getUsageProviderLabel, usageProviderTitle } from "./providerLabel";
import { RequestLogColumnsMenu } from "./RequestLogColumnsMenu";

// 常见的网关 / 上游错误码也列上（520/529 是 Cloudflare、Anthropic 自己返回的）
const STATUS_CODE_OPTIONS = [
  200, 400, 401, 403, 404, 429, 500, 502, 503, 504, 520, 529,
] as const;

const menuContentClass =
  "min-w-[200px] max-w-[320px] rounded-panel border-border bg-surface p-1 shadow-v7-md";
const menuItemClass = "h-[30px] gap-2 rounded-control px-2 text-body";

function MenuCheck({ checked }: { checked: boolean }) {
  return (
    <Check
      aria-hidden="true"
      strokeWidth={1.75}
      className={cn("h-3.5 w-3.5 shrink-0", !checked && "invisible")}
    />
  );
}

function MenuMeta({ children }: { children: React.ReactNode }) {
  return (
    <span className="ms-auto ps-3 text-caption tabular-nums text-fg-3">
      {children}
    </span>
  );
}

/** 级联菜单第二级：某个供应商（或全部供应商）名下的模型，展开时才查（走轻量 options 查询） */
function ScopeModelItems({
  range,
  appType,
  providerName,
  providerCount,
  active,
  selectedModel,
  locale,
  onPick,
}: {
  range: UsageRangeSelection;
  appType: AppTypeFilter;
  providerName: string | undefined;
  providerCount: number;
  /** 这一级就是当前选中的供应商（勾才画在它的模型上） */
  active: boolean;
  selectedModel: string | undefined;
  locale: string;
  onPick: (model: string | undefined) => void;
}) {
  const { t } = useTranslation();
  const { data } = useUsageModelOptions(
    range,
    { appType, providerName },
    { refetchInterval: false },
  );
  const options = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of data ?? []) {
      counts.set(item.name, (counts.get(item.name) ?? 0) + item.count);
    }
    // 数据刷新后选中项可能掉出列表（如改了时间范围）；补回去保证看得见、能清除
    if (selectedModel && !counts.has(selectedModel)) {
      counts.set(selectedModel, 0);
    }
    return Array.from(counts, ([name, count]) => ({ name, count })).sort(
      (a, b) => b.count - a.count,
    );
  }, [data, selectedModel]);

  return (
    <>
      <DropdownMenuItem
        className={menuItemClass}
        onSelect={() => onPick(undefined)}
      >
        <MenuCheck checked={active && selectedModel == null} />
        {t("usage.allModels")}
        <MenuMeta>{fmtInt(providerCount, locale)}</MenuMeta>
      </DropdownMenuItem>
      {options.map((option) => (
        <DropdownMenuItem
          key={option.name}
          className={menuItemClass}
          title={option.name}
          onSelect={() => onPick(option.name)}
        >
          <MenuCheck checked={active && selectedModel === option.name} />
          <span className="min-w-0 truncate font-mono text-caption">
            {option.name}
          </span>
          <MenuMeta>{fmtInt(option.count, locale)}</MenuMeta>
        </DropdownMenuItem>
      ))}
    </>
  );
}

/** 供应商与模型级联筛选；查询选项和选中状态由仪表盘提供。 */
export function UsageScopeMenu({
  range,
  appType,
  providerName,
  model,
  providerOptions,
  locale,
  open: scopeMenuOpen,
  onOpenChange: setScopeMenuOpen,
  onPick: pickScope,
}: {
  range: UsageRangeSelection;
  appType: AppTypeFilter;
  providerName: string | undefined;
  model: string | undefined;
  providerOptions: Array<{ name: string; count: number }>;
  locale: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (provider: string | undefined, model: string | undefined) => void;
}) {
  const { t } = useTranslation();

  const providerTotal = providerOptions.reduce((sum, p) => sum + p.count, 0);
  // 触发器：「供应商 / 模型」，哪一级选了就换成选中的名字
  const providerText = providerName
    ? getUsageProviderLabel(providerName, t).label
    : t("usage.providerFilter.label");
  const scopeLabel = `${providerText} / ${model ?? t("usage.modelFilter.label")}`;
  const scopeTitle = `${
    providerName
      ? usageProviderTitle(getUsageProviderLabel(providerName, t))
      : t("usage.providerFilter.all")
  } / ${model ?? t("usage.allModels")}`;
  const isFiltered = providerName != null || model != null;

  return (
    <DropdownMenu open={scopeMenuOpen} onOpenChange={setScopeMenuOpen}>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="neutral"
          size="regular"
          className={cn(
            "min-w-0 max-w-[260px] shrink gap-1.5 pe-2 ps-2.5",
            isFiltered && "border-action-border bg-action-soft/45",
          )}
          title={scopeTitle}
        >
          <ListTree
            aria-hidden="true"
            className={cn(
              "h-4 w-4 shrink-0",
              isFiltered ? "text-action-text" : "text-fg-3",
            )}
          />
          <span className="min-w-0 truncate">{scopeLabel}</span>
          <ChevronDown className="h-3.5 w-3.5 shrink-0 text-fg-2" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        aria-label={t("usage.providerFilter.title")}
        className={cn(menuContentClass, "max-h-[360px] overflow-y-auto")}
      >
        {[{ name: undefined, count: providerTotal }, ...providerOptions].map(
          (option) => {
            const label =
              option.name == null
                ? null
                : getUsageProviderLabel(option.name, t);
            const active = providerName === option.name;
            return (
              <DropdownMenuSub key={option.name ?? ""}>
                <DropdownMenuSubTrigger
                  className={menuItemClass}
                  title={label ? usageProviderTitle(label) : undefined}
                  onClick={() => pickScope(option.name, undefined)}
                >
                  <MenuCheck checked={active} />
                  <span className="min-w-0 truncate">
                    {label ? label.label : t("usage.providerFilter.all")}
                  </span>
                  <MenuMeta>{fmtInt(option.count, locale)}</MenuMeta>
                  <ChevronRight
                    aria-hidden="true"
                    className="-me-0.5 h-3.5 w-3.5 shrink-0 text-fg-3"
                  />
                </DropdownMenuSubTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuSubContent
                    // 子菜单默认顶边对齐触发项；减去自身 1px 边框 + 4px 内边距，第一项才和触发项同一行
                    alignOffset={-5}
                    aria-label={t("usage.modelFilter.title")}
                    className={cn(
                      menuContentClass,
                      "max-h-[360px] overflow-y-auto",
                    )}
                  >
                    <ScopeModelItems
                      range={range}
                      appType={appType}
                      providerName={option.name}
                      providerCount={option.count}
                      active={active}
                      selectedModel={active ? model : undefined}
                      locale={locale}
                      onPick={(next) => pickScope(option.name, next)}
                    />
                  </DropdownMenuSubContent>
                </DropdownMenuPortal>
              </DropdownMenuSub>
            );
          },
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** 日志工具栏：搜索 + 快捷状态/错误/未定价筛选 + 列选择。 */
export function UsageLogToolbar({
  statusCode,
  onStatusCodeChange: setStatusCode,
  statusFilter,
  onStatusFilterChange,
  search = "",
  onSearchChange,
  usageDisplay,
  onUsageDisplayChange,
}: {
  statusCode: number | undefined;
  onStatusCodeChange: (code: number | undefined) => void;
  statusFilter?: LogStatusFilter;
  onStatusFilterChange?: (filter: LogStatusFilter | undefined) => void;
  search?: string;
  onSearchChange?: (next: string) => void;
  usageDisplay?: UsageDisplaySettings;
  onUsageDisplayChange?: (
    next: UsageDisplaySettings,
  ) => Promise<boolean> | boolean | void;
}) {
  const { t } = useTranslation();
  const [searchDraft, setSearchDraft] = useState(search);

  useEffect(() => {
    setSearchDraft(search);
  }, [search]);

  useEffect(() => {
    if (!onSearchChange) return;
    if (searchDraft === search) return;
    const timer = window.setTimeout(() => {
      onSearchChange(searchDraft);
    }, 220);
    return () => window.clearTimeout(timer);
  }, [onSearchChange, search, searchDraft]);

  const errorsLabel = t("usage.statusFilter.errors", {
    defaultValue: "仅看失败",
  });
  const unpricedLabel = t("usage.statusFilter.unpriced", {
    defaultValue: "仅看未定价",
  });

  const activeStatusText =
    statusCode != null
      ? `${t("usage.statusCode")} · ${statusCode}`
      : statusFilter === "errors"
        ? errorsLabel
        : statusFilter === "unpriced"
          ? unpricedLabel
          : t("usage.statusCode");

  const statusActive = statusCode != null || statusFilter != null;
  const statusAriaLabel =
    statusCode != null
      ? `${t("usage.statusCode")}: ${t("usage.statusCode")} ${statusCode}`
      : statusFilter === "errors"
        ? `${t("usage.statusCode")}: ${errorsLabel}`
        : statusFilter === "unpriced"
          ? `${t("usage.statusCode")}: ${unpricedLabel}`
          : `${t("usage.statusCode")}: ${t("usage.statusFilter.all")}`;

  return (
    <div className="flex items-center gap-2">
      {onSearchChange && (
        <div className="relative flex items-center">
          <Search
            aria-hidden="true"
            className="pointer-events-none absolute start-2 h-3.5 w-3.5 text-fg-3"
          />
          <input
            type="text"
            value={searchDraft}
            onChange={(event) => setSearchDraft(event.target.value)}
            placeholder={t("usage.logSearch.placeholder", {
              defaultValue: "搜索模型 / ID / 错误…",
            })}
            aria-label={t("usage.logSearch.label", {
              defaultValue: "搜索请求日志",
            })}
            className="h-7 w-[176px] rounded-control border border-border bg-subtle/50 pe-6 ps-7 text-caption text-fg-1 placeholder:text-fg-3 transition-[border-color,background-color,width] focus:w-[220px] focus:border-ring focus:bg-surface focus:outline-none"
          />
          {searchDraft && (
            <button
              type="button"
              aria-label={t("usage.logSearch.clear", {
                defaultValue: "清空搜索",
              })}
              onClick={() => {
                setSearchDraft("");
                onSearchChange("");
              }}
              className="absolute end-1.5 inline-flex h-4 w-4 items-center justify-center rounded-full text-fg-3 hover:bg-subtle hover:text-fg-1"
            >
              <X className="h-3 w-3" />
            </button>
          )}
        </div>
      )}
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            type="button"
            variant="quiet"
            size="compact"
            className={cn(
              "gap-1.5 pe-1.5 ps-2 text-caption",
              !statusActive
                ? "text-fg-2"
                : "bg-action-soft/60 font-medium text-action-text",
            )}
            aria-label={statusAriaLabel}
          >
            <ListFilter aria-hidden="true" className="h-3.5 w-3.5" />
            {activeStatusText}
            <ChevronDown aria-hidden="true" className="h-3.5 w-3.5" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className={cn(menuContentClass, "min-w-[172px]")}
        >
          <DropdownMenuItem
            className={menuItemClass}
            onSelect={() => {
              setStatusCode(undefined);
              onStatusFilterChange?.(undefined);
            }}
          >
            <MenuCheck checked={!statusActive} />
            {t("usage.statusFilter.all")}
          </DropdownMenuItem>
          {onStatusFilterChange && (
            <>
              <DropdownMenuItem
                className={menuItemClass}
                onSelect={() => {
                  setStatusCode(undefined);
                  onStatusFilterChange("errors");
                }}
              >
                <MenuCheck
                  checked={statusCode == null && statusFilter === "errors"}
                />
                {errorsLabel}
              </DropdownMenuItem>
              <DropdownMenuItem
                className={menuItemClass}
                onSelect={() => {
                  setStatusCode(undefined);
                  onStatusFilterChange("unpriced");
                }}
              >
                <MenuCheck
                  checked={statusCode == null && statusFilter === "unpriced"}
                />
                {unpricedLabel}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
            </>
          )}
          {STATUS_CODE_OPTIONS.map((code) => (
            <DropdownMenuItem
              key={code}
              className={menuItemClass}
              onSelect={() => {
                onStatusFilterChange?.(undefined);
                setStatusCode(code);
              }}
            >
              <MenuCheck checked={statusCode === code} />
              <span className="tabular-nums">{code}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      {onUsageDisplayChange && (
        <>
          <span aria-hidden="true" className="h-4 w-px bg-border" />
          <RequestLogColumnsMenu
            value={usageDisplay}
            onChange={onUsageDisplayChange}
          />
        </>
      )}
    </div>
  );
}
