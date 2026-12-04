import { Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { CpaCoreStatus } from "@/lib/api/cpa";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaInstallBannerProps {
  status: CpaCoreStatus;
  installing: boolean;
  error: unknown;
  onInstall?: () => void;
  /** Whether to render the inline install button (hidden in dialogs whose primary action installs and enables in one click). */
  showAction?: boolean;
  /** Optional description override when the surrounding flow cannot enable Local Proxy immediately. */
  body?: string;
}

/**
 * In-place CPA core installation guidance shown wherever enabling Local Proxy
 * requires the CLIProxyAPI binary.
 */
export function CpaInstallBanner({
  status,
  installing,
  error,
  onInstall,
  showAction = true,
  body,
}: CpaInstallBannerProps) {
  const { t } = useTranslation();

  return (
    <Notice
      tone="warning"
      title={t("mode.cpaMissing.title")}
      actions={
        showAction && status.platformSupported && onInstall ? (
          <Button
            type="button"
            variant="route"
            size="compact"
            disabled={installing}
            onClick={onInstall}
          >
            {installing && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
            {t(installing ? "cpaCore.installing" : "cpaCore.install")}
          </Button>
        ) : undefined
      }
    >
      <div className="space-y-1">
        <p className="m-0">
          {status.platformSupported
            ? (body ?? t("mode.cpaMissing.body"))
            : t("cpaCore.unsupported")}
        </p>
        {installing && (
          <p className="m-0 text-fg-2">{t("cpaCore.downloadHint")}</p>
        )}
        {Boolean(error) && (
          <p role="alert" className="m-0 text-danger-text">
            {extractErrorMessage(error) || t("cpaCore.failed")}
          </p>
        )}
      </div>
    </Notice>
  );
}
