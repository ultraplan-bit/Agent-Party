import type { Dispatch, ReactNode, RefObject, SetStateAction } from "react";
import { ProfileProviderManagement } from "../ProfileProviderManagement";
import { ChevronDown, Pencil, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type {
  ClaudeProjectConnection,
  InheritedConnection,
  ProfileConfig,
  ProfileScope,
} from "@/lib/api/profiles";
import type { Provider } from "@/types";
import {
  ProfileModelFields,
  applyProviderModelDefaults,
} from "../ProfileModelFields";

/** 项目连接探测状态（与 ProfileEditPanel 内的 useQuery 结果一致）。 */
export interface ProfileConnectionStatus {
  data?: InheritedConnection;
  isFetching: boolean;
  refetch: () => Promise<unknown> | unknown;
}

interface ProfileModelsSectionProps {
  hidden: boolean;
  autoFocusName?: boolean;
  id: string;
  scope: ProfileScope;
  project: boolean;
  projectConnection: ClaudeProjectConnection;
  missingProjectProvider: boolean;
  checkingConnection: boolean;
  name: string;
  setName: (value: string) => void;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
  providers: Record<string, Provider>;
  provider?: Provider;
  providerSelect: RefObject<HTMLSelectElement>;
  connectionStatus: ProfileConnectionStatus;
  selectClass: string;
  onProjectConnectionChange: (mode: ClaudeProjectConnection) => void;
  onAddProvider: () => void;
  onEditProvider: (provider: Provider) => void;
  providerEditor: ReactNode;
  providerUpdated: boolean;
  providerSearch: string | null;
  onProviderSearch: (search: string | null) => void;
}

/** 「模型」页签：名称、统一供应商库选择与完整 CRUD、项目接入策略（继承/直连/CPA聚合）与模型字段。 */
export function ProfileModelsSection({
  hidden,
  autoFocusName = true,
  id,
  scope,
  project,
  projectConnection,
  missingProjectProvider,
  checkingConnection,
  name,
  setName,
  config,
  setConfig,
  providers,
  provider,
  providerSelect,
  connectionStatus,
  selectClass,
  onProjectConnectionChange,
  onAddProvider,
  onEditProvider,
  providerEditor,
  providerUpdated,
  providerSearch,
  onProviderSearch,
}: ProfileModelsSectionProps) {
  const { t } = useTranslation();
  const editing = Boolean(providerEditor);
  const projectDirect =
    project && scope === "claude" && projectConnection === "direct";
  const projectProxy =
    project && scope === "claude" && projectConnection === "proxy";
  const projectManaged = projectDirect || projectProxy;
  const inherited = project && !projectManaged;
  const configured = connectionStatus.data?.status === "configured";

  const providerList = Object.values(providers);
  const proxyMembers = config.claudeProjectProxyMembers ?? [];
  const toggleProxyMember = (memberId: string, checked: boolean) => {
    setConfig((current) => {
      const existing = current.claudeProjectProxyMembers ?? [];
      const next = checked
        ? [...new Set([...existing, memberId])]
        : existing.filter((item) => item !== memberId);
      const nextProviderId =
        current.providerId && (next.includes(current.providerId) || next.length === 0)
          ? current.providerId
          : (next[0] ?? current.providerId);
      return {
        ...current,
        providerId: nextProviderId,
        claudeProjectProxyMembers: next,
      };
    });
  };

  return (
    <div hidden={hidden} className="space-y-6">
      <div className="grid gap-4 rounded-panel border border-border bg-surface p-4 sm:grid-cols-2">
        <label className="space-y-2 text-sm">
          <span>{t("profiles.editor.name")}</span>
          <Input
            form="profile-editor-form"
            value={name}
            onChange={(event) => setName(event.target.value)}
            autoFocus={autoFocusName}
          />
        </label>
        {project && (
          <div className="space-y-2 sm:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-sm font-medium">
                {t("profiles.connection.section", { defaultValue: "API 接入" })}
                <span className="ms-2 inline-flex items-center rounded-control bg-subtle px-2 py-1 text-xs font-medium text-fg-2">
                  {projectProxy
                    ? t("profiles.editor.projectConnectionProxy", {
                        defaultValue: "项目本地路由 / 聚合 (CPA)",
                      })
                    : projectDirect
                      ? t("profiles.editor.projectConnectionDirect")
                      : t("profiles.editor.projectConnectionInherit")}
                </span>
              </h2>
              {scope === "claude" && (
                <div
                  role="group"
                  aria-label={t("profiles.connection.section", {
                    defaultValue: "API 接入",
                  })}
                  className="flex flex-wrap gap-1.5"
                >
                  {(
                    [
                      [
                        "inherit",
                        t("profiles.editor.projectConnectionInherit", {
                          defaultValue: "继承全局连接",
                        }),
                      ],
                      [
                        "direct",
                        t("profiles.editor.projectConnectionDirect", {
                          defaultValue: "项目独立直连",
                        }),
                      ],
                      [
                        "proxy",
                        t("profiles.editor.projectConnectionProxy", {
                          defaultValue: "项目本地路由 / 聚合",
                        }),
                      ],
                    ] as const
                  ).map(([mode, label]) => (
                    <Button
                      key={mode}
                      type="button"
                      size="sm"
                      variant={projectConnection === mode ? "default" : "outline"}
                      disabled={editing}
                      onClick={() => onProjectConnectionChange(mode)}
                    >
                      {label}
                    </Button>
                  ))}
                </div>
              )}
            </div>
            {scope === "claude" && (
              <p className="text-xs leading-relaxed text-fg-2">
                {projectProxy
                  ? t("profiles.editor.projectConnectionProxyHint", {
                      defaultValue:
                        "通过本机 CPA 网关路由请求，支持全部协议转换、托管 OAuth 账号以及项目级多供应商聚合；仅向 .claude/settings.local.json 写入本地网关地址与占位令牌，真实上游密钥不落盘项目目录。",
                    })
                  : projectDirect
                    ? t("profiles.editor.projectConnectionDirectHint")
                    : t("profiles.editor.projectConnectionInheritHint")}
              </p>
            )}
            {projectDirect && (
              <p className="text-xs leading-relaxed text-fg-2">
                {t("profiles.editor.projectConnectionCredentialsHint")}
              </p>
            )}
            {inherited && scope === "claude" && !editing && (
              <div
                role="status"
                className={`flex flex-wrap items-center gap-x-3 gap-y-1 rounded-control px-3 py-2 text-sm ${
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
                <div className="ms-auto">
                  <Button
                    type="button"
                    size="compact"
                    variant={configured ? "ghost" : "outline"}
                    disabled={connectionStatus.isFetching}
                    onClick={() => void connectionStatus.refetch()}
                  >
                    {t(configured ? "common.refresh" : "common.retry")}
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}
        <div className="space-y-2 text-sm sm:col-span-2">
          <label htmlFor={`${id}-provider`}>
            {projectProxy
              ? t("profiles.editor.projectProxyPrimaryProvider", {
                  defaultValue: "主路由供应商",
                })
              : project && !projectManaged
                ? t("profiles.editor.projectModelProvider")
                : t("profiles.editor.provider")}
          </label>
          <div className="flex flex-wrap items-start gap-2">
            <select
              id={`${id}-provider`}
              ref={providerSelect}
              disabled={editing}
              className={`${selectClass} min-w-0 flex-1 basis-full sm:basis-40`}
              value={config.providerId ?? ""}
              aria-invalid={missingProjectProvider || undefined}
              aria-describedby={
                missingProjectProvider ? `${id}-provider-error` : undefined
              }
              onChange={(event) => {
                const providerId = event.target.value || null;
                const selected = providers[providerId ?? ""];
                setConfig((current) => {
                  const next = applyProviderModelDefaults(
                    { ...current, providerId },
                    selected,
                    scope,
                  );
                  if (projectProxy && providerId) {
                    const existing = current.claudeProjectProxyMembers ?? [];
                    next.claudeProjectProxyMembers = existing.includes(providerId)
                      ? existing
                      : [providerId, ...existing];
                  }
                  return next;
                });
              }}
            >
              <option value="">
                {t(
                  projectManaged
                    ? "profiles.editor.projectConnectionProviderPlaceholder"
                    : "profiles.editor.inheritProvider",
                )}
              </option>
              {config.providerId && !providers[config.providerId] && (
                <option value={config.providerId}>
                  {t("profiles.editor.missing", { id: config.providerId })}
                </option>
              )}
              {providerList.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
            {provider && (
              <Button
                type="button"
                variant="outline"
                className="h-10 shrink-0"
                disabled={editing}
                onClick={() => onEditProvider(provider)}
              >
                <Pencil className="h-4 w-4" aria-hidden="true" />
                {t("provider.editProvider")}
              </Button>
            )}
            <Button
              type="button"
              variant="outline"
              className="h-10 shrink-0"
              disabled={editing}
              onClick={onAddProvider}
            >
              <Plus className="h-4 w-4" aria-hidden="true" />
              {t("profiles.editor.newProvider")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              className="h-10 shrink-0"
              disabled={editing}
              aria-expanded={!editing && providerSearch !== null}
              onClick={() =>
                onProviderSearch(providerSearch === null ? "" : null)
              }
            >
              {t("profiles.editor.manageProviders")}
              <ChevronDown
                aria-hidden="true"
                className={
                  !editing && providerSearch !== null
                    ? "h-4 w-4 rotate-180"
                    : "h-4 w-4"
                }
              />
            </Button>
          </div>
          {projectProxy && providerList.length > 0 && !editing && (
            <div className="space-y-2 rounded-control border border-border bg-subtle p-3">
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-medium text-fg-1">
                  {t("profiles.editor.projectProxyMembers", {
                    defaultValue: "项目级聚合供应商（多选启用 CPA 聚合）",
                  })}
                </span>
                <span className="text-xs text-fg-2">
                  {t("profiles.editor.projectProxyMembersCount", {
                    count: proxyMembers.length,
                    defaultValue: "已选 {{count}} 个",
                  })}
                </span>
              </div>
              <div className="flex flex-wrap gap-2">
                {providerList.map((item) => {
                  const checked =
                    proxyMembers.includes(item.id) ||
                    (proxyMembers.length === 0 && config.providerId === item.id);
                  return (
                    <label
                      key={item.id}
                      className="inline-flex cursor-pointer items-center gap-1.5 rounded-control border border-border bg-surface px-2.5 py-1 text-xs text-fg-1"
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={(e) =>
                          toggleProxyMember(item.id, e.target.checked)
                        }
                      />
                      <span>{item.name}</span>
                    </label>
                  );
                })}
              </div>
            </div>
          )}
          {providerEditor}
          {providerUpdated && !editing && (
            <p role="status" className="text-xs text-fg-2">
              {t("notifications.updateSuccess")}
            </p>
          )}
          {!editing && providerSearch !== null && !hidden && (
            <ProfileProviderManagement
              scope={scope}
              providers={providers}
              selectedId={config.providerId}
              search={providerSearch}
              onSearch={onProviderSearch}
              onEdit={onEditProvider}
            />
          )}
        </div>
        {missingProjectProvider && !editing && (
          <p
            id={`${id}-provider-error`}
            role="alert"
            className="text-sm text-danger-text sm:col-span-2"
          >
            {t("profiles.editor.projectConnectionProviderRequired")}
          </p>
        )}
        {!projectManaged && (
          <p className="text-xs leading-relaxed text-fg-2 sm:col-span-2">
            {t(
              project
                ? "profiles.editor.projectModelProviderHint"
                : "profiles.editor.providerReferenceHint",
            )}
          </p>
        )}
      </div>
      {scope !== "claude-desktop" && (
        <ProfileModelFields
          key={`${scope}:${provider?.id ?? "inherit"}`}
          provider={provider}
          scope={scope as Exclude<ProfileScope, "claude-desktop">}
          config={config}
          setConfig={setConfig}
        />
      )}
    </div>
  );
}
