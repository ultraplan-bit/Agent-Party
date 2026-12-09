import { useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderCog, Layers, Pencil, SlidersHorizontal } from "lucide-react";
import type { AppId } from "@/lib/api/types";
import { SCOPE_RESPONSE_KEY } from "@/lib/api/profiles";
import { useProfilesQuery } from "@/lib/query/profiles";
import { Button } from "@/components/ui/button";
import { APP_PROFILE_SCOPE, hasScopeSnapshot } from "./scope";

interface AgentProfileBarProps {
  activeApp: AppId;
  managing: boolean;
  onToggleManage: () => void;
  onOpenProjects?: () => void;
  onEditProfile?: (id: string, tab: "models" | "review") => void;
}

/** Choosing a profile opens its draft; writing Agent files is always explicit. */
export function AgentProfileBar({
  activeApp,
  managing,
  onToggleManage,
  onOpenProjects,
  onEditProfile,
}: AgentProfileBarProps) {
  const { t } = useTranslation();
  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data } = useProfilesQuery();
  const [choice, setChoice] = useState<{ app: AppId; id: string } | null>(null);
  if (!scope) return null;

  const globalProfiles = (data?.profiles ?? []).filter(
    (profile) => profile.target === "global" && hasScopeSnapshot(profile, scope),
  );
  const projectCount = (data?.profiles ?? []).filter(
    (profile) => profile.target === "project" && hasScopeSnapshot(profile, scope),
  ).length;
  const currentUse = data?.current[SCOPE_RESPONSE_KEY[scope]];
  const activeProfile = globalProfiles.find((profile) => profile.id === currentUse?.id);
  const chosenProfile = choice?.app === activeApp
    ? globalProfiles.find((profile) => profile.id === choice.id)
    : undefined;
  const selected = chosenProfile ?? activeProfile;
  const openEditor = (tab: "models" | "review") => {
    if (selected && onEditProfile) onEditProfile(selected.id, tab);
    else onToggleManage();
  };

  return (
    <div
      role="region"
      aria-label={t("profiles.context.title")}
      className="mx-6 mt-3 flex min-h-12 shrink-0 flex-wrap items-center gap-2 rounded-panel border border-border bg-surface px-3 py-2 text-body"
    >
      <span className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
        <Layers className="h-4 w-4" aria-hidden="true" />
        {t("profiles.title")}
      </span>
      {globalProfiles.length ? (
        <select
          aria-label={t("profiles.context.switcherAria")}
          value={selected?.id ?? ""}
          onChange={(event) => {
            const id = event.target.value;
            if (!id) return;
            setChoice({ app: activeApp, id });
            onEditProfile?.(id, "models");
          }}
          className="h-8 min-w-[140px] max-w-[240px] rounded-control border border-border bg-surface px-2 text-sm font-medium text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {!selected && <option value="">{t("profiles.context.available", { count: globalProfiles.length })}</option>}
          {globalProfiles.map((profile) => <option key={profile.id} value={profile.id}>{profile.name}</option>)}
        </select>
      ) : <span className="text-caption text-fg-3">{t("profiles.inEffect.noProfile")}</span>}
      {selected && (
        <>
          <Button type="button" variant="quiet" size="compact" onClick={() => openEditor("models")}>
            <Pencil className="h-3.5 w-3.5" />{t("common.edit")}
          </Button>
          <Button type="button" variant="neutral" size="compact" onClick={() => openEditor("review")}>
            {t("profiles.editor.reviewAndApply")}
          </Button>
        </>
      )}
      <span role="status" className="text-caption text-fg-2">
        {activeProfile
          ? t(currentUse?.stale ? "profiles.context.pending" : "profiles.context.active", { name: activeProfile.name })
          : t("agentWorkspace.globalConfig")}
      </span>
      <div className="ms-auto flex flex-wrap items-center gap-1">
        {scope !== "claude-desktop" && onOpenProjects && (
          <Button type="button" variant="quiet" size="compact" onClick={onOpenProjects}>
            <FolderCog className="h-3.5 w-3.5" />{t("profiles.context.projectCount", { count: projectCount })}
          </Button>
        )}
        <Button type="button" variant={managing ? "solid" : "quiet"} size="compact" onClick={onToggleManage}>
          <SlidersHorizontal className="h-3.5 w-3.5" />
          {t(managing ? "profiles.context.backToWorkspace" : "profiles.context.manage")}
        </Button>
      </div>
    </div>
  );
}
