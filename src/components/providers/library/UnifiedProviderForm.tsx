import { useEffect, useId, useMemo, useRef, useState } from "react";
import {
  ChevronLeft,
  ExternalLink,
  Plus,
  RotateCcw,
  Sparkles,
  Trash2,
  Undo2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { ProviderIcon } from "@/components/ProviderIcon";
import ApiKeyInput from "@/components/providers/forms/ApiKeyInput";
import { InlineEndpoints } from "@/components/providers/forms/InlineEndpoints";
import { InlineModelConnectivityTest } from "@/components/providers/ModelConnectivityTest";
import { normalizeModelTestProtocol } from "@/utils/modelConnectivity";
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
import type { EndpointChanges } from "@/lib/api/providers";
import { isPrimaryMod } from "@/lib/platform";
import { cn } from "@/lib/utils";
import type {
  ProviderApiInterface,
  ProviderAuth,
  ProviderProtocol,
  UnifiedProvider,
} from "@/types";
import { generateUUID } from "@/utils/uuid";
import {
  PROTOCOL_LABELS,
  PROTOCOL_SELECT_OPTIONS,
  computeCompatibilityBadges,
} from "./providerCompatibility";
import {
  applyTemplateValues,
  hasUnresolvedTemplateVars,
  unifiedFamilyVersions,
  unifiedPresetDisplayName,
  unifiedVersionLabel,
  unifiedVersionLayout,
  unifiedVersionShortLabel,
  type UnifiedPresetProtocolOption,
  type UnifiedProviderPreset,
} from "./unifiedProviderPresets";
import {
  looksLikeSmartPasteSnippet,
  maskSecret,
  parseUnifiedProviderPaste,
  type ParsedUnifiedPaste,
} from "./unifiedSmartPaste";

interface FormDraftSnapshot {
  name: string;
  protocol: ProviderProtocol;
  authType: ProviderAuth["type"];
  authScheme: string;
  secret: string;
  baseUrl: string;
  urls: string[];
  defaultModel: string;
  websiteUrl: string;
  icon?: string;
  iconColor?: string;
  category?: string;
}

function isValidHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return (
      ["http:", "https:"].includes(parsed.protocol) &&
      !parsed.username &&
      !parsed.password
    );
  } catch {
    return false;
  }
}

function initialTemplateMap(
  preset: UnifiedProviderPreset | null | undefined,
): Record<string, string> {
  if (!preset?.templateValues) return {};
  const map: Record<string, string> = {};
  for (const [key, cfg] of Object.entries(preset.templateValues)) {
    map[key] = cfg.editorValue || cfg.defaultValue || "";
  }
  return map;
}

function formatPasteSummary(parsed: ParsedUnifiedPaste): string {
  const parts: string[] = [];
  if (parsed.protocol) {
    parts.push(`协议 ${PROTOCOL_LABELS[parsed.protocol]}`);
  }
  if (parsed.baseUrl) {
    parts.push("接口地址");
  }
  if (parsed.extraUrls.length > 0) {
    parts.push(`+${parsed.extraUrls.length} 个备用地址`);
  }
  if (parsed.apiKey) {
    const scheme =
      parsed.authScheme === "api_key"
        ? "API Key"
        : parsed.authScheme === "google_api_key"
          ? "Gemini Key"
          : "Auth Token";
    parts.push(`${scheme} (${maskSecret(parsed.apiKey)})`);
  }
  if (parsed.model) {
    parts.push(`模型 ${parsed.model}`);
  }
  if (parsed.matchedPreset) {
    parts.push(`匹配预设「${parsed.matchedPreset.name}」`);
  }
  return parts.join(" · ");
}

export function UnifiedProviderForm({
  provider,
  initialPreset = null,
  initialPaste = null,
  isSaving,
  onCancel,
  onBackToCatalog,
  onSave,
  footerExtra,
  footerOverride,
}: {
  provider: UnifiedProvider | null;
  initialPreset?: UnifiedProviderPreset | null;
  initialPaste?: ParsedUnifiedPaste | null;
  isSaving: boolean;
  onCancel?: () => void;
  onBackToCatalog?: () => void;
  onSave: (
    next: UnifiedProvider,
    endpointChanges?: EndpointChanges,
  ) => Promise<void> | void;
  footerExtra?: React.ReactNode;
  /** 替换底部操作栏内容（例如原地展开的删除确认条），避免确认条跳到表单顶部导致页面跳动 */
  footerOverride?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const isEdit = Boolean(provider);

  const resolvedInitialPreset = !isEdit
    ? (initialPreset ?? initialPaste?.matchedPreset ?? null)
    : null;

  const [activePreset, setActivePreset] =
    useState<UnifiedProviderPreset | null>(resolvedInitialPreset);
  const [templateValues, setTemplateValues] = useState<Record<string, string>>(
    () => initialTemplateMap(resolvedInitialPreset),
  );

  const initialEndpoints = useMemo(() => {
    if (provider) return Object.keys(provider.endpoints ?? {});
    if (initialPaste?.extraUrls.length) return initialPaste.extraUrls;
    const candidates = (resolvedInitialPreset?.endpointCandidates ?? []).filter(
      (u) => !hasUnresolvedTemplateVars(u),
    );
    return candidates.length > 1 ? candidates.slice(1) : [];
  }, [provider, initialPaste, resolvedInitialPreset]);

  const initialAuth: ProviderAuth = provider?.connection.auth ?? {
    type: "static_key",
    secret:
      initialPaste?.apiKey ??
      resolvedInitialPreset?.defaultSecretPlaceholder ??
      "",
    authScheme:
      initialPaste?.authScheme ?? resolvedInitialPreset?.authScheme ?? "bearer",
  };

  const initialBaseUrl = useMemo(() => {
    if (provider) return provider.connection.baseUrl ?? "";
    if (initialPaste?.baseUrl) return initialPaste.baseUrl;
    if (resolvedInitialPreset?.baseUrl) {
      return applyTemplateValues(
        resolvedInitialPreset.baseUrl,
        initialTemplateMap(resolvedInitialPreset),
      );
    }
    return "";
  }, [provider, initialPaste, resolvedInitialPreset]);

  const [name, setName] = useState(
    provider?.name ??
      initialPaste?.name ??
      (resolvedInitialPreset
        ? unifiedPresetDisplayName(resolvedInitialPreset, t)
        : ""),
  );
  const [protocol, setProtocol] = useState<ProviderProtocol>(
    provider?.protocol ??
      initialPaste?.protocol ??
      resolvedInitialPreset?.protocol ??
      "anthropic",
  );
  const [authType, setAuthType] = useState<ProviderAuth["type"]>(
    initialAuth.type,
  );
  const [authScheme, setAuthScheme] = useState<string>(
    initialAuth.type === "static_key"
      ? (initialAuth.authScheme ?? "bearer")
      : "bearer",
  );
  const [secret, setSecret] = useState<string>(
    initialAuth.type === "static_key" ? initialAuth.secret : "",
  );
  const [baseUrl, setBaseUrl] = useState(initialBaseUrl);
  const [isFullUrl, setIsFullUrl] = useState(
    provider?.connection.isFullUrl ?? false,
  );
  const [urls, setUrls] = useState<string[]>(initialEndpoints);
  const [autoSelect, setAutoSelect] = useState(
    provider?.connection.endpointAutoSelect ?? true,
  );
  const [defaultModel, setDefaultModel] = useState(
    provider?.connection.defaultModel ??
      initialPaste?.model ??
      resolvedInitialPreset?.defaultModel ??
      "",
  );
  const [additionalInterfaces, setAdditionalInterfaces] = useState<
    ProviderApiInterface[]
  >(() => provider?.additionalInterfaces ?? []);
  const [websiteUrl, setWebsiteUrl] = useState(
    provider?.websiteUrl ?? resolvedInitialPreset?.websiteUrl ?? "",
  );
  const [notes, setNotes] = useState(provider?.notes ?? "");
  const [icon, setIcon] = useState<string | undefined>(
    provider?.icon ?? resolvedInitialPreset?.icon,
  );
  const [iconColor, setIconColor] = useState<string | undefined>(
    provider?.iconColor ?? resolvedInitialPreset?.iconColor,
  );
  const [category, setCategory] = useState<string | undefined>(
    provider?.category ?? resolvedInitialPreset?.category,
  );
  const [proxyUrl] = useState(provider?.connection.proxyUrl ?? "");
  const [submitted, setSubmitted] = useState(false);

  const [pasteNotice, setPasteNotice] = useState<{
    summary: string;
    undoSnapshot?: FormDraftSnapshot;
  } | null>(() =>
    initialPaste && initialPaste.detectedFields.length > 0
      ? { summary: formatPasteSummary(initialPaste) }
      : null,
  );

  const familyVersions = useMemo(
    () => (activePreset ? unifiedFamilyVersions(activePreset) : []),
    [activePreset],
  );
  const versionLayout = useMemo(
    () =>
      familyVersions.length > 1 ? unifiedVersionLayout(familyVersions) : null,
    [familyVersions],
  );

  const applyPresetSelection = (
    nextPreset: UnifiedProviderPreset,
    selectedProtocolOpt?: UnifiedPresetProtocolOption,
  ) => {
    const nextTemplates = initialTemplateMap(nextPreset);
    const opt = selectedProtocolOpt;
    const rawUrl = opt?.baseUrl ?? nextPreset.baseUrl;
    const resolvedUrl = applyTemplateValues(rawUrl, nextTemplates);
    const nextProtocol = opt?.protocol ?? nextPreset.protocol;
    const nextAuthScheme =
      opt?.authScheme ??
      nextPreset.authScheme ??
      (nextProtocol === "gemini" ? "google_api_key" : "bearer");

    setActivePreset(nextPreset);
    setTemplateValues(nextTemplates);
    setName(unifiedPresetDisplayName(nextPreset, t));
    setProtocol(nextProtocol);
    setAuthType(nextPreset.authType);
    setAuthScheme(nextAuthScheme);
    if (!secret.trim() && nextPreset.defaultSecretPlaceholder) {
      setSecret(nextPreset.defaultSecretPlaceholder);
    }
    setBaseUrl(resolvedUrl);
    setDefaultModel(opt?.defaultModel ?? nextPreset.defaultModel ?? "");
    setWebsiteUrl(nextPreset.websiteUrl ?? "");
    setIcon(nextPreset.icon);
    setIconColor(nextPreset.iconColor);
    setCategory(nextPreset.category);
    const candidates = (
      opt?.endpointCandidates ??
      nextPreset.endpointCandidates ??
      []
    ).filter((u) => !hasUnresolvedTemplateVars(u));
    setUrls(candidates.length > 1 ? candidates.slice(1) : []);
  };

  const handleTemplateVarChange = (key: string, value: string) => {
    const nextMap = { ...templateValues, [key]: value };
    setTemplateValues(nextMap);
    if (activePreset) {
      const activeOpt = activePreset.protocolOptions?.find(
        (o) => o.protocol === protocol,
      );
      const rawUrl = activeOpt?.baseUrl ?? activePreset.baseUrl;
      if (rawUrl) {
        setBaseUrl(applyTemplateValues(rawUrl, nextMap));
      }
    }
  };

  const handleSmartPasteEvent = (
    event: React.ClipboardEvent<HTMLInputElement>,
  ) => {
    const raw = event.clipboardData.getData("text");
    if (!looksLikeSmartPasteSnippet(raw)) return;
    const parsed = parseUnifiedProviderPaste(raw);
    if (parsed.detectedFields.length < 2 && !parsed.sourceFormat) return;

    event.preventDefault();
    const undoSnapshot: FormDraftSnapshot = {
      name,
      protocol,
      authType,
      authScheme,
      secret,
      baseUrl,
      urls,
      defaultModel,
      websiteUrl,
      icon,
      iconColor,
      category,
    };

    if (parsed.protocol) setProtocol(parsed.protocol);
    if (parsed.authScheme) setAuthScheme(parsed.authScheme);
    if (parsed.baseUrl) {
      setBaseUrl(parsed.baseUrl);
      setAuthType("static_key");
    }
    if (parsed.extraUrls.length > 0) {
      setUrls((prev) => Array.from(new Set([...prev, ...parsed.extraUrls])));
    }
    if (parsed.apiKey) {
      setSecret(parsed.apiKey);
      setAuthType("static_key");
    }
    if (parsed.model) setDefaultModel(parsed.model);
    if (parsed.name && !name.trim()) {
      setName(parsed.name);
    } else if (parsed.matchedPreset && !name.trim()) {
      setName(unifiedPresetDisplayName(parsed.matchedPreset, t));
    }
    if (parsed.matchedPreset) {
      if (!icon) setIcon(parsed.matchedPreset.icon);
      if (!iconColor) setIconColor(parsed.matchedPreset.iconColor);
      if (!websiteUrl) setWebsiteUrl(parsed.matchedPreset.websiteUrl ?? "");
      if (!category) setCategory(parsed.matchedPreset.category);
      if (!isEdit && !activePreset) {
        setActivePreset(parsed.matchedPreset);
      }
    }

    setPasteNotice({
      summary: formatPasteSummary(parsed),
      undoSnapshot,
    });
  };

  const handleUndoSmartPaste = () => {
    const snap = pasteNotice?.undoSnapshot;
    if (!snap) return;
    setName(snap.name);
    setProtocol(snap.protocol);
    setAuthType(snap.authType);
    setAuthScheme(snap.authScheme);
    setSecret(snap.secret);
    setBaseUrl(snap.baseUrl);
    setUrls(snap.urls);
    setDefaultModel(snap.defaultModel);
    setWebsiteUrl(snap.websiteUrl);
    setIcon(snap.icon);
    setIconColor(snap.iconColor);
    setCategory(snap.category);
    setPasteNotice(null);
  };

  const handleResetEdit = () => {
    if (!provider) return;
    const auth = provider.connection.auth;
    setName(provider.name);
    setProtocol(provider.protocol);
    setAuthType(auth.type);
    setAuthScheme(
      auth.type === "static_key" ? (auth.authScheme ?? "bearer") : "bearer",
    );
    setSecret(auth.type === "static_key" ? auth.secret : "");
    setBaseUrl(provider.connection.baseUrl ?? "");
    setIsFullUrl(provider.connection.isFullUrl ?? false);
    setUrls(Object.keys(provider.endpoints ?? {}));
    setAutoSelect(provider.connection.endpointAutoSelect ?? true);
    setDefaultModel(provider.connection.defaultModel ?? "");
    setAdditionalInterfaces(provider.additionalInterfaces ?? []);
    setWebsiteUrl(provider.websiteUrl ?? "");
    setNotes(provider.notes ?? "");
    setSubmitted(false);
    setPasteNotice(null);
  };

  const liveAuth: ProviderAuth =
    authType === "static_key"
      ? {
          type: "static_key",
          secret: secret.trim(),
          authScheme:
            protocol === "gemini" ? "google_api_key" : authScheme || "bearer",
        }
      : { type: "native_login" };

  const addApiInterface = () => {
    const protocol: ProviderProtocol = "openai_chat";
    setAdditionalInterfaces((current) => [
      ...current,
      {
        id: generateUUID(),
        protocol,
        connection: {
          baseUrl: "",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "",
            authScheme: "bearer",
          },
        },
      },
    ]);
  };

  const updateApiInterface = (
    id: string,
    update: (item: ProviderApiInterface) => ProviderApiInterface,
  ) => {
    setAdditionalInterfaces((current) =>
      current.map((item) => (item.id === id ? update(item) : item)),
    );
  };

  const liveCompatBadges = useMemo(
    () =>
      computeCompatibilityBadges({
        protocol,
        auth: liveAuth,
        isFullUrl,
        officialApp: provider?.connection.officialApp,
      }),
    [protocol, liveAuth, isFullUrl, provider?.connection.officialApp],
  );

  const unresolvedTemplate = hasUnresolvedTemplateVars(baseUrl);
  const needsEndpoint = protocol !== "official" && authType === "static_key";
  const urlInvalid =
    unresolvedTemplate ||
    (needsEndpoint && !isValidHttpUrl(baseUrl)) ||
    (baseUrl.trim() !== "" && !isValidHttpUrl(baseUrl));
  const endpointsInvalid = !urls.every((u) => isValidHttpUrl(u));
  const secretInvalid = authType === "static_key" && !secret.trim();
  const additionalInterfacesInvalid = additionalInterfaces.some(
    (item) =>
      !isValidHttpUrl(item.connection.baseUrl) ||
      item.connection.auth.type !== "static_key" ||
      !item.connection.auth.secret.trim(),
  );
  const invalid =
    !name.trim() ||
    urlInvalid ||
    endpointsInvalid ||
    secretInvalid ||
    additionalInterfacesInvalid;

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setSubmitted(true);
    if (invalid || isSaving) return;

    const normalizedUrls = urls.map((u) => u.trim().replace(/\/+$/, ""));
    const prevSet = new Set(initialEndpoints);
    const nextSet = new Set(normalizedUrls);
    const add = normalizedUrls.filter((u) => !prevSet.has(u));
    const remove = initialEndpoints.filter((u) => !nextSet.has(u));
    const endpointChanges =
      provider && (add.length > 0 || remove.length > 0)
        ? { add, remove }
        : undefined;

    const normalizedAdditionalInterfaces = additionalInterfaces.map((item) => ({
      ...item,
      connection: {
        ...item.connection,
        baseUrl: item.connection.baseUrl.trim(),
        auth:
          item.connection.auth.type === "static_key"
            ? {
                ...item.connection.auth,
                secret: item.connection.auth.secret.trim(),
              }
            : item.connection.auth,
        defaultModel: item.connection.defaultModel?.trim() || undefined,
      },
    }));

    const next: UnifiedProvider = {
      id: provider?.id ?? generateUUID(),
      name: name.trim(),
      protocol,
      category:
        category ??
        provider?.category ??
        (protocol === "official" ? "official" : "third_party"),
      connection: {
        ...(provider?.connection ?? {
          baseUrl: "",
          isFullUrl: false,
          auth: liveAuth,
        }),
        baseUrl: baseUrl.trim(),
        isFullUrl,
        endpointAutoSelect: autoSelect,
        auth: liveAuth,
        proxyUrl: proxyUrl.trim() || undefined,
        defaultModel: defaultModel.trim() || undefined,
        cpaPool: undefined,
      },
      additionalInterfaces: normalizedAdditionalInterfaces,
      endpoints: Object.fromEntries(
        normalizedUrls.map((url) => [
          url,
          provider?.endpoints?.[url] ?? { url, addedAt: Date.now() },
        ]),
      ),
      websiteUrl: websiteUrl.trim() || undefined,
      notes: notes.trim() || undefined,
      icon: icon ?? provider?.icon,
      iconColor: iconColor ?? provider?.iconColor,
      sortIndex: provider?.sortIndex,
      createdAt: provider?.createdAt ?? Date.now(),
      updatedAt: Date.now(),
      billingMultiplier: provider?.billingMultiplier,
      limitDailyUsd: provider?.limitDailyUsd,
      limitMonthlyUsd: provider?.limitMonthlyUsd,
      usageScript: provider?.usageScript,
      meta: provider?.meta,
    };

    await onSave(next, endpointChanges);
  };

  const protocolOptionsList =
    protocol === "official"
      ? [
          ...PROTOCOL_SELECT_OPTIONS,
          { value: "official" as const, label: "Official / Managed Login" },
        ]
      : PROTOCOL_SELECT_OPTIONS;

  const formRef = useRef<HTMLFormElement>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isSaving) return;
      if (
        isPrimaryMod(event) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "s"
      ) {
        const form = formRef.current;
        if (!form || form.offsetParent === null) return;
        event.preventDefault();
        if (typeof form.requestSubmit === "function") {
          form.requestSubmit();
        } else {
          form.dispatchEvent(
            new Event("submit", { bubbles: true, cancelable: true }),
          );
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isSaving]);

  return (
    <form
      ref={formRef}
      noValidate
      aria-labelledby={titleId}
      className="space-y-5"
      onSubmit={(event) => void handleSubmit(event)}
    >
      {/* Create mode header: back to preset catalog + selected preset identity */}
      {!isEdit && (
        <div className="space-y-3 rounded-panel border border-border bg-surface p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex min-w-0 items-center gap-2.5">
              {onBackToCatalog && (
                <Button
                  type="button"
                  size="compact"
                  variant="quiet"
                  onClick={onBackToCatalog}
                >
                  <ChevronLeft className="h-4 w-4" aria-hidden="true" />
                  {t("providerPreset.backToPick", {
                    defaultValue: "返回预设目录",
                  })}
                </Button>
              )}
              <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border bg-subtle">
                <ProviderIcon
                  icon={icon}
                  name={name || activePreset?.name || "Custom"}
                  size={20}
                />
              </div>
              <div className="min-w-0">
                <h2
                  id={titleId}
                  className="truncate text-body font-semibold text-fg-1"
                >
                  {activePreset
                    ? unifiedPresetDisplayName(activePreset, t)
                    : t("providerLibrary.createTitle", {
                        defaultValue: "新建统一供应商",
                      })}
                </h2>
                {activePreset?.description && (
                  <p className="truncate text-caption text-fg-2">
                    {activePreset.description}
                  </p>
                )}
              </div>
            </div>
            {(activePreset?.apiKeyUrl || activePreset?.websiteUrl) && (
              <a
                href={activePreset.apiKeyUrl || activePreset.websiteUrl}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1 rounded-control border border-border px-2.5 py-1 text-caption text-fg-2 transition-colors hover:border-action-border hover:bg-action-soft hover:text-action-text"
              >
                <span>
                  {activePreset.apiKeyUrl
                    ? t("providerLibrary.getApiKey", {
                        defaultValue: "获取 API Key",
                      })
                    : t("providerLibrary.openConsole", {
                        defaultValue: "打开控制台",
                      })}
                </span>
                <ExternalLink className="h-3 w-3" aria-hidden="true" />
              </a>
            )}
          </div>

          {/* Multi-version switcher (plan / region) */}
          {activePreset && versionLayout && (
            <div className="space-y-2 border-t border-border pt-3">
              {versionLayout.kind === "grid" ? (
                <div className="flex flex-wrap items-center gap-3">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-caption text-fg-2">
                      {t("providerLibrary.versionPlan", {
                        defaultValue: "套餐",
                      })}
                    </span>
                    {versionLayout.plans.map((plan) => {
                      const active = activePreset.planKey === plan;
                      const match = familyVersions.find(
                        (v) =>
                          v.planKey === plan &&
                          v.regionKey === activePreset.regionKey,
                      );
                      return (
                        <button
                          key={plan}
                          type="button"
                          aria-pressed={active}
                          onClick={() => match && applyPresetSelection(match)}
                          className={cn(
                            "inline-flex h-7 items-center rounded-full border px-2.5 text-caption transition-colors",
                            active
                              ? "border-action-border bg-action-soft font-medium text-action-text"
                              : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                          )}
                        >
                          {t(`providerPreset.plan.${plan}`, {
                            defaultValue: plan,
                          })}
                        </button>
                      );
                    })}
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-caption text-fg-2">
                      {t("providerLibrary.versionRegion", {
                        defaultValue: "地区",
                      })}
                    </span>
                    {versionLayout.regions.map((region) => {
                      const active = activePreset.regionKey === region;
                      const match = familyVersions.find(
                        (v) =>
                          v.planKey === activePreset.planKey &&
                          v.regionKey === region,
                      );
                      return (
                        <button
                          key={region}
                          type="button"
                          aria-pressed={active}
                          onClick={() => match && applyPresetSelection(match)}
                          className={cn(
                            "inline-flex h-7 items-center rounded-full border px-2.5 text-caption transition-colors",
                            active
                              ? "border-action-border bg-action-soft font-medium text-action-text"
                              : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                          )}
                        >
                          {t(`providerPreset.region.${region}`, {
                            defaultValue: region,
                          })}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : versionLayout.kind === "single" ? (
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-caption text-fg-2">
                    {t("providerLibrary.versionLabel", {
                      defaultValue: "版本",
                    })}
                  </span>
                  {familyVersions.map((ver) => {
                    const active = ver.id === activePreset.id;
                    return (
                      <button
                        key={ver.id}
                        type="button"
                        aria-pressed={active}
                        onClick={() => applyPresetSelection(ver)}
                        className={cn(
                          "inline-flex h-7 items-center rounded-full border px-2.5 text-caption transition-colors",
                          active
                            ? "border-action-border bg-action-soft font-medium text-action-text"
                            : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                        )}
                      >
                        {unifiedVersionShortLabel(
                          ver,
                          versionLayout.dimension,
                          t,
                        )}
                      </button>
                    );
                  })}
                </div>
              ) : (
                <div className="flex items-center gap-2 text-caption text-fg-2">
                  <span>
                    {t("providerLibrary.versionLabel", {
                      defaultValue: "版本",
                    })}
                  </span>
                  <Select
                    value={activePreset.id}
                    onValueChange={(value) => {
                      const found = familyVersions.find((v) => v.id === value);
                      if (found) applyPresetSelection(found);
                    }}
                  >
                    <SelectTrigger
                      size="sm"
                      aria-label={t("providerLibrary.versionLabel", {
                        defaultValue: "版本",
                      })}
                      className="max-w-xs"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {familyVersions.map((ver) => (
                        <SelectItem key={ver.id} value={ver.id}>
                          {unifiedVersionLabel(ver, t)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              )}
            </div>
          )}

          {/* Multi-protocol endpoint switcher (e.g., Anthropic vs OpenAI Responses) */}
          {activePreset?.protocolOptions &&
            activePreset.protocolOptions.length > 1 && (
              <div className="flex flex-wrap items-center gap-1.5 border-t border-border pt-3">
                <span className="text-caption text-fg-2">
                  {t("providerLibrary.protocolEndpoint", {
                    defaultValue: "协议端点",
                  })}
                </span>
                {activePreset.protocolOptions.map((opt) => {
                  const active = protocol === opt.protocol;
                  return (
                    <button
                      key={opt.protocol}
                      type="button"
                      aria-pressed={active}
                      onClick={() => applyPresetSelection(activePreset, opt)}
                      className={cn(
                        "inline-flex h-7 items-center rounded-full border px-2.5 text-caption transition-colors",
                        active
                          ? "border-action-border bg-action-soft font-medium text-action-text"
                          : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                      )}
                    >
                      {PROTOCOL_LABELS[opt.protocol]}
                    </button>
                  );
                })}
              </div>
            )}
        </div>
      )}

      {isEdit && (
        <h2 id={titleId} className="sr-only">
          {t("providerLibrary.editTitle", { defaultValue: "编辑统一供应商" })}
        </h2>
      )}

      {/* Smart Paste inline recognition receipt */}
      {pasteNotice && (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-action-border bg-action-soft/50 px-3.5 py-2 text-caption text-action-text"
        >
          <div className="flex min-w-0 items-center gap-1.5">
            <Sparkles className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">
              {t("providerLibrary.smartPasteApplied", {
                summary: pasteNotice.summary,
                defaultValue: `已智能识别：${pasteNotice.summary}`,
              })}
            </span>
          </div>
          {pasteNotice.undoSnapshot && (
            <Button
              type="button"
              size="compact"
              variant="quiet"
              onClick={handleUndoSmartPaste}
            >
              <Undo2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t("providerLibrary.undoSmartPaste", {
                defaultValue: "撤销填充",
              })}
            </Button>
          )}
        </div>
      )}

      {/* Cloud template placeholders (Azure Resource Name, AWS Region, Cloudflare IDs) */}
      {!isEdit &&
        activePreset?.templateValues &&
        Object.keys(activePreset.templateValues).length > 0 && (
          <div className="space-y-3 rounded-panel border border-border bg-subtle/50 p-4">
            <div className="text-caption font-medium text-fg-1">
              {t("providerLibrary.cloudTemplateParams", {
                defaultValue: "云服务端点参数",
              })}
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              {Object.entries(activePreset.templateValues).map(([key, cfg]) => (
                <label
                  key={key}
                  className="space-y-1 text-caption font-medium text-fg-2"
                >
                  <span>{cfg.label}</span>
                  <Input
                    value={templateValues[key] ?? ""}
                    placeholder={cfg.placeholder}
                    onChange={(e) =>
                      handleTemplateVarChange(key, e.target.value)
                    }
                  />
                </label>
              ))}
            </div>
          </div>
        )}

      {/* Core connection fields */}
      <div className="grid gap-4 sm:grid-cols-2">
        <label className="space-y-1.5 text-caption font-medium">
          <span>{t("providerForm.supplierName")}</span>
          <Input
            value={name}
            autoFocus={!isEdit}
            onChange={(e) => setName(e.target.value)}
            onPaste={handleSmartPasteEvent}
            placeholder="Anthropic / DeepSeek / Relay..."
            aria-required
          />
        </label>

        <div className="space-y-1.5 text-caption font-medium">
          <span className="block">
            {t("providerLibrary.protocol", { defaultValue: "上游协议" })}
          </span>
          <Select
            value={protocol}
            onValueChange={(value) => {
              const next = value as ProviderProtocol;
              setProtocol(next);
              if (next === "gemini" && authType === "static_key") {
                setAuthScheme("google_api_key");
              }
            }}
          >
            <SelectTrigger
              aria-label={t("providerLibrary.protocol", {
                defaultValue: "上游协议",
              })}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {protocolOptionsList.map((opt) => (
                <SelectItem key={opt.value} value={opt.value}>
                  {opt.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {authType === "native_login" && (
          <div className="space-y-1.5 text-caption font-medium">
            <span className="block">
              {t("providerLibrary.authType", { defaultValue: "认证方式" })}
            </span>
            <Select
              value={authType}
              onValueChange={(value) =>
                setAuthType(value as ProviderAuth["type"])
              }
            >
              <SelectTrigger
                aria-label={t("providerLibrary.authType", {
                  defaultValue: "认证方式",
                })}
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="static_key">
                  {t("providerLibrary.authStaticKey", {
                    defaultValue: "静态 API Key / Token",
                  })}
                </SelectItem>
                <SelectItem value="native_login">
                  {t("providerLibrary.authNativeLogin", {
                    defaultValue: "官方客户端原生登录",
                  })}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        )}

        {authType === "static_key" && protocol === "anthropic" && (
          <div className="space-y-1.5 text-caption font-medium sm:col-span-2">
            <div>
              {t("providerLibrary.authHeaderScheme", {
                defaultValue: "密钥传递方式",
              })}
            </div>
            <SegmentedControl
              size="sm"
              aria-label={t("providerLibrary.authHeaderScheme", {
                defaultValue: "密钥传递方式",
              })}
              value={authScheme === "api_key" ? "api_key" : "bearer"}
              onValueChange={(next) => setAuthScheme(next)}
              items={[
                {
                  value: "bearer",
                  label: "Auth Token (ANTHROPIC_AUTH_TOKEN)",
                },
                {
                  value: "api_key",
                  label: "API Key (ANTHROPIC_API_KEY)",
                },
              ]}
            />
          </div>
        )}

        {authType === "static_key" && (
          <>
            <label className="space-y-1.5 text-caption font-medium">
              <span>{t("providerForm.apiEndpoint")}</span>
              <Input
                type="url"
                value={baseUrl}
                onPaste={handleSmartPasteEvent}
                placeholder={
                  protocol === "anthropic"
                    ? "https://api.anthropic.com"
                    : protocol === "gemini"
                      ? "https://generativelanguage.googleapis.com"
                      : "https://api.openai.com/v1"
                }
                onChange={(e) => setBaseUrl(e.target.value)}
              />
            </label>

            <div onPaste={handleSmartPasteEvent}>
              <ApiKeyInput
                value={secret}
                onChange={setSecret}
                required
                label={
                  protocol === "anthropic" && authScheme === "bearer"
                    ? "Auth Token"
                    : "API Key"
                }
              />
            </div>
          </>
        )}

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerLibrary.defaultModel", {
              defaultValue: "推荐默认模型（可选）",
            })}
          </span>
          <Input
            value={defaultModel}
            onChange={(e) => setDefaultModel(e.target.value)}
            placeholder="claude-sonnet-4-6 / gpt-5 / gemini-2.5-pro"
          />
        </label>

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerForm.websiteUrl", {
              defaultValue: "官网 / 控制台链接",
            })}
          </span>
          <Input
            type="url"
            value={websiteUrl}
            onChange={(e) => setWebsiteUrl(e.target.value)}
            placeholder="https://"
          />
        </label>

        <label className="space-y-1.5 text-caption font-medium sm:col-span-2">
          <span>{t("provider.notes", { defaultValue: "备注" })}</span>
          <Input
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder={t("providerLibrary.notesPlaceholder", {
              defaultValue: "例如：团队中转 / 仅用于项目 A",
            })}
          />
        </label>
      </div>

      <section className="space-y-3 rounded-panel border border-border bg-subtle/35 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-medium text-fg-1">
              {t("providerLibrary.additionalInterfacesTitle", {
                defaultValue: "其他 API 接口",
              })}
            </h3>
            <p className="mt-1 text-caption text-fg-2">
              {t("providerLibrary.additionalInterfacesHint", {
                defaultValue: "为同一供应商保存其他协议端点和认证资料。",
              })}
            </p>
          </div>
          <Button
            type="button"
            size="compact"
            variant="outline"
            onClick={addApiInterface}
          >
            <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            {t("providerLibrary.addApiInterface", {
              defaultValue: "添加接口",
            })}
          </Button>
        </div>

        {additionalInterfaces.map((item, index) => {
          const auth = item.connection.auth;
          const authScheme =
            auth.type === "static_key"
              ? (auth.authScheme ?? "bearer")
              : "bearer";
          const interfaceLabel = index + 1;
          return (
            <div
              key={item.id}
              className="space-y-3 rounded-control border border-border bg-surface p-3"
            >
              <div className="flex items-center justify-between gap-3">
                <span className="text-caption font-medium text-fg-1">
                  {t("providerLibrary.apiInterfaceNumber", {
                    number: interfaceLabel,
                    defaultValue: `接口 ${interfaceLabel}`,
                  })}
                </span>
                <Button
                  type="button"
                  size="compact"
                  variant="quiet"
                  aria-label={t("providerLibrary.removeApiInterface", {
                    number: interfaceLabel,
                    defaultValue: `移除接口 ${interfaceLabel}`,
                  })}
                  onClick={() =>
                    setAdditionalInterfaces((current) =>
                      current.filter((entry) => entry.id !== item.id),
                    )
                  }
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                </Button>
              </div>

              <div className="grid gap-3 sm:grid-cols-2">
                <div className="space-y-1.5 text-caption font-medium">
                  <span className="block">
                    {t("providerLibrary.interfaceProtocol", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} 协议`,
                    })}
                  </span>
                  <Select
                    value={item.protocol}
                    onValueChange={(value) => {
                      const nextProtocol = value as ProviderProtocol;
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        protocol: nextProtocol,
                        connection: {
                          ...current.connection,
                          auth:
                            current.connection.auth.type === "static_key"
                              ? {
                                  ...current.connection.auth,
                                  authScheme:
                                    nextProtocol === "gemini"
                                      ? "google_api_key"
                                      : current.connection.auth.authScheme ===
                                          "google_api_key"
                                        ? "bearer"
                                        : current.connection.auth.authScheme,
                                }
                              : current.connection.auth,
                        },
                      }));
                    }}
                  >
                    <SelectTrigger
                      aria-label={t("providerLibrary.interfaceProtocol", {
                        number: interfaceLabel,
                        defaultValue: `接口 ${interfaceLabel} 协议`,
                      })}
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {PROTOCOL_SELECT_OPTIONS.map((option) => (
                        <SelectItem key={option.value} value={option.value}>
                          {option.label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <label className="space-y-1.5 text-caption font-medium">
                  <span>
                    {t("providerLibrary.interfaceDefaultModel", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} 默认模型（可选）`,
                    })}
                  </span>
                  <Input
                    value={item.connection.defaultModel ?? ""}
                    onChange={(event) =>
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        connection: {
                          ...current.connection,
                          defaultModel: event.target.value,
                        },
                      }))
                    }
                  />
                </label>

                <label className="space-y-1.5 text-caption font-medium sm:col-span-2">
                  <span>
                    {t("providerLibrary.interfaceEndpoint", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} 端点`,
                    })}
                  </span>
                  <Input
                    type="url"
                    value={item.connection.baseUrl}
                    placeholder="https://api.example.com/v1"
                    onChange={(event) =>
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        connection: {
                          ...current.connection,
                          baseUrl: event.target.value,
                        },
                      }))
                    }
                  />
                </label>

                <label className="flex items-center gap-2 text-caption text-fg-2 sm:col-span-2">
                  <input
                    type="checkbox"
                    className="ui-checkbox"
                    checked={item.connection.isFullUrl}
                    onChange={(event) =>
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        connection: {
                          ...current.connection,
                          isFullUrl: event.target.checked,
                        },
                      }))
                    }
                  />
                  <span>
                    {t("providerLibrary.interfaceFullUrl", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} 使用完整请求 URL`,
                    })}
                  </span>
                </label>

                <div className="space-y-1.5 text-caption font-medium">
                  <span className="block">
                    {t("providerLibrary.interfaceAuthScheme", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} 认证方式`,
                    })}
                  </span>
                  <Select
                    value={authScheme}
                    onValueChange={(value) =>
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        connection: {
                          ...current.connection,
                          auth: {
                            type: "static_key",
                            secret:
                              current.connection.auth.type === "static_key"
                                ? current.connection.auth.secret
                                : "",
                            authScheme: value,
                          },
                        },
                      }))
                    }
                  >
                    <SelectTrigger
                      aria-label={t("providerLibrary.interfaceAuthScheme", {
                        number: interfaceLabel,
                        defaultValue: `接口 ${interfaceLabel} 认证方式`,
                      })}
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="bearer">Bearer Token</SelectItem>
                      <SelectItem value="api_key">API Key</SelectItem>
                      {item.protocol === "gemini" && (
                        <SelectItem value="google_api_key">
                          Google API Key
                        </SelectItem>
                      )}
                    </SelectContent>
                  </Select>
                </div>

                <div className="space-y-1.5 text-caption font-medium">
                  <ApiKeyInput
                    value={auth.type === "static_key" ? auth.secret : ""}
                    id={`additional-api-key-${item.id}`}
                    onChange={(value) =>
                      updateApiInterface(item.id, (current) => ({
                        ...current,
                        connection: {
                          ...current.connection,
                          auth: {
                            type: "static_key",
                            secret: value,
                            authScheme,
                          },
                        },
                      }))
                    }
                    label={t("providerLibrary.interfaceApiKey", {
                      number: interfaceLabel,
                      defaultValue: `接口 ${interfaceLabel} API Key / Token`,
                    })}
                    required
                  />
                </div>
              </div>
            </div>
          );
        })}
      </section>

      {authType === "static_key" && (
        <div className="space-y-3">
          <label className="flex items-center gap-2 text-xs text-fg-2">
            <input
              type="checkbox"
              className="ui-checkbox"
              checked={isFullUrl}
              onChange={(e) => setIsFullUrl(e.target.checked)}
            />
            <span>
              {t("providerLibrary.isFullUrl", {
                defaultValue: "完整请求 URL（不做路径拼接，需经本地路由转发）",
              })}
            </span>
          </label>
          <InlineEndpoints
            project
            url={baseUrl}
            urls={urls}
            autoSelect={autoSelect}
            onUrlChange={setBaseUrl}
            onUrlsChange={setUrls}
            onAutoSelectChange={setAutoSelect}
          />
          {(() => {
            const testProtocol = normalizeModelTestProtocol(protocol);
            if (!testProtocol) return null;
            return (
              <InlineModelConnectivityTest
                target={{
                  protocol: testProtocol,
                  baseUrl,
                  apiKey: secret,
                  authScheme:
                    testProtocol === "anthropic"
                      ? authScheme
                      : testProtocol === "gemini"
                        ? secret.startsWith("ya29.")
                          ? "bearer"
                          : "google_api_key"
                        : "bearer",
                  isFullUrl,
                  defaultModel,
                }}
                scopeKey={`unified:${provider?.id ?? "new"}:${protocol}`}
              />
            );
          })()}
        </div>
      )}

      {/* Live compatibility preview */}
      {liveCompatBadges.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 rounded-control border border-border bg-subtle/45 px-3 py-2 text-caption text-fg-2">
          <span className="font-medium">
            {t("providerLibrary.compatibleTargets", {
              defaultValue: "可用目标：",
            })}
          </span>
          {liveCompatBadges.map((badge) => (
            <span
              key={badge}
              className="rounded-full border border-border bg-surface px-2 py-0.5 text-[11px] text-fg-1"
            >
              {badge}
            </span>
          ))}
        </div>
      )}

      {submitted && invalid && (
        <p role="alert" className="text-xs text-danger-text">
          {additionalInterfacesInvalid
            ? t("providerLibrary.additionalInterfaceValidationError", {
                defaultValue:
                  "请为每个其他 API 接口填写有效的 HTTP/HTTPS 地址和密钥。",
              })
            : unresolvedTemplate
              ? t("providerLibrary.templateValidationError", {
                  defaultValue: "请先补全上方云服务端点参数中的占位变量。",
                })
              : t("providerLibrary.validationError", {
                  defaultValue:
                    "请填写有效的供应商名称、HTTP/HTTPS 地址与密钥。",
                })}
        </p>
      )}

      <div className="sticky bottom-0 z-10 -mx-5 -mb-5 rounded-b-panel border-t border-border/80 bg-surface/95 px-5 py-3 backdrop-blur-md">
        {footerOverride ? (
          footerOverride
        ) : (
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">{footerExtra}</div>
            <div className="ms-auto flex items-center gap-2">
              {isEdit ? (
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  disabled={isSaving}
                  onClick={handleResetEdit}
                >
                  <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                  {t("common.reset", { defaultValue: "重置" })}
                </Button>
              ) : (
                onCancel && (
                  <Button
                    type="button"
                    variant="outline"
                    size="compact"
                    disabled={isSaving}
                    onClick={onCancel}
                  >
                    {t("common.cancel")}
                  </Button>
                )
              )}
              <Button type="submit" size="compact" disabled={isSaving}>
                {isSaving ? t("common.saving") : t("common.save")}
              </Button>
            </div>
          </div>
        )}
      </div>
    </form>
  );
}
