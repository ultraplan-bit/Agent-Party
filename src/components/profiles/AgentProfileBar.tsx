import { useState, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Layers, Plus, Upload, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import {
  SCOPE_RESPONSE_KEY,
  type Profile,
  type ProfileTarget,
} from "@/lib/api/profiles";
import { useProfilesQuery } from "@/lib/query/profiles";
import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { APP_PROFILE_SCOPE, hasScopeSnapshot } from "./scope";
import { ProjectPicker } from "./ProjectPicker";
import { ProfilePicker } from "./ProfilePicker";
import { ProfileActionsMenu } from "./ProfileActionsMenu";
import type { ProfileCreateContext } from "./ProfileCreateForm";

export interface AgentProfileBarProps {
  activeApp: AppId;
  providers: Record<string, Provider>;
  target: ProfileTarget;
  selectedProfileId: string | null;
  selectedProjectPath?: string;
  selectionDisabled?: boolean;
  deploymentDisabled?: boolean;
  showDeploymentAction?: boolean;
  workspaceReviewing?: boolean;
  onTargetChange: (target: ProfileTarget) => void;
  onSelectProfile: (id: string | null) => void;
  onSelectProject: (path: string) => void;
  onAddProject: () => void;
  onCreateProfile: (context: ProfileCreateContext) => void;
  createButtonRef?: Ref<HTMLButtonElement>;
  onProfileCopied: (profile: Profile) => void;
  onProfileDeleted: (profile: Profile) => void;
  onBeforeProfileChange: (action: () => void) => void;
  projectAdding?: boolean;
}

/** Selects the draft context and owns profile lifecycle/apply actions. */
export function AgentProfileBar({
  activeApp,
  providers,
  target,
  selectedProfileId,
  selectedProjectPath,
  selectionDisabled = false,
  deploymentDisabled = false,
  showDeploymentAction = false,
  workspaceReviewing = false,
  onTargetChange,
  onSelectProfile,
  onSelectProject,
  onAddProject,
  onCreateProfile,
  createButtonRef,
  onProfileCopied,
  onProfileDeleted,
  onBeforeProfileChange,
  projectAdding = false,
}: AgentProfileBarProps) {
  const { t } = useTranslation();
  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data } = useProfilesQuery(Boolean(scope));
  if (!scope) return null;

  const profiles = (data?.profiles ?? []).filter(
    (profile) => profile.target === target && hasScopeSnapshot(profile, scope),
  );
  const selectedProfile = profiles.find(
    (profile) => profile.id === selectedProfileId,
  );
  const projects = data?.projects ?? [];
  const selectedProject = projects.find(
    (item) => item.path === selectedProjectPath,
  );
  const projectPath = selectedProject?.path ?? selectedProjectPath;
  const projectUse =
    target === "project" && scope !== "claude-desktop"
      ? selectedProject?.deployed[scope]
      : undefined;
  const appliedProfileId =
    target === "global"
      ? data?.current[SCOPE_RESPONSE_KEY[scope]]?.id
      : projectUse?.profileId;
  const appliedStale =
    target === "global"
      ? data?.current[SCOPE_RESPONSE_KEY[scope]]?.stale
      : projectUse?.stale;
  const appliedName = profiles.find(
    (item) => item.id === appliedProfileId,
  )?.name;
  const globalState = data?.globalState?.[SCOPE_RESPONSE_KEY[scope]];
  const liveProvider = globalState?.providerId;
  const statusDetail =
    target === "global"
      ? [
          t("profiles.inEffect.global"),
          appliedName ?? t("profiles.inEffect.noProfile"),
          liveProvider && (providers[liveProvider]?.name ?? liveProvider),
          globalState?.model,
        ]
          .filter(Boolean)
          .join(" · ")
      : [
          projectPath,
          appliedName ??
            t(
              projectUse
                ? "profiles.inEffect.deletedProfile"
                : "profiles.inEffect.notDeployed",
            ),
        ]
          .filter(Boolean)
          .join(" · ");
  const status = selectedProfileId
    ? selectedProfileId === appliedProfileId
      ? appliedStale
        ? t(
            target === "global"
              ? "profiles.pendingApply"
              : "profiles.pendingDeploy",
          )
        : t(
            target === "global"
              ? "profiles.applied"
              : "profiles.projectDeploy.current",
          )
      : t(
          target === "global"
            ? "profiles.context.notApplied"
            : "profiles.context.notDeployed",
        )
    : t(
        target === "global"
          ? "profiles.context.liveGlobal"
          : "profiles.context.liveProject",
      );
  const deploymentLabel = t(
    workspaceReviewing
      ? target === "project"
        ? "profiles.editor.saveAndDeploy"
        : "profiles.editor.saveAndApply"
      : target === "project"
        ? "profiles.editor.reviewAndDeploy"
        : "profiles.editor.reviewAndApply",
  );

  const isEditingDraft = Boolean(selectedProfileId);
  const isStaleDraft =
    isEditingDraft &&
    selectedProfileId === appliedProfileId &&
    Boolean(appliedStale);

  // 实时全局模式收进页头轻量选择器，不再额外占一整行；仅在编辑方案草稿或项目模式时展开上下文提示条。
  if (!isEditingDraft && target === "global") {
    return null;
  }

  return (
    <>
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 pt-1.5")}>
        <div
          role="region"
          aria-label={t("profiles.context.title")}
          className={cn(
            "flex min-h-8 flex-wrap items-center gap-2 rounded-[9px] border px-2.5 py-1 text-body transition-colors duration-150",
            isStaleDraft
              ? "border-warning/35 bg-warning-soft/75"
              : isEditingDraft
                ? "border-action-border bg-action-soft/65"
                : "border-border/55 bg-subtle/45 dark:border-white/[0.06]",
          )}
        >
          <span className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
            <Layers className="h-3.5 w-3.5" aria-hidden="true" />
            {t("profiles.title")}
          </span>
          {scope !== "claude-desktop" && (
            <SegmentedControl
              size="sm"
              aria-label={t("profiles.scope.label")}
              value={target}
              onValueChange={onTargetChange}
              items={[
                {
                  value: "global",
                  label: t("profiles.scope.global"),
                  disabled: selectionDisabled,
                },
                {
                  value: "project",
                  label: t("profiles.scope.project"),
                  disabled: selectionDisabled,
                },
              ]}
            />
          )}
          {target === "project" && scope !== "claude-desktop" && (
            <ProjectPicker
              projects={projects}
              selected={selectedProject}
              onSelect={onSelectProject}
              onAdd={onAddProject}
              beforeProjectChange={onBeforeProfileChange}
              adding={projectAdding}
              disabled={selectionDisabled}
            />
          )}
          <div className="flex min-w-0 items-center gap-2 text-caption text-fg-2">
            <span className="shrink-0">
              {t("profiles.context.editingLabel")}
            </span>
            <ProfilePicker
              profiles={profiles}
              providers={providers}
              selected={selectedProfile}
              scope={scope}
              target={target}
              disabled={selectionDisabled}
              onSelect={onSelectProfile}
            />
          </div>
          <span
            role="status"
            title={statusDetail}
            className={cn(
              "inline-flex items-center gap-1.5 text-caption",
              isStaleDraft
                ? "font-medium text-warning-text"
                : isEditingDraft
                  ? "font-medium text-action-text"
                  : "text-fg-2",
            )}
          >
            <span
              aria-hidden="true"
              className={cn(
                "h-1.5 w-1.5 shrink-0 rounded-full",
                isStaleDraft
                  ? "bg-warning"
                  : isEditingDraft
                    ? "bg-action"
                    : "bg-success",
              )}
            />
            {status}
          </span>
          <div className="ms-auto flex flex-wrap items-center gap-1">
            {selectedProfile && (
              <ProfileActionsMenu
                profile={selectedProfile}
                scope={scope}
                disabled={selectionDisabled}
                beforeProfileChange={onBeforeProfileChange}
                onCopied={onProfileCopied}
                onDeleted={onProfileDeleted}
              />
            )}
            <Button
              ref={createButtonRef}
              type="button"
              variant={isEditingDraft ? "quiet" : "outline"}
              size="compact"
              disabled={selectionDisabled}
              onClick={() =>
                onBeforeProfileChange(() =>
                  onCreateProfile({ scope, target, projectPath }),
                )
              }
            >
              <Plus className="h-3.5 w-3.5" />
              {t("profiles.createFromCurrent")}
            </Button>
            {showDeploymentAction && selectedProfile && (
              <Button
                type="submit"
                form="profile-editor-form"
                variant="solid"
                size="compact"
                disabled={
                  selectionDisabled ||
                  deploymentDisabled ||
                  (target === "project" && !projectPath)
                }
              >
                <Upload className="h-3.5 w-3.5" />
                {deploymentLabel}
              </Button>
            )}
            {selectedProfile && (
              <Button
                type="button"
                variant="quiet"
                size="icon-compact"
                disabled={selectionDisabled}
                title={t("profiles.context.backToLive")}
                aria-label={t("profiles.context.backToLive")}
                onClick={() => onSelectProfile(null)}
              >
                <X className="h-3.5 w-3.5" />
              </Button>
            )}
          </div>
          {target === "project" && !projectPath && (
            <span className="w-full text-xs text-warning-text" role="status">
              {t("profiles.projects.empty")}
            </span>
          )}
          {target === "project" && selectedProject?.available === false && (
            <span className="w-full text-xs text-warning-text" role="status">
              {t("profiles.projects.unavailable")}
            </span>
          )}
        </div>
      </div>
    </>
  );
}

/**
 * 页头标题旁的轻量上下文胶囊：默认收起为「全局配置 ▾」，小白零干扰；
 * 点开即可切换全局/项目、挑选配置方案或从当前新建方案。
 */
export function AgentProfileContextTrigger({
  activeApp,
  providers,
  target,
  selectedProfileId,
  selectedProjectPath,
  selectionDisabled = false,
  onTargetChange,
  onSelectProfile,
  onSelectProject,
  onAddProject,
  onCreateProfile,
  onBeforeProfileChange,
  projectAdding = false,
  triggerRef,
}: Pick<
  AgentProfileBarProps,
  | "activeApp"
  | "providers"
  | "target"
  | "selectedProfileId"
  | "selectedProjectPath"
  | "selectionDisabled"
  | "onTargetChange"
  | "onSelectProfile"
  | "onSelectProject"
  | "onAddProject"
  | "onCreateProfile"
  | "onBeforeProfileChange"
  | "projectAdding"
> & {
  triggerRef?: Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data } = useProfilesQuery(Boolean(scope));
  if (!scope) return null;

  const profiles = (data?.profiles ?? []).filter(
    (profile) => profile.target === target && hasScopeSnapshot(profile, scope),
  );
  const selectedProfile = profiles.find(
    (profile) => profile.id === selectedProfileId,
  );
  const projects = data?.projects ?? [];
  const selectedProject = projects.find(
    (item) => item.path === selectedProjectPath,
  );
  const projectPath = selectedProject?.path ?? selectedProjectPath;
  const projectName = projectPath
    ? projectPath.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || projectPath
    : undefined;
  const appliedProfileId =
    target === "global"
      ? data?.current[SCOPE_RESPONSE_KEY[scope]]?.id
      : target === "project" && scope !== "claude-desktop"
        ? selectedProject?.deployed[scope]?.profileId
        : undefined;
  const appliedStale =
    target === "global"
      ? data?.current[SCOPE_RESPONSE_KEY[scope]]?.stale
      : target === "project" && scope !== "claude-desktop"
        ? selectedProject?.deployed[scope]?.stale
        : undefined;

  const isEditingDraft = Boolean(selectedProfileId);
  const isStaleDraft =
    isEditingDraft &&
    selectedProfileId === appliedProfileId &&
    Boolean(appliedStale);

  const triggerLabel = selectedProfile
    ? selectedProfile.name
    : target === "project"
      ? projectName ?? t("profiles.scope.project")
      : t("profiles.context.liveGlobal");

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          ref={triggerRef}
          type="button"
          disabled={selectionDisabled}
          aria-label={t("profiles.context.title")}
          className={cn(
            "inline-flex h-7 max-w-[200px] items-center gap-1.5 rounded-full border px-2.5 text-caption font-medium transition-colors disabled:opacity-50",
            isStaleDraft
              ? "border-warning/40 bg-warning-soft text-warning-text"
              : isEditingDraft
                ? "border-action-border bg-action-soft text-action-text"
                : target === "project"
                  ? "border-border-strong bg-surface text-fg-1 hover:bg-subtle"
                  : "border-border/70 bg-subtle/60 text-fg-2 hover:bg-subtle hover:text-fg-1",
          )}
        >
          <span
            aria-hidden="true"
            className={cn(
              "h-1.5 w-1.5 shrink-0 rounded-full",
              isStaleDraft
                ? "bg-warning"
                : isEditingDraft
                  ? "bg-action"
                  : "bg-success",
            )}
          />
          <span className="min-w-0 truncate">{triggerLabel}</span>
          <ChevronDown
            className="h-3 w-3 shrink-0 opacity-70"
            aria-hidden="true"
          />
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        sideOffset={8}
        className="w-[320px] space-y-3 rounded-panel p-3.5"
      >
        <div className="flex items-center justify-between gap-2">
          <span className="flex items-center gap-1.5 text-caption font-semibold text-fg-1">
            <Layers className="h-3.5 w-3.5 text-fg-2" aria-hidden="true" />
            {t("profiles.title")}
          </span>
          {scope !== "claude-desktop" && (
            <SegmentedControl
              size="sm"
              aria-label={t("profiles.scope.label")}
              value={target}
              onValueChange={(next) => {
                if (next === "project") setOpen(false);
                onTargetChange(next);
              }}
              items={[
                {
                  value: "global",
                  label: t("profiles.scope.global"),
                  disabled: selectionDisabled,
                },
                {
                  value: "project",
                  label: t("profiles.scope.project"),
                  disabled: selectionDisabled,
                },
              ]}
            />
          )}
        </div>

        {target === "project" && scope !== "claude-desktop" && (
          <div className="space-y-1">
            <div className="text-caption text-fg-3">
              {t("profiles.scope.project")}
            </div>
            <ProjectPicker
              projects={projects}
              selected={selectedProject}
              onSelect={onSelectProject}
              onAdd={onAddProject}
              beforeProjectChange={onBeforeProfileChange}
              adding={projectAdding}
              disabled={selectionDisabled}
            />
          </div>
        )}

        <div className="space-y-1">
          <div className="text-caption text-fg-3">
            {t("profiles.context.editingLabel")}
          </div>
          <ProfilePicker
            profiles={profiles}
            providers={providers}
            selected={selectedProfile}
            scope={scope}
            target={target}
            disabled={selectionDisabled}
            onSelect={(id) => {
              setOpen(false);
              onSelectProfile(id);
            }}
          />
        </div>

        <div className="flex items-center justify-between gap-2 border-t border-border/70 pt-2.5">
          <Button
            type="button"
            variant="neutral"
            size="compact"
            className="w-full"
            disabled={selectionDisabled}
            onClick={() => {
              setOpen(false);
              onBeforeProfileChange(() =>
                onCreateProfile({ scope, target, projectPath }),
              );
            }}
          >
            <Plus className="h-3.5 w-3.5" />
            {t("profiles.createFromCurrent")}
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
