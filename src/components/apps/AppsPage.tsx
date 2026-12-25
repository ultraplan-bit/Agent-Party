import { useEffect, useRef, useState } from "react";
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
import { Download } from "lucide-react";
import { settingsApi, type AppId } from "@/lib/api";
import type { BaseRuntimeId } from "@/lib/api/baseRuntimes";
import { providersApi } from "@/lib/api/providers";
import type { VisibleApps } from "@/types";
import { DEFAULT_VISIBLE_APPS, orderAppIds } from "@/config/appConfig";
import { useSettings } from "@/hooks/useSettings";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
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
import {
  Row,
  ROW_BY_APP,
  RowSection,
  rowKey,
  verticalDragModifiers,
  formatCheckedAt,
} from "./page/appRows";
import { AppRow, SortableAppRow, SectionTitle } from "./page/AppRow";
import { ToolRow } from "./page/ToolRow";
import { AppsPageHeader } from "./page/AppsPageHeader";
import { AppsPageDialogs } from "./page/AppsPageDialogs";
import { BaseRuntimesSection } from "./page/BaseRuntimesSection";
import { useBaseRuntimes } from "./runtimes/useBaseRuntimes";
/**
 * 「应用」页（v7）：每个应用一行 = 安装状态 / 版本 + 安装 / 升级 + 在侧栏显示的开关 + 「⋯」菜单（卸载）。
 * 隐藏一个应用只影响界面（侧栏、MCP / Skills 的列、提示词和会话的下拉），配置照常同步。
 */
export function AppsPage() {
  const { t, i18n } = useTranslation();
  const tools = useToolManagement();
  const baseRuntimes = useBaseRuntimes({
    onRuntimeMutated: () => tools.refreshLocalTools(),
  });
  const [runtimesExpandedRequest, setRuntimesExpandedRequest] = useState(false);
  const [focusedRuntimeId, setFocusedRuntimeId] =
    useState<BaseRuntimeId | null>(null);
  const handleFocusBaseRuntime = (id: BaseRuntimeId) => {
    setRuntimesExpandedRequest(true);
    setFocusedRuntimeId(id);
    document
      .getElementById("base-runtimes-section")
      ?.scrollIntoView({ behavior: "smooth", block: "start" });
  };
  const { settings, updateSettings, autoSaveSettings } = useSettings();
  const { data: desktopStatus, refetch: refetchDesktopStatus } = useQuery({
    queryKey: ["claudeDesktopStatus"],
    queryFn: () => providersApi.getClaudeDesktopStatus(),
    staleTime: Infinity,
    networkMode: "always",
  });
  const codexDesktopStatusQuery = useQuery({
    queryKey: ["codexDesktopCliStatus"],
    queryFn: () => settingsApi.getCodexDesktopCliStatus(),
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
    if (row.kind === "tool" && row.tool === "codex") {
      const cliInstalled = tools.installedTools.codex;
      if (cliInstalled || codexDesktopStatusQuery.data?.installed) return true;
      return cliInstalled === false && codexDesktopStatusQuery.isFetched
        ? false
        : null;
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
        baseRuntimes={baseRuntimes}
        onFocusBaseRuntime={handleFocusBaseRuntime}
        onUninstall={() => setPendingUninstall(row.tool)}
        codexDesktopStatus={
          row.tool === "codex" ? codexDesktopStatusQuery.data : undefined
        }
        expanded={expanded[row.tool] ?? false}
        onToggleExpanded={() =>
          setExpanded((prev) => ({
            ...prev,
            [row.tool]: !prev[row.tool],
          }))
        }
        visibility={visibilitySwitch(TOOL_APP_IDS[row.tool])}
      />
    );

  return (
    <>
      <AppsPageHeader
        tools={tools}
        lastChecked={lastChecked}
        updatableCount={updatableCount}
        refetchDesktopStatus={refetchDesktopStatus}
        refetchCodexDesktopStatus={codexDesktopStatusQuery.refetch}
        refetchWorkbuddyStatus={refetchWorkbuddyStatus}
        refreshBaseRuntimes={baseRuntimes.checkForUpdates}
        setShowCommands={setShowCommands}
        setShowUninstallCommands={setShowUninstallCommands}
      />

      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable"
      >
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-6 pb-10 pt-5")}>
          <BaseRuntimesSection
            controller={baseRuntimes}
            forceExpanded={runtimesExpandedRequest}
            focusedRuntimeId={focusedRuntimeId}
          />
          {sections.map((section) => {
            const showInstalledHeader = section.key !== "notInstalled";
            return (
              <section key={section.key} aria-label={section.title}>
                <div className="mb-2 flex items-center justify-between gap-4 px-1">
                  <SectionTitle title={section.title} />
                  {showInstalledHeader && (
                    <div className="flex shrink-0 items-center gap-3 text-caption font-medium text-fg-3">
                      <span>{t("appsPage.columnVersion")}</span>
                      <span
                        aria-hidden="true"
                        className="h-3.5 w-px bg-border/80"
                      />
                      <span className="flex items-center gap-0.5 pe-8">
                        {t("appsPage.columnVisible")}
                        <HelpTip
                          title={t("appsPage.columnVisible")}
                          align="end"
                        >
                          {t("appsPage.visibleHelp")}
                        </HelpTip>
                      </span>
                    </div>
                  )}
                </div>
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
                      <div className="divide-y divide-border/80 overflow-hidden rounded-panel border border-black/[0.07] bg-surface shadow-v7-card dark:border-white/[0.08]">
                        {section.rows.map((row) => (
                          <SortableAppRow key={rowKey(row)} id={rowKey(row)}>
                            {renderRow(row)}
                          </SortableAppRow>
                        ))}
                      </div>
                    </SortableContext>
                  </DndContext>
                ) : (
                  <div className="divide-y divide-border/80 overflow-hidden rounded-panel border border-black/[0.07] bg-surface shadow-v7-card dark:border-white/[0.08]">
                    {section.rows.map(renderRow)}
                  </div>
                )}
              </section>
            );
          })}
        </div>
      </div>

      <AppsPageDialogs
        tools={tools}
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
