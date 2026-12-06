import { lazy, Suspense, useEffect, useId, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useUnsavedChanges } from "@/lib/unsavedChanges";
import { parse as parseToml } from "smol-toml";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import { PageTabs } from "@/components/ui/page-tabs";
import { ProfileBehaviorSection } from "./sections/ProfileBehaviorSection";
import { ProfileInstructionsSection } from "./sections/ProfileInstructionsSection";
import { ProfileModelsSection } from "./sections/ProfileModelsSection";
import { ProfileResourcesSection } from "./sections/ProfileResourcesSection";
import { providersApi, promptsApi } from "@/lib/api";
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

const ProfileAddProvider = lazy(() => import("./ProfileAddProvider"));

interface ProfileEditPanelProps {
  profile: Profile;
  scope: ProfileScope;
  projectPath?: string;
  initialProjectConnection?: "direct";
  initialTab?: "models" | "behavior" | "resources" | "instructions";
  onClose: () => void;
}

export function ProfileEditPanel({
  profile,
  scope,
  projectPath,
  initialProjectConnection,
  initialTab,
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
        initialProjectConnection={initialProjectConnection}
        initialTab={initialTab}
        onClose={onClose}
        providers={providers.data ?? {}}
        mcp={mcp.data ?? {}}
        skills={skills.data ?? []}
        prompts={prompts.data ?? {}}
      />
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
      <div className="py-5" role={failed ? "alert" : "status"}>
        {failed
          ? t("profiles.editor.loadFailed", {
              detail: extractErrorMessage(failed.error),
            })
          : t("common.loading")}
      </div>
    </FullScreenPanel>
  );
}

function ProfileEditForm({
  profile,
  scope,
  projectPath,
  initialProjectConnection,
  initialTab = "models",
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
  const id = useId();
  const project = profile.target === "project";
  const saving = useRef(false);
  const providerSelect = useRef<HTMLSelectElement>(null);
  const [addingProvider, setAddingProvider] = useState(false);
  const [addedProviders, setAddedProviders] = useState<
    Record<string, Provider>
  >({});
  const effectiveProviders = { ...addedProviders, ...providers };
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
  const busy = mutation.isPending || applyMutation.isPending;
  const [name, setName] = useState(profile.name);
  const [tab, setTab] = useState<
    "models" | "behavior" | "resources" | "instructions"
  >(initialTab);
  const [resourceSearch, setResourceSearch] = useState("");
  const [config, setConfig] = useState<ProfileConfig>(() => {
    const providerId = profile.payload.providers[scope] ?? null;
    const defaults = providerModelDefaults(providers[providerId ?? ""], scope);
    return {
      providerId,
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
  });
  const [error, setError] = useState("");
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const draft = JSON.stringify({
    name,
    ...config,
    mcpIds: [...config.mcpIds].sort(),
    skillIds: [...config.skillIds].sort(),
    modelSettings: Object.fromEntries(
      Object.entries(config.modelSettings)
        .filter(([, value]) => value !== "")
        .sort(([a], [b]) => a.localeCompare(b)),
    ),
  });
  const initialDraft = useRef(draft);
  useUnsavedChanges(draft !== initialDraft.current);
  const requestClose = () => {
    if (saving.current || busy || confirmDiscard || addingProvider) return;
    if (draft !== initialDraft.current) setConfirmDiscard(true);
    else onClose();
  };
  const provider = effectiveProviders[config.providerId ?? ""];
  const projectDirect =
    project &&
    scope === "claude" &&
    config.claudeProjectConnection === "direct";
  const missingProjectProvider = projectDirect && !provider;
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
  const chooseProjectProvider = () => {
    setConfig((current) => ({ ...current, claudeProjectConnection: "direct" }));
    providerSelect.current?.focus();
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
      unsupportedLegacyResources ||
      invalidModel ||
      missingProjectProvider ||
      nativeError
    )
      return;
    saving.current = true;
    setError("");
    try {
      await mutation.mutateAsync({
        id: profile.id,
        scope,
        name: name.trim(),
        config: {
          ...config,
          model: config.model.trim(),
          modelSettings: Object.fromEntries(
            Object.entries(config.modelSettings).map(([key, value]) => [
              key,
              value.trim(),
            ]),
          ),
        },
      });
      initialDraft.current = draft;
      if (apply) {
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
      onClose();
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
  return (
    <>
      <FullScreenPanel
        isOpen
        title={t("profiles.editor.title")}
        subtitle={profile.name}
        onClose={requestClose}
        contentClassName="mx-auto max-w-5xl"
        footer={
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
              disabled={busy}
              onClick={onClose}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              variant={project ? "default" : "outline"}
              onClick={() => void save()}
              disabled={
                !name.trim() ||
                busy ||
                unsupportedLegacyResources ||
                invalidModel ||
                missingProjectProvider ||
                Boolean(nativeError)
              }
            >
              {t("common.save")}
            </Button>
            {!project && (
              <Button
                type="submit"
                form="profile-editor-form"
                disabled={
                  !name.trim() ||
                  busy ||
                  unsupportedLegacyResources ||
                  invalidModel ||
                  missingProjectProvider ||
                  Boolean(nativeError)
                }
              >
                {t("profiles.editor.saveAndApply")}
              </Button>
            )}
          </>
        }
      >
        <ConfirmDialog
          isOpen={confirmDiscard}
          title={t("common.unsavedLeaveTitle")}
          message={t("common.unsavedLeaveMessage")}
          confirmText={t("common.unsavedLeaveConfirm")}
          cancelText={t("common.unsavedLeaveCancel")}
          onConfirm={() => {
            setConfirmDiscard(false);
            onClose();
          }}
          onCancel={() => setConfirmDiscard(false)}
        />
        <p className="text-sm text-fg-2">
          {t("profiles.editor.scopeSummary", {
            agent:
              scope === "claude"
                ? "Claude Code"
                : scope === "codex"
                  ? "Codex"
                  : "Claude Desktop",
          })}{" "}
          · {t(project ? "profiles.target.project" : "profiles.target.global")}
        </p>
        <div data-unsaved-ignore>
          <PageTabs
            value={tab}
            onValueChange={setTab}
            aria-label={t("profiles.editor.sections")}
            idPrefix={`${id}-tab`}
            controls={`${id}-panel`}
            items={[
              { value: "models", label: t("profiles.editor.modelsTab") },
              { value: "behavior", label: t("profiles.editor.behaviorTab") },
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
            ]}
          />
        </div>
        <form
          id="profile-editor-form"
          noValidate
          className="space-y-5"
          onSubmit={(event) => {
            event.preventDefault();
            void save(!project);
          }}
        >
          {unsupportedLegacyResources && (
            <div
              role="alert"
              className="rounded-control bg-warning-soft px-3 py-2 text-sm text-warning-text"
            >
              {t("profiles.editor.unsupportedLegacyFormat")}
            </div>
          )}
          {missingProjectProvider && tab !== "models" && (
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
                onClick={() => setTab("models")}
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
              {tab !== "models" && (
                <Button
                  type="button"
                  variant="link"
                  size="sm"
                  onClick={() => setTab("models")}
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
                {t("profiles.editor.nativeInvalid", { detail: nativeError })}
              </span>
              {tab !== "behavior" && (
                <Button
                  type="button"
                  variant="link"
                  size="sm"
                  onClick={() => setTab("behavior")}
                >
                  {t("profiles.editor.behaviorTab")}
                </Button>
              )}
            </div>
          )}
          <fieldset disabled={busy} className="space-y-5">
            <div
              id={`${id}-panel`}
              role="tabpanel"
              aria-labelledby={`${id}-tab-${tab}`}
            >
              <ProfileModelsSection
                hidden={tab !== "models"}
                id={id}
                scope={scope}
                project={project}
                projectDirect={projectDirect}
                missingProjectProvider={missingProjectProvider}
                checkingConnection={checkingConnection}
                name={name}
                setName={setName}
                config={config}
                setConfig={setConfig}
                providers={effectiveProviders}
                provider={provider}
                providerSelect={providerSelect}
                connectionStatus={connectionStatus}
                selectClass={selectClass}
                onChooseProjectProvider={chooseProjectProvider}
                onAddProvider={() => setAddingProvider(true)}
              />
              <ProfileBehaviorSection
                hidden={tab !== "behavior"}
                scope={scope}
                config={config}
                setConfig={setConfig}
              />
              {scope !== "claude-desktop" && (
                <ProfileResourcesSection
                  hidden={tab !== "resources"}
                  profile={profile}
                  scope={scope}
                  project={project}
                  config={config}
                  setConfig={setConfig}
                  resourceSearch={resourceSearch}
                  setResourceSearch={setResourceSearch}
                  resources={resources}
                  toggleResource={toggleResource}
                />
              )}
              {scope !== "claude-desktop" && (
                <ProfileInstructionsSection
                  hidden={tab !== "instructions"}
                  config={config}
                  setConfig={setConfig}
                  prompts={prompts}
                  selectedPrompt={selectedPrompt}
                  missingPromptId={missingPromptId}
                  missingPromptName={missingPromptName}
                  selectClass={selectClass}
                />
              )}
            </div>
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            )}
          </fieldset>
        </form>
      </FullScreenPanel>
      {addingProvider && (
        <Suspense fallback={<p role="status">{t("common.loading")}</p>}>
          <ProfileAddProvider
            scope={scope}
            onClose={() => setAddingProvider(false)}
            onAdded={(added) => {
              setAddedProviders((prev) => ({ ...prev, [added.id]: added }));
              setConfig((current) =>
                applyProviderModelDefaults(
                  {
                    ...current,
                    providerId: added.id,
                    ...(project && scope === "claude"
                      ? { claudeProjectConnection: "direct" as const }
                      : {}),
                  },
                  added,
                  scope,
                ),
              );
              setAddingProvider(false);
            }}
          />
        </Suspense>
      )}
    </>
  );
}
