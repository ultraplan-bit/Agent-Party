import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cpaApi, cpaCoreQueryKey } from "@/lib/api/cpa";
import { extractErrorMessage } from "@/utils/errorUtils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";

export function CpaCoreSection() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const status = useQuery({
    queryKey: cpaCoreQueryKey,
    queryFn: cpaApi.status,
    staleTime: 30_000,
    retry: false,
  });
  const install = useMutation({
    mutationFn: cpaApi.install,
    onSuccess: (data) => client.setQueryData(cpaCoreQueryKey, data),
  });
  const error = install.error ?? status.error;
  const installed = status.data?.installed === true;

  return (
    <SettingsBlock title={t("cpaCore.title")}>
      <SettingsCard>
        <SettingsRow
          label="CLIProxyAPI"
          help={{ title: t("cpaCore.title"), body: t("cpaCore.description") }}
          description={status.data?.path}
          control={
            <>
              <span className="text-caption text-fg-2" role="status">
                {status.isPending
                  ? t("common.loading")
                  : status.data
                    ? t(
                        installed
                          ? "cpaCore.installed"
                          : "cpaCore.notInstalled",
                        {
                          version: status.data.version,
                        },
                      )
                    : t("common.unknown")}
              </span>
              {!installed && status.data?.platformSupported && (
                <Button
                  variant="neutral"
                  size="regular"
                  disabled={install.isPending}
                  onClick={() => install.mutate()}
                >
                  {install.isPending && (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  )}
                  {t(
                    install.isPending
                      ? "cpaCore.installing"
                      : "cpaCore.install",
                  )}
                </Button>
              )}
              <Button
                variant="ghost"
                size="regular"
                disabled={status.isFetching || install.isPending}
                onClick={() => {
                  install.reset();
                  void status.refetch();
                }}
              >
                {t("common.refresh")}
              </Button>
            </>
          }
        >
          {status.data?.platformSupported === false && (
            <p className="text-caption text-fg-2">{t("cpaCore.unsupported")}</p>
          )}
          {install.isPending && (
            <p className="text-caption text-fg-2">
              {t("cpaCore.downloadHint")}
            </p>
          )}
          {error && (
            <p
              role="alert"
              className="break-words text-caption text-danger-text"
            >
              {extractErrorMessage(error) || t("cpaCore.failed")}
            </p>
          )}
        </SettingsRow>
      </SettingsCard>
    </SettingsBlock>
  );
}
