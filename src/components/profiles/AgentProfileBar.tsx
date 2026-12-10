import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Layers, Plus, Upload } from "lucide-react";
import type { AppId } from "@/lib/api/types";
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
import { ProfileActionsMenu } from "./ProfileActionsMenu";
import { ProfileCreateDialog } from "./ProfileCreateDialog";

export interface AgentProfileBarProps {
  activeApp: AppId;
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
  onProfileCreated: (profile: Profile, projectPath?: string) => void;
  onProfileCopied: (profile: Profile) => void;
  onProfileDeleted: (profile: Profile) => void;
  onBeforeProfileChange: (action: () => void) => void;
  projectAdding?: boolean;
}

/** Selects the draft context and owns profile lifecycle/apply actions. */
export function AgentProfileBar({
  activeApp,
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
  onProfileCreated,
  onProfileCopied,
  onProfileDeleted,
  onBeforeProfileChange,
  projectAdding = false,
}: AgentProfileBarProps) {
  const { t } = useTranslation();
  const [creating, setCreating] = useState(false);
  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data } = useProfilesQuery();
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
        className="mx-6 mt-3 flex min-h-12 shrink-0 flex-wrap items-center gap-2 rounded-panel border border-border bg-surface px-3 py-2 text-body"
      >
        <span className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
          <Layers className="h-4 w-4" aria-hidden="true" />
          {t("profiles.title")}
        </span>
        {scope !== "claude-desktop" && (
          <SegmentedControl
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
            adding={projectAdding}
            disabled={selectionDisabled}
          />
        )}
        <label className="flex min-w-0 items-center gap-2 text-caption text-fg-2">
          <span className="shrink-0">{t("profiles.context.editingLabel")}</span>
          <select
            aria-label={t("profiles.context.switcherAria")}
            value={selectedProfileId ?? ""}
            disabled={selectionDisabled}
            onChange={(event) => onSelectProfile(event.target.value || null)}
            className="h-8 min-w-[150px] max-w-[260px] rounded-control border border-border bg-surface px-2 text-sm font-medium text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
          >
            <option value="">
              {t(
                target === "project"
                  ? "profiles.context.chooseProjectProfile"
                  : "profiles.context.liveConfiguration",
              )}
            </option>
            {profiles.map((profile) => (
              <option key={profile.id} value={profile.id}>
                {profile.name}
              </option>
            ))}
          </select>
        </label>
        <span role="status" className="text-caption text-fg-2">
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
            type="button"
            variant="outline"
            size="compact"
            disabled={selectionDisabled}
            onClick={() => setCreating(true)}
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
      </div>
      {creating && (
        <ProfileCreateDialog
          scope={scope}
          target={target}
          projectPath={projectPath}
          onClose={() => setCreating(false)}
          onCreated={(profile, createdProjectPath) => {
            setCreating(false);
            onProfileCreated(profile, createdProjectPath);
          }}
        />
      )}
    </>
  );
}
