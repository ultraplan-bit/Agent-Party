import type { Dispatch, ReactNode, RefObject, SetStateAction } from "react";
import { ProfileProviderManagement } from "../ProfileProviderManagement";
import { ChevronDown, Pencil, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type {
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
  projectDirect: boolean;
  missingProjectProvider: boolean;
  checkingConnection: boolean;
  name: string;
  setName: (value: string) => void;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
  providers: Record<string, Provider>;
  provider?: Provider;
  projectProvider?: Provider;
  providerSelect: RefObject<HTMLSelectElement>;
  connectionStatus: ProfileConnectionStatus;
  selectClass: string;
  onChooseProjectProvider: () => void;
  onRestoreGlobal: () => void;
  onAddProvider: () => void;
  onEditProvider: (provider: Provider) => void;
  providerEditor: ReactNode;
  providerUpdated: boolean;
  providerSearch: string | null;
  onProviderSearch: (search: string | null) => void;
}

/** 「模型」页签：名称、供应商/连接选择、项目接入状态与模型字段。 */
export function ProfileModelsSection({
  hidden,
  autoFocusName = true,
  id,
  scope,
  project,
  projectDirect,
  missingProjectProvider,
  checkingConnection,
  name,
  setName,
  config,
  setConfig,
  providers,
  provider,
  projectProvider,
  providerSelect,
  connectionStatus,
  selectClass,
  onChooseProjectProvider,
  onRestoreGlobal,
  onAddProvider,
  onEditProvider,
  providerEditor,
  providerUpdated,
  providerSearch,
  onProviderSearch,
}: ProfileModelsSectionProps) {
  const { t } = useTranslation();
  const editing = Boolean(providerEditor);
  const inherited = project && !projectDirect;
  const configured = connectionStatus.data?.status === "configured";
  const privateProvider = projectDirect ? projectProvider : undefined;
  const findProvider = (providerId: string | null) =>
    privateProvider?.id === providerId
      ? privateProvider
      : providers[providerId ?? ""];
  const libraryOptions = Object.values(providers)
    .filter((item) => item.id !== privateProvider?.id)
    .map((item) => (
      <option key={item.id} value={item.id}>
        {item.name}
      </option>
    ));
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
                  {t(
                    projectDirect
                      ? "profiles.editor.projectConnectionDirect"
                      : "profiles.editor.projectConnectionInherit",
                  )}
                </span>
              </h2>
              {scope === "claude" && (
                <div className="flex flex-wrap gap-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={editing}
                    onClick={
                      projectDirect ? onRestoreGlobal : onChooseProjectProvider
                    }
                  >
                    {projectDirect
                      ? t("profiles.editor.restoreGlobalConnection")
                      : t("profiles.connection.chooseProvider", {
                          defaultValue: "选择项目供应商",
                        })}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={editing}
                    onClick={onAddProvider}
                  >
                    <Plus className="h-4 w-4" aria-hidden="true" />
                    {t("profiles.editor.newProjectProvider")}
                  </Button>
                </div>
              )}
            </div>
            {scope === "claude" && (
              <p className="text-xs leading-relaxed text-fg-2">
                {t(
                  projectDirect
                    ? "profiles.editor.projectConnectionDirectHint"
                    : "profiles.editor.projectConnectionInheritHint",
                )}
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
        {inherited && scope === "claude" && editing && (
          <div className="sm:col-span-2">{providerEditor}</div>
        )}
        <div className="space-y-2 text-sm sm:col-span-2">
          <label htmlFor={`${id}-provider`}>
            {t(
              project && !projectDirect
                ? "profiles.editor.projectModelProvider"
                : "profiles.editor.provider",
            )}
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
                const selected = findProvider(providerId);
                setConfig((current) =>
                  applyProviderModelDefaults(
                    { ...current, providerId },
                    selected,
                    scope,
                  ),
                );
              }}
            >
              <option value="">
                {t(
                  projectDirect
                    ? "profiles.editor.projectConnectionProviderPlaceholder"
                    : "profiles.editor.inheritProvider",
                )}
              </option>
              {config.providerId && !findProvider(config.providerId) && (
                <option value={config.providerId}>
                  {t("profiles.editor.missing", { id: config.providerId })}
                </option>
              )}
              {privateProvider && (
                <optgroup label={t("profiles.editor.projectProviderCopy")}>
                  <option value={privateProvider.id}>
                    {privateProvider.name}
                  </option>
                </optgroup>
              )}
              {projectDirect && libraryOptions.length ? (
                <optgroup label={t("profiles.editor.projectProviderTemplate")}>
                  {libraryOptions}
                </optgroup>
              ) : (
                libraryOptions
              )}
            </select>
            {!inherited && provider && (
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
            {!project && (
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
            )}
            {!project && (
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
            )}
          </div>
          {!inherited && providerEditor}
          {!inherited && providerUpdated && !editing && (
            <p role="status" className="text-xs text-fg-2">
              {t("notifications.updateSuccess")}
            </p>
          )}
          {!project && !editing && providerSearch !== null && !hidden && (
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
        {!projectDirect && (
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
