import { createPortal } from "react-dom";
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageTabs } from "@/components/ui/page-tabs";
import { cn } from "@/lib/utils";
import { SkillsPage } from "./SkillsPage";
import { SkillsView, UnifiedSkillsPanelProps } from "./panel/types";
import { useSkillsPanelState } from "./panel/useSkillsPanelState";
import { useSkillWriteActions } from "./panel/useSkillWriteActions";
import { useSkillTransferActions } from "./panel/useSkillTransferActions";
import { SkillsPanelHeader } from "./panel/SkillsPanelHeader";
import { InstalledSkillsView } from "./panel/InstalledSkillsView";
import { InstalledSkillsList } from "./panel/InstalledSkillsList";
import { SkillsPanelDialogs } from "./panel/SkillsPanelDialogs";
/**
 * Skills 资源列表：全局部署和方案引用按需在使用详情中展开。
 * 只显示已安装且启用的应用；Pi 的状态来自后端对 ~/.pi/agent/skills 的目录检查，
 * get_installed_skills 返回前会用这个检查结果覆盖 apps.pi，所以这里显示的不是数据库里的开关。
 */
const UnifiedSkillsPanel: React.FC<UnifiedSkillsPanelProps> = ({
  initialView = "installed",
  onInteractionBlockedChange,
  onNavigationBlockedChange,
}) => {
  const { t } = useTranslation();
  const state = useSkillsPanelState({
    initialView,
    onInteractionBlockedChange,
    onNavigationBlockedChange,
  });
  const writes = useSkillWriteActions(state);
  const transfers = useSkillTransferActions(state, writes);
  const {
    appIds,
    targets,
    setTargets,
    installTo,
    view,
    setView,
    discoverMounted,
    discoverQuery,
    setRepoManagerOpen,
    navigationBlocked,
    showInstalled,
    nInstalled,
    loadOk,
  } = state;
  const { recordEnableFailures } = writes;
  // 「已安装 / 发现」换的是整块内容：页面级导航，用下划线页签（不是分段控件）。
  // 页签行只渲染一份（两段共用，下划线才滑得过去）；各段右侧的控件用 portal 放进 trailing 槽。
  const [tabsTrailingSlot, setTabsTrailingSlot] =
    useState<HTMLDivElement | null>(null);
  const viewTabsTrailing = (owner: SkillsView, trailing: React.ReactNode) =>
    view === owner && tabsTrailingSlot
      ? createPortal(trailing, tabsTrailingSlot)
      : null;
  const viewTabs = (
    <PageTabs<SkillsView>
      aria-label={t("skillsPage.viewAria")}
      idPrefix="skills-view"
      className="h-11"
      value={view}
      onValueChange={(next) => {
        if (next === "discover" && navigationBlocked) return;
        setView(next);
      }}
      items={[
        {
          value: "installed",
          label: loadOk
            ? t("skillsPage.viewInstalledCount", { count: nInstalled })
            : t("skillsPage.viewInstalled"),
        },
        {
          value: "discover",
          label: t("skillsPage.viewDiscover"),
        },
      ]}
      trailing={<div ref={setTabsTrailingSlot} className="flex items-center" />}
    />
  );

  return (
    <>
      <SkillsPanelHeader state={state} writes={writes} transfers={transfers} />
      <div id="main-content" className="flex min-h-0 flex-1 flex-col">
        <div className="shrink-0 px-6 pt-1">{viewTabs}</div>
        {/* 两段打开过就一直挂着，切回来不重新加载；不在看的那段只是隐藏 */}
        {discoverMounted && (
          <div
            className={cn(
              "min-h-0 flex-1 flex-col",
              view === "discover" ? "flex" : "hidden",
            )}
          >
            <SkillsPage
              key={discoverQuery}
              initialQuery={discoverQuery}
              renderViewTabs={(trailing) =>
                viewTabsTrailing("discover", trailing)
              }
              visibleAppIds={appIds}
              installTargets={targets}
              onInstallTargetsChange={setTargets}
              installTo={installTo}
              onShowInstalled={showInstalled}
              onOpenRepoManager={() => setRepoManagerOpen(true)}
              onEnableFailures={recordEnableFailures}
            />
          </div>
        )}
        <InstalledSkillsView
          state={state}
          writes={writes}
          transfers={transfers}
          viewTabsTrailing={viewTabsTrailing}
        >
          <InstalledSkillsList
            state={state}
            writes={writes}
            transfers={transfers}
          />
        </InstalledSkillsView>
      </div>
      <SkillsPanelDialogs state={state} writes={writes} transfers={transfers} />
    </>
  );
};
UnifiedSkillsPanel.displayName = "UnifiedSkillsPanel";
export default UnifiedSkillsPanel;
