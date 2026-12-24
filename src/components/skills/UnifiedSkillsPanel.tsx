import { createPortal } from "react-dom";
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { SkillsIcon } from "@/components/BrandIcons";
import { FileDropOverlay } from "@/components/ui/file-drop-overlay";
import { PageTabs } from "@/components/ui/page-tabs";
import { ManagedProfileNotice } from "@/components/resources/ManagedProfileNotice";
import { useFileDrop } from "@/hooks/useFileDrop";
import { cn } from "@/lib/utils";
import { WORKSPACE_FRAME_CLASS } from "@/lib/layout";
import { SkillsPage } from "./SkillsPage";
import { SkillsView, UnifiedSkillsPanelProps } from "./panel/types";
import { useSkillsPanelState } from "./panel/useSkillsPanelState";
import { useSkillWriteActions } from "./panel/useSkillWriteActions";
import { useSkillTransferActions } from "./panel/useSkillTransferActions";
import {
  SkillsHeaderActions,
  SkillsPanelHeader,
} from "./panel/SkillsPanelHeader";
import { InstalledSkillsView } from "./panel/InstalledSkillsView";
import { InstalledSkillsList } from "./panel/InstalledSkillsList";
import { SkillsPanelDialogs } from "./panel/SkillsPanelDialogs";
/**
 * Skills 资源列表 / Agent Skills 页签：
 * - 传 `agentApp` 时面向当前 Agent（每行直接开关、页内添加自动入库并为当前 Agent 启用）
 * - 传 `libraryOnly` 时作为纯共享资源库，不做跨 Agent 开关矩阵
 */
const UnifiedSkillsPanel: React.FC<UnifiedSkillsPanelProps> = ({
  agentApp,
  libraryOnly = false,
  inHub = false,
  onOpenProfiles,
  initialView = "installed",
  onInteractionBlockedChange,
  onNavigationBlockedChange,
}) => {
  const { t } = useTranslation();
  const state = useSkillsPanelState({
    agentApp,
    libraryOnly,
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
    interactionBlocked,
    showInstalled,
    nInstalled,
    loadOk,
  } = state;
  const { recordEnableFailures } = writes;
  const { isDragging } = useFileDrop({
    enabled: !interactionBlocked,
    onDrop: (paths) => void transfers.handleDropPaths(paths),
  });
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
      size={agentApp || inHub ? "sm" : undefined}
      aria-label={t("skillsPage.viewAria")}
      idPrefix="skills-view"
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
      trailing={
        <div className="flex items-center gap-2">
          <div ref={setTabsTrailingSlot} className="flex items-center" />
          {inHub && (
            <SkillsHeaderActions
              state={state}
              writes={writes}
              transfers={transfers}
              compact
            />
          )}
        </div>
      }
    />
  );

  return (
    <>
      <FileDropOverlay
        visible={isDragging}
        icon={<SkillsIcon size={24} />}
        title={t("skillsPage.fileDrop.title")}
        description={t("skillsPage.fileDrop.description")}
      />
      {!agentApp && !inHub && (
        <SkillsPanelHeader
          state={state}
          writes={writes}
          transfers={transfers}
        />
      )}
      <div
        id={agentApp || inHub ? undefined : "main-content"}
        className={cn(WORKSPACE_FRAME_CLASS, "flex min-h-0 flex-1 flex-col")}
      >
        {agentApp && (
          <ManagedProfileNotice
            app={agentApp}
            onOpenProfiles={onOpenProfiles}
            className="px-6 pt-3 empty:hidden"
          />
        )}
        <div className="shrink-0 px-6 py-1.5">{viewTabs}</div>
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
              libraryOnly={libraryOnly}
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
