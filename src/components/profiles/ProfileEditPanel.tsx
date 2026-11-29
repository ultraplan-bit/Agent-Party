import { lazy, Suspense, useEffect, useId, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { parse as parseToml } from "smol-toml";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { PageTabs } from "@/components/ui/page-tabs";
import { Switch } from "@/components/ui/switch";
import { providersApi, promptsApi } from "@/lib/api";
import { promptKeys } from "@/lib/query/prompts";
import { useAllMcpServers } from "@/hooks/useMcp";
import { useInstalledSkills } from "@/hooks/useSkills";
import { useSaveProfileConfigMutation } from "@/lib/query/profiles";
import type { Profile, ProfileConfig, ProfileScope } from "@/lib/api/profiles";
import { profilesApi } from "@/lib/api/profiles";
import type { Prompt } from "@/lib/api/prompts";
import type { InstalledSkill } from "@/lib/api/skills";
import type { McpServersMap, Provider } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  ProfileModelFields,
  providerModelDefaults,
} from "./ProfileModelFields";
import { followsGlobalResources } from "./scope";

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
  const connectionStatus = useQuery({
    queryKey: ["profile-connection", projectPath ?? null],
    queryFn: () => profilesApi.getConnectionStatus(projectPath),
    enabled: project && scope === "claude",
    retry: false,
    networkMode: "always",
  });
  const mutation = useSaveProfileConfigMutation();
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
      followGlobalResources:
        scope === "claude-desktop" || followsGlobalResources(profile, scope),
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
  const requestClose = () => {
    if (saving.current || mutation.isPending || confirmDiscard) return;
    if (draft !== initialDraft.current) setConfirmDiscard(true);
    else onClose();
  };
  const provider = providers[config.providerId ?? ""];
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
  const save = async () => {
    if (
      !name.trim() ||
      saving.current ||
      mutation.isPending ||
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
  if (addingProvider) {
    return (
      <Suspense fallback={<p role="status">{t("common.loading")}</p>}>
        <ProfileAddProvider
          onClose={() => setAddingProvider(false)}
          onAdded={(added) => {
            setConfig((current) => ({
              ...current,
              providerId: added.id,
              claudeProjectConnection: "direct",
            }));
            setAddingProvider(false);
          }}
        />
      </Suspense>
    );
  }
  return (
    <FullScreenPanel
      isOpen
      title={t("profiles.editor.title")}
      subtitle={profile.name}
      onClose={requestClose}
      trackUnsavedChanges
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
            disabled={mutation.isPending}
            onClick={onClose}
          >
            {t("common.cancel")}
          </Button>
          <Button
            type="submit"
            form="profile-editor-form"
            disabled={
              !name.trim() ||
              mutation.isPending ||
              invalidModel ||
              missingProjectProvider ||
              Boolean(nativeError)
            }
          >
            {t("common.save")}
          </Button>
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
                    label: config.followGlobalResources
                      ? t("profiles.editor.resourcesTab")
                      : `${t("profiles.editor.resourcesTab")} (${config.mcpIds.length + config.skillIds.length})`,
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
          void save();
        }}
      >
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
        <fieldset disabled={mutation.isPending} className="space-y-5">
          <div
            id={`${id}-panel`}
            role="tabpanel"
            aria-labelledby={`${id}-tab-${tab}`}
          >
            <div hidden={tab !== "models"} className="space-y-6">
              <div className="grid gap-4 rounded-panel border border-border bg-surface p-4 sm:grid-cols-2">
                <label className="space-y-2 text-sm">
                  <span>{t("profiles.editor.name")}</span>
                  <Input
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    autoFocus
                  />
                </label>
                <label className="space-y-2 text-sm">
                  <span>
                    {t(
                      project && !projectDirect
                        ? "profiles.editor.projectModelProvider"
                        : "profiles.editor.provider",
                    )}
                  </span>
                  <select
                    ref={providerSelect}
                    className={selectClass}
                    value={config.providerId ?? ""}
                    aria-invalid={missingProjectProvider || undefined}
                    aria-describedby={
                      missingProjectProvider
                        ? `${id}-provider-error`
                        : undefined
                    }
                    onChange={(event) => {
                      const providerId = event.target.value || null;
                      setConfig((current) => ({
                        ...current,
                        providerId,
                      }));
                    }}
                  >
                    <option value="">
                      {t(
                        projectDirect
                          ? "profiles.editor.projectConnectionProviderPlaceholder"
                          : "profiles.editor.inheritProvider",
                      )}
                    </option>
                    {config.providerId && !providers[config.providerId] && (
                      <option value={config.providerId}>
                        {t("profiles.editor.missing", {
                          id: config.providerId,
                        })}
                      </option>
                    )}
                    {Object.values(providers).map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.name}
                      </option>
                    ))}
                  </select>
                </label>
                {missingProjectProvider && (
                  <p
                    id={`${id}-provider-error`}
                    role="alert"
                    className="text-sm text-danger-text sm:col-span-2"
                  >
                    {t("profiles.editor.projectConnectionProviderRequired")}
                  </p>
                )}
                {!projectDirect && (
                  <p className="text-xs leading-relaxed text-fg-2 sm:col-span-2">
                    {t(
                      project
                        ? "profiles.editor.projectModelProviderHint"
                        : "profiles.editor.providerReferenceHint",
                    )}
                  </p>
                )}
                {project && scope === "claude" && (
                  <div className="space-y-2 sm:col-span-2">
                    <h2 className="text-sm font-medium">
                      {t("profiles.connection.section", {
                        defaultValue: "API 接入",
                      })}
                    </h2>
                    <label className="block space-y-2 text-sm">
                      <span>{t("profiles.editor.projectConnection")}</span>
                      <select
                        className={selectClass}
                        value={config.claudeProjectConnection ?? "inherit"}
                        aria-describedby={`${id}-project-connection-hint`}
                        onChange={(event) =>
                          setConfig((current) => ({
                            ...current,
                            claudeProjectConnection:
                              event.target.value === "direct"
                                ? "direct"
                                : "inherit",
                          }))
                        }
                      >
                        <option value="inherit">
                          {t("profiles.editor.projectConnectionInherit")}
                        </option>
                        <option value="direct">
                          {t("profiles.editor.projectConnectionDirect")}
                        </option>
                      </select>
                    </label>
                    <p
                      id={`${id}-project-connection-hint`}
                      className="text-xs leading-relaxed text-fg-2"
                    >
                      {t(
                        projectDirect
                          ? "profiles.editor.projectConnectionDirectHint"
                          : "profiles.editor.projectConnectionInheritHint",
                      )}
                    </p>
                    {projectDirect && (
                      <p className="text-xs leading-relaxed text-fg-2">
                        {t("profiles.editor.projectConnectionCredentialsHint")}
                      </p>
                    )}
                    {!projectDirect && (
                      <div
                        role="status"
                        className={`space-y-2 rounded-control p-3 text-sm ${
                          connectionStatus.data?.status === "missing"
                            ? "bg-warning-soft text-warning-text"
                            : "bg-subtle text-fg-2"
                        }`}
                      >
                        <p className="font-medium">
                          {checkingConnection
                            ? t("common.loading")
                            : connectionStatus.data?.status === "configured"
                              ? t("profiles.connection.configured", {
                                  defaultValue: "已检测到连接配置",
                                })
                              : connectionStatus.data?.status === "missing"
                                ? t("profiles.connection.missing", {
                                    defaultValue: "尚未配置 API 接入",
                                  })
                                : t("profiles.connection.unknown", {
                                    defaultValue: "连接状态待确认",
                                  })}
                        </p>
                        {connectionStatus.data?.status === "configured" ? (
                          <p>
                            {connectionStatus.data.source &&
                              t(
                                `profiles.connection.sources.${connectionStatus.data.source}`,
                              )}
                            {connectionStatus.data.providerName &&
                              ` · ${connectionStatus.data.providerName}`}
                          </p>
                        ) : !checkingConnection ? (
                          <p className="text-xs leading-relaxed">
                            {t(
                              connectionStatus.data?.status === "missing"
                                ? "profiles.connection.missingHint"
                                : "profiles.connection.unknownHint",
                              {
                                defaultValue:
                                  connectionStatus.data?.status === "missing"
                                    ? "仅设置模型还不能发送请求。可以选择项目供应商，也可以先保存方案。"
                                    : "暂时无法确认可继承连接，请检查 Claude Code 的登录或配置。",
                              },
                            )}
                          </p>
                        ) : null}
                        <div className="flex flex-wrap gap-2">
                          {connectionStatus.data?.status === "missing" && (
                            <Button
                              type="button"
                              size="sm"
                              onClick={chooseProjectProvider}
                            >
                              {t("profiles.connection.chooseProvider", {
                                defaultValue: "选择项目供应商",
                              })}
                            </Button>
                          )}
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={connectionStatus.isFetching}
                            onClick={() => void connectionStatus.refetch()}
                          >
                            {t("common.retry")}
                          </Button>
                        </div>
                      </div>
                    )}
                    {Object.keys(providers).length === 0 && (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() => setAddingProvider(true)}
                      >
                        {t("profiles.connection.addProvider", {
                          defaultValue: "添加供应商",
                        })}
                      </Button>
                    )}
                  </div>
                )}
              </div>
              {scope !== "claude-desktop" && (
                <ProfileModelFields
                  key={`${scope}:${provider?.id ?? "inherit"}`}
                  provider={provider}
                  scope={scope}
                  config={config}
                  setConfig={setConfig}
                />
              )}
            </div>
            <div
              hidden={tab !== "behavior"}
              className="space-y-4 rounded-panel border border-border bg-surface p-4"
            >
              {scope === "codex" ? (
                <CodexConfigSection
                  context="profile"
                  value={config.nativeConfig ?? ""}
                  onChange={(nativeConfig) =>
                    setConfig((current) => ({ ...current, nativeConfig }))
                  }
                />
              ) : (
                <CommonConfigEditor
                  context="profile"
                  showQuickToggles={scope === "claude"}
                  value={config.nativeConfig ?? "{}"}
                  onChange={(nativeConfig) =>
                    setConfig((current) => ({ ...current, nativeConfig }))
                  }
                />
              )}
            </div>
            {scope !== "claude-desktop" && (
              <div hidden={tab !== "resources"} className="space-y-5">
                <label className="flex cursor-pointer items-start gap-3 rounded-panel border border-border bg-surface p-4 text-sm">
                  <Switch
                    className="mt-0.5"
                    checked={!config.followGlobalResources}
                    onCheckedChange={(managed) =>
                      setConfig((current) => ({
                        ...current,
                        followGlobalResources: !managed,
                      }))
                    }
                    aria-label={t("profiles.editor.manageResources")}
                  />
                  <span className="min-w-0 space-y-1">
                    <span className="block font-medium">
                      {t("profiles.editor.manageResources")}
                    </span>
                    <span className="block text-xs leading-relaxed text-fg-2">
                      {t(
                        config.followGlobalResources
                          ? project
                            ? "profiles.editor.projectResourcesFollowHint"
                            : "profiles.editor.resourcesFollowHint"
                          : project
                            ? "profiles.editor.projectResourcesManagedHint"
                            : "profiles.editor.resourcesManagedHint",
                      )}
                    </span>
                  </span>
                </label>
                <div data-unsaved-ignore hidden={config.followGlobalResources}>
                  <Input
                    aria-label={t("profiles.editor.searchResources")}
                    placeholder={t("profiles.editor.searchResources")}
                    value={resourceSearch}
                    onChange={(event) => setResourceSearch(event.target.value)}
                  />
                </div>
                <div
                  className="grid gap-5 lg:grid-cols-2"
                  hidden={config.followGlobalResources}
                >
                  {resources.map(({ key, kind, label, available }) => {
                    const selected = config[key];
                    const availableIds = new Set(
                      available.map((item) => item.id),
                    );
                    const missingIds = [
                      ...new Set([
                        ...(profile.payload[kind][scope] ?? []),
                        ...selected,
                      ]),
                    ].filter((resourceId) => !availableIds.has(resourceId));
                    const entries = [
                      ...available.map((item) => ({
                        id: item.id,
                        name: item.name,
                        description: item.description,
                        missing: false,
                      })),
                      ...missingIds.map((resourceId) => ({
                        id: resourceId,
                        name:
                          profile.payload.resourceNames?.[scope]?.[kind]?.[
                            resourceId
                          ] || resourceId,
                        description: undefined,
                        missing: true,
                      })),
                    ];
                    const search = resourceSearch.trim().toLocaleLowerCase();
                    const visible = entries.filter(
                      (item) =>
                        !search ||
                        `${item.name} ${item.id} ${item.description ?? ""}`
                          .toLocaleLowerCase()
                          .includes(search),
                    );
                    return (
                      <fieldset
                        key={key}
                        className="min-w-0 rounded-panel border border-border p-4"
                      >
                        <legend className="px-1 text-sm font-medium">
                          {label} ·{" "}
                          {t("profiles.editor.selectedCount", {
                            count: selected.length,
                          })}
                        </legend>
                        {missingIds.length > 0 && (
                          <p className="mb-3 text-xs text-fg-2">
                            {t("profiles.editor.missingResourcesHint")}
                          </p>
                        )}
                        {visible.length === 0 && (
                          <p className="py-4 text-sm text-fg-2">
                            {t(
                              entries.length
                                ? "profiles.editor.noMatchingResources"
                                : "profiles.editor.emptyResources",
                            )}
                          </p>
                        )}
                        <div className="max-h-[50vh] space-y-2 overflow-y-auto">
                          {visible.map((resource) => (
                            <label
                              key={resource.id}
                              className={`flex min-h-11 cursor-pointer items-start gap-3 rounded-control border px-3 py-2.5 text-sm ${selected.includes(resource.id) ? "border-primary/30 bg-primary/5" : "border-border hover:bg-muted/40"}`}
                            >
                              <Checkbox
                                className="mt-0.5"
                                checked={selected.includes(resource.id)}
                                onCheckedChange={(checked) =>
                                  toggleResource(
                                    key,
                                    resource.id,
                                    checked === true,
                                  )
                                }
                              />
                              <span className="min-w-0">
                                <span className="block break-words font-medium">
                                  {resource.name}
                                </span>
                                {resource.description && (
                                  <span className="mt-1 line-clamp-2 block text-xs text-fg-2">
                                    {resource.description}
                                  </span>
                                )}
                                {resource.missing && (
                                  <span className="block break-all text-xs text-fg-2">
                                    {t("profiles.editor.unavailable")}
                                    {resource.name !== resource.id &&
                                      ` (${resource.id})`}
                                  </span>
                                )}
                              </span>
                            </label>
                          ))}
                        </div>
                      </fieldset>
                    );
                  })}
                </div>
              </div>
            )}
            {scope !== "claude-desktop" && (
              <div hidden={tab !== "instructions"} className="space-y-4">
                {config.followGlobalResources && (
                  <p className="flex flex-wrap items-center gap-2 text-sm text-fg-2">
                    <span>{t("profiles.editor.instructionsFollowHint")}</span>
                    <Button
                      type="button"
                      variant="link"
                      size="sm"
                      onClick={() => setTab("resources")}
                    >
                      {t("profiles.editor.resourcesTab")}
                    </Button>
                  </p>
                )}
                <label
                  className="block space-y-2 text-sm"
                  hidden={config.followGlobalResources}
                >
                  <span>{t("profiles.editor.prompt")}</span>
                  <select
                    className={selectClass}
                    value={config.promptId ?? ""}
                    onChange={(event) =>
                      setConfig((current) => ({
                        ...current,
                        promptId: event.target.value || null,
                      }))
                    }
                  >
                    <option value="">{t("profiles.editor.noPrompt")}</option>
                    {missingPromptId && (
                      <option value={missingPromptId}>
                        {missingPromptName
                          ? `${missingPromptName} (${missingPromptId}) · ${t("profiles.editor.unavailable")}`
                          : t("profiles.editor.missing", {
                              id: missingPromptId,
                            })}
                      </option>
                    )}
                    {Object.values(prompts).map((prompt) => (
                      <option key={prompt.id} value={prompt.id}>
                        {prompt.name}
                      </option>
                    ))}
                  </select>
                </label>
                <p
                  className="text-sm text-fg-2"
                  hidden={config.followGlobalResources}
                >
                  {t("profiles.editor.instructionHint")}
                </p>
                {selectedPrompt && !config.followGlobalResources && (
                  <pre className="max-h-[50vh] overflow-auto whitespace-pre-wrap break-words rounded-panel border border-border bg-surface p-4 font-mono text-xs leading-relaxed">
                    {selectedPrompt.content}
                  </pre>
                )}
              </div>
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
  );
}
