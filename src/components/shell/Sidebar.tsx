import {
  useContext,
  useMemo,
  useRef,
  useState,
  type ComponentType,
} from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import {
  ArrowLeft,
  BookOpen,
  ChartColumn,
  Database,
  EyeOff,
  Globe,
  History,
  Info,
  KeyRound,
  Layers,
  LayoutGrid,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Route,
  Search,
  Server,
  Settings,
  SlidersHorizontal,
} from "lucide-react";
import { SkillsIcon } from "@/components/BrandIcons";
import { settingsApi, type AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { KNOWN_APP_TYPES, type AppTypeFilter } from "@/types/usage";
import { orderAppIds } from "@/config/appConfig";
import {
  agentPagesFor,
  isAppPage,
  isGatewayHubPage,
  sharedFeatureAppOf,
  type AppPage,
  type GlobalPage,
  type SettingsSection,
  type View,
} from "@/lib/navigation";
import { useUpdate } from "@/contexts/UpdateContext";
import { sidebarWidth, useSidebarCollapsed } from "@/hooks/useSidebarCollapsed";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import { useSettingsQuery } from "@/lib/query";
import {
  fmtInt,
  formatHitRatePercent,
  formatTokensCompact,
  getLocaleFromLanguage,
  getResolvedLang,
  resolveSidebarToday,
  type SidebarTodayItem,
} from "@/components/usage/format";
import {
  useSidebarStatus,
  type AppNavStatus,
  type AppProxyHealth,
} from "@/hooks/useSidebarStatus";
import { showUndoToast } from "@/components/mcp/AppMatrix";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  PointerContextMenu,
  type ContextMenuItemDef,
  type ContextMenuPosition,
} from "@/components/ui/pointer-context-menu";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE, isMac } from "@/lib/platform";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { WindowControlsContext } from "@/components/shell/AppPageHeader";
import { cn } from "@/lib/utils";
import agentpartyLogo from "@/assets/icons/logo.svg";
import { APP_DISPLAY_NAME, AppGlyph } from "./AppGlyph";

const NO_DRAG: React.CSSProperties | undefined = isMac()
  ? ({ WebkitAppRegion: "no-drag" } as React.CSSProperties)
  : undefined;

type IconComponent = ComponentType<{ className?: string }>;

interface SidebarProps {
  activeApp: AppId;
  view: View;
  visibleApps: VisibleApps;
  settingsSection: SettingsSection;
  onSelectApp: (app: AppId) => void;
  onSelectAgentPage?: (app: AppId, page: AppPage) => void;
  onOpenUsageForApp?: (appType: AppTypeFilter) => void;
  onSelectPage: (page: GlobalPage | "settings") => void;
  onSelectSettingsSection: (section: SettingsSection) => void;
  onExitSettings: () => void;
  /** 打开全局 ⌘K 命令面板 */
  onOpenCommandPalette?: () => void;
  /** 打开了「启动时检查应用更新」并且查到了新版本 */
  appsUpdateAvailable?: boolean;
}

type DirectoryProps = SidebarProps & { collapsed: boolean };

/**
 * 主导航（v7）：顶条 44 → 应用与工作区入口（唯一滚动的区域）→ 共享资源库（贴底）→ 独立的「Agent 管理 / 设置」。
 * 进入设置后整条侧栏换成设置目录。收起时是 72px 的图标轨；
 * 展开 / 收起时宽度一步到位，边缘的滑动由盖板的 transform 动画画出（见 useSidebarCollapsed），文字不换行、被裁掉而不是挤成两行。
 * 收起时各行只剩图标，名字由 HoverTip 从右侧报；展开时文字可见，不再挂提示。
 */
export function Sidebar(props: SidebarProps) {
  const { t } = useTranslation();
  const navRef = useRef<HTMLElement>(null);
  const { collapsed, toggle } = useSidebarCollapsed(navRef);
  const { view } = props;
  const inSettings = view === "settings";

  return (
    <nav
      ref={navRef}
      aria-label={t("nav.mainLabel")}
      className={cn(
        "relative flex h-full shrink-0 flex-col overflow-hidden whitespace-nowrap border-e border-black/[0.07] bg-sidebar text-body text-fg-1 transition-opacity duration-150 dark:border-white/[0.07]",
      )}
      style={{ width: sidebarWidth(collapsed) }}
    >
      <a
        href="#main-content"
        className="absolute -start-[999px] top-2 z-10 rounded-control bg-surface px-2 py-1 text-caption shadow-v7-sm focus:start-2"
      >
        {t("nav.skipToContent")}
      </a>
      <SidebarTopBar collapsed={collapsed} onToggle={toggle} />
      {!inSettings && props.onOpenCommandPalette && (
        <SidebarQuickSearch
          collapsed={collapsed}
          onOpen={props.onOpenCommandPalette}
        />
      )}
      {inSettings ? (
        <SettingsDirectory {...props} collapsed={collapsed} />
      ) : (
        <MainDirectory {...props} collapsed={collapsed} />
      )}
    </nav>
  );
}

function SidebarQuickSearch({
  collapsed,
  onOpen,
}: {
  collapsed: boolean;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const shortcut = isMac() ? "⌘K" : "Ctrl+K";
  const label = t("commandPalette.trigger");

  if (collapsed) {
    return (
      <div className="mb-1.5 flex shrink-0 justify-center">
        <HoverTip
          content={`${label} (${shortcut})`}
          side="right"
          disableHoverableContent
        >
          <button
            type="button"
            onClick={onOpen}
            aria-label={label}
            className="flex h-8 w-12 items-center justify-center rounded-control text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1 active:scale-[0.96]"
          >
            <Search className="h-4 w-4" strokeWidth={1.75} />
          </button>
        </HoverTip>
      </div>
    );
  }

  return (
    <div className="mb-1.5 shrink-0 px-2.5">
      <button
        type="button"
        onClick={onOpen}
        aria-label={label}
        className="flex h-7 w-full items-center gap-2 rounded-[7px] border border-black/[0.06] bg-surface/75 px-2 text-caption text-fg-3 shadow-[0_0.5px_1px_rgba(0,0,0,0.03)] transition-colors hover:bg-surface hover:text-fg-2 dark:border-white/[0.07] dark:bg-white/[0.05] dark:hover:bg-white/[0.08]"
      >
        <Search className="h-3.5 w-3.5 shrink-0" strokeWidth={1.75} />
        <span className="min-w-0 flex-1 truncate text-start">{label}</span>
        <kbd className="rounded bg-subtle px-1 py-0.5 font-sans text-[10px] font-medium leading-none text-fg-3">
          {shortcut}
        </kbd>
      </button>
    </div>
  );
}

function SidebarTopBar({
  collapsed,
  onToggle,
}: {
  collapsed: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const tipSide = collapsed ? "right" : "left";
  const toggleShortcut = isMac() ? "⌘\\" : "Ctrl+\\";
  const label = collapsed ? t("nav.expandSidebar") : t("nav.collapseSidebar");
  const Icon = collapsed ? PanelLeftOpen : PanelLeftClose;
  const toggleButton = (
    <HoverTip
      content={`${label} (${toggleShortcut})`}
      side={tipSide}
      disableHoverableContent
    >
      <button
        type="button"
        onClick={onToggle}
        aria-label={label}
        style={NO_DRAG}
        className="flex h-7 w-7 items-center justify-center rounded-control text-fg-2 transition-[background-color,color,transform] hover:bg-subtle hover:text-fg-1 active:scale-[0.96]"
      >
        <Icon className="h-4 w-4" strokeWidth={1.6} />
      </button>
    </HoverTip>
  );

  const windowControls = useContext(WindowControlsContext);

  // macOS 展开：52px 顶栏与右侧 AppPageHeader 对齐，左侧让出红绿灯，右侧放原生侧栏收起按钮；下方清爽呈现品牌
  if (!collapsed && isMac()) {
    return (
      <>
        <div
          className="flex h-[52px] shrink-0 items-center justify-end pe-2.5 ps-[78px]"
          {...DRAG_REGION_ATTR}
          style={DRAG_REGION_STYLE as React.CSSProperties}
        >
          {toggleButton}
        </div>
        <div
          className="mb-2 flex h-7 shrink-0 items-center gap-2 px-3.5"
          {...DRAG_REGION_ATTR}
          style={DRAG_REGION_STYLE as React.CSSProperties}
        >
          <img
            src={agentpartyLogo}
            alt=""
            draggable={false}
            className="pointer-events-none h-[18px] w-[18px] shrink-0"
          />
          <span className="pointer-events-none min-w-0 truncate text-strong font-semibold text-fg-1">
            Agent Party
          </span>
        </div>
      </>
    );
  }

  // macOS 收起：红绿灯占顶条，按钮居中排在红绿灯下方
  if (collapsed && isMac()) {
    return (
      <>
        <div
          className="h-10 shrink-0"
          {...DRAG_REGION_ATTR}
          style={DRAG_REGION_STYLE as React.CSSProperties}
        />
        <div className="mb-1 flex h-8 shrink-0 items-center justify-center">
          {toggleButton}
        </div>
      </>
    );
  }

  const dragRegionAttr = windowControls
    ? { "data-tauri-drag-region": true }
    : DRAG_REGION_ATTR;

  return (
    <div
      className={cn(
        "flex h-[52px] shrink-0 items-center gap-0.5 px-2.5",
        collapsed ? "justify-center" : "justify-end",
      )}
      {...dragRegionAttr}
      style={DRAG_REGION_STYLE as React.CSSProperties}
    >
      {!collapsed && !isMac() && (
        <span className="pointer-events-none me-auto flex min-w-0 items-center gap-2 ps-1">
          <img
            src={agentpartyLogo}
            alt=""
            draggable={false}
            className="h-[20px] w-[20px] shrink-0"
          />
          <span className="truncate text-strong font-semibold text-fg-1">
            Agent Party
          </span>
        </span>
      )}
      {toggleButton}
    </div>
  );
}

// ─── 主目录 ────────────────────────────────────────────────────────────────

function MainDirectory({
  collapsed,
  activeApp,
  view,
  visibleApps,
  onSelectApp,
  onSelectAgentPage,
  onOpenUsageForApp,
  onSelectPage,
  appsUpdateAvailable = false,
}: DirectoryProps) {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const { moneyShort } = useMoneyFormat();
  const { data: settings } = useSettingsQuery();
  const { hasUpdate } = useUpdate();
  const [contextApp, setContextApp] = useState<{
    app: AppId;
    position: ContextMenuPosition;
  } | null>(null);
  const {
    appStatus,
    todayCost,
    todayTokens,
    todayRequests,
    todayHitRate,
    authNeedsAttention,
  } = useSidebarStatus();

  const handleHideApp = async (targetApp: AppId) => {
    try {
      const current = await settingsApi.get();
      await settingsApi.save({
        ...current,
        visibleApps: { ...visibleApps, [targetApp]: false },
      });
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      showUndoToast(
        t("appPage.hiddenFromSidebarToast", {
          name: APP_DISPLAY_NAME[targetApp],
        }),
        t("appMatrix.undo"),
        () => {
          void (async () => {
            try {
              const latest = await settingsApi.get();
              await settingsApi.save({
                ...latest,
                visibleApps: {
                  ...(latest.visibleApps ?? visibleApps),
                  [targetApp]: true,
                },
              });
              await queryClient.invalidateQueries({ queryKey: ["settings"] });
            } catch (err) {
              toast.error(
                t("settings.saveFailedGeneric", {
                  defaultValue: "保存失败，请重试",
                }),
                { description: extractErrorMessage(err) || undefined },
              );
            }
          })();
        },
      );
    } catch (error) {
      toast.error(
        t("settings.saveFailedGeneric", { defaultValue: "保存失败，请重试" }),
        { description: extractErrorMessage(error) || undefined },
      );
    }
  };

  const agentPageLabel = (page: AppPage) => {
    switch (page) {
      case "providers":
        return t("appPage.providers");
      case "agentMcp":
        return "MCP";
      case "agentSkills":
        return t("nav.skills");
      case "agentPrompts":
        return t("nav.prompts");
      case "agentPlugins":
        return t("nav.plugins");
      case "workspace":
        return t("appPage.workspace");
      case "openclawConfig":
        return t("appPage.openclawConfig");
      case "hermesMemory":
        return t("appPage.memory");
      case "agentSettings":
        return t("nav.settings");
    }
  };

  const contextMenuItems = useMemo<ContextMenuItemDef[]>(() => {
    if (!contextApp) return [];
    const targetApp = contextApp.app;
    const pages = agentPagesFor(targetApp);
    const items: ContextMenuItemDef[] = pages.map((page) => ({
      key: `page:${page}`,
      label: agentPageLabel(page),
      onSelect: () => {
        if (onSelectAgentPage) onSelectAgentPage(targetApp, page);
        else onSelectApp(targetApp);
      },
    }));
    const usageApp = sharedFeatureAppOf(targetApp);
    const hasUsage = (KNOWN_APP_TYPES as ReadonlyArray<string>).includes(
      usageApp,
    );
    items.push({ key: "sep-tools", type: "separator" });
    if (hasUsage && onOpenUsageForApp) {
      items.push({
        key: "usage",
        label: t("appPage.viewUsage"),
        icon: <ChartColumn className="h-3.5 w-3.5" />,
        onSelect: () => onOpenUsageForApp(usageApp as AppTypeFilter),
      });
    }
    items.push(
      {
        key: "apps",
        label: t("appPage.installAndUpgrade"),
        icon: <LayoutGrid className="h-3.5 w-3.5" />,
        onSelect: () => onSelectPage("apps"),
      },
      { key: "sep-hide", type: "separator" },
      {
        key: "hide",
        label: t("appPage.hideFromSidebar"),
        icon: <EyeOff className="h-3.5 w-3.5" />,
        onSelect: () => void handleHideApp(targetApp),
      },
    );
    return items;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [contextApp, onSelectAgentPage, onOpenUsageForApp, onSelectPage, t]);
  // 顺序跟应用页拖出来的一致
  const apps = orderAppIds(settings?.appOrder).filter(
    (app) => visibleApps[app],
  );
  const onAppPage = isAppPage(view);

  // 选了的项里是 0 的不写（没配定价时金额总是 0）；命中率在今天还没有请求时不写；
  // 全都没有就整个不显示。两项都有时只写数、上下两行（「今日」放进悬停和读屏）：
  // 带上「今日」，换成新台币这类长币种后一行放不下，会把「用量统计」挤成省略号
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const todayValue = (item: SidebarTodayItem): string | null => {
    switch (item) {
      case "cost":
        return todayCost > 0 ? moneyShort(todayCost) : null;
      case "tokens":
        return todayTokens > 0
          ? formatTokensCompact(todayTokens, locale)
          : null;
      case "requests":
        return todayRequests > 0
          ? t("nav.todayRequests", { value: fmtInt(todayRequests, locale) })
          : null;
      case "hitRate":
        return todayRequests > 0
          ? t("nav.todayHitRate", { value: formatHitRatePercent(todayHitRate) })
          : null;
    }
  };
  const todayValues = resolveSidebarToday(settings?.usageDisplay)
    .map(todayValue)
    .filter((part): part is string => part != null);
  const todayText =
    todayValues.length > 0
      ? t("nav.today", { value: todayValues.join(" · ") })
      : undefined;
  const todayTrailing = todayValues.length > 1 ? todayValues : todayText;

  const workspacePages: {
    page: GlobalPage;
    label: string;
    icon: IconComponent;
    trailing?: string | string[];
    trailingLabel?: string;
    alert?: string;
  }[] = [
    {
      page: "auth",
      label: t("nav.gatewayHub"),
      icon: KeyRound,
      alert: authNeedsAttention ? t("nav.authNeedsReauth") : undefined,
    },
    { page: "sessions", label: t("nav.sessions"), icon: History },
    {
      page: "usage",
      label: t("nav.usage"),
      icon: ChartColumn,
      trailing: todayTrailing,
      trailingLabel: todayText,
    },
  ];

  const libraries: {
    page: GlobalPage;
    label: string;
    icon: IconComponent;
  }[] = [
    { page: "providerLibrary", label: t("nav.providerLibrary"), icon: Plug },
    { page: "mcp", label: t("nav.mcpLibrary"), icon: Server },
    { page: "skills", label: t("nav.skillsLibrary"), icon: SkillsIcon },
    { page: "prompts", label: t("nav.promptsLibrary"), icon: BookOpen },
  ];

  const isGlobalSelected = (page: GlobalPage) =>
    page === "auth"
      ? isGatewayHubPage(view)
      : page === "skills"
        ? view === "skills" || view === "skillsDiscovery"
        : view === page;

  return (
    <>
      <div
        className={cn(
          "flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden pb-2 pt-0.5",
          // 图标轨放不下滚动条
          collapsed ? "no-scrollbar" : "px-2",
        )}
      >
        {!collapsed && apps.length > 0 && (
          <div className="px-2 pb-1 pt-0.5 text-[11px] font-medium tracking-wide text-fg-3">
            {t("nav.appsGroup")}
          </div>
        )}
        <div
          role="group"
          aria-label={t("nav.appsGroup")}
          className="flex shrink-0 flex-col gap-0.5"
        >
          {apps.map((app, index) => (
            <AppNavItem
              key={app}
              app={app}
              shortcutIndex={index < 9 ? index + 1 : undefined}
              collapsed={collapsed}
              selected={onAppPage && activeApp === app}
              contextActive={contextApp?.app === app}
              status={appStatus(app)}
              onSelect={() => onSelectApp(app)}
              onContextMenu={(position) => setContextApp({ app, position })}
            />
          ))}
        </div>
        <div
          className={cn(
            "h-px shrink-0 bg-border/80",
            collapsed ? "mx-[18px] my-2" : "mx-3.5 my-2",
          )}
        />
        {!collapsed && (
          <div className="px-2 pb-1 pt-0.5 text-[11px] font-medium tracking-wide text-fg-3">
            {t("nav.globalGroup")}
          </div>
        )}
        <div
          role="group"
          aria-label={t("nav.globalGroup")}
          className={cn("flex shrink-0 flex-col gap-0.5", !collapsed && "px-2")}
        >
          {workspacePages.map((item) => (
            <NavItem
              key={item.page}
              collapsed={collapsed}
              selected={isGlobalSelected(item.page)}
              icon={item.icon}
              label={item.label}
              trailing={item.trailing}
              trailingLabel={item.trailingLabel}
              alert={item.alert}
              onClick={() => onSelectPage(item.page)}
            />
          ))}
        </div>
      </div>
      <PointerContextMenu
        open={contextApp !== null}
        position={contextApp?.position ?? null}
        items={contextMenuItems}
        onClose={() => setContextApp(null)}
        ariaLabel={contextApp ? APP_DISPLAY_NAME[contextApp.app] : undefined}
      />

      <div
        className={cn(
          "h-px shrink-0 bg-border/80",
          collapsed ? "mx-[18px] my-1.5" : "mx-3.5 mb-1.5 mt-0.5",
        )}
      />

      <div
        className={cn("flex shrink-0 flex-col gap-0.5", !collapsed && "px-2")}
      >
        {!collapsed && (
          <div className="px-2 pb-0.5 pt-0.5 text-[11px] font-medium tracking-wide text-fg-3">
            {t("nav.librariesGroup")}
          </div>
        )}
        {libraries.map((item) => (
          <NavItem
            key={item.page}
            collapsed={collapsed}
            selected={
              item.page === "skills"
                ? view === "skills" || view === "skillsDiscovery"
                : view === item.page
            }
            icon={item.icon}
            label={item.label}
            onClick={() => onSelectPage(item.page)}
          />
        ))}
      </div>

      {/* 和上面那条分隔线同样缩进、上下各留 6px，选中的最后一项不会贴着线 */}
      <div
        className={cn(
          "my-1.5 h-px shrink-0 bg-border/80",
          collapsed ? "mx-[18px]" : "mx-3.5",
        )}
      />

      <div
        className={cn(
          "flex shrink-0 flex-col gap-0.5 pb-2",
          !collapsed && "px-2",
        )}
        data-agent-management-nav
      >
        <NavItem
          collapsed={collapsed}
          selected={view === "apps"}
          icon={LayoutGrid}
          label={t("nav.apps")}
          title={
            appsUpdateAvailable ? t("nav.appsHasUpdate") : t("nav.appsTitle")
          }
          dot={appsUpdateAvailable}
          onClick={() => onSelectPage("apps")}
        />
        <NavItem
          collapsed={collapsed}
          selected={false}
          icon={Settings}
          label={t("nav.settings")}
          title={hasUpdate ? t("nav.settingsHasUpdate") : t("nav.settings")}
          dot={hasUpdate}
          dotTone="success"
          onClick={() => onSelectPage("settings")}
        />
      </div>
    </>
  );
}

function resolveProxyHealth(status: AppNavStatus): AppProxyHealth | null {
  if (status.mode === "direct") return null;
  if (status.health) return status.health;
  return status.alert ? "offline" : "running";
}

function modeBadge(
  status: AppNavStatus,
  t: (key: string) => string,
): {
  label: string;
  pillClass: string;
  dotClass: string;
  tip: string;
} | null {
  const health = resolveProxyHealth(status);
  if (!health) return null;
  const label = t("nav.mode.proxy");
  if (health === "offline") {
    const baseTip = t("nav.proxyOffline");
    return {
      label,
      pillClass: "bg-danger-soft text-danger-text",
      dotClass: "bg-danger",
      tip: status.error ? `${baseTip} · ${status.error}` : baseTip,
    };
  }
  if (health === "starting") {
    return {
      label,
      pillClass: "bg-subtle text-fg-2",
      dotClass: "bg-warning animate-pulse",
      tip: t("nav.proxyStarting"),
    };
  }
  return {
    label,
    pillClass:
      status.mode === "stack"
        ? "bg-stack-soft text-stack-text"
        : "bg-route-soft text-route-text",
    dotClass: status.mode === "stack" ? "bg-stack" : "bg-route",
    tip: t("nav.proxyRunning"),
  };
}

function AppNavItem({
  app,
  shortcutIndex,
  collapsed,
  selected,
  contextActive = false,
  status,
  onSelect,
  onContextMenu,
}: {
  app: AppId;
  shortcutIndex?: number;
  collapsed: boolean;
  selected: boolean;
  contextActive?: boolean;
  status: AppNavStatus;
  onSelect: () => void;
  onContextMenu?: (position: ContextMenuPosition) => void;
}) {
  const { t } = useTranslation();
  const name = APP_DISPLAY_NAME[app];
  const health = resolveProxyHealth(status);
  const badge = modeBadge(status, t);
  const shortcutText = shortcutIndex
    ? `${isMac() ? "⌘" : "Ctrl+"}${shortcutIndex}`
    : undefined;
  const baseTip = badge ? `${name} · ${badge.tip}` : name;
  const tip =
    collapsed && shortcutText ? `${baseTip} (${shortcutText})` : baseTip;
  const badgeBg = selected ? "bg-selected" : "bg-sidebar";

  const handleContextMenu = (event: React.MouseEvent) => {
    if (!onContextMenu) return;
    event.preventDefault();
    onContextMenu({ x: event.clientX, y: event.clientY });
  };

  if (collapsed) {
    const marker =
      health === "offline"
        ? { className: "bg-danger text-action-fg", icon: AlertGlyph }
        : health === "starting"
          ? { className: "bg-warning text-action-fg", icon: Route }
          : status.mode === "stack"
            ? { className: "bg-stack-solid text-stack-on", icon: Layers }
            : status.mode === "route"
              ? { className: "bg-route-solid text-route-on", icon: Route }
              : null;
    return (
      <HoverTip content={tip} side="right" disableHoverableContent>
        <button
          type="button"
          onClick={onSelect}
          onContextMenu={handleContextMenu}
          aria-label={baseTip}
          aria-current={selected ? "page" : undefined}
          className={cn(
            "mx-auto flex h-8 w-12 shrink-0 items-center justify-center rounded-control transition-colors hover:bg-subtle",
            selected && "bg-selected hover:bg-selected",
            contextActive && !selected && "bg-subtle",
          )}
        >
          <span className="relative flex">
            <AppGlyph app={app} size={20} badgeClassName={badgeBg} />
            {marker && (
              <span
                aria-hidden="true"
                className={cn(
                  "absolute -end-[7px] -top-1.5 flex h-3.5 w-3.5 items-center justify-center rounded-full border-2",
                  selected ? "border-selected" : "border-sidebar",
                  marker.className,
                )}
              >
                <marker.icon className="h-2 w-2" strokeWidth={3} />
              </span>
            )}
          </span>
        </button>
      </HoverTip>
    );
  }

  return (
    <HoverTip
      content={badge ? baseTip : undefined}
      side="right"
      disableHoverableContent
    >
      <button
        type="button"
        onClick={onSelect}
        onContextMenu={handleContextMenu}
        aria-label={badge ? baseTip : undefined}
        aria-current={selected ? "page" : undefined}
        className={cn(
          "flex h-nav-row w-full shrink-0 items-center gap-2 rounded-[7px] px-2 text-start transition-colors hover:bg-subtle",
          selected && "bg-selected font-medium hover:bg-selected",
          contextActive && !selected && "bg-subtle",
        )}
      >
        <AppGlyph app={app} size={16} badgeClassName={badgeBg} />
        <span className="min-w-0 flex-1 truncate">{name}</span>
        {badge && (
          <span
            aria-hidden="true"
            className="inline-flex shrink-0 items-center pe-1"
          >
            <span
              data-status-dot={health}
              className={cn("h-2 w-2 shrink-0 rounded-full", badge.dotClass)}
            />
          </span>
        )}
      </button>
    </HoverTip>
  );
}

function AlertGlyph({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={3.5}
      strokeLinecap="round"
      className={className}
    >
      <path d="M12 4v10" />
      <path d="M12 20h.01" />
    </svg>
  );
}

function NavItem({
  collapsed,
  compact = false,
  selected,
  icon: Icon,
  label,
  title,
  trailing,
  trailingLabel,
  alert,
  dot = false,
  dotTone = "neutral",
  endDot = false,
  onClick,
}: {
  collapsed: boolean;
  /** 底栏两格并排：宽度由父级平分 */
  compact?: boolean;
  selected: boolean;
  icon: IconComponent;
  label: string;
  title?: string;
  /** 行尾的小字；放不下时在空格处折成两行，给数组时直接上下排 */
  trailing?: string | string[];
  /** 行尾小字的完整说法（读屏和悬停用），行尾只写了数时给 */
  trailingLabel?: string;
  /** 红点：需要处理，内容是给读屏的说明 */
  alert?: string;
  /** 圆点：有更新 */
  dot?: boolean;
  /** 工具更新用中性色（很多人不想追新）；Agent Party 自己的更新用绿色，和工具更新分开 */
  dotTone?: "neutral" | "success";
  /** 圆点放在行尾（设置目录里的「关于」），而不是图标角上 */
  endDot?: boolean;
  onClick: () => void;
}) {
  const ring = selected ? "border-selected" : "border-sidebar";
  const dotFill = dotTone === "success" ? "bg-success" : "bg-fg-1";
  const trailingLines =
    trailing == null ? [] : Array.isArray(trailing) ? trailing : [trailing];
  const accessibleName = [
    label,
    trailingLabel ?? trailingLines.join(" · "),
    alert,
  ]
    .filter(Boolean)
    .join(" · ");
  const glyph = (size: number) => (
    <span aria-hidden="true" className="relative flex shrink-0 text-fg-2">
      <Icon className={size === 20 ? "h-5 w-5" : "h-[18px] w-[18px]"} />
      {dot && (collapsed || !endDot) && (
        <span
          className={cn(
            "absolute -end-1 -top-[3px] h-2.5 w-2.5 rounded-full border-2",
            dotFill,
            ring,
          )}
        />
      )}
      {collapsed && alert && (
        <span
          className={cn(
            "absolute -end-[7px] -top-1.5 flex h-3.5 w-3.5 items-center justify-center rounded-full border-2 bg-danger text-action-fg",
            ring,
          )}
        >
          <AlertGlyph className="h-2 w-2" />
        </span>
      )}
    </span>
  );

  if (collapsed) {
    return (
      <HoverTip
        content={title ?? accessibleName}
        side="right"
        disableHoverableContent
      >
        <button
          type="button"
          onClick={onClick}
          aria-label={title ?? accessibleName}
          aria-current={selected ? "page" : undefined}
          className={cn(
            "mx-auto flex h-8 w-12 shrink-0 items-center justify-center rounded-control transition-colors hover:bg-subtle",
            selected && "bg-selected hover:bg-selected",
          )}
        >
          {glyph(20)}
        </button>
      </HoverTip>
    );
  }

  // 展开时名字可见；只有 title 比名字多说了点什么（如「有可用更新」），
  // 或行尾只写了数（完整说法在 trailingLabel）时才挂提示
  const hoverContent =
    title && title !== label
      ? title
      : trailingLabel
        ? accessibleName
        : undefined;
  return (
    <HoverTip
      content={hoverContent}
      side={compact ? "top" : "right"}
      disableHoverableContent
    >
      <button
        type="button"
        onClick={onClick}
        aria-label={trailingLabel ? accessibleName : undefined}
        aria-current={selected ? "page" : undefined}
        className={cn(
          "flex h-nav-row shrink-0 items-center gap-2 rounded-[7px] px-2 text-start transition-colors hover:bg-subtle",
          // 底栏两项按各自文字分宽度：「Apps」这类短词不必占满一半，长词（Optionen、Настройки）才放得下
          compact ? "min-w-0 flex-auto shrink" : "w-full",
          selected && "bg-selected font-medium hover:bg-selected",
        )}
      >
        {glyph(18)}
        {trailingLines.length === 0 ? (
          <span className="min-w-0 flex-1 truncate">{label}</span>
        ) : (
          <>
            {/* 有行尾小字时名字不让：放不下就让小字折行（两行正好塞进 28px 的行高）。
                裸文字贴着行内距会比模式标签的字更靠边，右边让出标签的 px-1.5 和它对齐 */}
            <span className="shrink-0 grow">{label}</span>
            <span className="min-w-0 pe-1.5 text-end text-caption leading-[13px] tabular-nums text-fg-3">
              {trailingLines.map((line) => (
                <span
                  key={line}
                  className={
                    trailingLines.length > 1
                      ? "block whitespace-nowrap"
                      : undefined
                  }
                >
                  {line}
                </span>
              ))}
            </span>
          </>
        )}
        {alert && (
          <span
            role="img"
            aria-label={alert}
            title={alert}
            className="h-1.5 w-1.5 shrink-0 rounded-full bg-danger"
          />
        )}
        {dot && endDot && (
          <span
            aria-hidden="true"
            className={cn("h-1.5 w-1.5 shrink-0 rounded-full", dotFill)}
          />
        )}
      </button>
    </HoverTip>
  );
}

// ─── 设置目录 ──────────────────────────────────────────────────────────────

const SETTINGS_ITEMS: { section: SettingsSection; icon: IconComponent }[] = [
  { section: "general", icon: SlidersHorizontal },
  { section: "routing", icon: Route },
  { section: "network", icon: Globe },
  { section: "data", icon: Database },
  { section: "about", icon: Info },
];

function SettingsDirectory({
  collapsed,
  settingsSection,
  onSelectSettingsSection,
  onExitSettings,
}: DirectoryProps) {
  const { t } = useTranslation();
  const { hasUpdate } = useUpdate();
  const { data: version } = useQuery({
    queryKey: ["app-version"],
    queryFn: () => getVersion(),
    staleTime: Infinity,
  });

  return (
    <>
      {collapsed ? (
        <NavItem
          collapsed
          selected={false}
          icon={ArrowLeft}
          label={t("nav.back")}
          onClick={onExitSettings}
        />
      ) : (
        <div className="px-2">
          <button
            type="button"
            onClick={onExitSettings}
            className="flex h-nav-row w-full shrink-0 items-center gap-2 rounded-[7px] px-2 text-start text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
          >
            <ArrowLeft
              className="h-4 w-4"
              strokeWidth={1.5}
              aria-hidden="true"
            />
            {t("nav.back")}
          </button>
        </div>
      )}
      {!collapsed && (
        <div className="mt-3 px-4 pb-1 text-[11px] font-medium tracking-wide text-fg-3">
          {t("nav.settings")}
        </div>
      )}
      <div
        role="group"
        aria-label={t("nav.settings")}
        className={cn(
          "flex min-h-0 flex-1 flex-col gap-0.5",
          collapsed ? "mt-2" : "px-2",
        )}
      >
        {SETTINGS_ITEMS.map(({ section, icon }) => (
          <NavItem
            key={section}
            collapsed={collapsed}
            selected={settingsSection === section}
            icon={icon}
            label={t(`settings.sections.${section}`)}
            dot={section === "about" && hasUpdate}
            dotTone="success"
            endDot
            title={
              section === "about" && hasUpdate
                ? t("nav.settingsHasUpdate")
                : undefined
            }
            onClick={() => onSelectSettingsSection(section)}
          />
        ))}
      </div>
      {!collapsed && version && (
        <div className="shrink-0 px-4 pb-4 text-caption text-fg-3">
          Agent Party v{version}
        </div>
      )}
    </>
  );
}

export type { SidebarProps };
