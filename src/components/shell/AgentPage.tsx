import {
  lazy,
  startTransition,
  Suspense,
  useEffect,
  useState,
  type Dispatch,
  type SetStateAction,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ExternalLink, Layers, MoreHorizontal, Plus } from "lucide-react";
import { settingsApi, type AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { KNOWN_APP_TYPES, type AppTypeFilter } from "@/types/usage";
import {
  agentPagesFor,
  appPageBelongsTo,
  sharedFeatureAppOf,
  type AppPage,
  type View,
} from "@/lib/navigation";
import { appHas } from "@/config/appSpecs";
import { toast } from "@/lib/toast";
import { showUndoToast } from "@/components/mcp/AppMatrix";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { AgentConnectionStatus } from "@/components/shell/AgentConnectionStatus";
import { AgentProfileBar } from "@/components/profiles/AgentProfileBar";
import { PageSubHeader } from "@/components/ui/page-sub-header";
import {
  ProfileCreateForm,
  type ProfileCreateContext,
  useProfileCreation,
} from "@/components/profiles/ProfileCreateForm";
import {
  ProfileEditPanel,
  type ProfileWorkspaceView,
} from "@/components/profiles/ProfileEditPanel";
import {
  APP_PROFILE_SCOPE,
  hasScopeSnapshot,
} from "@/components/profiles/scope";
import { useProfileLocation } from "@/components/profiles/useProfileLocation";
import {
  SCOPE_RESPONSE_KEY,
  type Profile,
  type ProfileTarget,
} from "@/lib/api/profiles";
import {
  useAddProfileProjectMutation,
  useProfilesQuery,
} from "@/lib/query/profiles";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import type { ProviderWorkspace } from "@/hooks/useProviderWorkspace";
import type { AppNavigation } from "@/hooks/useAppNavigation";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { HoverTip } from "@/components/ui/hover-tip";
import { PageTabs } from "@/components/ui/page-tabs";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

const WorkspaceFilesPanel = lazy(
  () => import("@/components/workspace/WorkspaceFilesPanel"),
);
const EnvPanel = lazy(() => import("@/components/openclaw/EnvPanel"));
const ToolsPanel = lazy(() => import("@/components/openclaw/ToolsPanel"));
const AgentsDefaultsPanel = lazy(
  () => import("@/components/openclaw/AgentsDefaultsPanel"),
);
const HermesMemoryPanel = lazy(
  () => import("@/components/hermes/HermesMemoryPanel"),
);
const HermesMemorySaveButton = lazy(() =>
  import("@/components/hermes/HermesMemoryPanel").then((m) => ({
    default: m.HermesMemorySaveButton,
  })),
);
const UnifiedMcpPanel = lazy(() => import("@/components/mcp/UnifiedMcpPanel"));
const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
const PromptPanel = lazy(() => import("@/components/prompts/PromptPanel"));
const PluginsPage = lazy(() =>
  import("@/components/plugins/PluginsPage").then((m) => ({
    default: m.PluginsPage,
  })),
);
const AgentSettingsPanel = lazy(() =>
  import("@/components/settings/AgentSettingsPanel").then((m) => ({
    default: m.AgentSettingsPanel,
  })),
);

export type OpenClawConfigTab = "env" | "tools" | "agents";

function isProfileWorkspaceView(view: View): view is ProfileWorkspaceView {
  return (
    view === "providers" ||
    view === "agentMcp" ||
    view === "agentSkills" ||
    view === "agentPrompts"
  );
}

interface AgentPageProps {
  activeApp: AppId;
  currentView: View;
  setCurrentView: Dispatch<SetStateAction<View>>;
  visibleApps: VisibleApps;
  workspace: Pick<
    ProviderWorkspace,
    "openclawHealthWarnings" | "modeAppId" | "providers" | "closeProviderPanels"
  > &
    Partial<Pick<ProviderWorkspace, "openAddProvider" | "currentModeView">>;
  navigation: Pick<
    AppNavigation,
    | "openPage"
    | "setUsageAppFilter"
    | "confirmLeave"
    | "setMcpManagementBusy"
    | "setSkillsNavigationBusy"
    | "setPromptNavigationBusy"
  >;
  openclawConfigTab: OpenClawConfigTab;
  setOpenclawConfigTab: Dispatch<SetStateAction<OpenClawConfigTab>>;
  openHermesWebUI: () => Promise<void>;
  children: ReactNode;
}

/** Agent header, local page tabs, and the selected Agent's content. */
export function AgentPage({
  activeApp,
  currentView,
  setCurrentView,
  visibleApps,
  workspace,
  navigation,
  openclawConfigTab,
  setOpenclawConfigTab,
  openHermesWebUI,
  children,
}: AgentPageProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const profileScope = APP_PROFILE_SCOPE[activeApp];
  const profilesQuery = useProfilesQuery(Boolean(profileScope));
  const profileLocation = useProfileLocation(
    profileScope ?? "claude",
    profilesQuery.data?.projects,
  );
  const projectMutation = useAddProfileProjectMutation();
  const [profileSelections, setProfileSelections] = useState<
    Record<string, string | null>
  >({});
  const [profileInteractionBlocked, setProfileInteractionBlocked] =
    useState(false);
  const [profileReviewing, setProfileReviewing] = useState(false);
  const { creating, setCreating, createButtonRef, cancelCreation } =
    useProfileCreation();
  useEffect(() => {
    setCreating(null);
  }, [activeApp, currentView, setCreating]);
  const profileContextReady = !profileScope || Boolean(profilesQuery.data);
  const profileTarget: ProfileTarget =
    profileScope === "claude-desktop"
      ? "global"
      : profileLocation.location.mode;
  const profileSelectionKey = `${activeApp}:${profileTarget}`;
  const appliedProfileId = profileScope
    ? profileTarget === "global"
      ? profilesQuery.data?.current[SCOPE_RESPONSE_KEY[profileScope]]?.id
      : profileLocation.location.project?.deployed[
          profileScope as "claude" | "codex"
        ]?.profileId
    : undefined;
  const requestedProfileId = Object.prototype.hasOwnProperty.call(
    profileSelections,
    profileSelectionKey,
  )
    ? profileSelections[profileSelectionKey]
    : (appliedProfileId ?? null);
  const selectedProfile =
    profileScope && requestedProfileId
      ? profilesQuery.data?.profiles.find(
          (profile) =>
            profile.id === requestedProfileId &&
            profile.target === profileTarget &&
            hasScopeSnapshot(profile, profileScope),
        )
      : undefined;
  const selectedProfileId = selectedProfile?.id ?? null;
  const selectedProjectPath =
    profileTarget === "project"
      ? profileLocation.location.project?.path
      : undefined;
  const hasProfiles = Boolean(profileScope);
  const {
    openclawHealthWarnings,
    modeAppId,
    closeProviderPanels,
    openAddProvider,
    currentModeView,
  } = workspace;
  const {
    openPage,
    setUsageAppFilter,
    confirmLeave,
    setMcpManagementBusy,
    setSkillsNavigationBusy,
    setPromptNavigationBusy,
  } = navigation;
  const isOpenClawView = activeApp === "openclaw";
  const handleHideActiveApp = async () => {
    const targetApp = activeApp;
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
                visibleApps: { ...(latest.visibleApps ?? visibleApps), [targetApp]: true },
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

  // ─── 应用页 ─────────────────────────────────────────────────────────────

  // 应用页 ⋯ →「查看此应用的用量」：带上这个应用的筛选（Claude Desktop 的流量并在 Claude 里）
  const usageAppOf = (app: AppId): AppTypeFilter | null => {
    const type = sharedFeatureAppOf(app);
    return (KNOWN_APP_TYPES as ReadonlyArray<string>).includes(type)
      ? (type as AppTypeFilter)
      : null;
  };
  const activeUsageApp = usageAppOf(activeApp);

  const appMenu = (
    <DropdownMenu>
      <HoverTip content={t("common.more")}>
        <DropdownMenuTrigger asChild>
          <Button
            variant="quiet"
            size="icon-compact"
            className="h-8 w-8"
            aria-label={t("appPage.moreActions", {
              name: APP_DISPLAY_NAME[activeApp],
            })}
          >
            <MoreHorizontal className="h-4 w-4" />
          </Button>
        </DropdownMenuTrigger>
      </HoverTip>
      <DropdownMenuContent align="end" className="min-w-[180px]">
        <DropdownMenuItem onSelect={() => openPage("sessions")}>
          {t("appPage.viewSessions")}
        </DropdownMenuItem>
        {activeUsageApp && (
          <DropdownMenuItem
            onSelect={() => {
              setUsageAppFilter(activeUsageApp);
              openPage("usage");
            }}
          >
            {t("appPage.viewUsage")}
          </DropdownMenuItem>
        )}
        {appPageBelongsTo("agentSettings", activeApp) && (
          <DropdownMenuItem
            onSelect={() => {
              const navigate = () => {
                setProfileReviewing(false);
                setCreating(null);
                closeProviderPanels();
                setCurrentView("agentSettings");
              };
              if (!confirmLeave(navigate)) navigate();
            }}
          >
            {t("appPage.configDirectory")}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onSelect={() => openPage("apps")}>
          {t("appPage.installAndUpgrade")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => void handleHideActiveApp()}>
          {t("appPage.hideFromSidebar")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const appPageName =
    currentView === "workspace"
      ? t("appPage.workspace")
      : currentView === "openclawConfig"
        ? t("appPage.openclawConfig")
        : currentView === "hermesMemory"
          ? t("appPage.memory")
          : undefined;

  const renderAppPageHeader = () => (
    <AppPageHeader
      variant="app"
      icon={<AppGlyph app={activeApp} size={20} badgeClassName="bg-app" />}
      title={APP_DISPLAY_NAME[activeApp]}
      truncateTitle={Boolean(modeAppId)}
      subtitle={
        activeApp === "openclaw" || activeApp === "hermes" || modeAppId
          ? undefined
          : appPageName
      }
      actions={
        <>
          {modeAppId && currentView !== "providers" && (
            <AgentConnectionStatus
              app={modeAppId}
              providers={workspace.providers}
              onOpenProviders={() => navigateToAgentView("providers")}
            />
          )}
          {activeApp === "hermes" && (
            <Button
              variant="quiet"
              size="regular"
              onClick={() => void openHermesWebUI()}
            >
              {t("appPage.webUi")}
              <ExternalLink className="h-3.5 w-3.5" />
            </Button>
          )}
          {currentView === "hermesMemory" && (
            <Suspense fallback={null}>
              <HermesMemorySaveButton />
            </Suspense>
          )}
          {currentView === "providers" &&
            !selectedProfile &&
            profileTarget === "global" &&
            openAddProvider &&
            !appHas(activeApp, "piFamily") && (
              <Button
                type="button"
                variant="solid"
                size="regular"
                onClick={() => openAddProvider(currentModeView)}
              >
                <Plus className="h-4 w-4" strokeWidth={1.75} />
                {t("provider.addProvider")}
              </Button>
            )}
          {appMenu}
        </>
      }
    />
  );

  const agentPages = agentPagesFor(activeApp);
  const globalPages: AppPage[] = agentPages.filter(
    (page) => page === "agentPlugins" || page === "agentSettings",
  );
  const isCodexProjectMode =
    profileScope === "codex" && profileTarget === "project";
  const orderedPages = [
    ...agentPages.filter((page) => !globalPages.includes(page)),
    ...(isCodexProjectMode ? [] : globalPages),
  ];
  useEffect(() => {
    if (
      isCodexProjectMode &&
      (currentView === "agentPlugins" || currentView === "agentSettings")
    ) {
      setCurrentView("providers");
    }
  }, [isCodexProjectMode, currentView, setCurrentView]);
  const pageTabLabel = (page: AppPage): string => {
    switch (page) {
      case "providers":
        return isCodexProjectMode
          ? t("appPage.projectModelsConfig", { defaultValue: "模型与配置" })
          : t("appPage.providers");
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

  const openProfilesTab = hasProfiles
    ? () => {
        const navigate = () => {
          setProfileReviewing(false);
          closeProviderPanels();
          profileLocation.setMode("global");
          setProfileSelections((previous) => ({
            ...previous,
            [`${activeApp}:global`]: profileScope
              ? (profilesQuery.data?.current[SCOPE_RESPONSE_KEY[profileScope]]
                  ?.id ?? null)
              : null,
          }));
          setCurrentView("providers");
        };
        if (!confirmLeave(navigate)) navigate();
      }
    : undefined;

  const navigateToAgentView = (view: AppPage) => {
    if (view === currentView || profileInteractionBlocked) return;
    const navigate = () => {
      setProfileReviewing(false);
      closeProviderPanels();
      startTransition(() => {
        setCurrentView(view);
      });
    };
    if (
      !(
        selectedProfile &&
        isProfileWorkspaceView(currentView) &&
        isProfileWorkspaceView(view)
      ) &&
      confirmLeave(navigate)
    ) {
      return;
    }
    navigate();
  };

  const selectProfileDraft = (profileId: string | null) => {
    if (profileInteractionBlocked) return;
    const select = () => {
      setProfileReviewing(false);
      closeProviderPanels();
      setProfileSelections((previous) => ({
        ...previous,
        [profileSelectionKey]: profileId,
      }));
    };
    if (!confirmLeave(select)) select();
  };

  const guardProfileChange = (action: () => void) => {
    if (!confirmLeave(action)) action();
  };

  const changeProfileTarget = (target: ProfileTarget) => {
    if (profileInteractionBlocked) return;
    const change = () => {
      setProfileReviewing(false);
      closeProviderPanels();
      profileLocation.setMode(target);
      setProfileSelections((previous) => {
        const next = { ...previous };
        delete next[`${activeApp}:${target}`];
        return next;
      });
    };
    if (!confirmLeave(change)) change();
  };

  const selectProfileProject = (path: string) => {
    if (profileInteractionBlocked) return;
    const select = () => {
      setProfileReviewing(false);
      closeProviderPanels();
      profileLocation.selectProject(path);
    };
    if (!confirmLeave(select)) select();
  };

  const addProfileProject = async () => {
    try {
      const path = await settingsApi.pickDirectory();
      if (path === null) return;
      projectMutation.mutate(path, {
        onSuccess: () => selectProfileProject(path),
      });
    } catch (error) {
      toast.error(
        t("profiles.projectPath.pickFailed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    }
  };

  const selectCreatedProfile = (profile: Profile, projectPath?: string) => {
    const target = profile.target;
    setCreating(null);
    setProfileReviewing(false);
    if (target === "project" && projectPath) {
      profileLocation.selectProject(projectPath);
    } else {
      profileLocation.setMode(target);
    }
    setProfileSelections((previous) => ({
      ...previous,
      [`${activeApp}:${target}`]: profile.id,
    }));
    closeProviderPanels();
    if (!isProfileWorkspaceView(currentView)) setCurrentView("providers");
  };

  const startProfileCreation = (context: ProfileCreateContext) => {
    setProfileReviewing(false);
    closeProviderPanels();
    setCreating(context);
  };

  if (creating && creating.scope === profileScope) {
    return (
      <>
        {renderAppPageHeader()}
        <div
          id="main-content"
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          <div className={cn(WORKSPACE_CONTAINER_CLASS, "py-5")}>
            <ProfileCreateForm
              {...creating}
              onClose={cancelCreation}
              onCreated={selectCreatedProfile}
            />
          </div>
        </div>
      </>
    );
  }

  const selectCopiedProfile = (profile: Profile) => {
    const select = () => {
      setProfileReviewing(false);
      profileLocation.setMode(profile.target);
      setProfileSelections((previous) => ({
        ...previous,
        [`${activeApp}:${profile.target}`]: profile.id,
      }));
      closeProviderPanels();
    };
    if (!confirmLeave(select)) select();
  };

  const clearDeletedProfile = (profile: Profile) => {
    setProfileReviewing(false);
    setProfileSelections((previous) => ({
      ...previous,
      [`${activeApp}:${profile.target}`]: null,
    }));
  };

  const renderAppSegments = () => {
    if (agentPages.length <= 1) return null;
    const activeTab: AppPage = agentPages.includes(currentView as AppPage)
      ? (currentView as AppPage)
      : "providers";
    return (
      <PageSubHeader>
        <PageTabs<AppPage>
          aria-label={APP_DISPLAY_NAME[activeApp]}
          idPrefix="agent-configuration"
          controls="main-content"
          value={activeTab}
          onValueChange={navigateToAgentView}
          items={orderedPages.map((page) => {
            const isGlobalOnlyPage =
              hasProfiles &&
              (page === "agentPlugins" || page === "agentSettings");
            return {
              value: page,
              dividerBefore: isGlobalOnlyPage && page === globalPages[0],
              label: (
                <span
                  title={
                    isGlobalOnlyPage
                      ? t("agentWorkspace.globalOnlyHint")
                      : hasProfiles
                        ? t("agentWorkspace.profileResourcesHint")
                        : undefined
                  }
                >
                  {pageTabLabel(page)}
                </span>
              ),
            };
          })}
        />
      </PageSubHeader>
    );
  };

  const navigateToProfileProvider = () => {
    closeProviderPanels();
    setCurrentView("providers");
  };

  const profileWorkspaceView =
    profileContextReady &&
    profileScope &&
    isProfileWorkspaceView(currentView) &&
    (selectedProfile || profileTarget === "project")
      ? currentView
      : undefined;
  const renderProfileWorkspace = (view: ProfileWorkspaceView) => (
    <div
      id="main-content"
      role="tabpanel"
      aria-labelledby={`agent-configuration-${view}`}
      className="flex min-h-0 flex-1 flex-col"
    >
      {selectedProfile && profileScope ? (
        <ProfileEditPanel
          key={`${activeApp}:${profileTarget}:${selectedProfile.id}:${selectedProjectPath ?? ""}`}
          profile={selectedProfile}
          scope={profileScope}
          projectPath={selectedProjectPath}
          deploymentDisabled={
            profileTarget === "project" &&
            profileLocation.location.project?.available === false
          }
          workspaceView={view}
          onInteractionBlockedChange={setProfileInteractionBlocked}
          onWorkspaceReviewChange={setProfileReviewing}
          onWorkspaceNavigate={navigateToProfileProvider}
          onClose={() => selectProfileDraft(null)}
        />
      ) : (
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "py-6")}>
          <EmptyState
            variant="dashed"
            icon={<Layers className="h-5 w-5" strokeWidth={1.6} />}
            title={t("profiles.context.projectProfileRequired")}
          />
        </div>
      )}
    </div>
  );

  const body = (() => {
    if (
      profileScope &&
      isProfileWorkspaceView(currentView) &&
      !profileContextReady
    ) {
      return (
        <div id="main-content" className="min-h-0 flex-1 overflow-y-auto">
          <div
            role={profilesQuery.isError ? "alert" : "status"}
            className={cn(
              WORKSPACE_CONTAINER_CLASS,
              "flex items-center gap-3 py-4 text-sm text-fg-2",
            )}
          >
            {t(
              profilesQuery.isError ? "profiles.loadFailed" : "common.loading",
            )}
            {profilesQuery.isError && (
              <Button
                variant="outline"
                size="sm"
                onClick={() => void profilesQuery.refetch()}
              >
                {t("common.retry")}
              </Button>
            )}
          </div>
        </div>
      );
    }
    if (profileWorkspaceView)
      return renderProfileWorkspace(profileWorkspaceView);
    switch (currentView) {
      case "agentMcp":
        if (!appHas(activeApp, "mcp")) return children;
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-agentMcp"
            className="flex min-h-0 flex-1 flex-col"
          >
            <UnifiedMcpPanel
              key={activeApp}
              agentApp={activeApp}
              onOpenProfiles={openProfilesTab}
              onInteractionBlockedChange={setMcpManagementBusy}
            />
          </div>
        );
      case "agentSkills":
        if (!appHas(activeApp, "skills")) return children;
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-agentSkills"
            className="flex min-h-0 flex-1 flex-col"
          >
            <UnifiedSkillsPanel
              key={activeApp}
              agentApp={activeApp}
              onOpenProfiles={openProfilesTab}
              onNavigationBlockedChange={setSkillsNavigationBusy}
            />
          </div>
        );
      case "agentPrompts":
        if (!appHas(activeApp, "prompts")) return children;
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-agentPrompts"
            className="flex min-h-0 flex-1 flex-col"
          >
            <PromptPanel
              key={activeApp}
              agentApp={activeApp}
              appId={activeApp}
              apps={[activeApp]}
              onAppChange={() => {}}
              onOpenProfiles={openProfilesTab}
              onNavigationBlockedChange={setPromptNavigationBusy}
            />
          </div>
        );
      case "agentPlugins":
        if (!appHas(activeApp, "plugins")) return children;
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-agentPlugins"
            className="flex min-h-0 flex-1 flex-col"
          >
            <PluginsPage
              key={activeApp}
              embedded
              apps={[activeApp]}
              initialApp={activeApp}
            />
          </div>
        );
      case "workspace":
        return <WorkspaceFilesPanel />;
      case "openclawConfig":
        return (
          <>
            {/* 二级页签：小一号、不画整行底线，挂在一级页签下面 */}
            <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 pt-1")}>
              <PageTabs
                size="sm"
                aria-label={t("appPage.openclawConfig")}
                idPrefix="openclaw-config"
                controls="main-content"
                value={openclawConfigTab}
                onValueChange={setOpenclawConfigTab}
                items={[
                  { value: "env", label: t("openclaw.env.title") },
                  { value: "tools", label: t("openclaw.tools.title") },
                  { value: "agents", label: t("openclaw.agents.title") },
                ]}
              />
            </div>
            <div
              id="main-content"
              role="tabpanel"
              aria-labelledby={`openclaw-config-${openclawConfigTab}`}
              className="min-h-0 flex-1 overflow-y-auto scroll-stable"
            >
              {openclawConfigTab === "env" ? (
                <EnvPanel />
              ) : openclawConfigTab === "tools" ? (
                <ToolsPanel />
              ) : (
                <AgentsDefaultsPanel />
              )}
            </div>
          </>
        );
      case "hermesMemory":
        return (
          <div
            id="main-content"
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
          >
            <HermesMemoryPanel onOpenWebUI={openHermesWebUI} />
          </div>
        );
      case "agentSettings":
        if (!appPageBelongsTo("agentSettings", activeApp)) return children;
        return (
          <div
            id="main-content"
            role="tabpanel"
            aria-labelledby="agent-configuration-agentSettings"
            className="min-h-0 flex-1 overflow-y-auto scroll-stable"
          >
            <AgentSettingsPanel key={activeApp} app={activeApp} />
          </div>
        );
      default:
        return children;
    }
  })();

  return (
    <>
      {renderAppPageHeader()}
      <AgentProfileBar
        activeApp={activeApp}
        providers={workspace.providers}
        target={profileTarget}
        selectedProfileId={selectedProfileId}
        selectedProjectPath={selectedProjectPath}
        selectionDisabled={profileInteractionBlocked || !profileContextReady}
        deploymentDisabled={
          profileTarget === "project" &&
          profileLocation.location.project?.available === false
        }
        showDeploymentAction={Boolean(profileWorkspaceView && selectedProfile)}
        workspaceReviewing={profileReviewing}
        onTargetChange={changeProfileTarget}
        onSelectProfile={selectProfileDraft}
        onSelectProject={selectProfileProject}
        onAddProject={addProfileProject}
        onCreateProfile={startProfileCreation}
        createButtonRef={createButtonRef}
        onProfileCopied={selectCopiedProfile}
        onProfileDeleted={clearDeletedProfile}
        onBeforeProfileChange={guardProfileChange}
        projectAdding={projectMutation.isPending}
      />
      {!hasProfiles && (
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 pt-1.5")}>
          <div
            role="region"
            aria-label={t("agentWorkspace.globalConfig")}
            title={t("agentWorkspace.globalConfigHint")}
            className="flex min-h-8 flex-wrap items-center gap-2 rounded-[9px] border border-border/55 bg-subtle/45 px-2.5 py-1 text-body dark:border-white/[0.06]"
          >
            <span className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
              <Layers className="h-3.5 w-3.5" aria-hidden="true" />
              {t("agentWorkspace.globalConfig")}
            </span>
            <span className="inline-flex items-center gap-1.5 text-caption text-fg-2">
              <span
                aria-hidden="true"
                className="h-1.5 w-1.5 shrink-0 rounded-full bg-success"
              />
              {t("profiles.context.liveGlobal")}
            </span>
          </div>
        </div>
      )}
      {renderAppSegments()}
      {hasProfiles &&
        (Boolean(selectedProfile) || profileTarget === "project") &&
        (currentView === "agentPlugins" || currentView === "agentSettings") && (
          <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 pt-3")}>
            <p className="rounded-control bg-subtle px-3 py-2 text-caption text-fg-2">
              {t("agentWorkspace.globalOnlyHint")}
            </p>
          </div>
        )}
      {isOpenClawView && openclawHealthWarnings.length > 0 && (
        <OpenClawHealthBanner warnings={openclawHealthWarnings} />
      )}
      <Suspense
        fallback={
          <div
            role="status"
            className={cn(
              WORKSPACE_CONTAINER_CLASS,
              "py-4 text-caption text-fg-3",
            )}
          >
            {t("common.loading")}
          </div>
        }
      >
        {body}
      </Suspense>
    </>
  );
}
