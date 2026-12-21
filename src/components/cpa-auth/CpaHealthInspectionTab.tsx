import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  Ban,
  ExternalLink,
  KeyRound,
  Loader2,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { settingsApi } from "@/lib/api";
import type { CpaCredential } from "@/lib/api/cpaManagement";
import {
  useDeleteCpaCredential,
  useToggleCpaCredential,
  useVerifyCpaCredential,
} from "@/lib/query/cpaAuth";
import { maskAccountLabel } from "@/lib/cpa/authJsonConverter";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { CpaOAuthDialogTarget } from "./CpaOAuthLoginDialog";

export type AnomalyKind =
  | "tos_banned"
  | "needs_relogin"
  | "auth_failed"
  | "quota_blocked"
  | "cooling_abnormal";

export interface CredentialAnomaly {
  credential: CpaCredential;
  kind: AnomalyKind;
  reason: string;
}

export function classifyCredentialAnomaly(
  c: CpaCredential,
): CredentialAnomaly | null {
  if (c.disabled) return null;
  const msg = `${c.status_message ?? ""} ${c.refresh_error?.message ?? ""} ${c.recovery_hint ?? ""}`.trim();
  const lowerMsg = msg.toLowerCase();

  if (
    c.tos_appeal_url ||
    lowerMsg.includes("terms of service") ||
    lowerMsg.includes("suspended") ||
    lowerMsg.includes("banned") ||
    lowerMsg.includes("tos")
  ) {
    return {
      credential: c,
      kind: "tos_banned",
      reason: msg || "账号可能触发平台 TOS 限制或封禁",
    };
  }

  if (
    c.requires_sign_in ||
    c.recovery_stage === "sign_in_required" ||
    c.renewal_state === "sign_in_required" ||
    c.renewal_state === "expired_sign_in_required"
  ) {
    return {
      credential: c,
      kind: "needs_relogin",
      reason: msg || "OAuth 会话已过期，需要重新登录授权",
    };
  }

  if (
    c.refresh_error?.message ||
    c.refresh_error?.http_status === 401 ||
    c.refresh_error?.http_status === 403 ||
    ((c.failed ?? 0) >= 3 && (c.success ?? 0) === 0)
  ) {
    return {
      credential: c,
      kind: "auth_failed",
      reason:
        c.refresh_error?.message ||
        msg ||
        `连续认证或调用失败（失败 ${c.failed ?? 0} 次）`,
    };
  }

  if (c.quota_blocked) {
    return {
      credential: c,
      kind: "quota_blocked",
      reason: msg || "账号额度已耗尽",
    };
  }

  if (c.unavailable || c.status === "cooldown" || c.next_retry_after) {
    return {
      credential: c,
      kind: "cooling_abnormal",
      reason: msg || "账号处于冷却或不可用状态",
    };
  }

  return null;
}

interface CpaHealthInspectionTabProps {
  credentials: CpaCredential[];
  privacyMask: boolean;
  onStartOAuth: (target: CpaOAuthDialogTarget) => void;
  onInspectCredential: (credential: CpaCredential) => void;
}

const ANOMALY_BADGE: Record<AnomalyKind, { label: string; className: string }> = {
  tos_banned: {
    label: "TOS 限制 / 封禁",
    className: "border-danger/50 bg-danger/15 text-danger-text",
  },
  needs_relogin: {
    label: "需重登",
    className: "border-danger/40 bg-danger/10 text-danger-text",
  },
  auth_failed: {
    label: "持续认证失败",
    className: "border-danger/40 bg-danger/10 text-danger-text",
  },
  quota_blocked: {
    label: "额度耗尽",
    className: "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
  },
  cooling_abnormal: {
    label: "冷却异常",
    className: "border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400",
  },
};

export function CpaHealthInspectionTab({
  credentials,
  privacyMask,
  onStartOAuth,
  onInspectCredential,
}: CpaHealthInspectionTabProps) {
  const { t } = useTranslation();
  const verifyCred = useVerifyCpaCredential();
  const toggleCred = useToggleCpaCredential();
  const deleteCred = useDeleteCpaCredential();

  const [batchBusy, setBatchBusy] = useState(false);
  const [deletingTarget, setDeletingTarget] = useState<CpaCredential | null>(
    null,
  );

  const anomalies = useMemo(
    () =>
      credentials
        .map(classifyCredentialAnomaly)
        .filter((item): item is CredentialAnomaly => item !== null),
    [credentials],
  );

  const handleBatchVerify = async () => {
    if (anomalies.length === 0 || batchBusy) return;
    setBatchBusy(true);
    let ok = 0;
    try {
      for (const item of anomalies) {
        try {
          const res = await verifyCred.mutateAsync({
            name: item.credential.name,
          });
          if (res.verified) ok += 1;
        } catch {
          // continue checking remaining accounts
        }
      }
      toast.success(`批量巡检验证完成：${ok} / ${anomalies.length} 个账号恢复可用`);
    } finally {
      setBatchBusy(false);
    }
  };

  const handleBatchDisable = async () => {
    if (anomalies.length === 0 || batchBusy) return;
    setBatchBusy(true);
    let disabledCount = 0;
    try {
      for (const item of anomalies) {
        try {
          await toggleCred.mutateAsync({
            name: item.credential.name,
            disabled: true,
            authIndex: item.credential.auth_index,
          });
          disabledCount += 1;
        } catch {
          // continue
        }
      }
      toast.success(`已禁用 ${disabledCount} 个异常账号`);
    } finally {
      setBatchBusy(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deletingTarget) return;
    try {
      await deleteCred.mutateAsync(deletingTarget.name);
      toast.success(t("cpaAuth.actions.deleted"));
      setDeletingTarget(null);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  if (anomalies.length === 0) {
    return (
      <div className="rounded-panel border border-dashed border-border bg-surface p-10 text-center space-y-2">
        <ShieldCheck className="mx-auto h-8 w-8 text-success" />
        <p className="m-0 text-body font-medium text-fg-1">
          {t("cpaAuth.inspection.allHealthy", {
            defaultValue: "所有已启用账号均处于健康状态",
          })}
        </p>
        <p className="m-0 text-caption text-fg-3">
          {t("cpaAuth.inspection.allHealthyHint", {
            defaultValue:
              "持续认证失败、需重登、TOS 封禁或冷却异常的账号会自动汇总在此队列，不会静默删除任何账号。",
          })}
        </p>
      </div>
    );
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-amber-500/30 bg-amber-500/5 px-4 py-3">
        <div className="flex items-center gap-2 text-body text-fg-1">
          <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
          <span>
            {t("cpaAuth.inspection.summary", {
              count: anomalies.length,
              defaultValue: `发现 ${anomalies.length} 个异常待处理账号（绝不静默删号，请按需验证、禁用或重登）`,
            })}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="neutral"
            size="compact"
            disabled={batchBusy}
            onClick={() => void handleBatchVerify()}
          >
            {batchBusy ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <ShieldCheck className="h-3.5 w-3.5" />
            )}
            {t("cpaAuth.inspection.batchVerify", { defaultValue: "一键批量验证" })}
          </Button>
          <Button
            variant="neutral"
            size="compact"
            disabled={batchBusy}
            onClick={() => void handleBatchDisable()}
          >
            <Ban className="h-3.5 w-3.5" />
            {t("cpaAuth.inspection.batchDisable", { defaultValue: "一键全部禁用" })}
          </Button>
        </div>
      </div>

      <div className="space-y-2.5">
        {anomalies.map(({ credential, kind, reason }) => {
          const badge = ANOMALY_BADGE[kind];
          const rawLabel =
            credential.email ||
            credential.account ||
            credential.label ||
            credential.name;
          const displayLabel = privacyMask
            ? maskAccountLabel(rawLabel)
            : rawLabel;
          const isFileBacked =
            credential.source !== "memory" && !credential.runtime_only;
          const reloginProvider =
            credential.oauth_provider || credential.provider;

          return (
            <div
              key={credential.id || credential.name}
              className={cn("space-y-2.5 p-3.5", SURFACE_CARD_CLASS)}
            >
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onClick={() => onInspectCredential(credential)}
                      className="truncate text-body font-semibold text-fg-1 hover:underline"
                    >
                      {displayLabel}
                    </button>
                    <Badge variant="outline" className="text-[10px] uppercase">
                      {credential.provider}
                    </Badge>
                    <Badge variant="outline" className={badge.className}>
                      {badge.label}
                    </Badge>
                  </div>
                  <p className="m-0 break-words text-caption text-danger-text">
                    {reason}
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  {credential.tos_appeal_url && (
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
                  )}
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
                  <Button
                    variant="neutral"
                    size="compact"
                    disabled={toggleCred.isPending}
                    onClick={() =>
                      void toggleCred.mutateAsync({
                        name: credential.name,
                        disabled: true,
                        authIndex: credential.auth_index,
                      })
                    }
                  >
                    <Ban className="h-3.5 w-3.5" />
                    {t("cpaAuth.actions.disable")}
                  </Button>
                  {isFileBacked && (
                    <Button
                      variant="ghost"
                      size="compact"
                      className="text-danger-text hover:text-danger-text"
                      onClick={() => setDeletingTarget(credential)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      {t("common.delete")}
                    </Button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      <ConfirmDialog
        isOpen={Boolean(deletingTarget)}
        title={t("cpaAuth.delete.title")}
        message={t("cpaAuth.delete.message", {
          name:
            deletingTarget?.email ||
            deletingTarget?.account ||
            deletingTarget?.name ||
            "",
        })}
        confirmText={t("common.delete")}
        pending={deleteCred.isPending}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => setDeletingTarget(null)}
      />
    </div>
  );
}
