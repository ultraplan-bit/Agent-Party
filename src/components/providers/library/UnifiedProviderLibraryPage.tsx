import { Fragment, useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  ChevronDown,
  ChevronLeft,
  ClipboardPaste,
  Link2,
  Loader2,
  Plug,
  Plus,
  Send,
  Sparkles,
  Trash2,
  Unlink,
  Upload,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { ProviderIcon } from "@/components/ProviderIcon";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuPortal,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { PageSubHeader } from "@/components/ui/page-sub-header";
import { PageTabs } from "@/components/ui/page-tabs";
import { SearchField } from "@/components/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ListSkeleton } from "@/components/ui/skeleton";
import { providerLibraryApi, providersApi, type AppId } from "@/lib/api";
import { appHas } from "@/config/appSpecs";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { APP_IDS } from "@/config/appSpecs";
import { useCpaResidentStatus, useSaveCpaApiKeyGroup } from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  unifiedProviderKeys,
  useDeleteUnifiedProviderMutation,
  useDetachProviderRuntimeReferenceMutation,
  useProviderReferencesQuery,
  useSaveUnifiedProviderMutation,
  useUnifiedProvidersQuery,
} from "@/lib/query/providerLibrary";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS, WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { PROVIDER_FORM_CONTAINER_CLASS } from "@/components/providers/forms/shared/FormSectionCard";
import type {
  ProviderConnectionMode,
  ProviderReference,
  UnifiedProvider,
} from "@/types";
import { UnifiedPresetCatalog } from "./UnifiedPresetCatalog";
import { UnifiedProviderForm } from "./UnifiedProviderForm";
import { CpaApiKeyProvidersTab } from "./CpaApiKeyProvidersTab";
import {
  PROTOCOL_LABELS,
  compatibleAppsForProvider,
  formatAuthBadge,
  providerCompatibilityBadges,
} from "./providerCompatibility";
import {
  QUICK_START_PRESET_IDS,
  UNIFIED_PROVIDER_PRESETS,
  isBuiltInNativeOfficialProvider,
  unifiedPresetDisplayName,
  type UnifiedProviderPreset,
} from "./unifiedProviderPresets";
import type { ParsedUnifiedPaste } from "./unifiedSmartPaste";
import { protocolToCpaBucket } from "./cpaBucketMapping";

type LibraryTab = "library" | "cpa" | "catalog";
type LibraryFilter =
  | "all"
  | "anthropic"
  | "openai_responses"
  | "openai_chat"
  | "gemini"
  | "cloud";

const DIRECT_INTERFACE_PROTOCOLS: Record<AppId, readonly string[]> = {
  claude: ["anthropic", "bedrock", "official"],
  "claude-desktop": ["anthropic", "official"],
  codex: ["openai_responses", "official"],
  gemini: ["gemini", "official"],
  grokbuild: ["openai_responses", "openai_chat", "anthropic", "official"],
  opencode: [
    "anthropic",
    "openai_responses",
    "openai_chat",
    "gemini",
    "bedrock",
    "vertex",
    "azure",
    "mistral",
    "official",
  ],
  openclaw: [
    "anthropic",
    "openai_responses",
    "openai_chat",
    "gemini",
    "bedrock",
    "mistral",
    "official",
  ],
  hermes: [
    "anthropic",
    "openai_responses",
    "openai_chat",
    "mistral",
    "official",
  ],
  pi: ["anthropic", "openai_responses", "openai_chat", "gemini", "official"],
  mcode: ["anthropic", "openai_responses", "openai_chat", "official"],
  kimi: [
    "anthropic",
    "openai_responses",
    "openai_chat",
    "gemini",
    "vertex",
    "official",
  ],
  dsh: ["anthropic", "openai_responses", "openai_chat", "official"],
  agy: ["gemini", "official"],
  omp: ["anthropic", "openai_responses", "openai_chat", "gemini", "official"],
  copilot: ["anthropic", "openai_responses", "openai_chat", "official"],
  workbuddy: ["anthropic", "openai_chat", "official"],
  codebuddy: ["anthropic", "openai_chat", "official"],
};

const CPA_INTERFACE_PROTOCOLS = [
  "anthropic",
  "openai_responses",
  "openai_chat",
  "gemini",
  "vertex",
];

function isInterfaceModeCompatible(
  app: AppId,
  protocol: string,
  mode: ProviderConnectionMode,
  officialApp?: string,
  isFullUrl = false,
): boolean {
  if (protocol === "official") {
    return mode === "direct" && officialApp === app;
  }
  if (mode === "cpa_route") {
    if (app === "claude" || app === "claude-desktop") {
      return [
        "anthropic",
        "openai_responses",
        "openai_chat",
        "gemini",
      ].includes(protocol);
    }
    if (app === "codex" || app === "grokbuild") {
      return ["anthropic", "openai_responses", "openai_chat"].includes(
        protocol,
      );
    }
    if (app === "gemini") {
      return [
        "anthropic",
        "openai_responses",
        "openai_chat",
        "gemini",
      ].includes(protocol);
    }
    return CPA_INTERFACE_PROTOCOLS.includes(protocol);
  }
  if (isFullUrl) return false;
  return DIRECT_INTERFACE_PROTOCOLS[app].includes(protocol);
}

interface CreateDraft {
  preset: UnifiedProviderPreset | null;
  paste: ParsedUnifiedPaste | null;
}

function compactHost(url?: string): string {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    return parsed.port ? `${parsed.hostname}:${parsed.port}` : parsed.hostname;
  } catch {
    return url;
  }
}

function MasterProviderItem({
  provider,
  selected,
  onSelect,
}: {
  provider: UnifiedProvider;
  selected: boolean;
  onSelect: () => void;
}) {
  const { t } = useTranslation();
  const authLabel = formatAuthBadge(provider.connection.auth, t);
  const endpointCount = Object.keys(provider.endpoints ?? {}).length;

  return (
    <li>
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        onClick={onSelect}
        className={cn(
          "flex w-full items-start gap-3 rounded-panel border px-3 py-2.5 text-start transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
          selected
            ? "border-action-border/80 bg-selected shadow-v7-card"
            : "border-transparent bg-transparent hover:bg-subtle/75",
        )}
      >
        <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border/70 bg-surface shadow-v7-card">
          <ProviderIcon icon={provider.icon} name={provider.name} size={20} />
        </div>
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-body font-medium text-fg-1">
              {provider.name}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-1">
            <Badge variant="outline">
              {PROTOCOL_LABELS[provider.protocol] ?? provider.protocol}
            </Badge>
            <Badge variant="neutral">{authLabel}</Badge>
            {endpointCount > 0 && (
              <Badge variant="outline" className="text-fg-3">
                +{endpointCount}
              </Badge>
            )}
          </div>
          {(provider.connection.baseUrl || provider.notes) && (
            <p className="truncate font-mono text-caption text-fg-3">
              {provider.connection.baseUrl
                ? compactHost(provider.connection.baseUrl)
                : provider.notes}
            </p>
          )}
        </div>
      </button>
    </li>
  );
}

function displayScopeName(scope: string): string {
  return APP_DISPLAY_NAME[scope as AppId] ?? scope;
}

function formatProviderReference(
  ref: ProviderReference,
  t: ReturnType<typeof useTranslation>["t"],
): string {
  const scopeName = displayScopeName(ref.scope);
  switch (ref.kind) {
    case "current_direct":
      return `${scopeName} · ${t("providerLibrary.refKind.currentDirect", {
        defaultValue: "当前直连",
      })}`;
    case "proxy_route":
      return `${scopeName} · ${t("providerLibrary.refKind.proxyRoute", {
        defaultValue: "路由目标",
      })}`;
    case "additive_live":
      return `${scopeName} · ${t("providerLibrary.refKind.additiveLive", {
        defaultValue: "已写入配置",
      })}`;
    case "cpa_route_group":
      return `${scopeName} · ${t("providerLibrary.cpaRouteGroup", {
        defaultValue: "CPA 路由分组（删除时自动清理）",
      })}`;
    case "global_profile":
      return `${t("providerLibrary.refKind.globalProfile", {
        defaultValue: "全局方案",
      })}「${ref.label}」(${scopeName})`;
    case "project_profile":
      return `${t("providerLibrary.refKind.projectProfile", {
        defaultValue: "项目方案",
      })}「${ref.label}」(${scopeName})`;
    default:
      return ref.label === ref.scope
        ? scopeName
        : `${ref.label} (${scopeName})`;
  }
}

function isDetachableRuntimeReference(ref: ProviderReference): boolean {
  if (ref.kind === "current_direct") return true;
  if (ref.kind === "proxy_route" && ref.scope !== "claude-desktop") return true;
  return false;
}

function ProviderDetailWorkspace({
  provider,
  isSaving,
  isDeleting,
  onSave,
  onDelete,
  onCopyToCpa,
  copyingToCpa,
  cpaRunning,
  onApplyToApp,
  applyingToApp,
  visibleApps,
  onBackMobile,
}: {
  provider: UnifiedProvider;
  isSaving: boolean;
  isDeleting: boolean;
  onSave: (
    next: UnifiedProvider,
    endpointChanges?: { add: string[]; remove: string[] },
  ) => Promise<void>;
  onDelete: (id: string) => void;
  onCopyToCpa?: (provider: UnifiedProvider) => Promise<void>;
  copyingToCpa?: boolean;
  cpaRunning?: boolean;
  onApplyToApp?: (
    provider: UnifiedProvider,
    targetApp: AppId,
    mode: ProviderConnectionMode,
    interfaceId: string,
  ) => Promise<void>;
  applyingToApp?: AppId | null;
  visibleApps?: AppId[];
  onBackMobile: () => void;
}) {
  const { t } = useTranslation();
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  // Reset inline delete confirmation when switching selected provider
  useEffect(() => {
    setConfirmingDelete(false);
  }, [provider.id]);

  const refsQuery = useProviderReferencesQuery(provider.id, true);
  const detachMutation = useDetachProviderRuntimeReferenceMutation();
  const refs = refsQuery.data ?? [];
  const blocked = refs.some((ref) => ref.kind !== "cpa_route_group");
  const detachableApps = useMemo(
    () =>
      Array.from(
        new Set(
          refs.filter(isDetachableRuntimeReference).map((ref) => ref.scope),
        ),
      ),
    [refs],
  );
  const formattedRefs = useMemo(
    () => refs.map((ref) => formatProviderReference(ref, t)).join(" · "),
    [refs, t],
  );
  const caps = providerCompatibilityBadges(provider);
  const authLabel = formatAuthBadge(provider.connection.auth, t);
  const compatibleApps = useMemo(() => {
    const interfaces = [
      { protocol: provider.protocol, connection: provider.connection },
      ...(provider.additionalInterfaces ?? []),
    ];
    const supported = new Set<AppId>();
    for (const api of interfaces) {
      const interfaceProvider = { ...provider, ...api };
      for (const app of compatibleAppsForProvider(interfaceProvider)) {
        supported.add(app);
      }
      if (
        api.connection.auth.type === "static_key" &&
        ["anthropic", "openai_chat", "openai_responses", "gemini"].includes(
          api.protocol,
        )
      ) {
        for (const app of APP_IDS) {
          if (appHas(app, "routeMode") || appHas(app, "additive")) {
            supported.add(app);
          }
        }
      }
    }
    if (!visibleApps?.length) return Array.from(supported);
    return APP_IDS.filter(
      (app) => visibleApps.includes(app) && supported.has(app),
    );
  }, [provider, visibleApps]);
  const apiInterfaces = useMemo(
    () => [
      {
        id: "primary",
        protocol: provider.protocol,
        connection: provider.connection,
      },
      ...(provider.additionalInterfaces ?? []),
    ],
    [provider],
  );
  const canCopyToCpa =
    Boolean(onCopyToCpa) &&
    Boolean(cpaRunning) &&
    provider.connection.auth.type === "static_key" &&
    Boolean(provider.connection.auth.secret.trim()) &&
    protocolToCpaBucket(provider.protocol) !== null;

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto scroll-stable">
      {/* Narrow viewport back bar */}
      <div className="border-b border-border/70 px-4 py-2 lg:hidden">
        <Button
          type="button"
          size="compact"
          variant="quiet"
          onClick={onBackMobile}
        >
          <ChevronLeft className="h-4 w-4" aria-hidden="true" />
          {t("providerLibrary.backToList", { defaultValue: "返回列表" })}
        </Button>
      </div>

      {/* Summary header strip */}
      <div className="space-y-2.5 border-b border-border/70 bg-subtle/35 px-6 py-4">
        <div className="flex flex-wrap items-start gap-3">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-control border border-border bg-surface shadow-v7-card">
            <ProviderIcon icon={provider.icon} name={provider.name} size={24} />
          </div>
          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="truncate text-base font-semibold text-fg-1">
                {provider.name}
              </h2>
              <Badge variant="outline" className="text-badge">
                {PROTOCOL_LABELS[provider.protocol] ?? provider.protocol}
              </Badge>
              <Badge variant="secondary" className="text-badge">
                {authLabel}
              </Badge>
            </div>
            {provider.connection.baseUrl && (
              <p className="truncate font-mono text-xs text-fg-2">
                {provider.connection.baseUrl}
              </p>
            )}
            {provider.additionalInterfaces &&
              provider.additionalInterfaces.length > 0 && (
                <div className="space-y-1 pt-1">
                  <p className="text-caption font-medium text-fg-2">
                    {t("providerLibrary.supportedApiInterfaces", {
                      defaultValue: "支持的请求接口",
                    })}
                  </p>
                  {provider.additionalInterfaces.map((apiInterface, index) => (
                    <p
                      key={apiInterface.id}
                      className="truncate text-caption text-fg-2"
                    >
                      {t("providerLibrary.apiInterfaceNumber", {
                        number: index + 1,
                        defaultValue: `接口 ${index + 1}`,
                      })}
                      {" · "}
                      {PROTOCOL_LABELS[apiInterface.protocol]}
                      {" · "}
                      <span className="font-mono">
                        {apiInterface.connection.baseUrl}
                      </span>
                    </p>
                  ))}
                </div>
              )}
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {onApplyToApp && compatibleApps.length > 0 && (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    size="compact"
                    variant="solid"
                    disabled={Boolean(applyingToApp)}
                  >
                    {applyingToApp ? (
                      <Loader2
                        className="h-3.5 w-3.5 animate-spin"
                        aria-hidden="true"
                      />
                    ) : (
                      <Send className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                    {t("providerLibrary.applyToAgent")}
                    <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="min-w-[200px]">
                  <DropdownMenuLabel>
                    {t("providerLibrary.applyToAgentMenuLabel")}
                  </DropdownMenuLabel>
                  {compatibleApps.map((targetApp) => (
                    <DropdownMenuSub key={targetApp}>
                      <DropdownMenuSubTrigger className="gap-2">
                        <AppGlyph
                          app={targetApp}
                          size={16}
                          badgeClassName="bg-surface"
                        />
                        <span className="truncate">
                          {APP_DISPLAY_NAME[targetApp]}
                        </span>
                      </DropdownMenuSubTrigger>
                      <DropdownMenuPortal>
                        <DropdownMenuSubContent className="max-h-80 min-w-64 overflow-y-auto">
                          <DropdownMenuLabel>
                            {t("providerLibrary.apiInterfaceAndMode", {
                              defaultValue: "选择 API 接口与连接模式",
                            })}
                          </DropdownMenuLabel>
                          {apiInterfaces.map((apiInterface) => {
                            const interfaceName =
                              apiInterface.id === "primary"
                                ? t("providerLibrary.primaryApiInterface", {
                                    defaultValue: "主接口",
                                  })
                                : t("providerLibrary.apiInterfaceNumber", {
                                    number:
                                      (
                                        provider.additionalInterfaces ?? []
                                      ).findIndex(
                                        (item) => item.id === apiInterface.id,
                                      ) + 1,
                                    defaultValue: `API 接口 ${(provider.additionalInterfaces ?? []).findIndex((item) => item.id === apiInterface.id) + 1}`,
                                  });
                            const detail = apiInterface.connection.baseUrl;
                            const directCompatible = isInterfaceModeCompatible(
                              targetApp,
                              apiInterface.protocol,
                              "direct",
                              provider.connection.officialApp,
                              apiInterface.connection.isFullUrl,
                            );
                            const routeCompatible = isInterfaceModeCompatible(
                              targetApp,
                              apiInterface.protocol,
                              "cpa_route",
                              provider.connection.officialApp,
                              apiInterface.connection.isFullUrl,
                            );
                            return (
                              <Fragment key={apiInterface.id}>
                                <DropdownMenuItem
                                  disabled={!directCompatible}
                                  onClick={() =>
                                    directCompatible &&
                                    void onApplyToApp(
                                      provider,
                                      targetApp,
                                      "direct",
                                      apiInterface.id,
                                    )
                                  }
                                  className="flex min-w-0 flex-col items-start gap-0.5"
                                >
                                  <span className="max-w-72 truncate">
                                    {interfaceName} ·{" "}
                                    {PROTOCOL_LABELS[apiInterface.protocol]} ·{" "}
                                    {t("providerLibrary.directMode", {
                                      defaultValue: "直连",
                                    })}
                                  </span>
                                  <span className="max-w-72 truncate font-mono text-caption text-fg-3">
                                    {directCompatible
                                      ? detail
                                      : t(
                                          "providerLibrary.interfaceModeUnsupported",
                                          {
                                            defaultValue:
                                              "协议与 Agent 直连模式不兼容",
                                          },
                                        )}
                                  </span>
                                </DropdownMenuItem>
                                <DropdownMenuItem
                                  disabled={!routeCompatible}
                                  onClick={() =>
                                    routeCompatible &&
                                    void onApplyToApp(
                                      provider,
                                      targetApp,
                                      "cpa_route",
                                      apiInterface.id,
                                    )
                                  }
                                  className="flex min-w-0 flex-col items-start gap-0.5"
                                >
                                  <span className="max-w-72 truncate">
                                    {interfaceName} ·{" "}
                                    {PROTOCOL_LABELS[apiInterface.protocol]} ·{" "}
                                    {t("providerLibrary.cpaRouteMode", {
                                      defaultValue: "CPA 路由",
                                    })}
                                  </span>
                                  <span className="max-w-72 truncate font-mono text-caption text-fg-3">
                                    {routeCompatible
                                      ? detail
                                      : t(
                                          "providerLibrary.interfaceModeUnsupported",
                                          {
                                            defaultValue:
                                              "协议与 Agent CPA 路由模式不兼容",
                                          },
                                        )}
                                  </span>
                                </DropdownMenuItem>
                              </Fragment>
                            );
                          })}
                        </DropdownMenuSubContent>
                      </DropdownMenuPortal>
                    </DropdownMenuSub>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            )}
            {canCopyToCpa && onCopyToCpa && (
              <Button
                type="button"
                size="compact"
                variant="neutral"
                disabled={copyingToCpa}
                onClick={() => void onCopyToCpa(provider)}
              >
                {copyingToCpa ? (
                  <Loader2
                    className="h-3.5 w-3.5 animate-spin"
                    aria-hidden="true"
                  />
                ) : (
                  <Upload className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                {t("providerLibrary.copyToCpa", {
                  defaultValue: "复制到 CPA 渠道",
                })}
              </Button>
            )}
          </div>
        </div>

        {caps.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {caps.map((cap) => (
              <span
                key={cap}
                className="rounded-full border border-border bg-surface/80 px-2 py-0.5 text-[11px] text-fg-2"
              >
                {cap}
              </span>
            ))}
          </div>
        )}

        {/* Live reference indicator */}
        <div className="flex flex-wrap items-center gap-1.5 pt-0.5 text-caption text-fg-2">
          <Link2
            className="h-3.5 w-3.5 shrink-0 text-fg-3"
            aria-hidden="true"
          />
          {refsQuery.isPending ? (
            <span>{t("common.loading")}</span>
          ) : refs.length > 0 ? (
            <span>
              {t("providerLibrary.referencedBy", {
                count: refs.length,
                defaultValue: `正在被 ${refs.length} 处使用：`,
              })}{" "}
              <span className="font-medium text-fg-1">{formattedRefs}</span>
            </span>
          ) : (
            <span className="text-fg-3">
              {t("providerLibrary.noReferences", {
                defaultValue: "暂未被任何全局方案或项目引用",
              })}
            </span>
          )}
        </div>
      </div>

      {/* Inline edit form + in-place sticky footer delete confirmation */}
      <div className="px-6 py-5">
        <UnifiedProviderForm
          key={provider.id}
          provider={provider}
          isSaving={isSaving}
          onSave={onSave}
          footerExtra={
            <Button
              type="button"
              size="compact"
              variant="ghost"
              className="text-danger-text hover:bg-danger-soft hover:text-danger-text"
              disabled={isDeleting || isSaving}
              onClick={() => setConfirmingDelete(true)}
            >
              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t("common.delete")}
            </Button>
          }
          footerOverride={
            confirmingDelete ? (
              <div
                role="alert"
                className={cn(
                  "flex flex-wrap items-center justify-between gap-3 rounded-[8px] border px-3 py-2 text-xs",
                  blocked
                    ? "border-warning/35 bg-warning-soft/80"
                    : "border-danger/30 bg-danger-soft/70",
                )}
              >
                {refsQuery.isPending ? (
                  <span className="text-fg-2">{t("common.loading")}</span>
                ) : blocked ? (
                  <div className="min-w-0 flex-1 space-y-0.5 text-warning-text">
                    <p className="font-medium">
                      {t("providerLibrary.inUseCannotDelete", {
                        defaultValue:
                          "该供应商正在被以下位置使用，请先解除引用后再删除：",
                      })}
                    </p>
                    <p className="truncate">{formattedRefs}</p>
                  </div>
                ) : (
                  <p className="min-w-0 flex-1 font-medium text-danger-text">
                    {t("confirm.deleteProviderMessage", {
                      name: provider.name,
                    })}
                  </p>
                )}
                <div className="flex shrink-0 items-center gap-1.5">
                  {blocked && detachableApps.length > 0 && (
                    <Button
                      type="button"
                      size="compact"
                      variant="outline"
                      disabled={detachMutation.isPending || isDeleting}
                      onClick={() =>
                        detachMutation.mutate({
                          providerId: provider.id,
                          appTypes: detachableApps,
                        })
                      }
                    >
                      {detachMutation.isPending ? (
                        <Loader2
                          className="h-3.5 w-3.5 animate-spin"
                          aria-hidden="true"
                        />
                      ) : (
                        <Unlink className="h-3.5 w-3.5" aria-hidden="true" />
                      )}
                      {t("providerLibrary.detachRuntimeReferences", {
                        defaultValue: "解除运行态引用",
                      })}
                    </Button>
                  )}
                  <Button
                    type="button"
                    size="compact"
                    variant="outline"
                    disabled={isDeleting || detachMutation.isPending}
                    onClick={() => setConfirmingDelete(false)}
                  >
                    {t("common.cancel")}
                  </Button>
                  <Button
                    type="button"
                    size="compact"
                    variant="destructive"
                    disabled={
                      isDeleting ||
                      detachMutation.isPending ||
                      refsQuery.isPending ||
                      blocked
                    }
                    onClick={() => onDelete(provider.id)}
                  >
                    {t("common.delete")}
                  </Button>
                </div>
              </div>
            ) : undefined
          }
        />
      </div>
    </div>
  );
}

export interface UnifiedProviderLibraryPageProps {
  /** 嵌入其他页面时省略页头，将主操作放入二级页签行。 */
  embedded?: boolean;
  /** 分发到目标 Agent 后允许一键跳转查看。 */
  onOpenApp?: (app: AppId) => void;
}

export function UnifiedProviderLibraryPage({
  embedded = false,
  onOpenApp,
}: UnifiedProviderLibraryPageProps = {}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const visibleApps = useVisibleAppIds(APP_IDS);
  const query = useUnifiedProvidersQuery();
  const saveMutation = useSaveUnifiedProviderMutation();
  const deleteMutation = useDeleteUnifiedProviderMutation();
  const cpaResident = useCpaResidentStatus(true);
  const saveCpaGroupMutation = useSaveCpaApiKeyGroup();
  const [applyingToApp, setApplyingToApp] = useState<AppId | null>(null);

  const handleApplyToApp = async (
    provider: UnifiedProvider,
    targetApp: AppId,
    mode: ProviderConnectionMode,
    interfaceId: string,
  ) => {
    setApplyingToApp(targetApp);
    try {
      await providerLibraryApi.importApiInterface(
        provider.id,
        targetApp,
        mode,
        interfaceId,
      );
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["providers"] }),
        queryClient.invalidateQueries({
          queryKey: unifiedProviderKeys.references(provider.id),
        }),
        queryClient.invalidateQueries({ queryKey: ["profiles"] }),
      ]);
      void providersApi.updateTrayMenu().catch(() => undefined);
      toast.success(
        t("providerLibrary.appliedToAgent", {
          name: provider.name,
          app: APP_DISPLAY_NAME[targetApp],
          mode:
            mode === "cpa_route"
              ? t("providerLibrary.cpaRouteMode", { defaultValue: "CPA 路由" })
              : t("providerLibrary.directMode", { defaultValue: "直连" }),
          defaultValue: `已将「${provider.name}」导入 ${APP_DISPLAY_NAME[targetApp]}（${mode === "cpa_route" ? "CPA 路由" : "直连"}）`,
        }),
        onOpenApp
          ? {
              action: {
                label: t("providerLibrary.openAgentAction"),
                onClick: () => onOpenApp(targetApp),
              },
            }
          : undefined,
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    } finally {
      setApplyingToApp(null);
    }
  };

  const handleCopyToCpa = async (provider: UnifiedProvider) => {
    const bucket = protocolToCpaBucket(provider.protocol);
    if (!bucket || provider.connection.auth.type !== "static_key") return;
    const secret = provider.connection.auth.secret.trim();
    if (!secret) return;
    const rawName = provider.name.trim();
    const safeName = rawName.toLowerCase().startsWith("ap:")
      ? rawName.slice(3).trim() || "channel"
      : rawName || undefined;
    const defaultModel = provider.connection.defaultModel?.trim();
    try {
      await saveCpaGroupMutation.mutateAsync({
        target: null,
        group: {
          bucket,
          disabled: false,
          name: safeName ?? null,
          baseUrl: provider.connection.baseUrl.trim() || null,
          proxyUrl:
            bucket !== "openai-compatibility"
              ? provider.connection.proxyUrl?.trim() || null
              : null,
          headers: provider.connection.headers ?? {},
          models: defaultModel ? [{ name: defaultModel }] : [],
          excludedModels: [],
          keys: [
            {
              apiKey: secret,
              proxyUrl:
                bucket === "openai-compatibility"
                  ? provider.connection.proxyUrl?.trim() || null
                  : null,
            },
          ],
        },
      });
      toast.success(
        t("providerLibrary.copiedToCpa", {
          name: safeName ?? provider.name,
          defaultValue: `已复制「${safeName ?? provider.name}」到 CPA 渠道`,
        }),
      );
      setTab("cpa");
    } catch (err) {
      toast.error(extractErrorMessage(err));
    }
  };

  const [tab, setTab] = useState<LibraryTab>("library");
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<LibraryFilter>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [mobileDetailOpen, setMobileDetailOpen] = useState(false);

  // Create flow state inside the "catalog" tab
  const [createDraft, setCreateDraft] = useState<CreateDraft | null>(null);
  const [catalogPasteOpen, setCatalogPasteOpen] = useState(false);

  // Exclude built-in native-login official seeds from the Provider Library view.
  const providers = useMemo(
    () =>
      Object.values(query.data ?? {}).filter(
        (item) => !isBuiltInNativeOfficialProvider(item),
      ),
    [query.data],
  );

  const hasCloudProviders = useMemo(
    () =>
      providers.some((p) =>
        [
          p.protocol,
          ...(p.additionalInterfaces ?? []).map((item) => item.protocol),
        ].some((protocol) => ["bedrock", "vertex", "azure"].includes(protocol)),
      ),
    [providers],
  );
  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return providers.filter((item) => {
      const protocols = [
        item.protocol,
        ...(item.additionalInterfaces ?? []).map((api) => api.protocol),
      ];
      if (filter === "cloud") {
        if (
          !protocols.some((protocol) =>
            ["bedrock", "vertex", "azure"].includes(protocol),
          )
        ) {
          return false;
        }
      } else if (filter !== "all" && !protocols.includes(filter)) {
        return false;
      }
      if (!q) return true;
      return [
        item.name,
        item.connection.baseUrl,
        ...(item.additionalInterfaces ?? []).flatMap((api) => [
          api.protocol,
          api.connection.baseUrl,
          api.connection.defaultModel,
        ]),
        item.notes,
        item.websiteUrl,
        item.protocol,
        item.connection.defaultModel,
      ].some((field) => field?.toLowerCase().includes(q));
    });
  }, [providers, filter, search]);

  // Keep selectedId valid and automatically focus the first visible provider on wide screens
  const effectiveSelected = useMemo(() => {
    if (selectedId) {
      const exact = filtered.find((p) => p.id === selectedId);
      if (exact) return exact;
    }
    return filtered[0] ?? null;
  }, [filtered, selectedId]);

  const quickStartPresets = useMemo(
    () =>
      QUICK_START_PRESET_IDS.map((id) =>
        UNIFIED_PROVIDER_PRESETS.find((preset) => preset.id === id),
      ).filter((preset): preset is UnifiedProviderPreset => Boolean(preset)),
    [],
  );

  const openCatalog = (opts?: { pasteOpen?: boolean }) => {
    setCreateDraft(null);
    setCatalogPasteOpen(Boolean(opts?.pasteOpen));
    setTab("catalog");
  };

  const openCreateFromPreset = (preset: UnifiedProviderPreset | null) => {
    setCreateDraft({ preset, paste: null });
    setTab("catalog");
  };

  const openCreateFromPaste = (parsed: ParsedUnifiedPaste) => {
    setCreateDraft({ preset: parsed.matchedPreset ?? null, paste: parsed });
    setTab("catalog");
  };

  const filterChips: Array<[LibraryFilter, string]> = [
    ["all", t("common.all", { defaultValue: "全部" })],
    ["anthropic", "Anthropic"],
    ["openai_responses", "OpenAI Responses"],
    ["openai_chat", "OpenAI Chat"],
    ["gemini", "Gemini"],
    ...(hasCloudProviders
      ? ([
          [
            "cloud",
            t("providerPreset.group.cloud", { defaultValue: "云服务商" }),
          ],
        ] as Array<[LibraryFilter, string]>)
      : []),
  ];

  const primaryHeaderAction =
    tab === "library" ? (
      <Button
        type="button"
        variant="solid"
        size={embedded ? "compact" : "regular"}
        onClick={() => openCatalog()}
      >
        <Plus className="h-4 w-4" strokeWidth={1.75} aria-hidden="true" />
        {t("providerLibrary.add", { defaultValue: "新建供应商" })}
      </Button>
    ) : undefined;

  return (
    <>
      {!embedded && (
        <AppPageHeader
          icon={<Plug className="h-[18px] w-[18px]" strokeWidth={1.75} />}
          title={t("nav.providerLibrary", { defaultValue: "供应商库" })}
          actions={primaryHeaderAction}
        />
      )}

      <div
        id={embedded ? undefined : "main-content"}
        className="flex min-h-0 flex-1 flex-col"
      >
        {/* Top PageTabs aligned to workspace width consistent with MCP / Skills / Prompts */}
        <PageSubHeader bordered={!embedded}>
          <PageTabs<LibraryTab>
            size={embedded ? "sm" : undefined}
            aria-label={t("providerLibrary.viewAria", {
              defaultValue: "供应商库视图切换",
            })}
            idPrefix="provider-library-view"
            value={tab}
            onValueChange={(next) => {
              setTab(next);
              if (next === "catalog") {
                setCatalogPasteOpen(false);
              }
            }}
            trailing={embedded ? primaryHeaderAction : undefined}
            items={[
              {
                value: "library",
                label: query.isPending
                  ? t("providerLibrary.tabMine", {
                      defaultValue: "我的供应商",
                    })
                  : t("providerLibrary.tabMineCount", {
                      count: providers.length,
                      defaultValue: `我的供应商 (${providers.length})`,
                    }),
              },
              {
                value: "cpa",
                label: t("providerLibrary.tabCpa", {
                  defaultValue: "CPA 渠道",
                }),
              },
              {
                value: "catalog",
                label: t("providerLibrary.tabCatalog", {
                  defaultValue: "预设目录",
                }),
              },
            ]}
          />
        </PageSubHeader>

        {tab === "cpa" ? (
          <CpaApiKeyProvidersTab
            localProvidersById={query.data ?? {}}
            onJumpToLocalProvider={(providerId) => {
              setFilter("all");
              setSearch("");
              setSelectedId(providerId);
              setMobileDetailOpen(true);
              setTab("library");
            }}
            onImportToLocalLibrary={(draft) => {
              openCreateFromPaste(draft);
            }}
          />
        ) : tab === "catalog" ? (
          createDraft ? (
            <div className="min-h-0 flex-1 overflow-y-auto scroll-stable px-6 pb-10 pt-4">
              <div className={PROVIDER_FORM_CONTAINER_CLASS}>
                <UnifiedProviderForm
                  key={
                    createDraft.preset?.id ??
                    (createDraft.paste ? "paste" : "custom")
                  }
                  provider={null}
                  initialPreset={createDraft.preset}
                  initialPaste={createDraft.paste}
                  isSaving={saveMutation.isPending}
                  onBackToCatalog={() => setCreateDraft(null)}
                  onCancel={() => {
                    setCreateDraft(null);
                    setTab("library");
                  }}
                  onSave={async (next, endpointChanges) => {
                    await saveMutation.mutateAsync({
                      provider: next,
                      endpointChanges,
                    });
                    setCreateDraft(null);
                    setSelectedId(next.id);
                    setMobileDetailOpen(true);
                    setTab("library");
                  }}
                />
              </div>
            </div>
          ) : (
            <UnifiedPresetCatalog
              key={catalogPasteOpen ? "paste-open" : "paste-closed"}
              initialPasteOpen={catalogPasteOpen}
              onPickPreset={(preset) => openCreateFromPreset(preset)}
              onPickCustom={() => openCreateFromPreset(null)}
              onSmartPaste={openCreateFromPaste}
            />
          )
        ) : query.isPending ? (
          <div className={cn(WORKSPACE_CONTAINER_CLASS, "py-6")}>
            <ListSkeleton rows={5} label={t("common.loading")} />
          </div>
        ) : providers.length === 0 ? (
          /* Clean empty state with quick-start vendor cards & smart paste */
          <div className="min-h-0 flex-1 overflow-y-auto scroll-stable px-6 pb-10 pt-5">
            <div className={cn(PROVIDER_FORM_CONTAINER_CLASS, "space-y-5")}>
              <div className={cn("p-6 text-center", SURFACE_CARD_CLASS)}>
                <div className="mx-auto mb-3 flex h-11 w-11 items-center justify-center rounded-full border border-action-border bg-action-soft text-action-text">
                  <Plug className="h-5 w-5" aria-hidden="true" />
                </div>
                <h2 className="text-base font-semibold text-fg-1">
                  {t("providerLibrary.emptyTitle", {
                    defaultValue: "还没有添加 API 供应商",
                  })}
                </h2>
                <p className="mx-auto mt-1.5 max-w-xl text-caption leading-relaxed text-fg-2">
                  {t("providerLibrary.emptyDescription", {
                    defaultValue:
                      "在这里统一维护模型厂商、云服务、本地模型或自建网关。各 Agent 全局配置、项目直连与 CPA 本地路由均会自动转译适配。",
                  })}
                </p>
                <div className="mt-4 flex flex-wrap items-center justify-center gap-2">
                  <Button
                    type="button"
                    size="sm"
                    onClick={() => openCatalog({ pasteOpen: true })}
                  >
                    <ClipboardPaste className="h-4 w-4" aria-hidden="true" />
                    {t("providerLibrary.emptySmartPaste", {
                      defaultValue: "智能粘贴配置",
                    })}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    onClick={() => openCatalog()}
                  >
                    <Sparkles className="h-4 w-4" aria-hidden="true" />
                    {t("providerLibrary.browseCatalog", {
                      defaultValue: "浏览全部厂商预设",
                    })}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="quiet"
                    onClick={() => openCreateFromPreset(null)}
                  >
                    <Plus className="h-4 w-4" aria-hidden="true" />
                    {t("providerLibrary.customConnection", {
                      defaultValue: "自定义连接",
                    })}
                  </Button>
                </div>
              </div>

              <div className="space-y-2.5">
                <h3 className="text-caption font-medium text-fg-2">
                  {t("providerLibrary.quickStartTitle", {
                    defaultValue: "常用厂商与本地服务快捷添加",
                  })}
                </h3>
                <div className="grid gap-2.5 sm:grid-cols-2">
                  {quickStartPresets.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => openCreateFromPreset(preset)}
                      className="flex items-center gap-3 rounded-panel border border-border bg-surface px-3.5 py-2.5 text-start transition-colors hover:border-action-border hover:bg-action-soft/35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border bg-subtle">
                        <ProviderIcon
                          icon={preset.icon}
                          name={unifiedPresetDisplayName(preset, t)}
                          size={20}
                        />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-body font-medium text-fg-1">
                          {unifiedPresetDisplayName(preset, t)}
                        </div>
                        <div className="truncate text-caption text-fg-2">
                          {PROTOCOL_LABELS[preset.protocol]}
                        </div>
                      </div>
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </div>
        ) : (
          /* Master-Detail Split Workspace aligned to WORKSPACE_CONTAINER_CLASS */
          <div
            className={cn(
              WORKSPACE_CONTAINER_CLASS,
              "flex min-h-0 flex-1 flex-col pb-5 pt-2",
            )}
          >
            <div
              className={cn(
                SURFACE_CARD_CLASS,
                "flex min-h-0 flex-1 flex-col overflow-hidden lg:grid lg:grid-cols-[288px_minmax(0,1fr)]",
              )}
            >
              {/* Left Master Pane */}
              <aside
                aria-label={t("providerLibrary.listAria", {
                  defaultValue: "供应商列表",
                })}
                className={cn(
                  "flex min-h-0 flex-col border-border/80 bg-subtle/30 lg:border-e",
                  mobileDetailOpen
                    ? "hidden lg:flex"
                    : "flex flex-1 lg:flex-none",
                )}
              >
                <div className="shrink-0 space-y-2 border-b border-border/70 p-3">
                  <SearchField
                    value={search}
                    onValueChange={setSearch}
                    clearLabel={t("common.clear", { defaultValue: "清除" })}
                    placeholder={t("provider.searchPlaceholder")}
                    aria-label={t("provider.searchAriaLabel")}
                    pageShortcut
                  />
                  <Select
                    value={filter}
                    onValueChange={(value) => setFilter(value as LibraryFilter)}
                  >
                    <SelectTrigger
                      size="sm"
                      aria-label={t("providerLibrary.filterAria", {
                        defaultValue: "按协议筛选",
                      })}
                      className="w-full"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {filterChips.map(([key, label]) => (
                        <SelectItem key={key} value={key}>
                          {label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <div
                  data-local-scroll
                  className="min-h-0 flex-1 overflow-y-auto p-2.5"
                >
                  {filtered.length === 0 ? (
                    <div className="rounded-panel border border-dashed border-border bg-subtle/40 px-4 py-8 text-center text-caption text-fg-2">
                      {t("provider.noSearchResults")}
                    </div>
                  ) : (
                    <ul className="space-y-1">
                      {filtered.map((item) => (
                        <MasterProviderItem
                          key={item.id}
                          provider={item}
                          selected={effectiveSelected?.id === item.id}
                          onSelect={() => {
                            setSelectedId(item.id);
                            setMobileDetailOpen(true);
                          }}
                        />
                      ))}
                    </ul>
                  )}
                </div>
              </aside>

              {/* Right Detail & Editor Pane */}
              <section
                aria-label={t("providerLibrary.detailAria", {
                  defaultValue: "供应商详情与编辑",
                })}
                className={cn(
                  "min-h-0 flex-1 flex-col bg-surface",
                  mobileDetailOpen ? "flex" : "hidden lg:flex",
                )}
              >
                {effectiveSelected ? (
                  <ProviderDetailWorkspace
                    provider={effectiveSelected}
                    isSaving={saveMutation.isPending}
                    isDeleting={deleteMutation.isPending}
                    cpaRunning={cpaResident.data?.running === true}
                    copyingToCpa={saveCpaGroupMutation.isPending}
                    onCopyToCpa={handleCopyToCpa}
                    onApplyToApp={handleApplyToApp}
                    applyingToApp={applyingToApp}
                    visibleApps={visibleApps}
                    onBackMobile={() => setMobileDetailOpen(false)}
                    onSave={async (next, endpointChanges) => {
                      await saveMutation.mutateAsync({
                        provider: next,
                        endpointChanges,
                      });
                      setSelectedId(next.id);
                    }}
                    onDelete={(id) => {
                      deleteMutation.mutate(id, {
                        onSuccess: () => {
                          setSelectedId(null);
                          setMobileDetailOpen(false);
                        },
                      });
                    }}
                  />
                ) : (
                  <div className="flex flex-1 items-center justify-center p-8 text-caption text-fg-3">
                    {t("providerLibrary.selectPrompt", {
                      defaultValue: "在左侧选择一个供应商查看或编辑配置",
                    })}
                  </div>
                )}
              </section>
            </div>
          </div>
        )}
      </div>
    </>
  );
}

export default UnifiedProviderLibraryPage;
