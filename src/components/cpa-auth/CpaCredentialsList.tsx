import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  Ban,
  CheckCircle2,
  ChevronRight,
  Clock,
  Eye,
  EyeOff,
  Gauge,
  KeyRound,
  Loader2,
  RotateCcw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { CpaCredential } from "@/lib/api/cpaManagement";
import {
  useCpaCredentialQuota,
  useDeleteCpaCredential,
  useResetCpaCooldown,
  useToggleCpaCredential,
  useVerifyCpaCredential,
} from "@/lib/query/cpaAuth";
import { maskAccountLabel } from "@/lib/cpa/authJsonConverter";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import type { CpaOAuthDialogTarget } from "./CpaOAuthLoginDialog";

export type CredentialStatusCategory =
  | "all"
  | "active"
  | "cooling"
  | "quota_blocked"
  | "needs_relogin"
  | "disabled";

interface CpaCredentialsListProps {
  credentials: CpaCredential[];
  isLoading: boolean;
  privacyMask: boolean;
  onTogglePrivacyMask: () => void;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
  onSelectCredential: (credential: CpaCredential) => void;
}

export function getCredentialStatusCategory(
  c: CpaCredential,
): Exclude<CredentialStatusCategory, "all"> {
  if (c.disabled) return "disabled";
  const needsRelogin = Boolean(
    c.requires_sign_in ||
      c.recovery_stage === "sign_in_required" ||
      c.renewal_state === "sign_in_required" ||
      c.renewal_state === "expired_sign_in_required",
  );
  if (needsRelogin) return "needs_relogin";
  if (c.quota_blocked) return "quota_blocked";
  const isCooling = Boolean(
    c.unavailable || c.next_retry_after || c.status === "cooldown",
  );
  if (isCooling) return "cooling";
  return "active";
}

function formatShortTime(iso?: string | null): string | null {
  if (!iso) return null;
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return iso;
  try {
    return new Date(ms).toLocaleString(undefined, {
      month: "numeric",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return iso;
  }
}

function CredentialSummaryCard({
  credential,
  selected,
  privacyMask,
  onToggleSelect,
  onInspect,
  onStartOAuth,
}: {
  credential: CpaCredential;
  selected: boolean;
  privacyMask: boolean;
  onToggleSelect: (checked: boolean) => void;
  onInspect: () => void;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
}) {
  const { t } = useTranslation();
  const toggleStatus = useToggleCpaCredential();
  const quotaQuery = useCpaCredentialQuota(credential, false);

  const category = getCredentialStatusCategory(credential);
  const rawDisplayName =
    credential.email ||
    credential.account ||
    credential.label ||
    credential.name;
  const displayName = privacyMask
    ? maskAccountLabel(rawDisplayName)
    : rawDisplayName;
  const quotaSnapshot = quotaQuery.data;
  const minQuotaPct = useMemo(() => {
    if (quotaSnapshot?.status !== "ok" || quotaSnapshot.rows.length === 0) {
      return null;
    }
    const nums = quotaSnapshot.rows
      .map((r) => r.remainingPercent)
      .filter((v): v is number => v != null);
    if (nums.length === 0) return null;
    return Math.min(...nums);
  }, [quotaSnapshot]);

  const isFileBacked =
    credential.source !== "memory" && !credential.runtime_only;
  const reloginProvider = credential.oauth_provider || credential.provider;

  const statusBadge = (() => {
    switch (category) {
      case "disabled":
        return {
          label: t("cpaAuth.status.disabled"),
          className: "border-border bg-subtle text-fg-3",
        };
      case "needs_relogin":
        return {
          label: t("cpaAuth.status.needsRelogin"),
          className: "border-danger/40 bg-danger/10 text-danger-text",
        };
      case "quota_blocked":
        return {
          label: t("cpaAuth.status.quotaBlocked"),
          className:
            "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
        };
      case "cooling":
        return {
          label: t("cpaAuth.status.coolingDown"),
          className:
            "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
        };
      default:
        return {
          label: t("cpaAuth.status.active"),
          className: "border-success/40 bg-success/10 text-success",
        };
    }
  })();

  const handleToggle = async (checked: boolean) => {
    try {
      await toggleStatus.mutateAsync({
        name: credential.name,
        disabled: !checked,
        authIndex: credential.auth_index,
      });
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  return (
    <div
      className={cn(
        "flex items-center gap-3 rounded-panel border bg-surface px-3.5 py-3 transition-colors hover:border-border-strong",
        selected ? "border-action bg-action-subtle/20" : "border-border",
      )}
    >
      <Checkbox
        checked={selected}
        aria-label={`Select ${displayName}`}
        onCheckedChange={(checked) => onToggleSelect(checked === true)}
      />

      <button
        type="button"
        onClick={onInspect}
        className="min-w-0 flex-1 space-y-1 text-start"
      >
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="truncate text-body font-semibold text-fg-1">
            {displayName}
          </span>
          <Badge variant="outline" className="text-[10px] uppercase">
            {credential.provider}
          </Badge>
          <Badge
            variant="outline"
            className={cn("text-[10px]", statusBadge.className)}
          >
            {statusBadge.label}
          </Badge>
          {quotaSnapshot?.plan && (
            <Badge variant="secondary" className="text-[10px]">
              {quotaSnapshot.plan}
            </Badge>
          )}
          {minQuotaPct != null && (
            <Badge
              variant="outline"
              className={cn(
                "gap-1 text-[10px] tabular-nums",
                minQuotaPct <= 15
                  ? "border-danger/40 text-danger-text"
                  : minQuotaPct <= 40
                    ? "border-amber-500/40 text-amber-600 dark:text-amber-400"
                    : "border-success/40 text-success",
              )}
            >
              <Gauge className="h-2.5 w-2.5" />
              {minQuotaPct}%
            </Badge>
          )}
          {credential.note && (
            <span className="truncate text-caption text-fg-3">
              · {credential.note}
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-fg-3">
          <span className="inline-flex items-center gap-1 tabular-nums">
            <Activity className="h-3 w-3" />
            {t("cpaAuth.stats.requests", {
              success: credential.success ?? 0,
              failed: credential.failed ?? 0,
            })}
          </span>
          {credential.priority != null && credential.priority !== 0 && (
            <span className="tabular-nums">P{credential.priority}</span>
          )}
          {credential.weight != null && (
            <span className="tabular-nums">W{credential.weight}</span>
          )}
          {credential.next_retry_after && (
            <span className="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400">
              <Clock className="h-3 w-3" />
              {formatShortTime(credential.next_retry_after)}
            </span>
          )}
          {(credential.refresh_error?.message || credential.status_message) && (
            <span className="truncate text-danger-text">
              {credential.refresh_error?.message || credential.status_message}
            </span>
          )}
        </div>
      </button>

      <div className="flex shrink-0 items-center gap-2">
        {category === "needs_relogin" &&
          reloginProvider &&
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

        <Switch
          checked={!credential.disabled}
          disabled={toggleStatus.isPending}
          aria-label={t("cpaAuth.actions.toggleEnabled")}
          onCheckedChange={(checked) => void handleToggle(checked)}
        />

        <Button
          variant="ghost"
          size="compact"
          onClick={onInspect}
          aria-label={`Details for ${displayName}`}
        >
          <span>{t("cpaAuth.actions.details")}</span>
          <ChevronRight className="h-3.5 w-3.5" />
        </Button>
      </div>
    </div>
  );
}

export function CpaCredentialsList({
  credentials,
  isLoading,
  privacyMask,
  onTogglePrivacyMask,
  onStartOAuth,
  onSelectCredential,
}: CpaCredentialsListProps) {
  const { t } = useTranslation();
  const toggleCred = useToggleCpaCredential();
  const verifyCred = useVerifyCpaCredential();
  const resetCooldown = useResetCpaCooldown();
  const deleteCred = useDeleteCpaCredential();

  const [search, setSearch] = useState("");
  const [providerFilter, setProviderFilter] = useState<string>("all");
  const [statusFilter, setStatusFilter] =
    useState<CredentialStatusCategory>("all");
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());
  const [batchBusy, setBatchBusy] = useState(false);
  const [confirmBatchDeleteOpen, setConfirmBatchDeleteOpen] = useState(false);

  const providers = useMemo(() => {
    const set = new Set<string>();
    credentials.forEach((c) => {
      if (c.provider) set.add(c.provider);
    });
    return Array.from(set).sort();
  }, [credentials]);

  const statusCounts = useMemo(() => {
    const counts: Record<CredentialStatusCategory, number> = {
      all: credentials.length,
      active: 0,
      cooling: 0,
      quota_blocked: 0,
      needs_relogin: 0,
      disabled: 0,
    };
    credentials.forEach((c) => {
      counts[getCredentialStatusCategory(c)] += 1;
    });
    return counts;
  }, [credentials]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return credentials.filter((c) => {
      if (providerFilter !== "all" && c.provider !== providerFilter) {
        return false;
      }
      if (
        statusFilter !== "all" &&
        getCredentialStatusCategory(c) !== statusFilter
      ) {
        return false;
      }
      if (!q) return true;
      return (
        (c.email ?? "").toLowerCase().includes(q) ||
        (c.account ?? "").toLowerCase().includes(q) ||
        (c.label ?? "").toLowerCase().includes(q) ||
        (c.name ?? "").toLowerCase().includes(q) ||
        (c.provider ?? "").toLowerCase().includes(q) ||
        (c.note ?? "").toLowerCase().includes(q)
      );
    });
  }, [credentials, providerFilter, statusFilter, search]);

  const selectedCredentials = useMemo(
    () => credentials.filter((c) => selectedKeys.has(c.name)),
    [credentials, selectedKeys],
  );

  const allFilteredSelected =
    filtered.length > 0 && filtered.every((c) => selectedKeys.has(c.name));

  const toggleSelectAllFiltered = (checked: boolean) => {
    setSelectedKeys((prev) => {
      const next = new Set(prev);
      filtered.forEach((c) => {
        if (checked) next.add(c.name);
        else next.delete(c.name);
      });
      return next;
    });
  };

  const runBatchAction = async (
    label: string,
    fn: (c: CpaCredential) => Promise<unknown>,
  ) => {
    if (selectedCredentials.length === 0 || batchBusy) return;
    setBatchBusy(true);
    let ok = 0;
    try {
      for (const cred of selectedCredentials) {
        try {
          await fn(cred);
          ok += 1;
        } catch {
          // continue remaining items
        }
      }
      toast.success(`${label}完成：${ok} / ${selectedCredentials.length}`);
    } finally {
      setBatchBusy(false);
    }
  };

  const handleConfirmBatchDelete = async () => {
    const deletable = selectedCredentials.filter(
      (c) => c.source !== "memory" && !c.runtime_only,
    );
    if (deletable.length === 0) {
      setConfirmBatchDeleteOpen(false);
      return;
    }
    setBatchBusy(true);
    let deleted = 0;
    try {
      for (const cred of deletable) {
        try {
          await deleteCred.mutateAsync(cred.name);
          deleted += 1;
        } catch {
          // continue
        }
      }
      toast.success(`已删除 ${deleted} / ${deletable.length} 个凭据`);
      setSelectedKeys(new Set());
      setConfirmBatchDeleteOpen(false);
    } finally {
      setBatchBusy(false);
    }
  };

  const statusFilterItems: Array<{
    key: CredentialStatusCategory;
    label: string;
  }> = [
    { key: "all", label: t("common.all", "全部") },
    { key: "active", label: "可用" },
    { key: "cooling", label: "冷却中" },
    { key: "quota_blocked", label: "额度耗尽" },
    { key: "needs_relogin", label: "需重登" },
    { key: "disabled", label: "已禁用" },
  ];

  const batchDeletePreviewNames = selectedCredentials
    .filter((c) => c.source !== "memory" && !c.runtime_only)
    .map((c) => {
      const raw = c.email || c.account || c.label || c.name;
      return privacyMask ? maskAccountLabel(raw) : raw;
    })
    .slice(0, 8)
    .join("、");

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="m-0 text-strong font-semibold text-fg-1">
            {t("cpaAuth.credentials.title")}
          </h2>
          <Badge variant="secondary" className="tabular-nums">
            {filtered.length} / {credentials.length}
          </Badge>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant={privacyMask ? "solid" : "neutral"}
            size="compact"
            onClick={onTogglePrivacyMask}
          >
            {privacyMask ? (
              <EyeOff className="h-3.5 w-3.5" />
            ) : (
              <Eye className="h-3.5 w-3.5" />
            )}
            {privacyMask ? "隐私遮罩已开" : "隐私遮罩"}
          </Button>
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t("cpaAuth.credentials.searchPlaceholder")}
            className="h-8 w-52 text-xs"
          />
        </div>
      </div>

      {/* Status & Provider Filters */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1">
          {statusFilterItems.map((item) => (
            <Button
              key={item.key}
              variant={statusFilter === item.key ? "solid" : "neutral"}
              size="compact"
              className="h-7 px-2.5 text-xs"
              onClick={() => setStatusFilter(item.key)}
            >
              <span>{item.label}</span>
              <span className="ms-1 opacity-70 tabular-nums">
                {statusCounts[item.key]}
              </span>
            </Button>
          ))}
        </div>

        {providers.length > 1 && (
          <div className="flex flex-wrap items-center gap-1">
            <Button
              variant={providerFilter === "all" ? "solid" : "ghost"}
              size="compact"
              className="h-7 px-2 text-xs"
              onClick={() => setProviderFilter("all")}
            >
              {t("cpaAuth.credentials.allChannels")}
            </Button>
            {providers.map((p) => (
              <Button
                key={p}
                variant={providerFilter === p ? "solid" : "ghost"}
                size="compact"
                className="h-7 px-2 text-xs uppercase"
                onClick={() => setProviderFilter(p)}
              >
                {p}
              </Button>
            ))}
          </div>
        )}
      </div>

      {/* Multi-select Batch Operations Bar */}
      {filtered.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-border bg-subtle/40 px-3.5 py-2">
          <label className="flex cursor-pointer items-center gap-2 text-caption text-fg-2">
            <Checkbox
              checked={allFilteredSelected}
              onCheckedChange={(c) => toggleSelectAllFiltered(c === true)}
            />
            <span>
              {selectedCredentials.length > 0
                ? `已选 ${selectedCredentials.length} 项`
                : "全选当前列表"}
            </span>
          </label>

          {selectedCredentials.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5">
              <Button
                variant="neutral"
                size="compact"
                disabled={batchBusy}
                onClick={() =>
                  void runBatchAction(t("cpaAuth.batch.enable"), (c) =>
                    toggleCred.mutateAsync({
                      name: c.name,
                      disabled: false,
                      authIndex: c.auth_index,
                    }),
                  )
                }
              >
                <CheckCircle2 className="h-3.5 w-3.5" />
                {t("cpaAuth.batch.enable")}
              </Button>
              <Button
                variant="neutral"
                size="compact"
                disabled={batchBusy}
                onClick={() =>
                  void runBatchAction(t("cpaAuth.batch.disable"), (c) =>
                    toggleCred.mutateAsync({
                      name: c.name,
                      disabled: true,
                      authIndex: c.auth_index,
                    }),
                  )
                }
              >
                <Ban className="h-3.5 w-3.5" />
                {t("cpaAuth.batch.disable")}
              </Button>
              <Button
                variant="neutral"
                size="compact"
                disabled={batchBusy}
                onClick={() =>
                  void runBatchAction(t("cpaAuth.batch.verify"), (c) =>
                    verifyCred.mutateAsync({ name: c.name }),
                  )
                }
              >
                {batchBusy ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <ShieldCheck className="h-3.5 w-3.5" />
                )}
                {t("cpaAuth.batch.verify")}
              </Button>
              <Button
                variant="neutral"
                size="compact"
                disabled={batchBusy}
                onClick={() =>
                  void runBatchAction(t("cpaAuth.batch.resetCooldown"), (c) =>
                    c.auth_index
                      ? resetCooldown.mutateAsync(c.auth_index)
                      : Promise.resolve(),
                  )
                }
              >
                <RotateCcw className="h-3.5 w-3.5" />
                {t("cpaAuth.batch.resetCooldown")}
              </Button>
              <Button
                variant="ghost"
                size="compact"
                disabled={batchBusy}
                className="text-danger-text hover:text-danger-text"
                onClick={() => setConfirmBatchDeleteOpen(true)}
              >
                <Trash2 className="h-3.5 w-3.5" />
                {t("cpaAuth.batch.delete")}
              </Button>
              <Button
                variant="ghost"
                size="compact"
                onClick={() => setSelectedKeys(new Set())}
              >
                {t("cpaAuth.batch.clearSelection")}
              </Button>
            </div>
          )}
        </div>
      )}

      {isLoading ? (
        <div className="flex items-center justify-center rounded-panel border border-border bg-surface py-12 text-body text-fg-2">
          <Loader2 className="me-2 h-4 w-4 animate-spin" />
          {t("common.loading")}
        </div>
      ) : filtered.length === 0 ? (
        <div className="rounded-panel border border-dashed border-border bg-surface p-8 text-center">
          <p className="m-0 text-body text-fg-2">
            {credentials.length === 0
              ? t("cpaAuth.credentials.empty")
              : t("cpaAuth.credentials.noMatches")}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {filtered.map((cred) => (
            <CredentialSummaryCard
              key={cred.id || cred.name}
              credential={cred}
              selected={selectedKeys.has(cred.name)}
              privacyMask={privacyMask}
              onToggleSelect={(checked) => {
                setSelectedKeys((prev) => {
                  const next = new Set(prev);
                  if (checked) next.add(cred.name);
                  else next.delete(cred.name);
                  return next;
                });
              }}
              onInspect={() => onSelectCredential(cred)}
              onStartOAuth={onStartOAuth}
            />
          ))}
        </div>
      )}

      <ConfirmDialog
        isOpen={confirmBatchDeleteOpen}
        title={`批量删除 ${selectedCredentials.length} 个凭据`}
        message={`即将永久删除以下凭据文件：${batchDeletePreviewNames}${selectedCredentials.length > 8 ? " 等" : ""}。确定继续吗？`}
        confirmText={t("common.delete")}
        pending={batchBusy}
        onConfirm={() => void handleConfirmBatchDelete()}
        onCancel={() => setConfirmBatchDeleteOpen(false)}
      />
    </div>
  );
}
