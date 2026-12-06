import { useTranslation } from "react-i18next";
import {
  FolderCog,
  Layers,
  RefreshCw,
  Save,
  SlidersHorizontal,
} from "lucide-react";
import type { AppId } from "@/lib/api/types";
import { SCOPE_RESPONSE_KEY } from "@/lib/api/profiles";
import {
  useApplyProfileMutation,
  useProfilesQuery,
  useUpdateProfileMutation,
} from "@/lib/query/profiles";
import { Button } from "@/components/ui/button";
import { APP_PROFILE_SCOPE, hasScopeSnapshot } from "./scope";

interface AgentProfileBarProps {
  activeApp: AppId;
  managing: boolean;
  onToggleManage: () => void;
  onOpenProjects?: () => void;
}

/**
 * Agent 顶部配置方案上下文栏：
 * - 将「配置方案」置于具体原子页签（供应商 / MCP / Skills / 提示词）之上，体现编排关系；
 * - 下拉切换全局方案后立即应用，下方各页签内容随之同步切换；
 * - 提供「同步当前配置到方案」「重新应用」及「管理方案 / 项目方案」入口。
 */
export function AgentProfileBar({
  activeApp,
  managing,
  onToggleManage,
  onOpenProjects,
}: AgentProfileBarProps) {
  const { t } = useTranslation();
  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data } = useProfilesQuery();
  const applyMutation = useApplyProfileMutation();
  const updateMutation = useUpdateProfileMutation();

  if (!scope) return null;

  const globalProfiles = (data?.profiles ?? []).filter(
    (profile) =>
      profile.target === "global" && hasScopeSnapshot(profile, scope),
  );
  const projectCount = (data?.profiles ?? []).filter(
    (profile) =>
      profile.target === "project" && hasScopeSnapshot(profile, scope),
  ).length;
  const currentUse = data?.current[SCOPE_RESPONSE_KEY[scope]] ?? null;
  const activeProfile = currentUse
    ? (globalProfiles.find((profile) => profile.id === currentUse.id) ?? null)
    : null;
  const busy = applyMutation.isPending || updateMutation.isPending;

  return (
    <div
      role="region"
      aria-label={t("profiles.context.title")}
      className="mx-6 mt-2 flex min-h-10 shrink-0 flex-wrap items-center gap-2 rounded-panel border border-border bg-subtle/70 px-3 py-1.5 text-body"
    >
      <span className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
        <Layers className="h-3.5 w-3.5" aria-hidden="true" />
        {t("profiles.title")}
      </span>

      {globalProfiles.length > 0 ? (
        <select
          aria-label={t("profiles.context.switcherAria")}
          value={activeProfile?.id ?? ""}
          disabled={busy}
          onChange={(event) => {
            const nextId = event.target.value;
            if (!nextId) return;
            applyMutation.mutate({ id: nextId, scope });
          }}
          className="h-7 min-w-[140px] max-w-[240px] rounded-control border border-border bg-surface px-2 text-caption font-medium text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {!activeProfile && (
            <option value="">
              {t("profiles.context.available", {
                count: globalProfiles.length,
              })}
            </option>
          )}
          {globalProfiles.map((profile) => (
            <option key={profile.id} value={profile.id}>
              {profile.name}
            </option>
          ))}
        </select>
      ) : (
        <span className="text-caption text-fg-3">
          {t("profiles.inEffect.noProfile")}
        </span>
      )}

      {!activeProfile && (
        <span
          className="text-caption text-fg-2"
          title={t("agentWorkspace.globalConfigHint")}
        >
          {t("agentWorkspace.globalConfig")}
        </span>
      )}

      {activeProfile && (
        <span
          className={
            currentUse?.stale
              ? "text-caption text-warning-text"
              : "text-caption text-fg-3"
          }
        >
          {currentUse?.stale
            ? t("profiles.context.customized")
            : t("profiles.applied")}
        </span>
      )}

      {activeProfile && (
        <div className="flex items-center gap-1">
          {currentUse?.stale && (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={busy}
              onClick={() =>
                applyMutation.mutate({ id: activeProfile.id, scope })
              }
            >
              <RefreshCw className="h-3 w-3" />
              {t("profiles.applyAgain")}
            </Button>
          )}
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={busy}
            onClick={() =>
              updateMutation.mutate({
                id: activeProfile.id,
                resnapshot: true,
                scope,
              })
            }
          >
            <Save className="h-3 w-3" />
            {t("profiles.context.syncCurrent")}
          </Button>
        </div>
      )}

      {scope !== "claude-desktop" && onOpenProjects && (
        <Button
          type="button"
          variant="quiet"
          size="compact"
          onClick={onOpenProjects}
          className="ms-auto"
        >
          <FolderCog className="h-3.5 w-3.5" />
          {t("profiles.context.projectCount", { count: projectCount })}
        </Button>
      )}
      <Button
        type="button"
        variant={managing ? "solid" : "quiet"}
        size="compact"
        className={
          scope !== "claude-desktop" && onOpenProjects ? undefined : "ms-auto"
        }
        onClick={onToggleManage}
      >
        <SlidersHorizontal className="h-3.5 w-3.5" />
        {managing
          ? t("profiles.context.backToWorkspace")
          : t("profiles.context.manage")}
      </Button>
    </div>
  );
}
