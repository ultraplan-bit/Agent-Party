import type { Ref } from "react";
import { useTranslation } from "react-i18next";
import { Layers, Plus, Upload } from "lucide-react";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import {
  SCOPE_RESPONSE_KEY,
  type Profile,
  type ProfileTarget,
} from "@/lib/api/profiles";
import { useProfilesQuery } from "@/lib/query/profiles";
import { Button } from "@/components/ui/button";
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

  return (
    <>
      <div
        role="region"
        aria-label={t("profiles.context.title")}
        className="mx-6 mt-1.5 flex min-h-9 shrink-0 flex-wrap items-center gap-2 rounded-[9px] border border-border/75 bg-subtle/60 px-2.5 py-1 text-body dark:border-white/[0.07]"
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
          <span className="shrink-0">{t("profiles.context.editingLabel")}</span>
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
          className="text-caption text-fg-2"
        >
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
            variant="outline"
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
    </>
  );
}
