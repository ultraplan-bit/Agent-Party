import { useTranslation } from "react-i18next";
import type { Profile, ProfileConfig, ProfileScope } from "@/lib/api/profiles";
import type { Prompt } from "@/lib/api/prompts";
import type { Provider } from "@/types";
import type { ProfileResourceGroup } from "./ProfileResourcesSection";

interface ProfileReviewSectionProps {
  hidden: boolean;
  profile: Profile;
  scope: ProfileScope;
  projectPath?: string;
  config: ProfileConfig;
  provider?: Provider;
  prompt?: Prompt;
  resources: ProfileResourceGroup[];
  currentMcpIds: string[];
  currentSkillIds: string[];
}

/** Review the destination and resource changes before writing any Agent files. */
export function ProfileReviewSection({
  hidden,
  profile,
  scope,
  projectPath,
  config,
  provider,
  prompt,
  resources,
  currentMcpIds,
  currentSkillIds,
}: ProfileReviewSectionProps) {
  const { t } = useTranslation();
  const project = profile.target === "project";
  return (
    <div hidden={hidden} className="space-y-5">
      <div className="space-y-2">
        <h2 className="text-lg font-semibold">{t("profiles.review.title")}</h2>
        <p className="text-sm text-fg-2">{t("profiles.review.description")}</p>
      </div>
      <dl className="divide-y divide-border rounded-panel border border-border bg-surface px-4">
        <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
          <dt className="text-sm text-fg-2">{t("profiles.review.destination")}</dt>
          <dd className="break-words text-sm font-medium [overflow-wrap:anywhere]">
            {project
              ? projectPath || t("profiles.review.noProject")
              : t("profiles.scope.global")}
          </dd>
        </div>
        <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
          <dt className="text-sm text-fg-2">{t("profiles.editor.provider")}</dt>
          <dd className="break-words text-sm font-medium">
            {project && config.claudeProjectConnection !== "direct"
              ? t("profiles.editor.projectConnectionInherit")
              : provider?.name ||
                (config.providerId
                  ? t("profiles.editor.missing", { id: config.providerId })
                  : t("profiles.editor.inheritProvider"))}
          </dd>
        </div>
        {scope !== "claude-desktop" && (
          <>
            <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
              <dt className="text-sm text-fg-2">{t("profiles.editor.model")}</dt>
              <dd className="break-words text-sm font-medium">
                {config.model || t("profiles.defaultModel")}
              </dd>
            </div>
            <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
              <dt className="text-sm text-fg-2">{t("profiles.editor.prompt")}</dt>
              <dd className="break-words text-sm font-medium">
                {prompt?.name ||
                  (config.promptId
                    ? t("profiles.editor.missing", { id: config.promptId })
                    : t("profiles.editor.noPrompt"))}
              </dd>
            </div>
          </>
        )}
      </dl>
      {scope !== "claude-desktop" && (
        <div className="space-y-3">
          <p className="text-sm text-fg-2">
            {t(project ? "profiles.review.projectComparison" : "profiles.review.globalComparison")}
          </p>
          {resources.map(({ key, kind, label, available }) => {
            const before = project
              ? profile.payload[kind][scope] ?? []
              : key === "mcpIds"
                ? currentMcpIds
                : currentSkillIds;
            const selected = config[key];
            const known = new Map(available.map((resource) => [resource.id, resource.name]));
            const displayName = (resourceId: string) =>
              known.get(resourceId) ||
              profile.payload.resourceNames?.[scope]?.[kind]?.[resourceId] ||
              resourceId;
            const added = selected.filter((resourceId) => !before.includes(resourceId));
            const removed = before.filter((resourceId) => !selected.includes(resourceId));
            const missing = selected.filter((resourceId) => !known.has(resourceId));
            return (
              <section key={key} className="space-y-3 rounded-panel border border-border bg-surface p-4">
                <h3 className="text-sm font-semibold">
                  {label} <span className="ms-1 font-normal text-fg-2">{t("profiles.editor.selectedCount", { count: selected.length })}</span>
                </h3>
                <p className="break-words text-sm text-fg-2">
                  {selected.length ? selected.map(displayName).join(" · ") : t("profiles.review.noneSelected")}
                </p>
                {added.length > 0 && <p className="text-sm text-success-text">{t("profiles.review.added", { names: added.map(displayName).join(" · ") })}</p>}
                {removed.length > 0 && <p className="text-sm text-warning-text">{t(project ? "profiles.review.removedFromProfile" : "profiles.review.disabled", { names: removed.map(displayName).join(" · ") })}</p>}
                {missing.length > 0 && <p role="status" className="text-sm text-warning-text">{t("profiles.review.missing", { names: missing.map(displayName).join(" · ") })}</p>}
              </section>
            );
          })}
        </div>
      )}
      <p className="rounded-control bg-subtle px-4 py-3 text-sm leading-relaxed text-fg-2">
        {t(project ? "profiles.editor.projectResourcesManagedHint" : "profiles.review.applyHint")}
      </p>
    </div>
  );
}
