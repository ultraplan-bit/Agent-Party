import { readPermissionFields } from "../profilePermissions";
import { CODEX_REASONING_LEVELS } from "@/components/providers/forms/codex/catalogRows";
import {
  CLAUDE_MODEL_ROLE_FIELDS,
  CLAUDE_SUBAGENT_MODEL_FIELD,
} from "@/components/providers/forms/modelSettings";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import type {
  InheritedConnection,
  Profile,
  ProfileConfig,
  ProfileScope,
} from "@/lib/api/profiles";
import type { Prompt } from "@/lib/api/prompts";
import type { Provider } from "@/types";
import type { ProfileResourceGroup } from "./ProfileResourcesSection";

interface ProfileReviewSectionProps {
  hidden: boolean;
  profile: Profile;
  scope: ProfileScope;
  projectPath?: string;
  config: ProfileConfig;
  saved: ProfileConfig;
  provider?: Provider;
  connection?: InheritedConnection;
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
  saved,
  provider,
  connection,
  prompt,
  resources,
  currentMcpIds,
  currentSkillIds,
}: ProfileReviewSectionProps) {
  const { t } = useTranslation();
  if (hidden) return null;
  const project = profile.target === "project";
  const direct =
    project &&
    scope === "claude" &&
    config.claudeProjectConnection === "direct";
  const proxy =
    project &&
    scope === "claude" &&
    config.claudeProjectConnection === "proxy";
  const inherited = project && !direct && !proxy;
  const isCodexProject = project && scope === "codex";
  const providerName =
    provider?.name ||
    (config.providerId
      ? t("profiles.editor.missing", { id: config.providerId })
      : t(
          direct || proxy
            ? "profiles.editor.projectConnectionProviderPlaceholder"
            : "profiles.editor.inheritProvider",
        ));
  const changes: { label: string; before: string; after: string }[] = [];
  const compare = (label: string, before = "", after = "") => {
    if (before !== after)
      changes.push({
        label,
        before: before || t("guidedModels.default"),
        after: after || t("guidedModels.default"),
      });
  };
  if (scope !== "claude-desktop") {
    compare("profiles.editor.model", saved.model, config.model);
    const fields =
      scope === "codex"
        ? [
            ["model_reasoning_effort", "profiles.editor.mainReasoningEffort"],
            [
              "plan_mode_reasoning_effort",
              "profiles.editor.planReasoningEffort",
            ],
            ["model_context_window", "codexConfig.catalogColumnContext"],
            ["model_auto_compact_token_limit", "codexConfig.autoCompactLimit"],
            ["agents.max_threads", "codexConfig.agentMaxThreadsLabel"],
            ["agents.default_subagent_model", "codexConfig.subagentModelLabel"],
            [
              "agents.default_subagent_reasoning_effort",
              "codexConfig.subagentReasoningEffortLabel",
            ],
          ]
        : [
            ...CLAUDE_MODEL_ROLE_FIELDS.map(({ modelField, labelKey }) => [
              modelField,
              labelKey,
            ]),
            [CLAUDE_SUBAGENT_MODEL_FIELD, "providerForm.modelRoleSubagent"],
          ];
    for (const [key, label] of fields) {
      const display = (value: string) =>
        key.endsWith("reasoning_effort") &&
        CODEX_REASONING_LEVELS.some((level) => level === value)
          ? t("guidedModels.effort." + value)
          : value;
      compare(
        label,
        display(saved.modelSettings[key]),
        display(config.modelSettings[key]),
      );
    }
    const previous = readPermissionFields(scope, saved.nativeConfig);
    for (const field of readPermissionFields(scope, config.nativeConfig)) {
      const before = previous.find((item) => item.key === field.key);
      if (before)
        compare(field.label, t(before.selectedLabel), t(field.selectedLabel));
    }
  }
  return (
    <div className="space-y-5">
      <div className="space-y-2">
        <h2 className="text-lg font-semibold">{t("profiles.review.title")}</h2>
        <p className="text-sm text-fg-2">{t("profiles.review.description")}</p>
      </div>
      <dl className={cn("divide-y divide-border px-4", SURFACE_CARD_CLASS)}>
        <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
          <dt className="text-sm text-fg-2">
            {t("profiles.review.destination")}
          </dt>
          <dd className="break-words text-sm font-medium [overflow-wrap:anywhere]">
            {project
              ? projectPath || t("profiles.review.noProject")
              : t("profiles.scope.global")}
          </dd>
        </div>
        {inherited && !isCodexProject && (
          <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
            <dt className="text-sm text-fg-2">
              {t("profiles.editor.projectConnection")}
            </dt>
            <dd className="break-words text-sm font-medium">
              {scope === "claude" ? (
                <>
                  <span>
                    {connection?.status === "configured"
                      ? connection.providerName ||
                        t("profiles.connection.configured")
                      : connection?.status === "missing"
                        ? t("profiles.connection.missing")
                        : t("profiles.connection.unknown")}
                  </span>
                  {connection?.source && (
                    <span className="text-fg-2">
                      {" "}
                      · {t("profiles.connection.sources." + connection.source)}
                    </span>
                  )}
                </>
              ) : (
                t("profiles.editor.projectConnectionInherit")
              )}
            </dd>
          </div>
        )}
        {!isCodexProject && (
          <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
            <dt className="text-sm text-fg-2">
              {t(
                inherited
                  ? "profiles.editor.projectModelProvider"
                  : direct || proxy
                    ? "profiles.editor.projectConnection"
                    : "profiles.editor.provider",
              )}
            </dt>
            <dd className="break-words text-sm font-medium [overflow-wrap:anywhere]">
              {proxy ? (
                t("profiles.editor.projectConnectionProxy", {
                  defaultValue: "项目 CPA 路由",
                })
              ) : (
                <>
                  {providerName}
                  {direct && (
                    <span className="text-fg-2">
                      {" "}
                      · {t("profiles.editor.projectConnectionDirect")}
                    </span>
                  )}
                </>
              )}
              {inherited && (
                <p className="mt-1 text-xs font-normal leading-relaxed text-fg-2">
                  {t("profiles.editor.projectModelProviderHint")}
                </p>
              )}
            </dd>
          </div>
        )}
        {scope !== "claude-desktop" && (
          <>
            <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
              <dt className="text-sm text-fg-2">
                {t("profiles.editor.model")}
              </dt>
              <dd className="break-words text-sm font-medium">
                {config.model || t("profiles.defaultModel")}
              </dd>
            </div>
            <div className="grid gap-1 py-3 sm:grid-cols-[140px_1fr]">
              <dt className="text-sm text-fg-2">
                {t("profiles.editor.prompt")}
              </dt>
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
      {changes.length > 0 && (
        <section className={cn("space-y-3 p-4", SURFACE_CARD_CLASS)}>
          <h3 className="text-sm font-semibold">
            {t("profiles.review.draftChanges")}
          </h3>
          <dl className="space-y-2 text-sm">
            {changes.map(({ label, before, after }) => (
              <div key={label} className="grid gap-1 sm:grid-cols-[160px_1fr]">
                <dt className="text-fg-2">{t(label)}</dt>
                <dd className="[overflow-wrap:anywhere]">
                  <span className="text-fg-2">{before} → </span>
                  <strong className="font-medium">{after}</strong>
                </dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      {scope !== "claude-desktop" && (
        <div className="space-y-3">
          <p className="text-sm text-fg-2">
            {t(
              project
                ? "profiles.review.projectComparison"
                : "profiles.review.globalComparison",
            )}
          </p>
          {resources.map(({ key, kind, label, available }) => {
            const before = project
              ? (profile.payload[kind][scope] ?? [])
              : key === "mcpIds"
                ? currentMcpIds
                : currentSkillIds;
            const selected = config[key];
            const known = new Map(
              available.map((resource) => [resource.id, resource.name]),
            );
            const displayName = (resourceId: string) =>
              known.get(resourceId) ||
              profile.payload.resourceNames?.[scope]?.[kind]?.[resourceId] ||
              resourceId;
            const added = selected.filter(
              (resourceId) => !before.includes(resourceId),
            );
            const removed = before.filter(
              (resourceId) => !selected.includes(resourceId),
            );
            const missing = selected.filter(
              (resourceId) => !known.has(resourceId),
            );
            return (
              <section
                key={key}
                className={cn("space-y-3 p-4", SURFACE_CARD_CLASS)}
              >
                <h3 className="text-sm font-semibold">
                  {label}{" "}
                  <span className="ms-1 font-normal text-fg-2">
                    {t("profiles.editor.selectedCount", {
                      count: selected.length,
                    })}
                  </span>
                </h3>
                <p className="break-words text-sm text-fg-2">
                  {selected.length
                    ? selected.map(displayName).join(" · ")
                    : t("profiles.review.noneSelected")}
                </p>
                {added.length > 0 && (
                  <p className="text-sm text-success-text">
                    {t("profiles.review.added", {
                      names: added.map(displayName).join(" · "),
                    })}
                  </p>
                )}
                {removed.length > 0 && (
                  <p className="text-sm text-warning-text">
                    {t(
                      project
                        ? "profiles.review.removedFromProfile"
                        : "profiles.review.disabled",
                      { names: removed.map(displayName).join(" · ") },
                    )}
                  </p>
                )}
                {missing.length > 0 && (
                  <p role="status" className="text-sm text-warning-text">
                    {t("profiles.review.missing", {
                      names: missing.map(displayName).join(" · "),
                    })}
                  </p>
                )}
              </section>
            );
          })}
        </div>
      )}
      <p className="rounded-control bg-subtle px-4 py-3 text-sm leading-relaxed text-fg-2">
        {t(
          project
            ? "profiles.editor.projectResourcesManagedHint"
            : "profiles.review.applyHint",
        )}
      </p>
    </div>
  );
}
