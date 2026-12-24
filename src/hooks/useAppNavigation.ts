import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import type { AppMode } from "@/types/proxy";
import type { AppTypeFilter } from "@/types/usage";
import {
  APP_STORAGE_KEY,
  appPageBelongsTo,
  isAppPage,
  sharedFeatureAppOf,
  storeView,
  type GlobalPage,
  type SettingsSection,
  type View,
} from "@/lib/navigation";
import { appHas } from "@/config/appSpecs";
import { orderAppIds } from "@/config/appConfig";
import { hasUnsavedChanges } from "@/lib/unsavedChanges";
import { isMac, isPrimaryMod } from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";
import { setZoom, stepZoom } from "@/lib/interfacePrefs";
import {
  useTrayAppPageSeen,
  useTrayNavigation,
} from "@/hooks/useTrayNavigation";

interface AppNavigationOptions {
  activeApp: AppId;
  setActiveApp: Dispatch<SetStateAction<AppId>>;
  currentView: View;
  setCurrentView: Dispatch<SetStateAction<View>>;
  sidebarVisibleApps: VisibleApps;
  appOrder?: string[];
  firstVisibleApp: AppId | undefined;
  isSettingsPending: boolean;
  isAvailabilityPending: boolean;
  closeProviderPanels: () => void;
  openAddProvider: (mode: AppMode | undefined) => void;
  onToggleShortcuts?: () => void;
}

/** All shell navigation shares the same unsaved-edit and running-operation guards. */
export function useAppNavigation({
  activeApp,
  setActiveApp,
  currentView,
  setCurrentView,
  sidebarVisibleApps,
  appOrder,
  firstVisibleApp,
  isSettingsPending,
  isAvailabilityPending,
  closeProviderPanels,
  openAddProvider,
  onToggleShortcuts,
}: AppNavigationOptions) {
  const sharedFeatureApp = sharedFeatureAppOf(activeApp);
  const activeAppVisible = sidebarVisibleApps[activeApp];
  const [settingsSection, setSettingsSection] =
    useState<SettingsSection>("general");
  // 进设置前停留的页面：设置目录里的「← 返回」回到这里
  const settingsReturnViewRef = useRef<View>("providers");
  const [promptsApp, setPromptsApp] = useState<AppId>(() =>
    appHas(sharedFeatureApp, "prompts") ? sharedFeatureApp : "claude",
  );
  // 托盘里的直连供应商需要路由时，在目标 Agent 页显示确认。
  const [trayNeedsRoute, setTrayNeedsRoute] = useState<{
    app: AppId;
    providerId: string;
    nonce: number;
  } | null>(null);
  const [mcpManagementBusy, setMcpManagementBusy] = useState(false);
  const [skillsNavigationBusy, setSkillsNavigationBusy] = useState(false);
  const [promptNavigationBusy, setPromptNavigationBusy] = useState(false);

  useEffect(() => {
    storeView(currentView);
  }, [currentView]);

  useEffect(() => {
    if (isAppPage(currentView) && !appPageBelongsTo(currentView, activeApp)) {
      setCurrentView("providers");
    }
  }, [activeApp, currentView]);

  const currentViewRef = useRef(currentView);
  const managementBusy =
    mcpManagementBusy || skillsNavigationBusy || promptNavigationBusy;
  const managementBusyRef = useRef(false);
  managementBusyRef.current = managementBusy;

  useEffect(() => {
    currentViewRef.current = currentView;
  }, [currentView]);
  // 整页编辑器里有未保存的修改：先确认，确认放弃后再执行这次导航
  const [pendingLeave, setPendingLeave] = useState<(() => void) | null>(null);
  const confirmLeave = (proceed: () => void) => {
    if (!hasUnsavedChanges()) return false;
    setPendingLeave(() => proceed);
    return true;
  };

  // 探测完成后才调整页面；草稿必须沿用已有离开确认，不能把 A 的编辑器切到 B。
  const hasUnsavedEditor = hasUnsavedChanges();
  const unavailableAppPromptedRef = useRef<AppId | null>(null);
  useEffect(() => {
    if (activeAppVisible || !isAppPage(currentView)) {
      unavailableAppPromptedRef.current = null;
      return;
    }
    if (isSettingsPending || isAvailabilityPending) return;
    const leaveUnavailableApp = () => {
      closeProviderPanels();
      setTrayNeedsRoute(null);
      if (firstVisibleApp) {
        setActiveApp(firstVisibleApp);
        localStorage.setItem(APP_STORAGE_KEY, firstVisibleApp);
        setCurrentView("providers");
      } else {
        setCurrentView("apps");
      }
    };
    if (hasUnsavedEditor) {
      if (unavailableAppPromptedRef.current === activeApp) return;
      unavailableAppPromptedRef.current = activeApp;
    }
    if (!confirmLeave(leaveUnavailableApp)) leaveUnavailableApp();
    // Navigation helpers intentionally stay out: changing pendingLeave must not
    // reopen the confirmation after the user chooses to keep editing.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    activeApp,
    activeAppVisible,
    currentView,
    firstVisibleApp,
    hasUnsavedEditor,
    isAvailabilityPending,
    isSettingsPending,
  ]);

  const openSettings = (section: SettingsSection = "general") => {
    if (managementBusyRef.current) return;
    if (confirmLeave(() => openSettings(section))) return;
    closeProviderPanels();
    if (currentViewRef.current !== "settings") {
      settingsReturnViewRef.current = currentViewRef.current;
    }
    setSettingsSection(section);
    setCurrentView("settings");
  };

  const exitSettings = () => {
    setCurrentView(settingsReturnViewRef.current);
  };

  const selectApp = (app: AppId) => {
    if (managementBusyRef.current) return;
    if (confirmLeave(() => selectApp(app))) return;
    closeProviderPanels();
    if (!sidebarVisibleApps[app]) {
      setTrayNeedsRoute(null);
      setCurrentView("apps");
      return;
    }
    setActiveApp(app);
    localStorage.setItem(APP_STORAGE_KEY, app);
    setCurrentView("providers");
  };

  const openPage = (page: GlobalPage | "settings") => {
    if (page === "settings") {
      openSettings("general");
      return;
    }
    if (managementBusyRef.current) return;
    // 再点当前页不会离开：不弹确认，也不能清掉编辑页的未保存登记
    if (currentViewRef.current === page) return;
    if (confirmLeave(() => openPage(page))) return;
    closeProviderPanels();
    if (page === "prompts" && currentViewRef.current !== "prompts") {
      // 提示词页默认选中侧栏里最后选的那个应用
      setPromptsApp(
        appHas(sharedFeatureApp, "prompts") ? sharedFeatureApp : "claude",
      );
    }
    setCurrentView(page);
  };
  useTrayAppPageSeen(
    currentView === "providers" && sidebarVisibleApps[activeApp]
      ? activeApp
      : null,
  );

  useTrayNavigation((navigation) => {
    const navigate = () => {
      if (navigation.section) {
        openSettings(navigation.section);
        return;
      }
      if (!navigation.app) return;
      selectApp(navigation.app);
      if (managementBusyRef.current || !sidebarVisibleApps[navigation.app])
        return;
      // 托盘先换应用：新应用那格还没报上来，按它实际生效的模式
      if (navigation.intent === "add") openAddProvider(undefined);
      if (navigation.intent === "needsRoute" && navigation.providerId) {
        setTrayNeedsRoute({
          app: navigation.app,
          providerId: navigation.providerId,
          nonce: Date.now(),
        });
      }
    };
    if (managementBusyRef.current || !confirmLeave(navigate)) navigate();
  });

  // 侧栏、⌘K 进用量统计看全部应用；只有应用页 ⋯ 进来时带应用筛选
  const openPageFromNav = (page: GlobalPage | "settings") => {
    if (page === "usage") setUsageAppFilter("all");
    openPage(page);
  };

  const openSettingsRef = useRef(openSettings);
  openSettingsRef.current = openSettings;
  const selectAppRef = useRef(selectApp);
  selectAppRef.current = selectApp;
  const onToggleShortcutsRef = useRef(onToggleShortcuts);
  onToggleShortcutsRef.current = onToggleShortcuts;
  const orderedVisibleAppsRef = useRef<AppId[]>([]);
  orderedVisibleAppsRef.current = orderAppIds(appOrder).filter(
    (app) => sidebarVisibleApps[app],
  );
  const [usageAppFilter, setUsageAppFilter] = useState<AppTypeFilter>("all");

  // 浏览器风格前进/后退导航历史栈
  type HistoryEntry = {
    app: AppId;
    view: View;
    section: SettingsSection;
  };
  const historyRef = useRef<HistoryEntry[]>([
    { app: activeApp, view: currentView, section: settingsSection },
  ]);
  const historyIndexRef = useRef(0);
  const restoringHistoryRef = useRef(false);

  useEffect(() => {
    if (restoringHistoryRef.current) {
      restoringHistoryRef.current = false;
      return;
    }
    const list = historyRef.current;
    const current = list[historyIndexRef.current];
    if (
      current &&
      current.app === activeApp &&
      current.view === currentView &&
      current.section === settingsSection
    ) {
      return;
    }
    const next = [
      ...list.slice(0, historyIndexRef.current + 1),
      { app: activeApp, view: currentView, section: settingsSection },
    ].slice(-30);
    historyRef.current = next;
    historyIndexRef.current = next.length - 1;
  }, [activeApp, currentView, settingsSection]);

  const navigateHistory = (delta: -1 | 1) => {
    if (managementBusyRef.current) return;
    const targetIdx = historyIndexRef.current + delta;
    const target = historyRef.current[targetIdx];
    if (!target) return;
    const apply = () => {
      restoringHistoryRef.current = true;
      historyIndexRef.current = targetIdx;
      closeProviderPanels();
      setActiveApp(target.app);
      localStorage.setItem(APP_STORAGE_KEY, target.app);
      setSettingsSection(target.section);
      setCurrentView(target.view);
    };
    if (!confirmLeave(apply)) apply();
  };
  const navigateHistoryRef = useRef(navigateHistory);
  navigateHistoryRef.current = navigateHistory;

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      const mod = isPrimaryMod(event);
      const mac = isMac();
      if (mod && !event.altKey && event.key === ",") {
        event.preventDefault();
        openSettingsRef.current("general");
        return;
      }
      // 快捷键速查：⌘/ / Ctrl+/（兼容非美式键盘 Slash 物理键位）或非输入态 ?
      if (
        mod &&
        !event.altKey &&
        (event.key === "/" || event.code === "Slash")
      ) {
        event.preventDefault();
        onToggleShortcutsRef.current?.();
        return;
      }
      if (
        !mod &&
        !event.altKey &&
        event.key === "?" &&
        !isTextEditableTarget(event.target) &&
        document.body.style.overflow !== "hidden"
      ) {
        event.preventDefault();
        onToggleShortcutsRef.current?.();
        return;
      }
      // 导航历史前进/后退：macOS ⌘[ / ⌘]，Windows/Linux Alt+← / Alt+→
      if (
        !isTextEditableTarget(event.target) &&
        document.body.style.overflow !== "hidden"
      ) {
        if (
          (mac && event.metaKey && !event.ctrlKey && !event.altKey && event.key === "[") ||
          (!mac && event.altKey && !mod && event.key === "ArrowLeft")
        ) {
          event.preventDefault();
          navigateHistoryRef.current(-1);
          return;
        }
        if (
          (mac && event.metaKey && !event.ctrlKey && !event.altKey && event.key === "]") ||
          (!mac && event.altKey && !mod && event.key === "ArrowRight")
        ) {
          event.preventDefault();
          navigateHistoryRef.current(1);
          return;
        }
      }
      // ⌘1~⌘9 快速切换侧栏前 9 个可见 Agent
      if (
        mod &&
        !event.altKey &&
        !event.shiftKey &&
        event.key >= "1" &&
        event.key <= "9" &&
        !isTextEditableTarget(event.target) &&
        document.body.style.overflow !== "hidden"
      ) {
        const target = orderedVisibleAppsRef.current[Number(event.key) - 1];
        if (target) {
          event.preventDefault();
          selectAppRef.current(target);
          return;
        }
      }
      // 界面缩放：= / +（含小键盘）放大、- 缩小、0 复原，档位见 ZOOM_LEVELS
      if (mod && !event.altKey) {
        if (event.key === "=" || event.key === "+") {
          event.preventDefault();
          stepZoom(1);
          return;
        }
        if (event.key === "-") {
          event.preventDefault();
          stepZoom(-1);
          return;
        }
        if (event.key === "0") {
          event.preventDefault();
          setZoom(1);
          return;
        }
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.body.style.overflow === "hidden") return;
      if (managementBusyRef.current) return;
      if (isTextEditableTarget(event.target)) return;

      const view = currentViewRef.current;
      if (view === "skillsDiscovery") {
        event.preventDefault();
        setCurrentView("skills");
      } else if (view === "settings") {
        event.preventDefault();
        setCurrentView(settingsReturnViewRef.current);
      }
    };

    const handleMouseUp = (event: MouseEvent) => {
      if (document.body.style.overflow === "hidden") return;
      if (event.button === 3) {
        event.preventDefault();
        navigateHistoryRef.current(-1);
      } else if (event.button === 4) {
        event.preventDefault();
        navigateHistoryRef.current(1);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("mouseup", handleMouseUp);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("mouseup", handleMouseUp);
    };
  }, []);

  return {
    settingsSection,
    setSettingsSection,
    promptsApp,
    setPromptsApp,
    trayNeedsRoute,
    setTrayNeedsRoute,
    setMcpManagementBusy,
    setSkillsNavigationBusy,
    setPromptNavigationBusy,
    pendingLeave,
    setPendingLeave,
    hasUnsavedEditor,
    confirmLeave,
    openSettings,
    exitSettings,
    selectApp,
    openPage,
    openPageFromNav,
    usageAppFilter,
    setUsageAppFilter,
  };
}
export type AppNavigation = ReturnType<typeof useAppNavigation>;
