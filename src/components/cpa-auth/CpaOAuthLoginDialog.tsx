import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  CheckCircle2,
  Copy,
  ExternalLink,
  Link2,
  Loader2,
  RefreshCw,
  ShieldAlert,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import { cpaCredentialsQueryKey } from "@/lib/api/cpa";
import {
  cpaManagementApi,
  type CpaCredential,
  type CpaOAuthStartResponse,
} from "@/lib/api/cpaManagement";
import { settingsApi } from "@/lib/api";
import { deliverLoginLink } from "@/lib/authLoginLink";
import { copyText } from "@/lib/clipboard";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export interface CpaOAuthDialogTarget {
  provider: string;
  providerLabel: string;
  mode?: "oauth" | "siwc";
  targetCredential?: CpaCredential;
}

interface CpaOAuthLoginDialogProps {
  target: CpaOAuthDialogTarget | null;
  onClose: () => void;
  onSuccess?: () => void;
}

type SessionPhase = "idle" | "starting" | "waiting" | "ok" | "error";

export function CpaOAuthLoginDialog({
  target,
  onClose,
  onSuccess,
}: CpaOAuthLoginDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const [phase, setPhase] = useState<SessionPhase>("idle");
  const [session, setSession] = useState<CpaOAuthStartResponse | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [callbackInput, setCallbackInput] = useState("");
  const [submittingCallback, setSubmittingCallback] = useState(false);
  const [proxyUrl, setProxyUrl] = useState("");
  const [verifyAfterLogin, setVerifyAfterLogin] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);

  const activeStateRef = useRef<string | null>(null);
  const startRequestIdRef = useRef(0);
  const mountedRef = useRef(true);
  const targetRef = useRef(target);
  targetRef.current = target;
  const tRef = useRef(t);
  tRef.current = t;
  const onSuccessRef = useRef(onSuccess);
  onSuccessRef.current = onSuccess;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      startRequestIdRef.current += 1;
    };
  }, []);

  const cancelPendingSession = useCallback(async () => {
    const state = activeStateRef.current;
    activeStateRef.current = null;
    if (!state) return;
    try {
      await cpaManagementApi.cancelOAuthSession(state);
    } catch {
      // Ignore cancel errors if session already completed or expired.
    }
  }, []);

  const startSession = useCallback(
    async (
      currentTarget: CpaOAuthDialogTarget,
      opts?: { proxyUrl?: string; verify?: boolean },
    ) => {
      const requestId = ++startRequestIdRef.current;
      await cancelPendingSession();
      if (
        !mountedRef.current ||
        requestId !== startRequestIdRef.current ||
        targetRef.current !== currentTarget
      ) {
        return;
      }
      setPhase("starting");
      setSession(null);
      setErrorMessage(null);
      setCallbackInput("");

      try {
        const res =
          currentTarget.mode === "siwc" && currentTarget.targetCredential
            ? await cpaManagementApi.startSiwcBind(
                currentTarget.targetCredential.name,
              )
            : await cpaManagementApi.startOAuthLogin({
                provider: currentTarget.provider,
                name: currentTarget.targetCredential?.name,
                authIndex: currentTarget.targetCredential?.auth_index,
                proxyUrl: opts?.proxyUrl,
                verify: opts?.verify,
              });
        if (
          !mountedRef.current ||
          requestId !== startRequestIdRef.current ||
          targetRef.current !== currentTarget
        ) {
          if (res.state) {
            void cpaManagementApi.cancelOAuthSession(res.state).catch(() => {});
          }
          return;
        }
        activeStateRef.current = res.state;
        setSession(res);
        setPhase("waiting");

        const openUrl =
          res.verification_uri_complete || res.url || res.verification_uri;
        if (openUrl) {
          const { linkOnly } = await deliverLoginLink(openUrl, tRef.current);
          if (!linkOnly && res.user_code) {
            void copyText(res.user_code).catch(() => {});
          }
        }
      } catch (err) {
        if (
          !mountedRef.current ||
          requestId !== startRequestIdRef.current ||
          targetRef.current !== currentTarget
        ) {
          return;
        }
        setPhase("error");
        setErrorMessage(
          extractErrorMessage(err) || tRef.current("cpaAuth.oauth.startFailed"),
        );
      }
    },
    [cancelPendingSession],
  );

  // Auto-start immediately whenever a new target opens.
  useEffect(() => {
    if (!target) {
      startRequestIdRef.current += 1;
      void cancelPendingSession();
      setPhase("idle");
      setSession(null);
      setErrorMessage(null);
      setCallbackInput("");
      setProxyUrl("");
      setVerifyAfterLogin(false);
      setShowAdvanced(false);
      return;
    }
    void startSession(target);
  }, [target, startSession, cancelPendingSession]);

  // Poll GET /v8/management/oauth/status?state=... while waiting.
  useEffect(() => {
    if (phase !== "waiting" || !session?.state) return;
    const state = session.state;
    let stopped = false;

    const timer = window.setInterval(async () => {
      if (stopped || activeStateRef.current !== state) return;
      try {
        const statusRes = await cpaManagementApi.getOAuthStatus(state);
        if (stopped || activeStateRef.current !== state) return;
        if (statusRes.status === "ok") {
          activeStateRef.current = null;
          setPhase("ok");
          void queryClient.invalidateQueries({
            queryKey: cpaCredentialsQueryKey,
          });
          toast.success(
            target?.mode === "siwc"
              ? tRef.current("cpaAuth.oauth.siwcSuccess")
              : tRef.current("cpaAuth.oauth.success"),
          );
          onSuccessRef.current?.();
        } else if (statusRes.status === "error") {
          activeStateRef.current = null;
          setPhase("error");
          setErrorMessage(statusRes.error || tRef.current("cpaAuth.oauth.failed"));
        }
      } catch (err) {
        if (stopped) return;
        // Transient network hiccups shouldn't immediately abort polling unless session expired.
        const msg = extractErrorMessage(err);
        if (msg.includes("404") || msg.toLowerCase().includes("expired")) {
          activeStateRef.current = null;
          setPhase("error");
          setErrorMessage(msg || tRef.current("cpaAuth.oauth.expired"));
        }
      }
    }, 1500);

    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [phase, session?.state, queryClient, target?.mode]);

  const handleClose = useCallback(() => {
    startRequestIdRef.current += 1;
    void cancelPendingSession();
    onClose();
  }, [cancelPendingSession, onClose]);

  const handleSubmitManualCallback = async () => {
    const raw = callbackInput.trim();
    if (!raw || !session?.state) return;
    setSubmittingCallback(true);
    try {
      const looksLikeUrl =
        raw.startsWith("http://") ||
        raw.startsWith("https://") ||
        raw.includes("://");
      await cpaManagementApi.submitOAuthCallback(
        looksLikeUrl
          ? {
              provider: target?.mode === "siwc" ? "codex" : target?.provider,
              redirectUrl: raw,
            }
          : {
              provider: target?.mode === "siwc" ? "codex" : target?.provider,
              state: session.state,
              code: raw,
            },
      );
      setCallbackInput("");
      toast.success(t("cpaAuth.oauth.callbackSubmitted"));
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.oauth.callbackFailed"),
      );
    } finally {
      setSubmittingCallback(false);
    }
  };

  const authUrl =
    session?.verification_uri_complete ||
    session?.url ||
    session?.verification_uri ||
    "";
  const isDeviceFlow =
    session?.flow === "device" || Boolean(session?.user_code);
  const isSiwc = target?.mode === "siwc";

  const dialogTitle = !target
    ? ""
    : isSiwc
      ? t("cpaAuth.oauth.siwcTitle")
      : target.targetCredential
        ? t("cpaAuth.oauth.reloginTitle", {
            provider: target.providerLabel,
          })
        : t("cpaAuth.oauth.loginTitle", {
            provider: target.providerLabel,
          });

  return (
    <Dialog
      open={Boolean(target)}
      onOpenChange={(open) => {
        if (!open) handleClose();
      }}
    >
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{dialogTitle}</DialogTitle>
          <DialogDescription>
            {isSiwc
              ? t("cpaAuth.oauth.siwcDescription")
              : target?.targetCredential
                ? t("cpaAuth.oauth.reloginDescription", {
                    account:
                      target.targetCredential.email ||
                      target.targetCredential.account ||
                      target.targetCredential.name,
                  })
                : t("cpaAuth.oauth.description")}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4 px-6 py-2">
          {phase === "starting" && (
            <div className="flex items-center gap-2.5 rounded-panel border border-border bg-subtle p-4 text-body text-fg-2">
              <Loader2 className="h-4 w-4 animate-spin text-fg-1" />
              <span>{t("cpaAuth.oauth.starting")}</span>
            </div>
          )}

          {phase === "waiting" && session && (
            <>
              {isDeviceFlow && session.user_code && (
                <div className="rounded-panel border border-border bg-subtle p-4 space-y-2">
                  <div className="text-caption text-fg-2">
                    {t("cpaAuth.oauth.deviceCodeLabel")}
                  </div>
                  <div className="flex items-center justify-between gap-3">
                    <code className="text-xl font-bold tracking-widest text-fg-1 select-all">
                      {session.user_code}
                    </code>
                    <Button
                      variant="neutral"
                      size="compact"
                      onClick={() => {
                        void copyText(session.user_code ?? "");
                        toast.success(t("cpaAuth.oauth.codeCopied"));
                      }}
                    >
                      <Copy className="h-3.5 w-3.5" />
                      {t("common.copy", "复制")}
                    </Button>
                  </div>
                </div>
              )}

              {authUrl && (
                <div className="space-y-2">
                  <div className="text-caption font-medium text-fg-2">
                    {t("cpaAuth.oauth.authUrlLabel")}
                  </div>
                  <div className="flex items-center gap-2">
                    <Input
                      readOnly
                      value={authUrl}
                      className="h-8 flex-1 font-mono text-xs"
                    />
                    <Button
                      variant="neutral"
                      size="compact"
                      onClick={() => {
                        void copyText(authUrl);
                        toast.success(t("cpaAuth.oauth.linkCopied"));
                      }}
                    >
                      <Copy className="h-3.5 w-3.5" />
                      {t("common.copy", "复制")}
                    </Button>
                    <Button
                      variant="neutral"
                      size="compact"
                      onClick={() => {
                        void settingsApi.openExternal(authUrl).catch(() => {});
                      }}
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      {t("cpaAuth.oauth.openBrowser")}
                    </Button>
                  </div>
                </div>
              )}

              <div className="flex items-center gap-2 text-caption text-fg-2">
                <Loader2 className="h-3.5 w-3.5 animate-spin text-action-text" />
                <span>{t("cpaAuth.oauth.waitingCallback")}</span>
              </div>

              {!isDeviceFlow && (
                <div className="space-y-2 rounded-panel border border-border bg-surface p-3">
                  <div className="flex items-center gap-1.5 text-caption font-medium text-fg-1">
                    <Link2 className="h-3.5 w-3.5 text-fg-2" />
                    <span>{t("cpaAuth.oauth.manualCallbackTitle")}</span>
                  </div>
                  <p className="m-0 text-caption text-fg-3">
                    {isSiwc
                      ? t("cpaAuth.oauth.siwcCallbackHint")
                      : t("cpaAuth.oauth.manualCallbackHint")}
                  </p>
                  <div className="flex items-center gap-2">
                    <Input
                      value={callbackInput}
                      onChange={(e) => setCallbackInput(e.target.value)}
                      placeholder={t("cpaAuth.oauth.manualCallbackPlaceholder")}
                      className="h-8 flex-1 font-mono text-xs"
                      disabled={submittingCallback}
                    />
                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={!callbackInput.trim() || submittingCallback}
                      onClick={() => void handleSubmitManualCallback()}
                    >
                      {submittingCallback && (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      )}
                      {t("cpaAuth.oauth.submitCallback")}
                    </Button>
                  </div>
                </div>
              )}
            </>
          )}

          {phase === "ok" && (
            <div className="flex items-center gap-2.5 rounded-panel border border-border bg-subtle p-4 text-body text-fg-1">
              <CheckCircle2 className="h-4 w-4 text-success" />
              <span>
                {isSiwc
                  ? t("cpaAuth.oauth.siwcSuccess")
                  : t("cpaAuth.oauth.success")}
              </span>
            </div>
          )}

          {phase === "error" && (
            <div
              role="alert"
              className="flex items-start gap-2.5 rounded-panel border border-danger/40 bg-danger/5 p-3.5 text-caption text-danger-text"
            >
              <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
              <span className="break-words">{errorMessage}</span>
            </div>
          )}

          {!isSiwc && target && phase !== "ok" && (
            <div className="border-t border-border pt-2">
              <button
                type="button"
                className="text-caption text-fg-3 hover:text-fg-1"
                onClick={() => setShowAdvanced((v) => !v)}
              >
                {showAdvanced
                  ? t("cpaAuth.oauth.hideAdvanced")
                  : t("cpaAuth.oauth.showAdvanced")}
              </button>
              {showAdvanced && (
                <div className="mt-2.5 space-y-2.5 rounded-panel border border-border bg-subtle p-3">
                  <div className="space-y-1">
                    <label className="text-caption text-fg-2">
                      {t("cpaAuth.oauth.sessionProxyLabel")}
                    </label>
                    <Input
                      value={proxyUrl}
                      onChange={(e) => setProxyUrl(e.target.value)}
                      placeholder="http://127.0.0.1:7890"
                      className="h-8 font-mono text-xs"
                    />
                  </div>
                  {target.targetCredential && (
                    <label className="flex cursor-pointer items-center gap-2 text-caption text-fg-2">
                      <Checkbox
                        checked={verifyAfterLogin}
                        onCheckedChange={(checked) =>
                          setVerifyAfterLogin(checked === true)
                        }
                      />
                      <span>{t("cpaAuth.oauth.verifyAfterLogin")}</span>
                    </label>
                  )}
                  <Button
                    variant="neutral"
                    size="compact"
                    onClick={() =>
                      void startSession(target, {
                        proxyUrl: proxyUrl.trim() || undefined,
                        verify: verifyAfterLogin,
                      })
                    }
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    {t("cpaAuth.oauth.restartWithOptions")}
                  </Button>
                </div>
              )}
            </div>
          )}
        </div>

        <DialogFooter>
          {phase === "error" && target && (
            <Button
              variant="neutral"
              size="regular"
              onClick={() =>
                void startSession(target, {
                  proxyUrl: proxyUrl.trim() || undefined,
                  verify: verifyAfterLogin,
                })
              }
            >
              <RefreshCw className="h-3.5 w-3.5" />
              {t("common.retry")}
            </Button>
          )}
          <Button
            variant={phase === "ok" ? "solid" : "neutral"}
            size="regular"
            onClick={handleClose}
          >
            {phase === "ok" ? t("common.done", "完成") : t("common.cancel")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
