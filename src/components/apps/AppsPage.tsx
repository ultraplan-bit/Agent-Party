import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  closestCenter,
  DndContext,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { ArrowUpCircle, Download } from "lucide-react";
import { settingsApi, type AppId } from "@/lib/api";
import { providersApi } from "@/lib/api/providers";
import type { VisibleApps } from "@/types";
import { DEFAULT_VISIBLE_APPS, orderAppIds } from "@/config/appConfig";
import { useSettings } from "@/hooks/useSettings";
import { cn } from "@/lib/utils";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  TOOL_APP_IDS,
  useToolManagement,
  type ToolName,
} from "./useToolManagement";
import type { ProjectEnvironmentTarget } from "./ProjectEnvironmentPanel";
import {
  Row,
  ROW_BY_APP,
  RowSection,
  rowKey,
  verticalDragModifiers,
  APP_ROW_GRID,
  formatCheckedAt,
} from "./page/appRows";
import { AppRow, SortableAppRow, SectionTitle } from "./page/AppRow";
import { ToolRow } from "./page/ToolRow";
import { AppsPageHeader } from "./page/AppsPageHeader";
import { AppsPageDialogs } from "./page/AppsPageDialogs";
/**
 * 「应用」页（v7）：每个应用一行 = 安装状态 / 版本 + 安装 / 升级 + 在侧栏显示的开关 + 「⋯」菜单（卸载）。
 * 隐藏一个应用只影响界面（侧栏、MCP / Skills 的列、提示词和会话的下拉），配置照常同步。
 */
export function AppsPage() {
  const { t, i18n } = useTranslation();
  const tools = useToolManagement();
  const [projectEnvironment, setProjectEnvironment] =
    useState<ProjectEnvironmentTarget | null>(null);
  const { settings, updateSettings, autoSaveSettings } = useSettings();
  const tableRef = useRef<HTMLDivElement>(null);
  const { data: desktopStatus, refetch: refetchDesktopStatus } = useQuery({
    queryKey: ["claudeDesktopStatus"],
    queryFn: () => providersApi.getClaudeDesktopStatus(),
    staleTime: Infinity,
    networkMode: "always",
  });
  const { data: workbuddyStatus, refetch: refetchWorkbuddyStatus } = useQuery({
    queryKey: ["config-status", "workbuddy"],
    queryFn: () => settingsApi.getConfigStatus("workbuddy"),
    staleTime: Infinity,
    networkMode: "always",
  });

  // 按「已安装 / 未安装」分两组。Claude Desktop 没有命令可探，用后端按数据目录 / 应用包推断的结果。
  // 首次探测还没出结果时不分组，免得各行探完一个跳一个；之后重新检查时沿用上次结果，位置不动。
  const rowInstalled = (row: Row): boolean | null => {
    if (row.kind === "desktop") {
      return desktopStatus === undefined ? null : desktopStatus.installed;
    }
    // WorkBuddy 同样没有命令可探，按配置目录（~/.workbuddy）在不在判断
    if (row.kind === "workbuddy") {
      return workbuddyStatus === undefined ? null : workbuddyStatus.exists;
    }
    return tools.installedTools[row.tool] ?? null;
  };
  // 两组共用一份顺序（拖动后写进设置，侧栏也按它排），每组只是按装没装过滤
  const appOrder = orderAppIds(settings?.appOrder);
  const orderedRows = appOrder.map((app) => ROW_BY_APP[app]);
  const rowStates = orderedRows.map((row) => ({
    row,
    installed: rowInstalled(row),
  }));
  const sections: RowSection[] = rowStates.some((s) => s.installed === null)
    ? [{ key: "all", title: t("appsPage.columnApp"), rows: orderedRows }]
    : (
        [
          { key: "installed", installed: true },
          { key: "notInstalled", installed: false },
        ] as const
      )
        .map(({ key, installed }) => {
          const rows = rowStates
            .filter((s) => s.installed === installed)
            .map((s) => s.row);
          return {
            key,
            title: t(
              installed
                ? "appsPage.sectionInstalled"
                : "appsPage.sectionNotInstalled",
              { count: rows.length },
            ),
            rows,
          };
        })
        .filter((section) => section.rows.length > 0);
  // 行换组会重新挂载，操作列的量宽要跟着重新观察新节点
  const sectionLayoutKey = sections
    .map((section) => `${section.key}:${section.rows.map(rowKey).join(",")}`)
    .join("|");

  useLayoutEffect(() => {
    const table = tableRef.current;
    if (!table) return;
    const actions = Array.from(
      table.querySelectorAll<HTMLElement>("[data-tool-actions]"),
    );
    const updateActionWidth = () => {
      const width = Math.max(
        0,
        ...actions.map((action) => action.getBoundingClientRect().width),
      );
      table.style.setProperty("--apps-actions-width", `${width}px`);
    };
    updateActionWidth();
    // 按钮增减、文案或字体变化时同步整列，避免各行自行收缩后版本列错位。
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(updateActionWidth);
    actions.forEach((action) => observer.observe(action));
    return () => observer.disconnect();
  }, [sectionLayoutKey]);

  const [showCommands, setShowCommands] = useState(false);
  const [showUninstallCommands, setShowUninstallCommands] = useState(false);
  const [pendingUninstall, setPendingUninstall] = useState<ToolName | null>(
    null,
  );
  const [expanded, setExpanded] = useState<Partial<Record<ToolName, boolean>>>(
    {},
  );
  // 「诊断安装冲突」（和升级后的自动补诊）有结果的行自动展开，否则点了诊断看起来没反应
  const diagnosedTools = Object.keys(tools.toolDiagnostics) as ToolName[];
  useEffect(() => {
    if (diagnosedTools.length === 0) return;
    setExpanded((prev) => {
      const next = { ...prev };
      for (const tool of diagnosedTools) next[tool] = true;
      return next;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tools.toolDiagnostics]);

  const visibleApps: VisibleApps = {
    ...DEFAULT_VISIBLE_APPS,
    ...settings?.visibleApps,
  };
  const setVisible = (app: AppId, visible: boolean) => {
    if (!settings) return;
    const next = { ...visibleApps, [app]: visible };
    const previous = settings.visibleApps;
    updateSettings({ visibleApps: next });
    void autoSaveSettings({ visibleApps: next }).catch(() =>
      updateSettings({ visibleApps: previous }),
    );
  };

  const visibilitySwitch = (app: AppId) =>
    rowInstalled(ROW_BY_APP[app]) === true ? (
      <Switch
        size="sm"
        checked={visibleApps[app]}
        disabled={!settings}
        onCheckedChange={(checked) => setVisible(app, checked)}
        aria-label={t("appsPage.showInSidebar", {
          name: APP_DISPLAY_NAME[app],
        })}
      />
    ) : null;

  const officialDownload = (url: string) => (
    <HoverTip content={t("appsPage.manualInstallHint")}>
      <Button
        variant="neutral"
        size="compact"
        onClick={() => {
          void settingsApi.openExternal(url).catch(() => {
            toast.error(t("notifications.openLinkFailed"));
          });
        }}
      >
        <Download className="h-3.5 w-3.5" aria-hidden />
        {t("appsPage.officialDownload")}
      </Button>
    </HoverTip>
  );

  // 检查更新时各工具逐个进入加载，可升级列表会先清零再逐个回来；页头沿用检查前的数，
  // 检查完再一次性更新，免得「全部升级」闪没又出现、数字逐个跳。
  const settledUpdatableCount = useRef(0);
  if (!tools.isLoadingTools) {
    settledUpdatableCount.current = tools.updatableToolNames.length;
  }
  const updatableCount = tools.isLoadingTools
    ? settledUpdatableCount.current
    : tools.updatableToolNames.length;

  const lastChecked = tools.lastCheckedAt
    ? t("appsPage.lastChecked", {
        time: formatCheckedAt(tools.lastCheckedAt, i18n.language),
      })
    : t("appsPage.neverChecked");

  const dragSensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 8 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );

  // 在整份顺序里移动：组内两行之间夹着的别组应用相对次序不变
  const handleDragEnd = ({ active, over }: DragEndEvent) => {
    if (!settings || !over || active.id === over.id) return;
    const oldIndex = appOrder.indexOf(active.id as AppId);
    const newIndex = appOrder.indexOf(over.id as AppId);
    if (oldIndex === -1 || newIndex === -1) return;
    const next = arrayMove(appOrder, oldIndex, newIndex);
    const previous = settings.appOrder;
    updateSettings({ appOrder: next });
    void autoSaveSettings({ appOrder: next }).catch(() =>
      updateSettings({ appOrder: previous }),
    );
  };

  const renderRow = (row: Row) =>
    row.kind === "workbuddy" ? (
      <AppRow
        key="workbuddy"
        app="workbuddy"
        name={<span className="truncate">{APP_DISPLAY_NAME.workbuddy}</span>}
        version={
          <span className="inline-flex items-center gap-1 text-caption text-fg-2">
            {workbuddyStatus?.exists
              ? t("appsPage.desktopConnected")
              : t("appsPage.desktopNotConnected")}
            <HelpTip title={APP_DISPLAY_NAME.workbuddy} align="end">
              {t("appsPage.workbuddyHelp")}
            </HelpTip>
          </span>
        }
        visibility={visibilitySwitch("workbuddy")}
        action={
          workbuddyStatus?.exists === false
            ? officialDownload("https://www.workbuddy.cn/")
            : undefined
        }
      />
    ) : row.kind === "desktop" ? (
      <AppRow
        key="claude-desktop"
        app="claude-desktop"
        name={
          <span className="truncate">{APP_DISPLAY_NAME["claude-desktop"]}</span>
        }
        version={
          <span className="inline-flex items-center gap-1 text-caption text-fg-2">
            {desktopStatus?.supported === false
              ? t("appsPage.desktopUnsupported")
              : desktopStatus?.configured
                ? t("appsPage.desktopConnected")
                : t("appsPage.desktopNotConnected")}
            <HelpTip title={APP_DISPLAY_NAME["claude-desktop"]} align="end">
              {t("appsPage.desktopHelp")}
            </HelpTip>
          </span>
        }
        visibility={visibilitySwitch("claude-desktop")}
        action={
          desktopStatus?.supported && desktopStatus.installed === false
            ? officialDownload("https://claude.com/download")
            : undefined
        }
      />
    ) : (
      <ToolRow
        key={row.tool}
        tool={row.tool}
        tools={tools}
        onUninstall={() => setPendingUninstall(row.tool)}
        expanded={expanded[row.tool] ?? false}
        onToggleExpanded={() =>
          setExpanded((prev) => ({
            ...prev,
            [row.tool]: !prev[row.tool],
          }))
        }
        visibility={visibilitySwitch(TOOL_APP_IDS[row.tool])}
        onConfigureProject={
          row.tool === "claude" || row.tool === "codex"
            ? () =>
                setProjectEnvironment({ tool: row.tool as "claude" | "codex" })
            : undefined
        }
      />
    );

  return (
    <>
      <AppsPageHeader
        tools={tools}
        lastChecked={lastChecked}
        updatableCount={updatableCount}
        refetchDesktopStatus={refetchDesktopStatus}
        refetchWorkbuddyStatus={refetchWorkbuddyStatus}
        setShowCommands={setShowCommands}
        setShowUninstallCommands={setShowUninstallCommands}
      />

      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable"
      >
        <div ref={tableRef} className="px-6 pb-10 pt-4">
          <div
            className={cn(
              APP_ROW_GRID,
              "mx-px h-8 px-4 text-caption font-medium text-fg-2",
            )}
          >
            <SectionTitle title={sections[0]?.title} />
            <span className="text-end">{t("appsPage.columnVersion")}</span>
            {/* 看不见的「安装 / 升级」按钮只用来量宽：操作列始终留出按钮的位置，
                版本号加载完或检查到新版本、按钮冒出来时，版本列不会被推开。 */}
            <div
              data-tool-actions
              aria-hidden
              className="invisible grid w-max justify-self-end [&>*]:col-start-1 [&>*]:row-start-1"
            >
              <Button variant="neutral" size="compact" tabIndex={-1}>
                <Download className="h-3.5 w-3.5" />
                {t("settings.toolInstall")}
              </Button>
              <Button variant="neutral" size="compact" tabIndex={-1}>
                <ArrowUpCircle className="h-3.5 w-3.5" />
                {t("settings.toolUpdate")}
              </Button>
            </div>
            <span className="flex items-center justify-end gap-0.5">
              {t("appsPage.columnVisible")}
              <HelpTip title={t("appsPage.columnVisible")} align="end">
                {t("appsPage.visibleHelp")}
              </HelpTip>
            </span>
            <span />
          </div>

          {sections.map((section, index) => (
            <section key={section.key} aria-label={section.title}>
              {index > 0 && (
                <div className="mx-px mt-4 flex h-8 items-center px-4">
                  <SectionTitle title={section.title} />
                </div>
              )}
              {section.key === "installed" ? (
                // 只有已安装的能拖：未安装的排在哪无所谓；首次探测时还不知道装没装，也先不给拖
                <DndContext
                  sensors={dragSensors}
                  modifiers={verticalDragModifiers}
                  collisionDetection={closestCenter}
                  onDragEnd={handleDragEnd}
                >
                  <SortableContext
                    items={section.rows.map(rowKey)}
                    strategy={verticalListSortingStrategy}
                  >
                    <div className="divide-y divide-border overflow-hidden rounded-panel border border-border bg-surface">
                      {section.rows.map((row) => (
                        <SortableAppRow key={rowKey(row)} id={rowKey(row)}>
                          {renderRow(row)}
                        </SortableAppRow>
                      ))}
                    </div>
                  </SortableContext>
                </DndContext>
              ) : (
                <div className="divide-y divide-border overflow-hidden rounded-panel border border-border bg-surface">
                  {section.rows.map(renderRow)}
                </div>
              )}
            </section>
          ))}
        </div>
      </div>

      <AppsPageDialogs
        tools={tools}
        projectEnvironment={projectEnvironment}
        setProjectEnvironment={setProjectEnvironment}
        showCommands={showCommands}
        setShowCommands={setShowCommands}
        showUninstallCommands={showUninstallCommands}
        setShowUninstallCommands={setShowUninstallCommands}
        pendingUninstall={pendingUninstall}
        setPendingUninstall={setPendingUninstall}
      />
    </>
  );
}
