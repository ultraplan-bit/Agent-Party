import type { Dispatch, RefObject, SetStateAction } from "react";
import { Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type {
  InheritedConnection,
  ProfileConfig,
  ProfileScope,
} from "@/lib/api/profiles";
import type { Provider } from "@/types";
import { ProfileModelFields, applyProviderModelDefaults } from "../ProfileModelFields";

/** 项目连接探测状态（与 ProfileEditPanel 内的 useQuery 结果一致）。 */
export interface ProfileConnectionStatus {
  data?: InheritedConnection;
  isFetching: boolean;
  refetch: () => Promise<unknown> | unknown;
}

interface ProfileModelsSectionProps {
  hidden: boolean;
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
  providerSelect: RefObject<HTMLSelectElement>;
  connectionStatus: ProfileConnectionStatus;
  selectClass: string;
  onChooseProjectProvider: () => void;
  onAddProvider: () => void;
}

/** 「模型」页签：名称、供应商/连接选择、项目接入状态与模型字段。 */
export function ProfileModelsSection({
  hidden,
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
  providerSelect,
  connectionStatus,
  selectClass,
  onChooseProjectProvider,
  onAddProvider,
}: ProfileModelsSectionProps) {
  const { t } = useTranslation();
  return (
    <div hidden={hidden} className="space-y-6">
      <div className="grid gap-4 rounded-panel border border-border bg-surface p-4 sm:grid-cols-2">
        <label className="space-y-2 text-sm">
          <span>{t("profiles.editor.name")}</span>
          <Input
            value={name}
            onChange={(event) => setName(event.target.value)}
            autoFocus
          />
        </label>
        {project && scope === "claude" && (
          <div className="space-y-2 sm:col-span-2">
            <h2 className="text-sm font-medium">
              {t("profiles.connection.section", { defaultValue: "API 接入" })}
            </h2>
            <label className="block space-y-2 text-sm">
              <span>{t("profiles.editor.projectConnection")}</span>
              <select
                className={selectClass}
                value={config.claudeProjectConnection ?? "inherit"}
                aria-describedby={`${id}-project-connection-hint`}
                onChange={(event) =>
                  setConfig((current) => ({
                    ...current,
                    claudeProjectConnection:
                      event.target.value === "direct" ? "direct" : "inherit",
                  }))
                }
              >
                <option value="inherit">
                  {t("profiles.editor.projectConnectionInherit")}
                </option>
                <option value="direct">
                  {t("profiles.editor.projectConnectionDirect")}
                </option>
              </select>
            </label>
            <p
              id={`${id}-project-connection-hint`}
              className="text-xs leading-relaxed text-fg-2"
            >
              {t(
                projectDirect
                  ? "profiles.editor.projectConnectionDirectHint"
                  : "profiles.editor.projectConnectionInheritHint",
              )}
            </p>
            {projectDirect && (
              <p className="text-xs leading-relaxed text-fg-2">
                {t("profiles.editor.projectConnectionCredentialsHint")}
              </p>
            )}
            {!projectDirect && (
              <div
                role="status"
                className={`space-y-2 rounded-control p-3 text-sm ${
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
                <div className="flex flex-wrap gap-2">
                  {connectionStatus.data?.status === "missing" && (
                    <Button
                      type="button"
                      size="sm"
                      onClick={onChooseProjectProvider}
                    >
                      {t("profiles.connection.chooseProvider", {
                        defaultValue: "选择项目供应商",
                      })}
                    </Button>
                  )}
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={connectionStatus.isFetching}
                    onClick={() => void connectionStatus.refetch()}
                  >
                    {t("common.retry")}
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}
        <div className="space-y-2 text-sm">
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
              className={`${selectClass} min-w-0 flex-1 basis-40`}
              value={config.providerId ?? ""}
              aria-invalid={missingProjectProvider || undefined}
              aria-describedby={
                missingProjectProvider ? `${id}-provider-error` : undefined
              }
              onChange={(event) => {
                if (event.target.value === "__new_provider__") {
                  onAddProvider();
                  return;
                }
                const providerId = event.target.value || null;
                setConfig((current) => applyProviderModelDefaults(
                  { ...current, providerId },
                  providers[providerId ?? ""],
                  scope,
                ));
              }}
            >
              <option value="">
                {t(
                  projectDirect
                    ? "profiles.editor.projectConnectionProviderPlaceholder"
                    : "profiles.editor.inheritProvider",
                )}
              </option>
              {config.providerId && !providers[config.providerId] && (
                <option value={config.providerId}>
                  {t("profiles.editor.missing", { id: config.providerId })}
                </option>
              )}
              {Object.values(providers).map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
              <option value="__new_provider__">
                + {t("profiles.editor.newProvider")}
              </option>
            </select>
            <Button
              type="button"
              variant="outline"
              className="h-10 shrink-0"
              onClick={onAddProvider}
            >
              <Plus className="h-4 w-4" aria-hidden="true" />
              {t("profiles.editor.newProvider")}
            </Button>
          </div>
        </div>
        {missingProjectProvider && (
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
