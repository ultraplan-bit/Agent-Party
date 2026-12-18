import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  AlertCircle,
  CheckCircle2,
  Clock,
  Cpu,
  Gauge,
  KeyRound,
  Link2,
  Loader2,
  RefreshCw,
  RotateCcw,
  Settings2,
  ShieldCheck,
  Trash2,
  Unlink,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { CpaCredential } from "@/lib/api/cpaManagement";
import {
  useCpaCredentialModels,
  useCpaCredentialQuota,
  useDeleteCpaCredential,
  useFetchCpaCredentialQuota,
  useReleaseCpaSessionAffinity,
  useResetCpaCooldown,
  useToggleCpaCredential,
  useVerifyCpaCredential,
} from "@/lib/query/cpaAuth";
import { supportsQuotaCheck, type CpaQuotaRow } from "@/lib/cpa/quota";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import type { CpaOAuthDialogTarget } from "./CpaOAuthLoginDialog";
import { CpaCredentialSettingsDialog } from "./CpaCredentialSettingsDialog";

interface CpaCredentialsListProps {
  credentials: CpaCredential[];
  isLoading: boolean;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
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

function barTone(remainingPercent: number | null): string {
  if (remainingPercent == null) return "bg-fg-3";
  if (remainingPercent <= 15) return "bg-danger";
  if (remainingPercent <= 40) return "bg-amber-500";
  return "bg-success";
}

function QuotaBarRow({ row }: { row: CpaQuotaRow }) {
  const pct = row.remainingPercent;
  const resetText = formatShortTime(row.resetAt);
  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between gap-2 text-[11px]">
        <span className="truncate font-medium text-fg-2">{row.label}</span>
        <span className="shrink-0 tabular-nums text-fg-2">
          {pct != null ? `${pct}%` : (row.detail ?? "—")}
          {pct != null && row.detail ? ` · ${row.detail}` : ""}
          {resetText ? ` · ↻ ${resetText}` : ""}
        </span>
      </div>
      {pct != null && (
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-subtle">
          <div
            className={cn("h-full rounded-full transition-all", barTone(pct))}
            style={{ width: `${Math.max(0, Math.min(100, pct))}%` }}
          />
        </div>
      )}
    </div>
  );
}

function CredentialModelsDialog({
  credential,
  onClose,
}: {
  credential: CpaCredential | null;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const modelsQuery = useCpaCredentialModels(
    credential?.name ?? null,
    Boolean(credential),
  );
  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const list = modelsQuery.data ?? [];
    if (!q) return list;
    return list.filter(
      (m) =>
        m.id.toLowerCase().includes(q) ||
        (m.display_name ?? "").toLowerCase().includes(q),
    );
  }, [modelsQuery.data, filter]);

  return (
    <Dialog
      open={Boolean(credential)}
      onOpenChange={(open) => {
        if (!open) {
          setFilter("");
          onClose();
        }
      }}
    >
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{t("cpaAuth.models.title")}</DialogTitle>
          <DialogDescription>
            {credential?.email || credential?.account || credential?.name}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-6 py-2">
          <Input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={t("cpaAuth.models.searchPlaceholder")}
            className="h-8 text-xs"
          />
          <div className="max-h-[340px] space-y-1.5 overflow-y-auto rounded-panel border border-border bg-subtle p-2.5">
            {modelsQuery.isPending ? (
              <div className="flex items-center justify-center py-8 text-caption text-fg-2">
                <Loader2 className="me-2 h-4 w-4 animate-spin" />
                {t("common.loading")}
              </div>
            ) : modelsQuery.error ? (
              <div className="py-4 text-center text-caption text-danger-text">
                {extractErrorMessage(modelsQuery.error)}
              </div>
            ) : filtered.length === 0 ? (
              <div className="py-6 text-center text-caption text-fg-3">
                {t("cpaAuth.models.empty")}
              </div>
            ) : (
              filtered.map((m) => (
                <div
                  key={m.id}
                  className="flex items-center justify-between gap-2 rounded-control bg-surface px-2.5 py-1.5"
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
                  {m.owned_by && (
                    <Badge variant="outline" className="shrink-0 text-[10px]">
                      {m.owned_by}
                    </Badge>
                  )}
                </div>
              ))
            )}
          </div>
        </div>
        <DialogFooter>
          <Button variant="neutral" size="regular" onClick={onClose}>
            {t("common.close", "关闭")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function CredentialCard({
  credential,
  onStartOAuth,
  onEditSettings,
  onViewModels,
  onRequestDelete,
}: {
  credential: CpaCredential;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
  onEditSettings: (credential: CpaCredential) => void;
  onViewModels: (credential: CpaCredential) => void;
  onRequestDelete: (credential: CpaCredential) => void;
}) {
  const { t } = useTranslation();
  const toggleStatus = useToggleCpaCredential();
  const verifyCred = useVerifyCpaCredential();
  const resetCooldown = useResetCpaCooldown();
  const releaseAffinity = useReleaseCpaSessionAffinity();
  const quotaQuery = useCpaCredentialQuota(credential, false);
  const fetchQuota = useFetchCpaCredentialQuota();

  const canQuota = supportsQuotaCheck(credential);
  const quotaSnapshot = quotaQuery.data;
  const isFileBacked = credential.source !== "memory" && !credential.runtime_only;
  const displayName =
    credential.email ||
    credential.account ||
    credential.label ||
    credential.name;
  const isCodex = credential.provider?.toLowerCase() === "codex";
  const isCoolingDown = Boolean(
    credential.unavailable ||
      credential.next_retry_after ||
      credential.status === "cooldown",
  );
  const needsRelogin = Boolean(
    credential.requires_sign_in ||
      credential.recovery_stage === "sign_in_required" ||
      credential.renewal_state === "sign_in_required" ||
      credential.renewal_state === "expired_sign_in_required",
  );

  const statusBadge = (() => {
    if (credential.disabled) {
      return {
        label: t("cpaAuth.status.disabled"),
        className: "border-border bg-subtle text-fg-3",
      };
    }
    if (needsRelogin) {
      return {
        label: t("cpaAuth.status.needsRelogin"),
        className: "border-danger/40 bg-danger/10 text-danger-text",
      };
    }
    if (credential.quota_blocked) {
      return {
        label: t("cpaAuth.status.quotaBlocked"),
        className: "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
      };
    }
    if (isCoolingDown) {
      return {
        label: t("cpaAuth.status.coolingDown"),
        className: "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
      };
    }
    return {
      label: t("cpaAuth.status.active"),
      className: "border-success/40 bg-success/10 text-success",
    };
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

  const handleVerify = async () => {
    try {
      const res = await verifyCred.mutateAsync({ name: credential.name });
      if (res.verified) {
        toast.success(t("cpaAuth.actions.verifySuccess"));
      } else {
        toast.error(res.error || t("cpaAuth.actions.verifyFailed"));
      }
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.actions.verifyFailed"),
      );
    }
  };

  const handleResetCooldown = async () => {
    try {
      await resetCooldown.mutateAsync(credential.auth_index);
      toast.success(t("cpaAuth.actions.cooldownResetSuccess"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleReleaseAffinity = async () => {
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
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleFetchQuota = async () => {
    try {
      const res = await fetchQuota.mutateAsync(credential);
      if (res.status === "error") {
        toast.error(res.error || t("cpaAuth.quota.failed"));
      }
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaAuth.quota.failed"));
    }
  };

  const reloginProvider = credential.oauth_provider || credential.provider;

  return (
    <div className="rounded-panel border border-border bg-surface p-4 space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-strong font-semibold text-fg-1">
              {displayName}
            </span>
            <Badge variant="outline" className="text-[11px] uppercase">
              {credential.provider}
            </Badge>
            <Badge
              variant="outline"
              className={cn("text-[11px]", statusBadge.className)}
            >
              {statusBadge.label}
            </Badge>
            {quotaSnapshot?.plan && (
              <Badge variant="secondary" className="text-[11px]">
                {quotaSnapshot.plan}
              </Badge>
            )}
            {credential.rate_limit_tier && (
              <Badge variant="secondary" className="text-[11px]">
                {credential.rate_limit_tier}
              </Badge>
            )}
            {credential.note && (
              <span className="truncate text-caption text-fg-3">
                · {credential.note}
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-fg-3">
            <span className="font-mono text-[11px]">{credential.name}</span>
            <span className="inline-flex items-center gap-1 tabular-nums">
              <Activity className="h-3 w-3" />
              {t("cpaAuth.stats.requests", {
                success: credential.success ?? 0,
                failed: credential.failed ?? 0,
              })}
            </span>
            {credential.priority != null && credential.priority !== 0 && (
              <span className="tabular-nums">
                {t("cpaAuth.settings.priority")}: {credential.priority}
              </span>
            )}
            {credential.weight != null && (
              <span className="tabular-nums">
                {t("cpaAuth.settings.weight")}: {credential.weight}
              </span>
            )}
            {credential.next_retry_after && (
              <span className="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400">
                <Clock className="h-3 w-3" />
                {t("cpaAuth.status.retryAfter", {
                  time: formatShortTime(credential.next_retry_after),
                })}
              </span>
            )}
          </div>

          {/* Codex recovery / renewal / SIWC lifecycle badges */}
          {(isCodex ||
            credential.recovery_stage ||
            credential.renewal_state) && (
            <div className="flex flex-wrap items-center gap-2 pt-0.5 text-[11px] text-fg-2">
              {credential.recovery_stage && (
                <span className="inline-flex items-center gap-1 rounded bg-subtle px-1.5 py-0.5">
                  {credential.inference_verified ? (
                    <CheckCircle2 className="h-3 w-3 text-success" />
                  ) : (
                    <AlertCircle className="h-3 w-3 text-fg-3" />
                  )}
                  {t("cpaAuth.codex.recoveryStage")}: {credential.recovery_stage}
                </span>
              )}
              {credential.renewal_state && (
                <span className="rounded bg-subtle px-1.5 py-0.5">
                  {t("cpaAuth.codex.renewalState")}: {credential.renewal_state}
                </span>
              )}
              {isCodex && credential.siwc_status && (
                <span className="rounded bg-subtle px-1.5 py-0.5">
                  SIWC: {credential.siwc_status}
                </span>
              )}
            </div>
          )}

          {(credential.status_message ||
            credential.refresh_error?.message ||
            credential.recovery_hint) && (
            <p className="m-0 break-words text-caption text-danger-text">
              {credential.refresh_error?.message ||
                credential.status_message ||
                credential.recovery_hint}
            </p>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Switch
            checked={!credential.disabled}
            disabled={toggleStatus.isPending}
            aria-label={t("cpaAuth.actions.toggleEnabled")}
            onCheckedChange={(checked) => void handleToggle(checked)}
          />
        </div>
      </div>

      {/* Quota progress section */}
      {canQuota && (
        <div className="rounded-control border border-border/80 bg-subtle/40 p-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-caption font-medium text-fg-2">
              <Gauge className="h-3.5 w-3.5" />
              {t("cpaAuth.quota.title")}
              {credential.quota_plugin_id && (
                <Badge variant="outline" className="text-[10px]">
                  {credential.quota_plugin_id}
                </Badge>
              )}
            </span>
            <Button
              variant="ghost"
              size="compact"
              className="h-6 px-2 text-xs"
              disabled={fetchQuota.isPending}
              onClick={() => void handleFetchQuota()}
            >
              {fetchQuota.isPending ? (
                <Loader2 className="h-3 w-3 animate-spin" />
              ) : (
                <RefreshCw className="h-3 w-3" />
              )}
              {t("cpaAuth.quota.refresh")}
            </Button>
          </div>
          {quotaSnapshot?.status === "error" && (
            <p className="m-0 text-caption text-danger-text">
              {quotaSnapshot.error}
            </p>
          )}
          {quotaSnapshot?.status === "ok" && quotaSnapshot.rows.length > 0 ? (
            <div className="grid gap-2 sm:grid-cols-2">
              {quotaSnapshot.rows.map((row, idx) => (
                <QuotaBarRow key={`${row.label}-${idx}`} row={row} />
              ))}
            </div>
          ) : quotaSnapshot?.status === "ok" ? (
            <p className="m-0 text-caption text-fg-3">
              {t("cpaAuth.quota.noWindows")}
            </p>
          ) : !quotaSnapshot ? (
            <p className="m-0 text-caption text-fg-3">
              {t("cpaAuth.quota.clickToQuery")}
            </p>
          ) : null}
        </div>
      )}

      {/* Action bar */}
      <div className="flex flex-wrap items-center gap-1.5 border-t border-border/70 pt-2.5">
        {reloginProvider && isFileBacked && reloginProvider !== "vertex" && (
          <Button
            variant={needsRelogin ? "solid" : "neutral"}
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
          onClick={() => void handleVerify()}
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
          disabled={resetCooldown.isPending || !credential.auth_index}
          onClick={() => void handleResetCooldown()}
        >
          <RotateCcw className="h-3.5 w-3.5" />
          {t("cpaAuth.actions.resetCooldown")}
        </Button>

        <Button
          variant="ghost"
          size="compact"
          disabled={releaseAffinity.isPending}
          onClick={() => void handleReleaseAffinity()}
        >
          <Unlink className="h-3.5 w-3.5" />
          {t("cpaAuth.actions.releaseAffinity")}
        </Button>

        {isFileBacked && (
          <Button
            variant="ghost"
            size="compact"
            onClick={() => onEditSettings(credential)}
          >
            <Settings2 className="h-3.5 w-3.5" />
            {t("cpaAuth.actions.settings")}
          </Button>
        )}

        <Button
          variant="ghost"
          size="compact"
          onClick={() => onViewModels(credential)}
        >
          <Cpu className="h-3.5 w-3.5" />
          {t("cpaAuth.actions.models")}
        </Button>

        {isFileBacked && (
          <Button
            variant="ghost"
            size="compact"
            className="ms-auto text-danger-text hover:text-danger-text"
            onClick={() => onRequestDelete(credential)}
          >
            <Trash2 className="h-3.5 w-3.5" />
            {t("common.delete")}
          </Button>
        )}
      </div>
    </div>
  );
}

export function CpaCredentialsList({
  credentials,
  isLoading,
  onStartOAuth,
}: CpaCredentialsListProps) {
  const { t } = useTranslation();
  const deleteCred = useDeleteCpaCredential();

  const [search, setSearch] = useState("");
  const [providerFilter, setProviderFilter] = useState<string>("all");
  const [editingCred, setEditingCred] = useState<CpaCredential | null>(null);
  const [modelsCred, setModelsCred] = useState<CpaCredential | null>(null);
  const [deletingCred, setDeletingCred] = useState<CpaCredential | null>(null);

  const providers = useMemo(() => {
    const set = new Set<string>();
    credentials.forEach((c) => {
      if (c.provider) set.add(c.provider);
    });
    return Array.from(set).sort();
  }, [credentials]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return credentials.filter((c) => {
      if (providerFilter !== "all" && c.provider !== providerFilter) {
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
  }, [credentials, providerFilter, search]);

  const handleConfirmDelete = async () => {
    if (!deletingCred) return;
    try {
      await deleteCred.mutateAsync(deletingCred.name);
      toast.success(t("cpaAuth.actions.deleted"));
      setDeletingCred(null);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="m-0 text-strong font-semibold text-fg-1">
            {t("cpaAuth.credentials.title")}
          </h2>
          <Badge variant="secondary" className="tabular-nums">
            {credentials.length}
          </Badge>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {providers.length > 1 && (
            <div className="flex flex-wrap items-center gap-1">
              <Button
                variant={providerFilter === "all" ? "solid" : "neutral"}
                size="compact"
                className="h-7 px-2.5 text-xs"
                onClick={() => setProviderFilter("all")}
              >
                {t("common.all", "全部")}
              </Button>
              {providers.map((p) => (
                <Button
                  key={p}
                  variant={providerFilter === p ? "solid" : "neutral"}
                  size="compact"
                  className="h-7 px-2.5 text-xs"
                  onClick={() => setProviderFilter(p)}
                >
                  {p}
                </Button>
              ))}
            </div>
          )}
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t("cpaAuth.credentials.searchPlaceholder")}
            className="h-8 w-52 text-xs"
          />
        </div>
      </div>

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
        <div className="space-y-3">
          {filtered.map((cred) => (
            <CredentialCard
              key={cred.id || cred.name}
              credential={cred}
              onStartOAuth={onStartOAuth}
              onEditSettings={setEditingCred}
              onViewModels={setModelsCred}
              onRequestDelete={setDeletingCred}
            />
          ))}
        </div>
      )}

      <CpaCredentialSettingsDialog
        credential={editingCred}
        onClose={() => setEditingCred(null)}
      />

      <CredentialModelsDialog
        credential={modelsCred}
        onClose={() => setModelsCred(null)}
      />

      <ConfirmDialog
        isOpen={Boolean(deletingCred)}
        title={t("cpaAuth.delete.title")}
        message={t("cpaAuth.delete.message", {
          name:
            deletingCred?.email ||
            deletingCred?.account ||
            deletingCred?.name ||
            "",
        })}
        confirmText={t("common.delete")}
        pending={deleteCred.isPending}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => setDeletingCred(null)}
      />
    </div>
  );
}
