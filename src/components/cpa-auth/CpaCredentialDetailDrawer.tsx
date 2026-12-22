import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertCircle,
  Ban,
  CheckCircle2,
  Clock,
  ExternalLink,
  Gauge,
  KeyRound,
  Link2,
  Loader2,
  Plus,
  Puzzle,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldCheck,
  Sparkles,
  Stethoscope,
  Trash2,
  Unlink,
} from "lucide-react";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { PageTabs } from "@/components/ui/page-tabs";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { Checkbox } from "@/components/ui/checkbox";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { settingsApi } from "@/lib/api";
import type {
  CpaCredential,
  CpaCredentialFieldPatch,
  CpaCredentialModelAlias,
  CpaPluginEntry,
  CpaPluginExtensionDrawerTab,
  CpaPluginExtensionManifest,
} from "@/lib/api/cpaManagement";
import { useCpaCredentialDiagnostics } from "@/lib/query/cpa";
import {
  useCpaCredentialDetails,
  useCpaCredentialModels,
  useCpaCredentialQuota,
  useCpaOAuthExcludedModels,
  useCpaOAuthModelAliases,
  useDeleteCpaCredential,
  useFetchCpaCredentialQuota,
  usePatchCpaCredentialFields,
  useReleaseCpaSessionAffinity,
  useResetCpaCooldown,
  useResetCpaPluginQuota,
  useSaveCpaOAuthExcludedModels,
  useSaveCpaOAuthModelAliases,
  useToggleCpaCredential,
  useVerifyCpaCredential,
} from "@/lib/query/cpaAuth";
import {
  resolveBuiltinQuotaProvider,
  supportsQuotaCheck,
  type CpaQuotaRow,
} from "@/lib/cpa/quota";
import {
  consumeCodexResetCredit,
  fetchClaudeResetGrants,
  fetchCodexResetCredits,
  getClaudePendingClaim,
  getCodexPendingRedeem,
  redeemClaudeResetGrant,
  type ClaudeResetStatus,
  type CodexResetCreditItem,
} from "@/lib/cpa/quotaReset";
import { maskAccountLabel } from "@/lib/cpa/authJsonConverter";
import { CpaPluginFrame } from "@/components/cpa-plugins/CpaPluginFrame";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import type { CpaOAuthDialogTarget } from "./CpaOAuthLoginDialog";

interface CpaCredentialDetailDrawerProps {
  credential: CpaCredential | null;
  privacyMask: boolean;
  plugins: CpaPluginEntry[];
  manifests: Record<string, CpaPluginExtensionManifest>;
  onClose: () => void;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
}

type DrawerTab =
  | "overview"
  | "quota"
  | "models"
  | "config"
  | "diagnostics"
  | "plugins";

interface AliasDraft {
  name: string;
  alias: string;
  forceMapping: boolean;
  fork: boolean;
}

interface MountedPluginTab {
  plugin: CpaPluginEntry;
  tab: CpaPluginExtensionDrawerTab;
}

function formatDateTime(raw?: string | number | null): string {
  if (raw == null || raw === "") return "—";
  const ms =
    typeof raw === "number"
      ? raw < 1e12
        ? raw * 1000
        : raw
      : Date.parse(raw);
  if (!Number.isFinite(ms)) return String(raw);
  try {
    return new Date(ms).toLocaleString();
  } catch {
    return String(raw);
  }
}

function formatCountdown(iso?: string | null): string | null {
  if (!iso) return null;
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return iso;
  const diffSec = Math.round((ms - Date.now()) / 1000);
  if (diffSec <= 0) return "0m";
  const hours = Math.floor(diffSec / 3600);
  const mins = Math.floor((diffSec % 3600) / 60);
  if (hours >= 24) {
    const days = Math.floor(hours / 24);
    return `${days}d ${hours % 24}h`;
  }
  if (hours > 0) return `${hours}h ${mins}m`;
  return `${Math.max(1, mins)}m`;
}

function barTone(remainingPercent: number | null): string {
  if (remainingPercent == null) return "bg-fg-3";
  if (remainingPercent <= 15) return "bg-danger";
  if (remainingPercent <= 40) return "bg-warning";
  return "bg-success";
}

function resolveTabLabel(
  label: string | Record<string, string>,
  lang: string,
): string {
  if (typeof label === "string") return label;
  const norm = lang.toLowerCase();
  return (
    label[norm] ||
    label[norm.split("-")[0]] ||
    label["zh-CN"] ||
    label.zh ||
    label.en ||
    Object.values(label)[0] ||
    "Plugin"
  );
}

function normalizeCooldownEntries(
  cooldowns: unknown,
): Array<{ model: string; until: string; reason?: string }> {
  if (!cooldowns) return [];
  if (Array.isArray(cooldowns)) {
    return cooldowns
      .filter((item): item is Record<string, unknown> =>
        Boolean(item && typeof item === "object"),
      )
      .map((item) => ({
        model: String(item.model ?? item.name ?? "unknown"),
        until: String(
          item.next_retry_after ?? item.until ?? item.expires_at ?? "",
        ),
        reason: typeof item.reason === "string" ? item.reason : undefined,
      }));
  }
  if (typeof cooldowns === "object") {
    return Object.entries(cooldowns as Record<string, unknown>).map(
      ([model, val]) => {
        if (val && typeof val === "object") {
          const rec = val as Record<string, unknown>;
          return {
            model,
            until: String(
              rec.next_retry_after ?? rec.until ?? rec.expires_at ?? "",
            ),
            reason: typeof rec.reason === "string" ? rec.reason : undefined,
          };
        }
        return { model, until: String(val ?? "") };
      },
    );
  }
  return [];
}

function DetailedQuotaBar({
  row,
  resetAtLabel,
}: {
  row: CpaQuotaRow;
  resetAtLabel: string;
}) {
  const pct = row.remainingPercent;
  const countdown = formatCountdown(row.resetAt);
  return (
    <div className="space-y-1.5 rounded-control border border-border bg-subtle/40 p-2.5">
      <div className="flex items-center justify-between gap-2 text-caption">
        <span className="font-medium text-fg-1">{row.label}</span>
        <span className="tabular-nums text-fg-2">
          {pct != null ? `${pct}%` : (row.detail ?? "—")}
          {pct != null && row.detail ? ` · ${row.detail}` : ""}
        </span>
      </div>
      {pct != null && (
        <div className="h-2 w-full overflow-hidden rounded-full bg-subtle">
          <div
            className={cn("h-full rounded-full transition-all", barTone(pct))}
            style={{ width: `${Math.max(0, Math.min(100, pct))}%` }}
          />
        </div>
      )}
      {row.resetAt && (
        <div className="flex items-center justify-between text-[11px] text-fg-3">
          <span>
            {resetAtLabel} {formatDateTime(row.resetAt)}
          </span>
          {countdown && (
            <span className="font-medium text-fg-2">{countdown}</span>
          )}
        </div>
      )}
    </div>
  );
}

export function CpaCredentialDetailDrawer({
  credential,
  privacyMask,
  plugins,
  manifests,
  onClose,
  onStartOAuth,
}: CpaCredentialDetailDrawerProps) {
  const { t, i18n } = useTranslation();
  const [tab, setTab] = useState<DrawerTab>("overview");
  const [confirmDeleteOpen, setConfirmDeleteOpen] = useState(false);

  const toggleStatus = useToggleCpaCredential();
  const verifyCred = useVerifyCpaCredential();
  const resetCooldown = useResetCpaCooldown();
  const releaseAffinity = useReleaseCpaSessionAffinity();
  const deleteCred = useDeleteCpaCredential();
  const fetchQuota = useFetchCpaCredentialQuota();
  const resetPluginQuota = useResetCpaPluginQuota();
  const patchFields = usePatchCpaCredentialFields();

  const channelExcludedQuery = useCpaOAuthExcludedModels(
    Boolean(credential) && tab === "models",
  );
  const channelAliasesQuery = useCpaOAuthModelAliases(
    Boolean(credential) && tab === "models",
  );
  const saveChannelExcluded = useSaveCpaOAuthExcludedModels();
  const saveChannelAliases = useSaveCpaOAuthModelAliases();

  const detailsQuery = useCpaCredentialDetails(
    credential?.name ?? null,
    Boolean(credential) && (tab === "config" || tab === "quota"),
  );
  const modelsQuery = useCpaCredentialModels(
    credential?.name ?? null,
    Boolean(credential) && tab === "models",
  );
  const quotaQuery = useCpaCredentialQuota(
    credential ??
      ({ id: "", auth_index: "", name: "", provider: "" } as CpaCredential),
    false,
  );

  const diagnosticProviderId =
    credential && credential.provider && credential.auth_index
      ? `cpa:${credential.provider}:${credential.auth_index}`
      : null;
  const diagnosticsQuery = useCpaCredentialDiagnostics(
    diagnosticProviderId,
    Boolean(credential) && tab === "diagnostics",
  );

  const [modelSearch, setModelSearch] = useState("");
  const [quickAliasModel, setQuickAliasModel] = useState<string | null>(null);
  const [quickAliasTarget, setQuickAliasTarget] = useState("");

  const [prefix, setPrefix] = useState("");
  const [priority, setPriority] = useState("");
  const [weight, setWeight] = useState("");
  const [requestRetry, setRequestRetry] = useState("");
  const [proxyUrl, setProxyUrl] = useState("");
  const [note, setNote] = useState("");
  const [disableCoolingMode, setDisableCoolingMode] = useState<
    "inherit" | "enable" | "disable"
  >("inherit");
  const [excludedModelsText, setExcludedModelsText] = useState("");
  const [aliases, setAliases] = useState<AliasDraft[]>([]);

  const [claudeGrants, setClaudeGrants] = useState<ClaudeResetStatus | null>(
    null,
  );
  const [claudeGrantsLoading, setClaudeGrantsLoading] = useState(false);
  const [claudeRedeemTarget, setClaudeRedeemTarget] = useState<string | null>(
    null,
  );
  const [claudeRedeeming, setClaudeRedeeming] = useState(false);

  const [codexCredits, setCodexCredits] = useState<
    CodexResetCreditItem[] | null
  >(null);
  const [codexCreditsLoading, setCodexCreditsLoading] = useState(false);
  const [codexRedeemTarget, setCodexRedeemTarget] =
    useState<CodexResetCreditItem | null>(null);
  const [codexRedeeming, setCodexRedeeming] = useState(false);

  const pluginDrawerTabs = useMemo<MountedPluginTab[]>(() => {
    if (!credential) return [];
    const credProvider = (credential.provider || "").trim().toLowerCase();
    const out: MountedPluginTab[] = [];
    for (const plugin of plugins) {
      if (!plugin.effective_enabled || !plugin.registered) continue;
      const manifest = manifests[plugin.id];
      if (!manifest?.drawerTabs?.length) continue;
      for (const dt of manifest.drawerTabs) {
        if (
          dt.providers.length === 0 ||
          dt.providers.includes("*") ||
          dt.providers.includes(credProvider)
        ) {
          out.push({ plugin, tab: dt });
        }
      }
    }
    return out.sort((a, b) => (a.tab.order ?? 0) - (b.tab.order ?? 0));
  }, [credential, plugins, manifests]);

  const [selectedPluginTabKey, setSelectedPluginTabKey] = useState<string>("");

  useEffect(() => {
    if (credential) {
      setTab("overview");
      setModelSearch("");
      setQuickAliasModel(null);
      setQuickAliasTarget("");
      setClaudeGrants(null);
      setCodexCredits(null);
    }
  }, [credential?.id, credential?.name]);

  useEffect(() => {
    if (pluginDrawerTabs.length > 0 && !selectedPluginTabKey) {
      const first = pluginDrawerTabs[0];
      setSelectedPluginTabKey(`${first.plugin.id}:${first.tab.id}`);
    }
  }, [pluginDrawerTabs, selectedPluginTabKey]);

  useEffect(() => {
    if (!credential) return;
    const d = detailsQuery.data;
    setPrefix(d?.prefix ?? "");
    setPriority(
      d?.priority != null
        ? String(d.priority)
        : credential.priority != null
          ? String(credential.priority)
          : "",
    );
    setWeight(
      d?.weight != null
        ? String(d.weight)
        : credential.weight != null
          ? String(credential.weight)
          : "",
    );
    setRequestRetry(
      d?.request_retry != null
        ? String(d.request_retry)
        : credential.request_retry != null
          ? String(credential.request_retry)
          : "",
    );
    setProxyUrl(d?.proxy_url ?? "");
    setNote(d?.note ?? credential.note ?? "");
    const rawCooling =
      d?.disable_cooling !== undefined
        ? d.disable_cooling
        : d?.["disable-cooling"];
    if (rawCooling === true) setDisableCoolingMode("disable");
    else if (rawCooling === false) setDisableCoolingMode("enable");
    else setDisableCoolingMode("inherit");

    setExcludedModelsText((d?.excluded_models ?? []).join("\n"));
    setAliases(
      (d?.model_aliases ?? []).map((item) => ({
        name: item.name ?? "",
        alias: item.alias ?? "",
        forceMapping: Boolean(item["force-mapping"]),
        fork: Boolean(item.fork),
      })),
    );
  }, [credential, detailsQuery.data]);

  const filteredModels = useMemo(() => {
    const q = modelSearch.trim().toLowerCase();
    const list = modelsQuery.data ?? [];
    if (!q) return list;
    return list.filter(
      (m) =>
        m.id.toLowerCase().includes(q) ||
        (m.display_name ?? "").toLowerCase().includes(q),
    );
  }, [modelsQuery.data, modelSearch]);

  const diag = diagnosticsQuery.data;
  const diagnosticAdvice = useMemo(() => {
    if (!diag) return null;
    const recent = diag.recentFailures;
    if (recent.some((f) => f.statusCode === 401 || f.statusCode === 403)) {
      return t("cpaAuth.drawer.adviceAuth");
    }
    if (recent.some((f) => f.statusCode === 429)) {
      return t("cpaAuth.drawer.adviceRateLimit");
    }
    if (diag.failureRate >= 0.3 && diag.totalRequests >= 5) {
      return t("cpaAuth.drawer.adviceHighFailure");
    }
    return null;
  }, [diag, t]);

  if (!credential) return null;

  const rawDisplayName =
    credential.email ||
    credential.account ||
    credential.label ||
    credential.name;
  const displayName = privacyMask
    ? maskAccountLabel(rawDisplayName)
    : rawDisplayName;
  const isFileBacked =
    credential.source !== "memory" && !credential.runtime_only;
  const reloginProvider = credential.oauth_provider || credential.provider;
  const builtinProvider = resolveBuiltinQuotaProvider(credential);
  const isClaude = builtinProvider === "claude";
  const isCodex = builtinProvider === "codex";
  const canQuota = supportsQuotaCheck(credential);
  const quotaSnapshot = quotaQuery.data;
  const cooldownEntries = normalizeCooldownEntries(credential.cooldowns);
  const channelKey = (credential.provider || "").toLowerCase();
  const channelExcluded = channelExcludedQuery.data?.[channelKey] ?? [];
  const claudePending = credential.auth_index
    ? getClaudePendingClaim(credential.auth_index)
    : null;
  const codexPending = credential.auth_index
    ? getCodexPendingRedeem(credential.auth_index)
    : null;

  const canSaveConfig =
    isFileBacked && detailsQuery.isSuccess && !patchFields.isPending;

  const handleSaveConfig = async () => {
    const patch: CpaCredentialFieldPatch = {
      prefix: prefix.trim(),
      proxy_url: proxyUrl.trim(),
      note: note.trim(),
      disable_cooling:
        disableCoolingMode === "disable"
          ? true
          : disableCoolingMode === "enable"
            ? false
            : null,
    };
    if (priority.trim() === "") {
      patch.priority = 0;
    } else {
      const n = Number.parseInt(priority.trim(), 10);
      if (!Number.isInteger(n)) {
        toast.error(t("cpaAuth.settings.invalidNumber"));
        return;
      }
      patch.priority = n;
    }
    if (weight.trim() === "") {
      patch.weight = null;
    } else {
      const n = Number.parseInt(weight.trim(), 10);
      if (!Number.isInteger(n) || n <= 0) {
        toast.error(t("cpaAuth.settings.invalidWeight"));
        return;
      }
      patch.weight = n;
    }
    if (requestRetry.trim() === "") {
      patch.request_retry = null;
    } else {
      const n = Number.parseInt(requestRetry.trim(), 10);
      if (!Number.isInteger(n) || n < 0) {
        toast.error(t("cpaAuth.settings.invalidNumber"));
        return;
      }
      patch.request_retry = n;
    }
    patch.excluded_models = excludedModelsText
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    patch.model_aliases = aliases
      .filter((a) => a.name.trim() && a.alias.trim())
      .map((a) => ({
        name: a.name.trim(),
        alias: a.alias.trim(),
        ...(a.forceMapping ? { "force-mapping": true } : {}),
        ...(a.fork ? { fork: true } : {}),
      }));

    try {
      await patchFields.mutateAsync({ name: credential.name, patch });
      toast.success(t("cpaAuth.settings.saved"));
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.settings.saveFailed"),
      );
    }
  };

  const handleQuickExcludeModel = async (modelId: string) => {
    try {
      const next = Array.from(new Set([...channelExcluded, modelId]));
      await saveChannelExcluded.mutateAsync({
        channel: channelKey,
        models: next,
      });
      toast.success(
        t("cpaAuth.drawer.modelExcludedToast", {
          model: modelId,
          channel: channelKey,
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleQuickAddAlias = async () => {
    if (!quickAliasModel || !quickAliasTarget.trim()) return;
    const existing = channelAliasesQuery.data?.[channelKey] ?? [];
    const next: CpaCredentialModelAlias[] = [
      ...existing.filter(
        (item) =>
          item.alias.toLowerCase() !== quickAliasTarget.trim().toLowerCase(),
      ),
      { name: quickAliasModel, alias: quickAliasTarget.trim() },
    ];
    try {
      await saveChannelAliases.mutateAsync({
        channel: channelKey,
        aliases: next,
      });
      toast.success(
        t("cpaAuth.drawer.aliasAddedToast", {
          model: quickAliasModel,
          alias: quickAliasTarget.trim(),
        }),
      );
      setQuickAliasModel(null);
      setQuickAliasTarget("");
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleLoadClaudeGrants = async () => {
    if (!credential.auth_index) return;
    setClaudeGrantsLoading(true);
    try {
      const status = await fetchClaudeResetGrants(credential.auth_index);
      setClaudeGrants(status);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaAuth.quota.failed"));
    } finally {
      setClaudeGrantsLoading(false);
    }
  };

  const handleConfirmClaudeRedeem = async () => {
    if (!credential.auth_index || !claudeRedeemTarget) return;
    setClaudeRedeeming(true);
    try {
      const res = await redeemClaudeResetGrant(
        credential.auth_index,
        claudeRedeemTarget,
      );
      if (res.outcome === "reset" || res.outcome === "already_used") {
        toast.success(
          t("cpaAuth.drawer.redeemSuccess", { outcome: res.outcome }),
        );
        void fetchQuota.mutateAsync(credential);
        void handleLoadClaudeGrants();
      } else {
        toast.error(
          t("cpaAuth.drawer.redeemReturned", { outcome: res.outcome }),
        );
      }
      setClaudeRedeemTarget(null);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    } finally {
      setClaudeRedeeming(false);
    }
  };

  const handleLoadCodexCredits = async () => {
    if (!credential.auth_index) return;
    setCodexCreditsLoading(true);
    try {
      const accountId =
        detailsQuery.data?.chatgpt_account_id ?? detailsQuery.data?.account_id;
      const items = await fetchCodexResetCredits(
        credential.auth_index,
        accountId,
      );
      setCodexCredits(items);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaAuth.quota.failed"));
    } finally {
      setCodexCreditsLoading(false);
    }
  };

  const handleConfirmCodexRedeem = async () => {
    if (!credential.auth_index || !codexRedeemTarget) return;
    setCodexRedeeming(true);
    try {
      const accountId =
        detailsQuery.data?.chatgpt_account_id ?? detailsQuery.data?.account_id;
      const res = await consumeCodexResetCredit(
        credential.auth_index,
        codexRedeemTarget.id,
        accountId,
      );
      if (res.outcome === "reset" || res.outcome === "already_redeemed") {
        toast.success(
          t("cpaAuth.drawer.redeemSuccess", { outcome: res.outcome }),
        );
        void fetchQuota.mutateAsync(credential);
        void handleLoadCodexCredits();
      } else {
        toast.error(
          t("cpaAuth.drawer.redeemReturned", {
            outcome: `${res.outcome}${res.detail ? ` (${res.detail})` : ""}`,
          }),
        );
      }
      setCodexRedeemTarget(null);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    } finally {
      setCodexRedeeming(false);
    }
  };

  const activePluginTab =
    pluginDrawerTabs.find(
      (item) => `${item.plugin.id}:${item.tab.id}` === selectedPluginTabKey,
    ) ?? pluginDrawerTabs[0];

  const tabItems: Array<{ value: DrawerTab; label: React.ReactNode }> = [
    { value: "overview", label: t("cpaAuth.drawer.tabs.overview") },
    { value: "quota", label: t("cpaAuth.drawer.tabs.quota") },
    { value: "models", label: t("cpaAuth.drawer.tabs.models") },
    { value: "config", label: t("cpaAuth.drawer.tabs.config") },
    { value: "diagnostics", label: t("cpaAuth.drawer.tabs.diagnostics") },
    ...(pluginDrawerTabs.length > 0
      ? [
          {
            value: "plugins" as DrawerTab,
            label: (
              <span className="inline-flex items-center gap-1">
                <Puzzle className="h-3 w-3" />
                {t("cpaAuth.drawer.tabs.plugins")}
                <Badge variant="secondary" className="h-4 px-1 text-[10px]">
                  {pluginDrawerTabs.length}
                </Badge>
              </span>
            ),
          },
        ]
      : []),
  ];

  const metadataRows: Array<[string, string]> = [
    [
      t("cpaAuth.drawer.metaStatus"),
      credential.disabled
        ? t("cpaAuth.status.disabled")
        : credential.status || "active",
    ],
    [
      t("cpaAuth.drawer.metaStats"),
      t("cpaAuth.stats.requests", {
        success: credential.success ?? 0,
        failed: credential.failed ?? 0,
      }),
    ],
    [
      t("cpaAuth.drawer.metaTokenExpires"),
      formatDateTime(credential.access_token_expires_at),
    ],
    [
      t("cpaAuth.drawer.metaNextRefresh"),
      formatDateTime(credential.next_refresh_after),
    ],
    [
      t("cpaAuth.drawer.metaLastRefresh"),
      formatDateTime(credential.last_refresh),
    ],
    [t("cpaAuth.drawer.metaOrgType"), credential.organization_type || "—"],
    [t("cpaAuth.drawer.metaProjectId"), credential.project_id || "—"],
    [t("cpaAuth.drawer.metaRateTier"), credential.rate_limit_tier || "—"],
    [
      t("cpaAuth.codex.recoveryStage"),
      credential.recovery_stage || "—",
    ],
    [
      t("cpaAuth.codex.renewalState"),
      credential.renewal_state || "—",
    ],
    ...(isCodex
      ? [
          [
            "SIWC",
            `SIWC: ${credential.siwc_status || "off"}${credential.siwc_expires_at ? ` (${formatDateTime(credential.siwc_expires_at)})` : ""}`,
          ] as [string, string],
        ]
      : []),
  ];

  return (
    <>
      <Sheet
        open={Boolean(credential)}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
      >
        <SheetContent
          width={580}
          closeLabel={t("common.close")}
          dismissOnOutsideClick
        >
          <SheetHeader>
            <div className="flex flex-wrap items-center gap-2">
              <SheetTitle className="truncate">{displayName}</SheetTitle>
              <Badge variant="outline" className="text-[10px] uppercase">
                {credential.provider}
              </Badge>
              {credential.rate_limit_tier && (
                <Badge variant="secondary" className="text-[10px]">
                  {credential.rate_limit_tier}
                </Badge>
              )}
            </div>
            <SheetDescription className="truncate font-mono text-[11px]">
              {credential.name}
              {credential.auth_index
                ? ` · auth_index: ${credential.auth_index}`
                : ""}
            </SheetDescription>
          </SheetHeader>

          <div className="mt-3 border-b border-border px-5">
            <PageTabs
              aria-label="Credential Detail Tabs"
              value={tab}
              onValueChange={(v) => setTab(v as DrawerTab)}
              items={tabItems}
            />
          </div>

          <SheetBody className="space-y-4">
            {/* TAB 1: OVERVIEW */}
            {tab === "overview" && (
              <div className="space-y-4">
                {(credential.status_message ||
                  credential.refresh_error?.message ||
                  credential.recovery_hint) && (
                  <div className="space-y-1 rounded-panel border border-danger/40 bg-danger/5 p-3 text-caption text-danger-text">
                    <div className="font-medium">
                      {t("cpaAuth.drawer.errorSectionTitle")}
                    </div>
                    <p className="m-0 break-words">
                      {credential.refresh_error?.message ||
                        credential.status_message ||
                        credential.recovery_hint}
                    </p>
                  </div>
                )}

                {credential.tos_appeal_url && (
                  <div className="flex items-center justify-between gap-2 rounded-panel border border-warning/35 bg-warning-soft p-3 text-caption">
                    <span className="text-fg-1">
                      {credential.tos_appeal_url_text ||
                        t("cpaAuth.drawer.tosAppealHint")}
                    </span>
                    <Button
                      variant="neutral"
                      size="compact"
                      onClick={() =>
                        void settingsApi
                          .openExternal(credential.tos_appeal_url!)
                          .catch(() => {})
                      }
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      {t("cpaAuth.drawer.openAppealUrl")}
                    </Button>
                  </div>
                )}

                <div className="divide-y divide-border rounded-panel border border-border bg-subtle/30 text-caption">
                  {metadataRows.map(([label, value]) => (
                    <div
                      key={label}
                      className="flex items-center justify-between gap-3 px-3 py-2"
                    >
                      <span className="text-fg-3">{label}</span>
                      <span className="truncate font-mono text-fg-1">
                        {value}
                      </span>
                    </div>
                  ))}
                </div>

                {cooldownEntries.length > 0 && (
                  <div className="space-y-1.5">
                    <div className="flex items-center gap-1.5 text-caption font-medium text-fg-2">
                      <Clock className="h-3.5 w-3.5" />
                      {t("cpaAuth.drawer.modelCooldowns", {
                        count: cooldownEntries.length,
                      })}
                    </div>
                    <div className="space-y-1">
                      {cooldownEntries.map((cd, idx) => (
                        <div
                          key={`${cd.model}-${idx}`}
                          className="flex items-center justify-between gap-2 rounded-control border border-border bg-subtle/40 px-2.5 py-1.5 text-caption"
                        >
                          <span className="truncate font-mono text-fg-1">
                            {cd.model}
                          </span>
                          <span className="shrink-0 text-warning-text">
                            {formatCountdown(cd.until) ||
                              formatDateTime(cd.until)}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                <div className="space-y-2 border-t border-border pt-3">
                  <div className="text-caption font-medium text-fg-2">
                    {t("cpaAuth.drawer.quickActions")}
                  </div>
                  <div className="flex flex-wrap gap-2">
                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={toggleStatus.isPending}
                      onClick={() =>
                        void toggleStatus.mutateAsync({
                          name: credential.name,
                          disabled: !credential.disabled,
                          authIndex: credential.auth_index,
                        })
                      }
                    >
                      <Ban className="h-3.5 w-3.5" />
                      {credential.disabled
                        ? t("cpaAuth.actions.enable")
                        : t("cpaAuth.actions.disable")}
                    </Button>

                    {reloginProvider &&
                      isFileBacked &&
                      reloginProvider !== "vertex" && (
                        <Button
                          variant="solid"
                          size="compact"
                          onClick={() =>
                            onStartOAuth({
                              provider: reloginProvider,
                              providerLabel: reloginProvider,
                              mode: "oauth",
                              targetCredential: credential,
                            })
                          }
                        >
                          <KeyRound className="h-3.5 w-3.5" />
                          {t("cpaAuth.actions.relogin")}
                        </Button>
                      )}

                    {isCodex && credential.siwc_bind_supported && (
                      <Button
                        variant="neutral"
                        size="compact"
                        onClick={() =>
                          onStartOAuth({
                            provider: "codex",
                            providerLabel: "Codex SIWC",
                            mode: "siwc",
                            targetCredential: credential,
                          })
                        }
                      >
                        <Link2 className="h-3.5 w-3.5" />
                        {credential.siwc_bound
                          ? t("cpaAuth.actions.rebindSiwc")
                          : t("cpaAuth.actions.bindSiwc")}
                      </Button>
                    )}

                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={verifyCred.isPending}
                      onClick={async () => {
                        try {
                          const res = await verifyCred.mutateAsync({
                            name: credential.name,
                          });
                          if (res.verified) {
                            toast.success(t("cpaAuth.actions.verifySuccess"));
                          } else {
                            toast.error(
                              res.error || t("cpaAuth.actions.verifyFailed"),
                            );
                          }
                        } catch (err) {
                          toast.error(extractErrorMessage(err));
                        }
                      }}
                    >
                      {verifyCred.isPending ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <ShieldCheck className="h-3.5 w-3.5" />
                      )}
                      {t("cpaAuth.actions.verify")}
                    </Button>

                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={
                        resetCooldown.isPending || !credential.auth_index
                      }
                      onClick={async () => {
                        try {
                          await resetCooldown.mutateAsync(credential.auth_index);
                          toast.success(
                            t("cpaAuth.actions.cooldownResetSuccess"),
                          );
                        } catch (err) {
                          toast.error(extractErrorMessage(err));
                        }
                      }}
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      {t("cpaAuth.actions.resetCooldown")}
                    </Button>

                    <Button
                      variant="ghost"
                      size="compact"
                      disabled={releaseAffinity.isPending}
                      onClick={async () => {
                        try {
                          const res = await releaseAffinity.mutateAsync({
                            name: credential.name,
                          });
                          toast.success(
                            t("cpaAuth.actions.affinityReleased", {
                              count: res.removed ?? 0,
                            }),
                          );
                        } catch (err) {
                          toast.error(extractErrorMessage(err));
                        }
                      }}
                    >
                      <Unlink className="h-3.5 w-3.5" />
                      {t("cpaAuth.actions.releaseAffinity")}
                    </Button>

                    {isFileBacked && (
                      <Button
                        variant="ghost"
                        size="compact"
                        className="text-danger-text hover:text-danger-text"
                        onClick={() => setConfirmDeleteOpen(true)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        {t("common.delete")}
                      </Button>
                    )}
                  </div>
                </div>
              </div>
            )}

            {/* TAB 2: QUOTA & RESET GRANTS/CREDITS */}
            {tab === "quota" && (
              <div className="space-y-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-body font-medium text-fg-1">
                    <Gauge className="h-4 w-4 text-fg-2" />
                    <span>{t("cpaAuth.quota.title")}</span>
                    {quotaSnapshot?.plan && (
                      <Badge variant="secondary" className="text-[11px]">
                        {quotaSnapshot.plan}
                      </Badge>
                    )}
                  </div>
                  <div className="flex items-center gap-1.5">
                    {credential.supports_quota &&
                      credential.quota_plugin_id &&
                      credential.auth_index && (
                        <Button
                          variant="neutral"
                          size="compact"
                          disabled={resetPluginQuota.isPending}
                          onClick={async () => {
                            try {
                              await resetPluginQuota.mutateAsync({
                                pluginId: credential.quota_plugin_id!,
                                authIndex: credential.auth_index,
                              });
                              toast.success(
                                t("cpaAuth.drawer.pluginQuotaResetSuccess"),
                              );
                            } catch (err) {
                              toast.error(extractErrorMessage(err));
                            }
                          }}
                        >
                          {resetPluginQuota.isPending ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RotateCcw className="h-3.5 w-3.5" />
                          )}
                          {t("cpaAuth.drawer.resetPluginQuota")}
                        </Button>
                      )}
                    {canQuota && (
                      <Button
                        variant="neutral"
                        size="compact"
                        disabled={fetchQuota.isPending}
                        onClick={() => void fetchQuota.mutateAsync(credential)}
                      >
                        {fetchQuota.isPending ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <RefreshCw className="h-3.5 w-3.5" />
                        )}
                        {t("cpaAuth.quota.refresh")}
                      </Button>
                    )}
                  </div>
                </div>

                {!canQuota ? (
                  <p className="text-caption text-fg-3">
                    {t("cpaAuth.drawer.quotaUnsupported")}
                  </p>
                ) : quotaSnapshot?.status === "error" ? (
                  <div className="rounded-control border border-danger/40 bg-danger/5 p-3 text-caption text-danger-text">
                    {quotaSnapshot.error}
                  </div>
                ) : quotaSnapshot?.status === "ok" &&
                  quotaSnapshot.rows.length > 0 ? (
                  <div className="space-y-2">
                    {quotaSnapshot.rows.map((row, idx) => (
                      <DetailedQuotaBar
                        key={`${row.label}-${idx}`}
                        row={row}
                        resetAtLabel={t("cpaAuth.drawer.resetAtLabel")}
                      />
                    ))}
                  </div>
                ) : (
                  <div className="rounded-panel border border-dashed border-border p-6 text-center text-caption text-fg-3">
                    {t("cpaAuth.quota.clickToQuery")}
                  </div>
                )}

                {isClaude && credential.auth_index && (
                  <div className="space-y-2.5 rounded-panel border border-border bg-subtle/30 p-3.5">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
                        <Sparkles className="h-4 w-4 text-fg-2" />
                        <span>{t("cpaAuth.drawer.claudeResetTitle")}</span>
                      </div>
                      <Button
                        variant="neutral"
                        size="compact"
                        disabled={claudeGrantsLoading}
                        onClick={() => void handleLoadClaudeGrants()}
                      >
                        {claudeGrantsLoading ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <RefreshCw className="h-3.5 w-3.5" />
                        )}
                        {t("cpaAuth.drawer.checkGrants")}
                      </Button>
                    </div>

                    {claudePending && (
                      <div className="rounded-control border border-warning/35 bg-warning-soft px-2.5 py-1.5 text-caption text-warning-text">
                        {t("cpaAuth.drawer.pendingIdempotent", {
                          id: claudePending.requestId.slice(0, 8),
                        })}
                      </div>
                    )}

                    {claudeGrants ? (
                      !claudeGrants.available ||
                      claudeGrants.grants.length === 0 ? (
                        <p className="m-0 text-caption text-fg-3">
                          {t("cpaAuth.drawer.noClaudeGrants")}
                          {claudeGrants.reason ? ` (${claudeGrants.reason})` : ""}
                        </p>
                      ) : (
                        <div className="space-y-2">
                          {claudeGrants.grants.map((grant) => (
                            <div
                              key={grant.id}
                              className="flex items-center justify-between gap-2 rounded-control border border-border bg-surface px-3 py-2 text-caption"
                            >
                              <div>
                                <div className="font-medium text-fg-1">
                                  {grant.label || grant.id}
                                  <Badge
                                    variant="secondary"
                                    className="ms-2 text-[10px]"
                                  >
                                    {t("cpaAuth.drawer.resetsLeft", {
                                      count: grant.resetsLeft,
                                    })}
                                  </Badge>
                                </div>
                                {grant.expiresAt && (
                                  <div className="text-[11px] text-fg-3">
                                    {t("cpaAuth.drawer.expiresAt")}{" "}
                                    {formatDateTime(grant.expiresAt)}
                                  </div>
                                )}
                              </div>
                              <Button
                                variant="solid"
                                size="compact"
                                disabled={
                                  grant.resetsLeft <= 0 || claudeRedeeming
                                }
                                onClick={() => setClaudeRedeemTarget(grant.id)}
                              >
                                {t("cpaAuth.drawer.redeemButton")}
                              </Button>
                            </div>
                          ))}
                        </div>
                      )
                    ) : (
                      <p className="m-0 text-caption text-fg-3">
                        {t("cpaAuth.drawer.claudeResetHint")}
                      </p>
                    )}
                  </div>
                )}

                {isCodex && credential.auth_index && (
                  <div className="space-y-2.5 rounded-panel border border-border bg-subtle/30 p-3.5">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
                        <Sparkles className="h-4 w-4 text-fg-2" />
                        <span>{t("cpaAuth.drawer.codexResetTitle")}</span>
                      </div>
                      <Button
                        variant="neutral"
                        size="compact"
                        disabled={codexCreditsLoading}
                        onClick={() => void handleLoadCodexCredits()}
                      >
                        {codexCreditsLoading ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <RefreshCw className="h-3.5 w-3.5" />
                        )}
                        {t("cpaAuth.drawer.checkGrants")}
                      </Button>
                    </div>

                    {codexPending && (
                      <div className="rounded-control border border-warning/35 bg-warning-soft px-2.5 py-1.5 text-caption text-warning-text">
                        {t("cpaAuth.drawer.pendingIdempotent", {
                          id: codexPending.redeemRequestId.slice(0, 8),
                        })}
                      </div>
                    )}

                    {codexCredits ? (
                      codexCredits.length === 0 ? (
                        <p className="m-0 text-caption text-fg-3">
                          {t("cpaAuth.drawer.noCodexCredits")}
                        </p>
                      ) : (
                        <div className="space-y-2">
                          {codexCredits.map((credit) => (
                            <div
                              key={credit.id}
                              className="flex items-center justify-between gap-2 rounded-control border border-border bg-surface px-3 py-2 text-caption"
                            >
                              <div className="min-w-0">
                                <div className="flex items-center gap-1.5">
                                  <span className="truncate font-mono font-medium text-fg-1">
                                    {credit.id}
                                  </span>
                                  {credit.recommended && (
                                    <Badge
                                      variant="outline"
                                      className="border-success/40 bg-success/10 text-[10px] text-success"
                                    >
                                      {t("cpaAuth.drawer.fefoRecommended")}
                                    </Badge>
                                  )}
                                </div>
                                <div className="text-[11px] text-fg-3">
                                  {t("cpaAuth.drawer.expiresAt")}{" "}
                                  {credit.expiresAt
                                    ? `${formatDateTime(credit.expiresAt)} (${formatCountdown(credit.expiresAt) ?? ""})`
                                    : "—"}
                                </div>
                              </div>
                              <Button
                                variant={
                                  credit.recommended ? "solid" : "neutral"
                                }
                                size="compact"
                                disabled={codexRedeeming}
                                onClick={() => setCodexRedeemTarget(credit)}
                              >
                                {t("cpaAuth.drawer.redeemButton")}
                              </Button>
                            </div>
                          ))}
                        </div>
                      )
                    ) : (
                      <p className="m-0 text-caption text-fg-3">
                        {t("cpaAuth.drawer.codexResetHint")}
                      </p>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* TAB 3: MODELS */}
            {tab === "models" && (
              <div className="space-y-3">
                <SearchField
                  value={modelSearch}
                  onValueChange={setModelSearch}
                  clearLabel={t("common.clear", { defaultValue: "清除" })}
                  placeholder={t("cpaAuth.models.searchPlaceholder")}
                  className="h-control-sm text-caption"
                />

                {quickAliasModel && (
                  <div className="flex flex-wrap items-center gap-2 rounded-panel border border-border bg-subtle p-2.5 text-caption">
                    <span className="font-mono text-fg-1">
                      {quickAliasModel} →
                    </span>
                    <Input
                      value={quickAliasTarget}
                      onChange={(e) => setQuickAliasTarget(e.target.value)}
                      placeholder={t("cpaAuth.settings.publicAlias")}
                      className="h-7 flex-1 font-mono text-xs"
                    />
                    <Button
                      variant="solid"
                      size="compact"
                      disabled={
                        !quickAliasTarget.trim() || saveChannelAliases.isPending
                      }
                      onClick={() => void handleQuickAddAlias()}
                    >
                      {t("common.save")}
                    </Button>
                    <Button
                      variant="ghost"
                      size="compact"
                      onClick={() => {
                        setQuickAliasModel(null);
                        setQuickAliasTarget("");
                      }}
                    >
                      {t("common.cancel")}
                    </Button>
                  </div>
                )}

                {modelsQuery.isPending ? (
                  <div className="flex items-center justify-center py-8 text-caption text-fg-2">
                    <Loader2 className="me-2 h-4 w-4 animate-spin" />
                    {t("common.loading")}
                  </div>
                ) : filteredModels.length === 0 ? (
                  <div className="py-8 text-center text-caption text-fg-3">
                    {t("cpaAuth.models.empty")}
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {filteredModels.map((m) => {
                      const alreadyExcluded = channelExcluded.includes(m.id);
                      return (
                        <div
                          key={m.id}
                          className="flex items-center justify-between gap-2 rounded-control border border-border bg-subtle/30 px-2.5 py-2"
                        >
                          <div className="min-w-0">
                            <div className="truncate font-mono text-xs text-fg-1">
                              {m.id}
                            </div>
                            {m.display_name && m.display_name !== m.id && (
                              <div className="truncate text-[11px] text-fg-3">
                                {m.display_name}
                              </div>
                            )}
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <Button
                              variant="ghost"
                              size="compact"
                              className="h-6 px-2 text-[11px]"
                              onClick={() => {
                                setQuickAliasModel(m.id);
                                setQuickAliasTarget("");
                              }}
                            >
                              {t("cpaAuth.drawer.quickAlias")}
                            </Button>
                            <Button
                              variant="ghost"
                              size="compact"
                              className="h-6 px-2 text-[11px]"
                              disabled={
                                alreadyExcluded || saveChannelExcluded.isPending
                              }
                              onClick={() => void handleQuickExcludeModel(m.id)}
                            >
                              {alreadyExcluded
                                ? t("cpaAuth.drawer.alreadyExcluded")
                                : t("cpaAuth.drawer.quickExclude")}
                            </Button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            )}

            {/* TAB 4: SINGLE CREDENTIAL CONFIG */}
            {tab === "config" && (
              <div className="space-y-3">
                {!isFileBacked ? (
                  <p className="text-caption text-fg-3">
                    {t("cpaAuth.drawer.runtimeOnlyUnsupported")}
                  </p>
                ) : (
                  <>
                    {detailsQuery.isPending && (
                      <div className="flex items-center gap-2 text-caption text-fg-2">
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        <span>{t("common.loading")}</span>
                      </div>
                    )}
                    <div className="grid grid-cols-2 gap-3">
                      <label className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.prefix")}</span>
                        <Input
                          value={prefix}
                          disabled={!canSaveConfig}
                          onChange={(e) => setPrefix(e.target.value)}
                          placeholder="e.g. work"
                          className="h-8 font-mono text-xs"
                        />
                      </label>
                      <label className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.note")}</span>
                        <Input
                          value={note}
                          disabled={!canSaveConfig}
                          onChange={(e) => setNote(e.target.value)}
                          className="h-8 text-xs"
                        />
                      </label>
                      <label className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.priority")}</span>
                        <Input
                          type="number"
                          value={priority}
                          disabled={!canSaveConfig}
                          onChange={(e) => setPriority(e.target.value)}
                          placeholder="0"
                          className="h-8 font-mono text-xs"
                        />
                      </label>
                      <label className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.weight")}</span>
                        <Input
                          type="number"
                          min={1}
                          value={weight}
                          disabled={!canSaveConfig}
                          onChange={(e) => setWeight(e.target.value)}
                          placeholder="1"
                          className="h-8 font-mono text-xs"
                        />
                      </label>
                      <label className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.requestRetry")}</span>
                        <Input
                          type="number"
                          min={0}
                          value={requestRetry}
                          disabled={!canSaveConfig}
                          onChange={(e) => setRequestRetry(e.target.value)}
                          placeholder={t("cpaAuth.settings.inheritGlobal")}
                          className="h-8 font-mono text-xs"
                        />
                      </label>
                      <div className="space-y-1 text-caption font-medium text-fg-2">
                        <span>{t("cpaAuth.settings.disableCooling")}</span>
                        <Select
                          value={disableCoolingMode}
                          disabled={!canSaveConfig}
                          onValueChange={(value) =>
                            setDisableCoolingMode(
                              value as "inherit" | "enable" | "disable",
                            )
                          }
                        >
                          <SelectTrigger
                            size="sm"
                            aria-label={t("cpaAuth.settings.disableCooling")}
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="inherit">
                              {t("providerLibrary.cpaPool.coolingInherit")}
                            </SelectItem>
                            <SelectItem value="enable">
                              {t("providerLibrary.cpaPool.coolingForceEnable")}
                            </SelectItem>
                            <SelectItem value="disable">
                              {t("providerLibrary.cpaPool.coolingForceDisable")}
                            </SelectItem>
                          </SelectContent>
                        </Select>
                      </div>
                    </div>

                    <label className="block space-y-1 text-caption font-medium text-fg-2">
                      <span>{t("cpaAuth.settings.proxyUrl")}</span>
                      <Input
                        value={proxyUrl}
                        disabled={!canSaveConfig}
                        onChange={(e) => setProxyUrl(e.target.value)}
                        placeholder="http://127.0.0.1:7890"
                        className="h-8 font-mono text-xs"
                      />
                    </label>

                    <label className="block space-y-1 text-caption font-medium text-fg-2">
                      <span>{t("cpaAuth.settings.excludedModels")}</span>
                      <Textarea
                        value={excludedModelsText}
                        disabled={!canSaveConfig}
                        onChange={(e) => setExcludedModelsText(e.target.value)}
                        rows={2}
                        className="font-mono text-xs"
                      />
                    </label>

                    <div className="space-y-2">
                      <div className="flex items-center justify-between">
                        <span className="text-caption font-medium text-fg-2">
                          {t("cpaAuth.settings.modelAliases")}
                        </span>
                        <Button
                          variant="neutral"
                          size="compact"
                          type="button"
                          disabled={!canSaveConfig}
                          onClick={() =>
                            setAliases((prev) => [
                              ...prev,
                              {
                                name: "",
                                alias: "",
                                forceMapping: false,
                                fork: false,
                              },
                            ])
                          }
                        >
                          <Plus className="h-3.5 w-3.5" />
                          {t("cpaAuth.settings.addAlias")}
                        </Button>
                      </div>
                      {aliases.map((row, idx) => (
                        <div
                          key={idx}
                          className="flex flex-wrap items-center gap-1.5 rounded-control border border-border bg-subtle p-2"
                        >
                          <Input
                            value={row.name}
                            disabled={!canSaveConfig}
                            onChange={(e) =>
                              setAliases((prev) =>
                                prev.map((it, i) =>
                                  i === idx
                                    ? { ...it, name: e.target.value }
                                    : it,
                                ),
                              )
                            }
                            placeholder={t("cpaAuth.settings.upstreamModel")}
                            className="h-7 min-w-[110px] flex-1 font-mono text-xs"
                          />
                          <span className="text-caption text-fg-3">→</span>
                          <Input
                            value={row.alias}
                            disabled={!canSaveConfig}
                            onChange={(e) =>
                              setAliases((prev) =>
                                prev.map((it, i) =>
                                  i === idx
                                    ? { ...it, alias: e.target.value }
                                    : it,
                                ),
                              )
                            }
                            placeholder={t("cpaAuth.settings.publicAlias")}
                            className="h-7 min-w-[110px] flex-1 font-mono text-xs"
                          />
                          <label className="flex items-center gap-1 text-[11px]">
                            <Checkbox
                              checked={row.forceMapping}
                              disabled={!canSaveConfig}
                              onCheckedChange={(c) =>
                                setAliases((prev) =>
                                  prev.map((it, i) =>
                                    i === idx
                                      ? { ...it, forceMapping: c === true }
                                      : it,
                                  ),
                                )
                              }
                            />
                            force
                          </label>
                          <label className="flex items-center gap-1 text-[11px]">
                            <Checkbox
                              checked={row.fork}
                              disabled={!canSaveConfig}
                              onCheckedChange={(c) =>
                                setAliases((prev) =>
                                  prev.map((it, i) =>
                                    i === idx
                                      ? { ...it, fork: c === true }
                                      : it,
                                  ),
                                )
                              }
                            />
                            fork
                          </label>
                          <Button
                            variant="ghost"
                            size="icon-compact"
                            disabled={!canSaveConfig}
                            onClick={() =>
                              setAliases((prev) =>
                                prev.filter((_, i) => i !== idx),
                              )
                            }
                          >
                            <Trash2 className="h-3 w-3 text-danger-text" />
                          </Button>
                        </div>
                      ))}
                    </div>

                    <div className="flex justify-end pt-2">
                      <Button
                        variant="solid"
                        size="regular"
                        disabled={!canSaveConfig}
                        onClick={() => void handleSaveConfig()}
                      >
                        {patchFields.isPending ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Save className="h-3.5 w-3.5" />
                        )}
                        {t("common.save")}
                      </Button>
                    </div>
                  </>
                )}
              </div>
            )}

            {/* TAB 5: DIAGNOSTICS */}
            {tab === "diagnostics" && (
              <div className="space-y-4">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
                    <Stethoscope className="h-4 w-4 text-fg-2" />
                    <span>{t("cpaAuth.drawer.diagnosticsTitle")}</span>
                  </div>
                  <Button
                    variant="ghost"
                    size="compact"
                    disabled={diagnosticsQuery.isFetching}
                    onClick={() => void diagnosticsQuery.refetch()}
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    {t("common.refresh")}
                  </Button>
                </div>

                {diagnosticProviderId && (
                  <div className="font-mono text-[11px] text-fg-3">
                    provider_id: {diagnosticProviderId}
                  </div>
                )}

                {diagnosticsQuery.isPending ? (
                  <div className="flex items-center justify-center py-8 text-caption text-fg-2">
                    <Loader2 className="me-2 h-4 w-4 animate-spin" />
                    {t("common.loading")}
                  </div>
                ) : diag ? (
                  <>
                    <div className="grid grid-cols-3 gap-2.5">
                      <div className="rounded-panel border border-border bg-subtle/40 p-3">
                        <div className="text-[11px] text-fg-3">
                          {t("cpaAuth.drawer.totalRequests")}
                        </div>
                        <div className="mt-1 text-lg font-semibold tabular-nums text-fg-1">
                          {diag.totalRequests}
                        </div>
                      </div>
                      <div className="rounded-panel border border-border bg-subtle/40 p-3">
                        <div className="text-[11px] text-fg-3">
                          {t("cpaAuth.drawer.failureRate")}
                        </div>
                        <div
                          className={cn(
                            "mt-1 text-lg font-semibold tabular-nums",
                            diag.failureRate >= 0.2
                              ? "text-danger-text"
                              : "text-fg-1",
                          )}
                        >
                          {(diag.failureRate * 100).toFixed(1)}%
                        </div>
                      </div>
                      <div className="rounded-panel border border-border bg-subtle/40 p-3">
                        <div className="text-[11px] text-fg-3">
                          {t("cpaAuth.drawer.p95Latency")}
                        </div>
                        <div className="mt-1 text-lg font-semibold tabular-nums text-fg-1">
                          {diag.p95LatencyMs != null
                            ? `${diag.p95LatencyMs} ms`
                            : "—"}
                        </div>
                      </div>
                    </div>

                    {diagnosticAdvice && (
                      <div className="flex items-start gap-2 rounded-panel border border-warning/35 bg-warning-soft p-3 text-caption text-fg-1">
                        <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-warning-text" />
                        <span>{diagnosticAdvice}</span>
                      </div>
                    )}

                    <div className="space-y-2">
                      <div className="text-caption font-medium text-fg-2">
                        {t("cpaAuth.drawer.recentFailures", {
                          count: diag.recentFailures.length,
                        })}
                      </div>
                      {diag.recentFailures.length === 0 ? (
                        <div className="flex items-center gap-2 rounded-panel border border-dashed border-border p-4 text-caption text-fg-3">
                          <CheckCircle2 className="h-4 w-4 text-success" />
                          <span>{t("cpaAuth.drawer.noRecentFailures")}</span>
                        </div>
                      ) : (
                        <div className="space-y-1.5">
                          {diag.recentFailures.map((item) => (
                            <div
                              key={item.requestId}
                              className="space-y-1 rounded-control border border-border bg-subtle/40 p-2.5 text-caption"
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span className="truncate font-mono font-medium text-fg-1">
                                  {item.model || "unknown"}
                                </span>
                                <div className="flex shrink-0 items-center gap-1.5">
                                  <Badge
                                    variant="outline"
                                    className="border-danger/40 text-[10px] text-danger-text"
                                  >
                                    HTTP {item.statusCode}
                                  </Badge>
                                  <span className="text-[10px] text-fg-3">
                                    {formatDateTime(item.createdAt)}
                                  </span>
                                </div>
                              </div>
                              {item.errorMessage && (
                                <p className="m-0 break-words font-mono text-[11px] text-danger-text">
                                  {item.errorMessage}
                                </p>
                              )}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  </>
                ) : (
                  <p className="text-caption text-fg-3">
                    {t("cpaAuth.drawer.noDiagnostics")}
                  </p>
                )}
              </div>
            )}

            {/* TAB 6: PLUGIN EXTENSION DRAWER TABS */}
            {tab === "plugins" && activePluginTab && (
              <div className="space-y-3">
                {pluginDrawerTabs.length > 1 && (
                  <div className="flex flex-wrap gap-1.5">
                    {pluginDrawerTabs.map(({ plugin, tab: dt }) => {
                      const key = `${plugin.id}:${dt.id}`;
                      return (
                        <Button
                          key={key}
                          variant={
                            selectedPluginTabKey === key ? "solid" : "neutral"
                          }
                          size="compact"
                          onClick={() => setSelectedPluginTabKey(key)}
                        >
                          {resolveTabLabel(dt.label, i18n.language)}
                        </Button>
                      );
                    })}
                  </div>
                )}
                <CpaPluginFrame
                  plugin={activePluginTab.plugin}
                  entryPath={activePluginTab.tab.entry}
                  context={{
                    accountName: credential.name,
                    authIndex: credential.auth_index,
                    provider: credential.provider,
                    tabId: activePluginTab.tab.id,
                  }}
                  className="h-[460px] w-full rounded-md border border-border bg-surface"
                />
              </div>
            )}
          </SheetBody>
        </SheetContent>
      </Sheet>

      <ConfirmDialog
        isOpen={confirmDeleteOpen}
        title={t("cpaAuth.delete.title")}
        message={t("cpaAuth.delete.message", { name: displayName })}
        confirmText={t("common.delete")}
        pending={deleteCred.isPending}
        onConfirm={async () => {
          try {
            await deleteCred.mutateAsync(credential.name);
            toast.success(t("cpaAuth.actions.deleted"));
            setConfirmDeleteOpen(false);
            onClose();
          } catch (err) {
            toast.error(extractErrorMessage(err));
          }
        }}
        onCancel={() => setConfirmDeleteOpen(false)}
      />

      <ConfirmDialog
        isOpen={Boolean(claudeRedeemTarget)}
        variant="info"
        title={t("cpaAuth.drawer.confirmClaudeRedeemTitle")}
        message={t("cpaAuth.drawer.confirmClaudeRedeemMessage", {
          grantId: claudeRedeemTarget ?? "",
        })}
        confirmText={t("cpaAuth.drawer.confirmRedeem")}
        pending={claudeRedeeming}
        onConfirm={() => void handleConfirmClaudeRedeem()}
        onCancel={() => setClaudeRedeemTarget(null)}
      />

      <ConfirmDialog
        isOpen={Boolean(codexRedeemTarget)}
        variant="info"
        title={t("cpaAuth.drawer.confirmCodexRedeemTitle")}
        message={t("cpaAuth.drawer.confirmCodexRedeemMessage", {
          creditId: codexRedeemTarget?.id ?? "",
        })}
        confirmText={t("cpaAuth.drawer.confirmRedeem")}
        pending={codexRedeeming}
        onConfirm={() => void handleConfirmCodexRedeem()}
        onCancel={() => setCodexRedeemTarget(null)}
      />
    </>
  );
}
