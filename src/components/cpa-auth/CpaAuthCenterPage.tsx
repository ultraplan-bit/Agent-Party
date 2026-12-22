import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  FileJson,
  FileUp,
  Gauge,
  KeyRound,
  Loader2,
  LogIn,
  MoreHorizontal,
  Puzzle,
  RefreshCw,
  Settings,
  ShieldAlert,
  SlidersHorizontal,
} from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { PageTabs } from "@/components/ui/page-tabs";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS, WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import {
  CPA_BUILTIN_OAUTH_PROVIDERS,
  type CpaCredential,
} from "@/lib/api/cpaManagement";
import { useCpaResidentStatus, useRestartCpaResident } from "@/lib/query/cpa";
import {
  useCpaCredentialsList,
  useRefreshAllCpaQuotas,
  useRefreshCpaCredentials,
} from "@/lib/query/cpaAuth";
import {
  useCpaPluginManifests,
  useCpaPluginsList,
} from "@/lib/query/cpaPlugins";
import {
  useAuthOpenBrowser,
  writeAuthOpenBrowser,
} from "@/lib/authLoginLink";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { CpaCredentialsList } from "./CpaCredentialsList";
import {
  CpaOAuthLoginDialog,
  type CpaOAuthDialogTarget,
} from "./CpaOAuthLoginDialog";
import {
  CpaAuthImportDrawer,
  type CpaAuthImportTab,
} from "./CpaAuthImportDrawer";
import { CpaChannelModelRulesSection } from "./CpaChannelModelRulesSection";
import { CpaCredentialDetailDrawer } from "./CpaCredentialDetailDrawer";
import {
  CpaHealthInspectionTab,
  classifyCredentialAnomaly,
} from "./CpaHealthInspectionTab";

interface CpaAuthCenterPageProps {
  onOpenPlugins?: () => void;
  onOpenRoutingSettings?: () => void;
}

type AuthCenterTab = "accounts" | "model-rules" | "inspection";

interface PluginOAuthEntry {
  key: string;
  pluginId: string;
  pluginName: string;
  providerId: string;
  label: string;
}

function OpenBrowserToggle() {
  const { t } = useTranslation();
  const openBrowser = useAuthOpenBrowser();
  const titleId = useId();
  const title = t("authCenter.openBrowser.title", {
    defaultValue: "登录时自动打开浏览器",
  });
  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-4 px-4 py-3",
        SURFACE_CARD_CLASS,
      )}
    >
      <div className="flex min-w-0 flex-1 items-center gap-1">
        <p id={titleId} className="m-0 text-body font-medium text-fg-1">
          {title}
        </p>
        <HelpTip title={title}>
          {t("authCenter.openBrowser.description", {
            defaultValue:
              "关掉后只复制登录链接，由你自己选浏览器打开，适合用独立的浏览器环境管理多个账号。",
          })}
        </HelpTip>
      </div>
      <Switch
        checked={openBrowser}
        onCheckedChange={writeAuthOpenBrowser}
        aria-labelledby={titleId}
      />
    </div>
  );
}

export function CpaAuthCenterPage({
  onOpenPlugins,
  onOpenRoutingSettings,
}: CpaAuthCenterPageProps) {
  const { t } = useTranslation();
  const resident = useCpaResidentStatus();
  const restartResident = useRestartCpaResident();
  const residentRunning = resident.data?.running === true;
  const canRestart = resident.data?.capabilities?.restart !== false;

  const credentialsQuery = useCpaCredentialsList(residentRunning);
  const pluginsQuery = useCpaPluginsList(residentRunning);
  const installedPlugins = pluginsQuery.data?.plugins ?? [];
  const manifestsQuery = useCpaPluginManifests(
    installedPlugins,
    residentRunning,
  );
  const refreshCredentials = useRefreshCpaCredentials();
  const refreshAllQuotas = useRefreshAllCpaQuotas();

  const [tab, setTab] = useState<AuthCenterTab>("accounts");
  const [privacyMask, setPrivacyMask] = useState(false);
  const [oauthTarget, setOauthTarget] = useState<CpaOAuthDialogTarget | null>(
    null,
  );
  const [importDrawerTab, setImportDrawerTab] =
    useState<CpaAuthImportTab | null>(null);
  const [selectedCredentialName, setSelectedCredentialName] = useState<
    string | null
  >(null);

  const credentials = credentialsQuery.data ?? [];

  const selectedCredential = useMemo<CpaCredential | null>(() => {
    if (!selectedCredentialName) return null;
    return credentials.find((c) => c.name === selectedCredentialName) ?? null;
  }, [credentials, selectedCredentialName]);

  const anomalyCount = useMemo(
    () =>
      credentials.filter((c) => classifyCredentialAnomaly(c) !== null).length,
    [credentials],
  );

  // Dynamically discover OAuth providers exposed by enabled CPA plugins.
  const pluginOAuthProviders = useMemo<PluginOAuthEntry[]>(() => {
    const entries: PluginOAuthEntry[] = [];
    for (const plugin of installedPlugins) {
      if (!plugin.effective_enabled || !plugin.supports_oauth) continue;
      const pluginName = plugin.metadata?.name || plugin.id;
      if (
        plugin.oauth_provider_entries &&
        plugin.oauth_provider_entries.length > 0
      ) {
        for (const item of plugin.oauth_provider_entries) {
          if (!item.identifier) continue;
          entries.push({
            key: `${plugin.id}:${item.identifier}`,
            pluginId: plugin.id,
            pluginName,
            providerId: item.identifier,
            label: item.name || item.identifier,
          });
        }
      } else if (plugin.oauth_providers && plugin.oauth_providers.length > 0) {
        for (const id of plugin.oauth_providers) {
          entries.push({
            key: `${plugin.id}:${id}`,
            pluginId: plugin.id,
            pluginName,
            providerId: id,
            label: id,
          });
        }
      } else if (plugin.oauth_provider) {
        entries.push({
          key: `${plugin.id}:${plugin.oauth_provider}`,
          pluginId: plugin.id,
          pluginName,
          providerId: plugin.oauth_provider,
          label: pluginName,
        });
      }
    }
    return entries;
  }, [installedPlugins]);

  const handleRefreshAll = async () => {
    try {
      await refreshCredentials.mutateAsync();
      await credentialsQuery.refetch();
      toast.success(t("cpaAuth.refreshed"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleRefreshAllQuotas = async () => {
    if (credentials.length === 0) return;
    try {
      const summary = await refreshAllQuotas.mutateAsync(credentials);
      toast.success(
        t("cpaAuth.quota.refreshedAll", {
          succeeded: summary.succeeded,
          total: summary.total,
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaAuth.quota.failed"));
    }
  };

  return (
    <>
      <AppPageHeader
        icon={<KeyRound className="h-[18px] w-[18px]" strokeWidth={1.75} />}
        title={t("cpaAuth.title")}
        titleExtra={
          <HelpTip title={t("cpaAuth.title")}>
            {t("cpaAuth.description")}
          </HelpTip>
        }
        actions={
          <>
            <Button
              variant="quiet"
              size="regular"
              disabled={
                !residentRunning ||
                refreshCredentials.isPending ||
                credentialsQuery.isFetching
              }
              onClick={() => void handleRefreshAll()}
            >
              {refreshCredentials.isPending || credentialsQuery.isFetching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.75} />
              )}
              {t("common.refresh")}
            </Button>
            <Button
              variant="solid"
              size="regular"
              disabled={!residentRunning}
              onClick={() => setImportDrawerTab("json")}
            >
              <FileUp className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("cpaAuth.importJson.button", { defaultValue: "导入 JSON" })}
            </Button>
            <DropdownMenu>
              <HoverTip content={t("common.more")}>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    className="h-8 w-8"
                    aria-label={t("common.more")}
                  >
                    <MoreHorizontal className="h-4 w-4" />
                  </Button>
                </DropdownMenuTrigger>
              </HoverTip>
              <DropdownMenuContent align="end" className="min-w-[180px]">
                <DropdownMenuItem
                  disabled={
                    !residentRunning ||
                    credentials.length === 0 ||
                    refreshAllQuotas.isPending
                  }
                  onSelect={() => void handleRefreshAllQuotas()}
                >
                  {refreshAllQuotas.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Gauge className="h-3.5 w-3.5" />
                  )}
                  {t("cpaAuth.quota.refreshAll")}
                </DropdownMenuItem>
                {onOpenPlugins && (
                  <DropdownMenuItem onSelect={onOpenPlugins}>
                    <Puzzle className="h-3.5 w-3.5" />
                    {t("nav.cpaPlugins")}
                  </DropdownMenuItem>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      <div className="shrink-0 border-b border-border/60">
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "pb-2 pt-1")}>
          <PageTabs
            aria-label={t("cpaAuth.title")}
            value={tab}
            onValueChange={(v) => setTab(v as AuthCenterTab)}
            items={[
              {
                value: "accounts",
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <KeyRound className="h-3.5 w-3.5" />
                    <span>{t("cpaAuth.tabs.accounts")}</span>
                    <Badge variant="neutral" className="h-4 px-1.5">
                      {credentials.length}
                    </Badge>
                  </span>
                ),
              },
              {
                value: "model-rules",
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    <span>{t("cpaAuth.tabs.modelRules")}</span>
                  </span>
                ),
              },
              {
                value: "inspection",
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <ShieldAlert className="h-3.5 w-3.5" />
                    <span>{t("cpaAuth.tabs.inspection")}</span>
                    {anomalyCount > 0 && (
                      <Badge variant="danger" className="h-4 px-1.5">
                        {anomalyCount}
                      </Badge>
                    )}
                  </span>
                ),
              },
            ]}
          />
        </div>
      </div>

      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable"
      >
        <div
          className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-5 pb-10 pt-4")}
        >
          {!residentRunning && (
            <div
              role="alert"
              className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-warning/35 bg-warning-soft px-4 py-3"
            >
              <div className="flex items-center gap-2.5 text-body text-fg-1">
                <AlertTriangle className="h-4 w-4 shrink-0 text-warning-text" />
                <span>{t("cpaAuth.residentNotRunning")}</span>
              </div>
              <div className="flex items-center gap-2">
                {canRestart && (
                  <Button
                    variant="solid"
                    size="compact"
                    disabled={restartResident.isPending}
                    onClick={() => void restartResident.mutateAsync()}
                  >
                    {restartResident.isPending && (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    )}
                    {t("cpaCore.restartResident")}
                  </Button>
                )}
                {onOpenRoutingSettings && (
                  <Button
                    variant="neutral"
                    size="compact"
                    onClick={onOpenRoutingSettings}
                  >
                    <Settings className="h-3.5 w-3.5" />
                    {t("nav.settings")}
                  </Button>
                )}
              </div>
            </div>
          )}

          {tab === "accounts" && (
            <>
              <OpenBrowserToggle />

              {/* Built-in CPA OAuth Providers + Vertex / Auth JSON Import */}
              <section className="space-y-2.5">
                <div className="flex items-center gap-1">
                  <h2 className="m-0 text-strong font-semibold text-fg-1">
                    {t("cpaAuth.providers.builtinTitle")}
                  </h2>
                  <HelpTip title={t("cpaAuth.providers.builtinTitle")}>
                    {t("cpaAuth.providers.builtinHint")}
                  </HelpTip>
                </div>

                <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-4">
                  {CPA_BUILTIN_OAUTH_PROVIDERS.map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      disabled={!residentRunning}
                      onClick={() =>
                        setOauthTarget({
                          provider: p.id,
                          providerLabel: p.label,
                          mode: "oauth",
                        })
                      }
                      className={cn(
                        "flex items-center justify-between gap-2 px-3.5 py-2.5 text-start transition-colors hover:border-border-strong hover:bg-subtle disabled:cursor-not-allowed disabled:opacity-50",
                        SURFACE_CARD_CLASS,
                      )}
                    >
                      <div className="min-w-0">
                        <div className="truncate text-body font-medium text-fg-1">
                          {p.label}
                        </div>
                        <div className="text-[11px] text-fg-3">
                          {p.flowHint === "device"
                            ? t("cpaAuth.providers.deviceFlow")
                            : t("cpaAuth.providers.browserFlow")}
                        </div>
                      </div>
                      <LogIn className="h-4 w-4 shrink-0 text-fg-3" />
                    </button>
                  ))}

                  <button
                    type="button"
                    disabled={!residentRunning}
                    onClick={() => setImportDrawerTab("vertex")}
                    className={cn(
                      "flex items-center justify-between gap-2 px-3.5 py-2.5 text-start transition-colors hover:border-border-strong hover:bg-subtle disabled:cursor-not-allowed disabled:opacity-50",
                      SURFACE_CARD_CLASS,
                    )}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-body font-medium text-fg-1">
                        Vertex AI
                      </div>
                      <div className="text-[11px] text-fg-3">
                        {t("cpaAuth.providers.jsonImport")}
                      </div>
                    </div>
                    <FileJson className="h-4 w-4 shrink-0 text-fg-3" />
                  </button>

                  <button
                    type="button"
                    disabled={!residentRunning}
                    onClick={() => setImportDrawerTab("json")}
                    className={cn(
                      "flex items-center justify-between gap-2 px-3.5 py-2.5 text-start transition-colors hover:border-border-strong hover:bg-subtle disabled:cursor-not-allowed disabled:opacity-50",
                      SURFACE_CARD_CLASS,
                    )}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-body font-medium text-fg-1">
                        Auth / Session / Sub2API
                      </div>
                      <div className="text-[11px] text-fg-3">
                        {t("cpaAuth.importJson.cardSubtitle")}
                      </div>
                    </div>
                    <FileUp className="h-4 w-4 shrink-0 text-fg-3" />
                  </button>
                </div>
              </section>

              {/* Dynamically Discovered Plugin OAuth Providers */}
              <section className="space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <h2 className="m-0 text-strong font-semibold text-fg-1">
                      {t("cpaAuth.providers.pluginTitle")}
                    </h2>
                    {pluginOAuthProviders.length > 0 && (
                      <Badge variant="secondary" className="tabular-nums">
                        {pluginOAuthProviders.length}
                      </Badge>
                    )}
                  </div>
                  {onOpenPlugins && (
                    <Button
                      variant="ghost"
                      size="compact"
                      onClick={onOpenPlugins}
                    >
                      <Puzzle className="h-3.5 w-3.5" />
                      {t("cpaAuth.providers.managePlugins")}
                    </Button>
                  )}
                </div>

                {pluginOAuthProviders.length === 0 ? (
                  <div className="rounded-panel border border-dashed border-border bg-surface px-4 py-3 text-caption text-fg-3">
                    {t("cpaAuth.providers.pluginEmpty")}
                  </div>
                ) : (
                  <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-4">
                    {pluginOAuthProviders.map((item) => (
                      <button
                        key={item.key}
                        type="button"
                        disabled={!residentRunning}
                        onClick={() =>
                          setOauthTarget({
                            provider: item.providerId,
                            providerLabel: item.label,
                            mode: "oauth",
                          })
                        }
                        className={cn(
                        "flex items-center justify-between gap-2 px-3.5 py-2.5 text-start transition-colors hover:border-border-strong hover:bg-subtle disabled:cursor-not-allowed disabled:opacity-50",
                        SURFACE_CARD_CLASS,
                      )}
                      >
                        <div className="min-w-0">
                          <div className="truncate text-body font-medium text-fg-1">
                            {item.label}
                          </div>
                          <div className="truncate text-[11px] text-fg-3">
                            {item.pluginName}
                          </div>
                        </div>
                        <LogIn className="h-4 w-4 shrink-0 text-fg-3" />
                      </button>
                    ))}
                  </div>
                )}
              </section>

              {/* Managed Credentials List */}
              <CpaCredentialsList
                credentials={credentials}
                isLoading={residentRunning && credentialsQuery.isPending}
                privacyMask={privacyMask}
                onTogglePrivacyMask={() => setPrivacyMask((v) => !v)}
                onStartOAuth={setOauthTarget}
                onSelectCredential={(cred) =>
                  setSelectedCredentialName(cred.name)
                }
              />
            </>
          )}

          {tab === "model-rules" && (
            <CpaChannelModelRulesSection
              credentials={credentials}
              residentRunning={residentRunning}
            />
          )}

          {tab === "inspection" && (
            <CpaHealthInspectionTab
              credentials={credentials}
              privacyMask={privacyMask}
              onStartOAuth={setOauthTarget}
              onInspectCredential={(cred) =>
                setSelectedCredentialName(cred.name)
              }
            />
          )}
        </div>
      </div>

      <CpaCredentialDetailDrawer
        credential={selectedCredential}
        privacyMask={privacyMask}
        plugins={installedPlugins}
        manifests={manifestsQuery.data ?? {}}
        onClose={() => setSelectedCredentialName(null)}
        onStartOAuth={setOauthTarget}
      />

      <CpaOAuthLoginDialog
        target={oauthTarget}
        onClose={() => setOauthTarget(null)}
      />

      <CpaAuthImportDrawer
        activeTab={importDrawerTab}
        onClose={() => setImportDrawerTab(null)}
      />
    </>
  );
}
