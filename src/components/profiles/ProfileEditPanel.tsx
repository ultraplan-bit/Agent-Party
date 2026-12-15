import { lazy, Suspense, useEffect, useId, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useUnsavedChanges } from "@/lib/unsavedChanges";
import { parse as parseToml } from "smol-toml";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";

import { Button } from "@/components/ui/button";
import { PageTabs } from "@/components/ui/page-tabs";
import { ProfileReviewSection } from "./sections/ProfileReviewSection";
import { agentPreferenceFields } from "./profileNativeConfig";
import {
  ProjectProfileDeploymentNotice,
  useProjectProfileDeployment,
} from "./ProjectProfileDeployment";
import { ProfileBehaviorSection } from "./sections/ProfileBehaviorSection";
import { ProfileInstructionsSection } from "./sections/ProfileInstructionsSection";
import { ProfileModelsSection } from "./sections/ProfileModelsSection";
import { ProfileResourcesSection } from "./sections/ProfileResourcesSection";
import { providersApi, promptsApi } from "@/lib/api";
import { useUpdateProviderMutation } from "@/lib/query/mutations";
import { promptKeys } from "@/lib/query/prompts";
import { useAllMcpServers } from "@/hooks/useMcp";
import { useInstalledSkills } from "@/hooks/useSkills";
import {
  useApplyProfileMutation,
  useSaveProfileConfigMutation,
} from "@/lib/query/profiles";
import type { Profile, ProfileConfig, ProfileScope } from "@/lib/api/profiles";
import { profilesApi } from "@/lib/api/profiles";
import type { Prompt } from "@/lib/api/prompts";
import type { InstalledSkill } from "@/lib/api/skills";
import type { McpServersMap, Provider } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  applyProviderModelDefaults,
  providerModelDefaults,
} from "./ProfileModelFields";

const EditProviderDialog = lazy(() =>
  import("@/components/providers/EditProviderDialog").then((m) => ({
    default: m.EditProviderDialog,
  })),
);
const ProjectProviderEditor = lazy(() => import("./ProjectProviderEditor"));
const ProfileAddProvider = lazy(() => import("./ProfileAddProvider"));

export type ProfileWorkspaceView =
  | "providers"
  | "agentMcp"
  | "agentSkills"
  | "agentPrompts";

interface ProfileEditPanelProps {
  profile: Profile;
  scope: ProfileScope;
  projectPath?: string;
  deploymentDisabled?: boolean;
  initialProjectConnection?: "direct";
  initialTab?: "models" | "behavior" | "resources" | "instructions" | "review";
  workspaceView?: ProfileWorkspaceView;
  onInteractionBlockedChange?: (blocked: boolean) => void;
  onWorkspaceReviewChange?: (reviewing: boolean) => void;
  onWorkspaceNavigate?: (view: ProfileWorkspaceView) => void;
  onClose: () => void;
}

export function ProfileEditPanel({
  profile,
  scope,
  projectPath,
  deploymentDisabled = false,
  initialProjectConnection,
  initialTab,
  workspaceView,
  onInteractionBlockedChange,
  onWorkspaceReviewChange,
  onWorkspaceNavigate,
  onClose,
}: ProfileEditPanelProps) {
  const { t } = useTranslation();
  const providers = useQuery({
    networkMode: "always",
    queryKey: ["providers", scope, "profile-editor"],
    queryFn: () => providersApi.getAll(scope),
  });
  const mcp = useAllMcpServers();
  const skills = useInstalledSkills();
  const prompts = useQuery({
    networkMode: "always",
    queryKey: promptKeys.list(),
    queryFn: () => promptsApi.getPrompts(),
    enabled: scope !== "claude-desktop",
  });
  const required =
    scope === "claude-desktop"
      ? [providers]
      : [providers, mcp, skills, prompts];
  const failed = required.find(
    (query) => query.isError && query.data === undefined,
  );
  const loading = required.some(
    (query) => query.data === undefined && query.isPending,
  );

  if (!failed && !loading) {
    return (
      <ProfileEditForm
        key={`${profile.id}:${scope}`}
        profile={profile}
        scope={scope}
        projectPath={projectPath}
        deploymentDisabled={deploymentDisabled}
        initialProjectConnection={initialProjectConnection}
        initialTab={initialTab}
        workspaceView={workspaceView}
        onInteractionBlockedChange={onInteractionBlockedChange}
        onWorkspaceReviewChange={onWorkspaceReviewChange}
        onWorkspaceNavigate={onWorkspaceNavigate}
        onClose={onClose}
        providers={providers.data ?? {}}
        mcp={mcp.data ?? {}}
        skills={skills.data ?? []}
        prompts={prompts.data ?? {}}
      />
    );
  }
  const message = (
    <div className="py-5" role={failed ? "alert" : "status"}>
      {failed
        ? t("profiles.editor.loadFailed", {
            detail: extractErrorMessage(failed.error),
          })
        : t("common.loading")}
    </div>
  );
  if (workspaceView) {
    return (
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-8 pt-4">
        {message}
        {failed && (
          <Button
            onClick={() => {
              void Promise.all(required.map((query) => query.refetch()));
            }}
          >
            {t("common.retry")}
          </Button>
        )}
      </div>
    );
  }
  return (
    <FullScreenPanel
      isOpen
      title={t("profiles.editor.title")}
      subtitle={t("profiles.editor.description")}
      onClose={onClose}
      contentClassName="mx-auto max-w-3xl"
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          {failed && (
            <Button
              onClick={() => {
                void Promise.all(required.map((query) => query.refetch()));
              }}
            >
              {t("common.retry")}
            </Button>
          )}
        </>
      }
    >
      {message}
    </FullScreenPanel>
  );
}

function ProfileEditForm({
  profile,
  scope,
  projectPath,
  deploymentDisabled = false,
  initialProjectConnection,
  initialTab = "models",
  workspaceView,
  onInteractionBlockedChange,
  onWorkspaceReviewChange,
  onWorkspaceNavigate,
  onClose,
  providers,
  mcp,
  skills,
  prompts,
}: ProfileEditPanelProps & {
  providers: Record<string, Provider>;
  mcp: McpServersMap;
  skills: InstalledSkill[];
  prompts: Record<string, Prompt>;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const id = useId();
  const project = profile.target === "project";
  const saving = useRef(false);
  const providerSelect = useRef<HTMLSelectElement>(null);
  const updateProvider = useUpdateProviderMutation(scope, { notify: false });
  const [editingProvider, setEditingProvider] = useState<Provider | null>(null);
  const [providerSearch, setProviderSearch] = useState<string | null>(null);
  const [addingProvider, setAddingProvider] = useState(false);
  const [creatingProjectProvider, setCreatingProjectProvider] = useState(false);
  const [projectDraft, setProjectDraft] = useState<Provider>();
  const projectEditing =
    project && (creatingProjectProvider || Boolean(editingProvider));
  const [focusProjectProvider, setFocusProjectProvider] = useState(false);
  const [workspaceReviewView, setWorkspaceReviewView] =
    useState<ProfileWorkspaceView | null>(null);
  const setWorkspaceReview = (view: ProfileWorkspaceView | null) => {
    setWorkspaceReviewView(view);
  };
  const unsupportedLegacyResources =
    scope !== "claude-desktop" &&
    (profile.payload.mcp[scope] === null ||
      profile.payload.skills[scope] === null ||
      profile.payload.prompts[scope] === null);
  const connectionStatus = useQuery({
    queryKey: ["profile-connection", projectPath ?? null],
    queryFn: () => profilesApi.getConnectionStatus(projectPath),
    enabled: project && scope === "claude",
    retry: false,
    networkMode: "always",
  });
  const mutation = useSaveProfileConfigMutation();
  const applyMutation = useApplyProfileMutation();
  const deployment = useProjectProfileDeployment(
    scope,
    !deploymentDisabled,
    () => {
      if (workspaceView) setWorkspaceReview(null);
      else onClose();
    },
  );
  const [resourceDialogOpen, setResourceDialogOpen] = useState(false);
  const [promptDialogOpen, setPromptDialogOpen] = useState(false);
  const childOpen =
    Boolean(editingProvider) ||
    creatingProjectProvider ||
    addingProvider ||
    resourceDialogOpen ||
    promptDialogOpen;
  const deploying =
    deployment.isPending ||
    Boolean(deployment.pendingDeploy || deployment.pendingConnection);
  const busy = mutation.isPending || applyMutation.isPending || deploying;
  const [name, setName] = useState(profile.name);
  const [tab, setTab] = useState<
    "models" | "behavior" | "resources" | "instructions" | "review"
  >(initialTab);
  const workspaceReview = Boolean(
    workspaceView && workspaceReviewView === workspaceView,
  );
  const activeTab = workspaceView
    ? workspaceReview
      ? "review"
      : workspaceView === "providers"
        ? "models"
        : workspaceView === "agentPrompts"
          ? "instructions"
          : "resources"
    : tab;
  useEffect(() => {
    setWorkspaceReview(null);
  }, [workspaceView]);
  const [resourceSearch, setResourceSearch] = useState("");
  const savedProviderId = profile.payload.providers[scope] ?? null;
  const savedDirect =
    project &&
    scope === "claude" &&
    profile.payload.claudeProjectConnection === "direct";
  const privateConnection = useQuery({
    queryKey: ["project-provider", profile.id, savedProviderId],
    queryFn: () => profilesApi.getProjectProvider(profile.id),
    enabled: savedDirect && Boolean(savedProviderId),
    networkMode: "always",
    retry: false,
    gcTime: 0,
  });
  const savedProvider = savedDirect
    ? privateConnection.data?.id === savedProviderId
      ? privateConnection.data
      : undefined
    : providers[savedProviderId ?? ""];
  const buildProfileConfig = (): ProfileConfig => {
    const defaults = providerModelDefaults(savedProvider, scope);
    return {
      providerId: savedProviderId,
      ...(project && scope === "claude"
        ? {
            claudeProjectConnection:
              profile.payload.claudeProjectConnection ?? "inherit",
          }
        : {}),
      model: profile.payload.models?.[scope] ?? defaults.model,
      modelSettings:
        profile.payload.modelSettings?.[scope] ?? defaults.modelSettings,
      modelCatalog:
        profile.payload.modelCatalog?.[scope] ?? defaults.modelCatalog,
      nativeConfig: profile.payload.nativeConfig?.[scope],
      mcpIds: [...(profile.payload.mcp[scope] ?? [])],
      skillIds: [...(profile.payload.skills[scope] ?? [])],
      promptId: profile.payload.prompts[scope] || null,
    };
  };
  const [config, setConfig] = useState<ProfileConfig>(buildProfileConfig);
  const [error, setError] = useState("");
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const serializeDraft = (draftName: string, draftConfig: ProfileConfig) =>
    JSON.stringify({
      name: draftName,
      ...draftConfig,
      mcpIds: [...draftConfig.mcpIds].sort(),
      skillIds: [...draftConfig.skillIds].sort(),
      modelSettings: Object.fromEntries(
        Object.entries(draftConfig.modelSettings)
          .filter(([, value]) => value !== "")
          .sort(([a], [b]) => a.localeCompare(b)),
      ),
    });
  const selectedProjectDraft =
    config.claudeProjectConnection === "direct" &&
    projectDraft?.id === config.providerId
      ? projectDraft
      : undefined;
  const draft = serializeDraft(name, config);
  const initialDraft = useRef(draft);
  // A private address/key edit keeps the same provider ID. Credentials stay out of the serialized profile.
  const dirty = draft !== initialDraft.current || Boolean(selectedProjectDraft);
  const savedDraft = useRef(config);
  const syncDraft = (savedName: string, savedConfig: ProfileConfig) => {
    savedDraft.current = savedConfig;
    initialDraft.current = serializeDraft(savedName, savedConfig);
    setName(savedName);
    setConfig(savedConfig);
  };
  useUnsavedChanges(dirty, () => {
    syncDraft(profile.name, buildProfileConfig());
    setProjectDraft(undefined);
    setWorkspaceReview(null);
  });
  useEffect(() => {
    if (dirty || saving.current) return;
    syncDraft(profile.name, buildProfileConfig());
  }, [profile.name, profile.payload, savedProvider, scope, project]);
  const requestClose = () => {
    if (saving.current || busy || confirmDiscard || childOpen) return;
    if (dirty) setConfirmDiscard(true);
    else onClose();
  };
  const projectDirect =
    project &&
    scope === "claude" &&
    config.claudeProjectConnection === "direct";
  const privateProvider =
    projectDraft ?? (savedDirect ? savedProvider : undefined);
  const provider =
    projectDirect && privateProvider?.id === config.providerId
      ? privateProvider
      : savedDirect && savedProviderId === config.providerId
        ? undefined
        : providers[config.providerId ?? ""];
  const loadingProvider =
    projectDirect &&
    config.providerId === savedProviderId &&
    savedDirect &&
    Boolean(savedProviderId) &&
    privateConnection.isPending;
  const missingProjectProvider = projectDirect && !provider;
  const closeProjectEditor = () => {
    setCreatingProjectProvider(false);
    setEditingProvider(null);
  };
  const checkingConnection =
    connectionStatus.isPending && !connectionStatus.data;
  useEffect(() => {
    if (
      project &&
      scope === "claude" &&
      initialProjectConnection === "direct"
    ) {
      setConfig((current) => ({
        ...current,
        claudeProjectConnection: "direct",
      }));
      providerSelect.current?.focus();
    }
  }, [initialProjectConnection, project, scope]);
  useEffect(() => {
    if (focusProjectProvider && activeTab === "models") {
      providerSelect.current?.focus();
      setFocusProjectProvider(false);
    }
  }, [activeTab, focusProjectProvider]);
  const navigateToModels = () => {
    setWorkspaceReview(null);
    setTab("models");
    onWorkspaceNavigate?.("providers");
  };
  const chooseProjectProvider = () => {
    setConfig((current) => ({ ...current, claudeProjectConnection: "direct" }));
    navigateToModels();
    setFocusProjectProvider(true);
  };
  const catalogRows = Array.isArray(config.modelCatalog?.models)
    ? config.modelCatalog.models
    : [];
  const invalidModel =
    scope === "codex" &&
    catalogRows.some(
      (row) => !row || typeof row.model !== "string" || !row.model.trim(),
    );
  let nativeError = "";
  if (config.nativeConfig?.trim()) {
    try {
      const parsed =
        scope === "codex"
          ? parseToml(config.nativeConfig)
          : JSON.parse(config.nativeConfig);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        nativeError = t("profiles.editor.nativeObjectRequired");
      } else {
        const fields = agentPreferenceFields(scope, parsed);
        if (fields.length) {
          nativeError = t("profiles.editor.agentPreferenceError", {
            fields: fields.join(", "),
          });
        }
      }
    } catch (failure) {
      nativeError = extractErrorMessage(failure);
    }
  }
  const save = async (apply = false) => {
    if (
      !name.trim() ||
      saving.current ||
      busy ||
      childOpen ||
      unsupportedLegacyResources ||
      invalidModel ||
      missingProjectProvider ||
      nativeError
    )
      return;
    saving.current = true;
    setError("");
    try {
      const savedName = name.trim();
      const savedConfig = {
        ...config,
        model: config.model.trim(),
        modelSettings: Object.fromEntries(
          Object.entries(config.modelSettings).map(([key, value]) => [
            key,
            value.trim(),
          ]),
        ),
      };
      const saved = await mutation.mutateAsync({
        id: profile.id,
        scope,
        name: savedName,
        config: savedConfig,
        ...(selectedProjectDraft
          ? { projectProvider: selectedProjectDraft }
          : {}),
      });
      const storedId = saved?.payload?.providers[scope];
      syncDraft(savedName, {
        ...savedConfig,
        providerId: storedId === undefined ? savedConfig.providerId : storedId,
      });
      setProjectDraft(undefined);
      if (projectDirect && selectedProjectDraft && storedId) {
        queryClient.setQueryData(["project-provider", profile.id, storedId], {
          ...selectedProjectDraft,
          id: storedId,
        });
      }
      if (apply && project && projectPath) {
        await deployment.deployToProject(profile.id, projectPath);
        return;
      }
      if (apply && !project) {
        try {
          await applyMutation.mutateAsync({ id: profile.id, scope });
        } catch (failure) {
          setError(
            t("profiles.editor.savedApplyFailed", {
              detail: extractErrorMessage(failure),
            }),
          );
          return;
        }
      }
      if (workspaceView) setWorkspaceReview(null);
      else onClose();
    } catch (failure) {
      setError(extractErrorMessage(failure) || t("common.unknown"));
    } finally {
      saving.current = false;
    }
  };
  const toggleResource = (
    key: "mcpIds" | "skillIds",
    resourceId: string,
    checked: boolean,
  ) => {
    setConfig((current) => ({
      ...current,
      [key]: checked
        ? [...new Set([...current[key], resourceId])]
        : current[key].filter((selected) => selected !== resourceId),
    }));
  };
  const resources = [
    {
      key: "mcpIds" as const,
      kind: "mcp" as const,
      label: t("profiles.editor.mcp"),
      available: Object.values(mcp),
    },
    {
      key: "skillIds" as const,
      kind: "skills" as const,
      label: t("profiles.editor.skills"),
      available: skills,
    },
  ];
  const visibleResources =
    workspaceView === "agentMcp"
      ? resources.slice(0, 1)
      : workspaceView === "agentSkills"
        ? resources.slice(1)
        : resources;
  const originalPromptId = profile.payload.prompts[scope];
  const missingPromptId = [config.promptId, originalPromptId].find(
    (promptId) => promptId && !prompts[promptId],
  );
  const missingPromptName = missingPromptId
    ? profile.payload.resourceNames?.[scope]?.prompts?.[missingPromptId]
    : undefined;
  const selectedPrompt = config.promptId ? prompts[config.promptId] : undefined;
  const selectClass =
    "h-10 w-full rounded-control border border-border bg-surface px-3 text-sm text-fg-1";
  const invalid =
    !name.trim() ||
    busy ||
    childOpen ||
    unsupportedLegacyResources ||
    invalidModel ||
    missingProjectProvider ||
    Boolean(nativeError);
  useEffect(() => {
    onInteractionBlockedChange?.(
      Boolean(
        workspaceView && (busy || childOpen || (workspaceReview && invalid)),
      ),
    );
    return () => onInteractionBlockedChange?.(false);
  }, [
    busy,
    childOpen,
    invalid,
    onInteractionBlockedChange,
    workspaceReview,
    workspaceView,
  ]);
  useEffect(() => {
    onWorkspaceReviewChange?.(workspaceReview);
    return () => onWorkspaceReviewChange?.(false);
  }, [onWorkspaceReviewChange, workspaceReview]);
  const canWriteTarget = !project || Boolean(projectPath);
  const draftStatus = (
    <span
      role="status"
      className={`text-xs ${dirty ? "text-warning-text" : "text-fg-2"}`}
    >
      {t("profiles.context.editingLabel")} ·{" "}
      {t(dirty ? "profiles.editor.unsavedDraft" : "profiles.editor.savedDraft")}
    </span>
  );
  return (
    <>
      <FullScreenPanel
        isOpen={!workspaceView}
        inline={Boolean(workspaceView)}
        title={t("profiles.editor.title")}
        subtitle={profile.name}
        onClose={requestClose}
        contentClassName={
          addingProvider ? "mx-auto h-full max-w-6xl p-0" : "mx-auto max-w-6xl"
        }
        footer={
          addingProvider ? null : workspaceView ? (
            <>
              <span className="mr-auto hidden text-xs text-fg-2 sm:block">
                {t(
                  project
                    ? "profiles.editor.projectSaveHint"
                    : "profiles.editor.globalSaveHint",
                )}
              </span>
              {workspaceReview && (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy || childOpen}
                  onClick={() => setWorkspaceReview(null)}
                >
                  {t("common.back")}
                </Button>
              )}
              <Button
                type="button"
                variant="outline"
                onClick={() => void save()}
                disabled={invalid}
              >
                {t("common.save")}
              </Button>
            </>
          ) : (
            <>
              <span className="mr-auto hidden text-xs text-fg-2 sm:block">
                {t(
                  project
                    ? "profiles.editor.projectSaveHint"
                    : "profiles.editor.globalSaveHint",
                )}
              </span>
              <Button
                type="button"
                variant="outline"
                disabled={busy || childOpen}
                onClick={onClose}
              >
                {t("common.cancel")}
              </Button>
              <Button
                type="button"
                variant={canWriteTarget ? "outline" : "default"}
                onClick={() => void save()}
                disabled={invalid}
              >
                {t("common.save")}
              </Button>
              {canWriteTarget && (
                <Button
                  type="button"
                  disabled={invalid || (project && deploymentDisabled)}
                  onClick={() =>
                    tab === "review" ? void save(true) : setTab("review")
                  }
                >
                  {busy
                    ? t("common.saving")
                    : t(
                        tab === "review"
                          ? project
                            ? "profiles.editor.saveAndDeploy"
                            : "profiles.editor.saveAndApply"
                          : project
                            ? "profiles.editor.reviewAndDeploy"
                            : "profiles.editor.reviewAndApply",
                      )}
                </Button>
              )}
            </>
          )
        }
      >
        {confirmDiscard && (
          <div
            role="alert"
            className="mb-3 flex flex-wrap items-center gap-2 rounded-control border border-border bg-subtle p-3 text-sm"
          >
            <span className="me-auto">{t("common.unsavedLeaveMessage")}</span>
            <Button
              type="button"
              autoFocus
              variant="outline"
              onClick={() => setConfirmDiscard(false)}
            >
              {t("common.unsavedLeaveCancel")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              onClick={() => {
                setConfirmDiscard(false);
                onClose();
              }}
            >
              {t("common.unsavedLeaveConfirm")}
            </Button>
          </div>
        )}
        {addingProvider ? (
          <div className="flex h-full flex-col" data-unsaved-ignore>
            <Suspense fallback={<p role="status">{t("common.loading")}</p>}>
              <ProfileAddProvider
                scope={scope}
                onClose={() => setAddingProvider(false)}
                onAdded={(added) => {
                  setConfig((current) =>
                    applyProviderModelDefaults(
                      { ...current, providerId: added.id },
                      added,
                      scope,
                    ),
                  );
                  setAddingProvider(false);
                }}
              />
            </Suspense>
          </div>
        ) : (
          <>
            {workspaceView ? (
              <div className="flex justify-end">{draftStatus}</div>
            ) : (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-border bg-surface px-4 py-3">
                <p className="text-sm text-fg-2">
                  <span className="font-medium text-fg-1">{name}</span>
                  {" · "}
                  {t("profiles.editor.scopeSummary", {
                    agent:
                      scope === "claude"
                        ? "Claude Code"
                        : scope === "codex"
                          ? "Codex"
                          : "Claude Desktop",
                  })}{" "}
                  ·{" "}
                  {t(
                    project
                      ? "profiles.target.project"
                      : "profiles.target.global",
                  )}
                  {projectPath && project && (
                    <span className="mt-1 block text-xs [overflow-wrap:anywhere]">
                      {projectPath}
                    </span>
                  )}
                </p>
                {draftStatus}
              </div>
            )}
            <div
              className={
                workspaceView
                  ? "min-w-0"
                  : "grid gap-6 md:grid-cols-[180px_minmax(0,1fr)]"
              }
            >
              {!workspaceView && (
                <fieldset
                  disabled={Boolean(editingProvider) || creatingProjectProvider}
                  data-unsaved-ignore
                  className="min-w-0 md:sticky md:top-0 md:self-start"
                >
                  <PageTabs
                    value={tab}
                    orientation="vertical"
                    onValueChange={setTab}
                    aria-label={t("profiles.editor.sections")}
                    idPrefix={`${id}-tab`}
                    controls={`${id}-panel`}
                    items={[
                      {
                        value: "models",
                        label: t("profiles.editor.modelsTab"),
                      },
                      ...(scope === "claude-desktop"
                        ? []
                        : [
                            {
                              value: "resources" as const,
                              label: `${t("profiles.editor.resourcesTab")} (${config.mcpIds.length + config.skillIds.length})`,
                            },
                            {
                              value: "instructions" as const,
                              label: t("profiles.editor.instructionsTab"),
                            },
                          ]),
                      {
                        value: "behavior",
                        label: t("profiles.editor.behaviorTab"),
                      },
                      { value: "review", label: t("profiles.review.tab") },
                    ]}
                  />
                </fieldset>
              )}
              <div className="min-w-0 space-y-5">
                {/* 独立提交方案，避免内嵌的供应商表单触发方案预览或部署。 */}
                <form
                  id="profile-editor-form"
                  noValidate
                  hidden
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (busy || childOpen) return;
                    if (workspaceView && canWriteTarget && !workspaceReview) {
                      setWorkspaceReview(workspaceView);
                    } else if (
                      !workspaceView &&
                      canWriteTarget &&
                      tab !== "review"
                    ) {
                      setTab("review");
                    } else {
                      void save(
                        canWriteTarget && !(project && deploymentDisabled),
                      );
                    }
                  }}
                />
                <ProjectProfileDeploymentNotice
                  deployment={deployment}
                  deploymentDisabled={deploymentDisabled}
                  onChooseProvider={chooseProjectProvider}
                />
                {unsupportedLegacyResources && (
                  <div
                    role="alert"
                    className="rounded-control bg-warning-soft px-3 py-2 text-sm text-warning-text"
                  >
                    {t("profiles.editor.unsupportedLegacyFormat")}
                  </div>
                )}
                {missingProjectProvider && activeTab !== "models" && (
                  <div
                    role="alert"
                    className="flex flex-wrap items-center gap-2 text-sm text-danger-text"
                  >
                    <span>
                      {t("profiles.editor.projectConnectionProviderRequired")}
                    </span>
                    <Button
                      type="button"
                      variant="link"
                      size="sm"
                      onClick={navigateToModels}
                    >
                      {t("profiles.editor.modelsTab")}
                    </Button>
                  </div>
                )}
                {invalidModel && (
                  <div
                    role="alert"
                    className="flex flex-wrap items-center gap-2 text-sm text-danger-text"
                  >
                    <span>{t("profiles.editor.incompleteModels")}</span>
                    {activeTab !== "models" && (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        onClick={navigateToModels}
                      >
                        {t("profiles.editor.modelsTab")}
                      </Button>
                    )}
                  </div>
                )}
                {nativeError && (
                  <div
                    role="alert"
                    className="flex flex-wrap items-center gap-2 text-sm text-danger-text"
                  >
                    <span>
                      {t("profiles.editor.nativeInvalid", {
                        detail: nativeError,
                      })}
                    </span>
                    {(workspaceView
                      ? activeTab !== "models"
                      : tab !== "behavior") && (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        onClick={
                          workspaceView
                            ? navigateToModels
                            : () => setTab("behavior")
                        }
                      >
                        {t("profiles.editor.behaviorTab")}
                      </Button>
                    )}
                  </div>
                )}
                <fieldset disabled={busy} className="space-y-5">
                  <div
                    id={`${id}-panel`}
                    role={workspaceView ? undefined : "tabpanel"}
                    aria-labelledby={
                      workspaceView ? undefined : `${id}-tab-${tab}`
                    }
                  >
                    {activeTab === "models" && loadingProvider && (
                      <p role="status">{t("common.loading")}</p>
                    )}
                    {activeTab === "models" &&
                      projectDirect &&
                      savedDirect &&
                      savedProviderId === config.providerId &&
                      privateConnection.isError && (
                        <div
                          role="alert"
                          className="flex items-center gap-2 text-sm text-danger-text"
                        >
                          {t("profiles.editor.loadFailed", {
                            detail: extractErrorMessage(
                              privateConnection.error,
                            ),
                          })}
                          <Button
                            type="button"
                            variant="outline"
                            onClick={() => void privateConnection.refetch()}
                          >
                            {t("common.retry")}
                          </Button>
                        </div>
                      )}
                    <ProfileModelsSection
                      hidden={activeTab !== "models"}
                      autoFocusName={!workspaceView}
                      id={id}
                      scope={scope}
                      project={project}
                      projectDirect={projectDirect}
                      missingProjectProvider={
                        missingProjectProvider && !loadingProvider
                      }
                      projectProvider={privateProvider}
                      checkingConnection={checkingConnection}
                      name={name}
                      setName={setName}
                      config={config}
                      setConfig={setConfig}
                      providers={providers}
                      provider={provider}
                      providerSelect={providerSelect}
                      connectionStatus={connectionStatus}
                      selectClass={selectClass}
                      onChooseProjectProvider={chooseProjectProvider}
                      onRestoreGlobal={() => {
                        setError("");
                        setProjectDraft(undefined);
                        setConfig((current) => ({
                          ...current,
                          providerId: null,
                          claudeProjectConnection: "inherit",
                        }));
                        void connectionStatus.refetch();
                      }}
                      onAddProvider={() =>
                        project
                          ? setCreatingProjectProvider(true)
                          : setAddingProvider(true)
                      }
                      onEditProvider={(item) => {
                        updateProvider.reset();
                        setEditingProvider(item);
                      }}
                      providerUpdated={
                        updateProvider.isSuccess &&
                        updateProvider.data?.id === provider?.id
                      }
                      providerEditor={
                        projectEditing ? (
                          <Suspense
                            fallback={
                              <p role="status">{t("common.loading")}</p>
                            }
                          >
                            <ProjectProviderEditor
                              provider={editingProvider}
                              onCancel={closeProjectEditor}
                              onUse={(next) => {
                                setProjectDraft(next);
                                setConfig((prev) => ({
                                  ...prev,
                                  claudeProjectConnection: "direct",
                                  providerId: next.id,
                                }));
                                setError("");
                                closeProjectEditor();
                              }}
                            />
                          </Suspense>
                        ) : (
                          !project &&
                          editingProvider && (
                            <Suspense
                              fallback={
                                <p role="status">{t("common.loading")}</p>
                              }
                            >
                              <EditProviderDialog
                                open
                                inline
                                appId={scope}
                                provider={editingProvider}
                                modeView="direct"
                                onOpenChange={(open) => {
                                  if (!open) setEditingProvider(null);
                                }}
                                onSubmit={async (input) => {
                                  await updateProvider.mutateAsync(input);
                                }}
                              />
                            </Suspense>
                          )
                        )
                      }
                      providerSearch={providerSearch}
                      onProviderSearch={setProviderSearch}
                    />
                    <ProfileBehaviorSection
                      hidden={
                        workspaceView
                          ? activeTab !== "models"
                          : activeTab !== "behavior"
                      }
                      scope={scope}
                      config={config}
                      setConfig={setConfig}
                    />
                    {scope !== "claude-desktop" && (
                      <ProfileResourcesSection
                        hidden={activeTab !== "resources"}
                        profile={profile}
                        scope={scope}
                        project={project}
                        config={config}
                        setConfig={setConfig}
                        resourceSearch={resourceSearch}
                        setResourceSearch={setResourceSearch}
                        resources={visibleResources}
                        toggleResource={toggleResource}
                        onInteractionBlockedChange={setResourceDialogOpen}
                      />
                    )}
                    {scope !== "claude-desktop" && (
                      <ProfileInstructionsSection
                        hidden={activeTab !== "instructions"}
                        config={config}
                        setConfig={setConfig}
                        prompts={prompts}
                        selectedPrompt={selectedPrompt}
                        onInteractionBlockedChange={setPromptDialogOpen}
                        missingPromptId={missingPromptId}
                        missingPromptName={missingPromptName}
                        selectClass={selectClass}
                      />
                    )}
                    <ProfileReviewSection
                      hidden={activeTab !== "review"}
                      profile={profile}
                      scope={scope}
                      projectPath={projectPath}
                      config={config}
                      provider={provider}
                      saved={savedDraft.current}
                      connection={connectionStatus.data}
                      prompt={selectedPrompt}
                      resources={resources}
                      currentMcpIds={Object.values(mcp)
                        .filter((item) => item.apps?.[scope])
                        .map((item) => item.id)}
                      currentSkillIds={skills
                        .filter((item) => item.apps?.[scope])
                        .map((item) => item.id)}
                    />
                  </div>
                  {error && (
                    <p role="alert" className="text-sm text-destructive">
                      {error}
                    </p>
                  )}
                </fieldset>
              </div>
            </div>
          </>
        )}
      </FullScreenPanel>
    </>
  );
}
