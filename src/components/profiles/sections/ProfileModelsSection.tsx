import type { Dispatch, ReactNode, RefObject, SetStateAction } from "react";
import { ProfileProviderManagement } from "../ProfileProviderManagement";
import { ProjectCpaGatewaySection } from "./ProjectCpaGatewaySection";
import { ChevronDown, Pencil, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import type {
  ClaudeProjectConnection,
  InheritedConnection,
  ProfileConfig,
  ProfileScope,
} from "@/lib/api/profiles";
import type { FetchedModel } from "@/lib/api/model-fetch";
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
  /** Resolved global Codex provider used to fetch live models in Codex project profiles. */
  codexFetchProvider?: Provider;
  /** Optional live CPA model fetcher when Codex global connection is CPA Gateway. */
  codexCustomModelFetcher?: () => Promise<FetchedModel[]>;
  providerSelect: RefObject<HTMLButtonElement>;
  connectionStatus: ProfileConnectionStatus;
  selectClass?: string;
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
  codexFetchProvider,
  codexCustomModelFetcher,
  providerSelect,
  connectionStatus,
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
  const isCodexProject = project && scope === "codex";
  const projectDirect =
    project && scope === "claude" && projectConnection === "direct";
  const projectProxy =
    project && scope === "claude" && projectConnection === "proxy";
  const projectManaged = projectDirect || projectProxy;
  const inherited = project && !projectManaged;
  const configured = connectionStatus.data?.status === "configured";

  const providerList = Object.values(providers);

  return (
    <div hidden={hidden} className="space-y-5">
      <div
        className={cn(
          "grid gap-4 p-5 sm:grid-cols-2",
          SURFACE_CARD_CLASS,
        )}
      >
        <label className="space-y-2 text-body">
          <span className="font-medium text-fg-1">
            {t("profiles.editor.name")}
          </span>
          <Input
            form="profile-editor-form"
            value={name}
            onChange={(event) => setName(event.target.value)}
            autoFocus={autoFocusName}
          />
        </label>
        {project && scope === "claude" && (
          <div className="space-y-2 sm:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="m-0 text-body font-medium text-fg-1">
                {t("profiles.connection.section", { defaultValue: "API 接入" })}
                <span className="ms-2 inline-flex items-center rounded-control bg-subtle px-2 py-0.5 text-caption font-medium text-fg-2">
                  {projectProxy
                    ? t("profiles.editor.projectConnectionProxy", {
                        defaultValue: "项目 CPA 路由",
                      })
                    : projectDirect
                      ? t("profiles.editor.projectConnectionDirect")
                      : t("profiles.editor.projectConnectionInherit")}
                </span>
              </h2>
              {scope === "claude" && (
                <SegmentedControl<ClaudeProjectConnection>
                  size="sm"
                  aria-label={t("profiles.connection.section", {
                    defaultValue: "API 接入",
                  })}
                  value={projectConnection}
                  onValueChange={onProjectConnectionChange}
                  items={[
                    {
                      value: "inherit",
                      label: t("profiles.editor.projectConnectionInherit", {
                        defaultValue: "继承全局连接",
                      }),
                      disabled: editing,
                    },
                    {
                      value: "direct",
                      label: t("profiles.editor.projectConnectionDirect", {
                        defaultValue: "项目独立直连",
                      }),
                      disabled: editing,
                    },
                    {
                      value: "proxy",
                      label: t("profiles.editor.projectConnectionProxy", {
                        defaultValue: "项目 CPA 路由",
                      }),
                      disabled: editing,
                    },
                  ]}
                />
              )}
            </div>
            {scope === "claude" && (
              <p className="text-xs leading-relaxed text-fg-2">
                {projectProxy
                  ? t("profiles.editor.projectConnectionProxyHint", {
                      defaultValue:
                        "通过当前 CPA 网关（本地或远程）路由请求，不依赖本地直连供应商库；支持全部协议转换、CPA API Key 渠道与 OAuth 账号池。仅向 .claude/settings.local.json 写入网关地址、项目专属密钥与所选模型，真实上游密钥不落盘项目目录。",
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
        {!projectProxy && !isCodexProject && (
          <div className="space-y-2 text-sm sm:col-span-2">
            <label htmlFor={`${id}-provider`}>
              {project && !projectManaged
                ? t("profiles.editor.projectModelProvider")
                : t("profiles.editor.provider")}
            </label>
            <div className="flex flex-wrap items-start gap-2">
              <Select
                disabled={editing}
                value={config.providerId ?? "__inherit__"}
                onValueChange={(raw) => {
                  const providerId = raw === "__inherit__" ? null : raw;
                  const selected = providers[providerId ?? ""];
                  setConfig((current) =>
                    applyProviderModelDefaults(
                      { ...current, providerId },
                      selected,
                      scope,
                    ),
                  );
                }}
              >
                <SelectTrigger
                  id={`${id}-provider`}
                  ref={providerSelect}
                  className="min-w-0 flex-1 basis-full sm:basis-40"
                  aria-invalid={missingProjectProvider || undefined}
                  aria-describedby={
                    missingProjectProvider ? `${id}-provider-error` : undefined
                  }
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="__inherit__">
                    {t(
                      projectManaged
                        ? "profiles.editor.projectConnectionProviderPlaceholder"
                        : "profiles.editor.inheritProvider",
                    )}
                  </SelectItem>
                  {config.providerId && !providers[config.providerId] && (
                    <SelectItem value={config.providerId}>
                      {t("profiles.editor.missing", { id: config.providerId })}
                    </SelectItem>
                  )}
                  {providerList.map((item) => (
                    <SelectItem key={item.id} value={item.id}>
                      {item.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              {provider && (
                <Button
                  type="button"
                  variant="outline"
                  size="regular"
                  className="shrink-0"
                  disabled={editing}
                  onClick={() => onEditProvider(provider)}
                >
                  <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                  {t("provider.editProvider")}
                </Button>
              )}
              <Button
                type="button"
                variant="outline"
                size="regular"
                className="shrink-0"
                disabled={editing}
                onClick={onAddProvider}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                {t("profiles.editor.newProvider")}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="regular"
                className="shrink-0"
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
                      ? "h-3.5 w-3.5 rotate-180"
                      : "h-3.5 w-3.5"
                  }
                />
              </Button>
            </div>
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
        )}
        {missingProjectProvider && !editing && (
          <p
            id={`${id}-provider-error`}
            role="alert"
            className="text-sm text-danger-text sm:col-span-2"
          >
            {t("profiles.editor.projectConnectionProviderRequired")}
          </p>
        )}
        {!projectManaged && !isCodexProject && (
          <p className="text-xs leading-relaxed text-fg-2 sm:col-span-2">
            {t(
              project
                ? "profiles.editor.projectModelProviderHint"
                : "profiles.editor.providerReferenceHint",
            )}
          </p>
        )}
      </div>
      {projectProxy ? (
        <ProjectCpaGatewaySection config={config} setConfig={setConfig} />
      ) : (
        scope !== "claude-desktop" && (
          <ProfileModelFields
            key={`${scope}:${(isCodexProject ? (codexFetchProvider?.id ?? (codexCustomModelFetcher ? "cpa" : "inherit")) : provider?.id) ?? "inherit"}`}
            provider={isCodexProject ? (codexFetchProvider ?? provider) : provider}
            scope={scope as Exclude<ProfileScope, "claude-desktop">}
            config={config}
            setConfig={setConfig}
            hideResetModels={isCodexProject}
            customModelFetcher={isCodexProject ? codexCustomModelFetcher : undefined}
          />
        )
      )}
    </div>
  );
}
