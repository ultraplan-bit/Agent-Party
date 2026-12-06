import { useEffect, useRef, useState } from "react";
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ResourceUsageSheet } from "@/components/resources/ResourceUsageSheet";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { promptsApi, type AppId, type Prompt } from "@/lib/api";
import { promptKeys } from "@/lib/query/prompts";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { PromptDistributionDialog } from "./PromptDistributionDialog";

interface Props {
  prompt: Prompt;
  apps: AppId[];
  initialApp: AppId;
  onClose: () => void;
}

/** Global writes keep their reviewed revision and never change Profile references. */
export function PromptUsageSheet({ prompt, apps, initialApp, onClose }: Props) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [distributing, setDistributing] = useState<{ app?: AppId } | null>(
    null,
  );
  const [removing, setRemoving] = useState<{
    app: AppId;
    revision: string;
    path: string;
  } | null>(null);
  const [pending, setPending] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<AppId, string>>>({});
  const lock = useRef(false);
  const availableApps = useRef(apps);
  availableApps.current = apps;
  const snapshots = useQueries({
    queries: apps.map((app) => ({
      queryKey: promptKeys.target(app),
      queryFn: () => promptsApi.getPromptTarget(app),
      networkMode: "always" as const,
      staleTime: 0,
    })),
  });

  useEffect(() => {
    if (removing && !apps.includes(removing.app) && !lock.current) {
      setRemoving(null);
    }
  }, [apps, removing]);

  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: promptKeys.all });
  const remove = async () => {
    if (
      !removing ||
      lock.current ||
      !availableApps.current.includes(removing.app)
    )
      return;
    const reviewed = removing;
    lock.current = true;
    setPending(true);
    try {
      const snapshot = await promptsApi.removePromptApplication(
        reviewed.app,
        reviewed.revision,
      );
      queryClient.setQueryData(promptKeys.target(reviewed.app), snapshot);
      setErrors((current) => ({ ...current, [reviewed.app]: undefined }));
      await refresh();
      toast.success(t("prompts.library.removed"));
    } catch (error) {
      setErrors((current) => ({
        ...current,
        [reviewed.app]:
          extractErrorMessage(error) || t("prompts.library.writeFailed"),
      }));
    } finally {
      void queryClient.invalidateQueries({ queryKey: ["profiles"] });
      lock.current = false;
      setPending(false);
      setRemoving(null);
    }
  };

  return (
    <>
      <ResourceUsageSheet
        resource={{ kind: "prompt", id: prompt.id, name: prompt.name }}
        apps={apps}
        open
        suspended={Boolean(distributing || removing)}
        onOpenChange={(open) => {
          if (!open && !lock.current) onClose();
        }}
        busy={pending}
      >
        <div className="divide-y divide-border">
          {apps.map((app, index) => {
            const query = snapshots[index];
            const snapshot = query.data;
            const applied = snapshot?.appliedPromptId === prompt.id;
            const unavailable = !snapshot || query.isFetching || query.isError;
            return (
              <div
                key={app}
                role="group"
                aria-label={APP_DISPLAY_NAME[app]}
                className="space-y-2 py-3 first:pt-0"
              >
                <div className="flex min-w-0 flex-wrap items-center gap-2">
                  <AppGlyph app={app} size={18} />
                  <span className="min-w-0 flex-1 text-body font-medium">
                    {APP_DISPLAY_NAME[app]}
                  </span>
                  {snapshot && !query.isError && (
                    <span className="text-caption text-fg-2">
                      {t(
                        applied
                          ? snapshot.matchesLibrary
                            ? "prompts.library.applied"
                            : "prompts.library.pending"
                          : "resourceUsage.promptUnapplied",
                      )}
                    </span>
                  )}
                </div>
                {snapshot && (
                  <p className="break-all font-mono text-caption text-fg-2">
                    {snapshot.displayPath}
                  </p>
                )}
                {query.isPending && (
                  <p role="status" className="text-caption text-fg-2">
                    {t("common.loading")}
                  </p>
                )}
                {(query.isError || errors[app]) && (
                  <p role="alert" className="text-caption text-danger-text">
                    {errors[app] || t("prompts.library.targetUnavailable")}{" "}
                    <Button
                      variant="link"
                      size="compact"
                      disabled={query.isFetching || pending}
                      onClick={() => {
                        setErrors((current) => ({
                          ...current,
                          [app]: undefined,
                        }));
                        void query.refetch();
                      }}
                    >
                      {t("common.retry")}
                    </Button>
                  </p>
                )}
                {applied && !snapshot.managed && snapshot.content !== null && (
                  <p className="text-caption text-fg-2">
                    {t("prompts.library.externalChanges")}
                  </p>
                )}
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="neutral"
                    size="compact"
                    disabled={pending || unavailable}
                    aria-label={t("resourceUsage.promptApplyAria", {
                      app: APP_DISPLAY_NAME[app],
                    })}
                    onClick={() => setDistributing({ app })}
                  >
                    {t(
                      applied
                        ? "prompts.library.reapply"
                        : "prompts.library.distribute",
                    )}
                  </Button>
                  {applied &&
                    (snapshot.managed || snapshot.content === null) && (
                      <Button
                        variant="quiet"
                        size="compact"
                        disabled={pending || unavailable}
                        aria-label={t("resourceUsage.promptRemoveAria", {
                          app: APP_DISPLAY_NAME[app],
                        })}
                        onClick={() =>
                          setRemoving({
                            app,
                            revision: snapshot.revision,
                            path: snapshot.displayPath,
                          })
                        }
                      >
                        {t("prompts.library.remove")}
                      </Button>
                    )}
                </div>
              </div>
            );
          })}
        </div>
        {apps.length > 1 && (
          <Button
            variant="neutral"
            size="compact"
            disabled={pending}
            onClick={() => setDistributing({})}
          >
            {t("resourceUsage.promptDistribute")}
          </Button>
        )}
      </ResourceUsageSheet>
      {distributing && (
        <PromptDistributionDialog
          prompt={prompt}
          apps={
            distributing.app
              ? apps.filter((app) => app === distributing.app)
              : apps
          }
          initialApp={distributing.app ?? initialApp}
          onClose={() => setDistributing(null)}
          onApplied={() => void refresh()}
        />
      )}
      <ConfirmDialog
        isOpen={Boolean(removing)}
        title={t("prompts.library.remove")}
        message={t("prompts.library.removeHint", { path: removing?.path })}
        pending={pending}
        onConfirm={() => void remove()}
        onCancel={() => {
          if (!lock.current) setRemoving(null);
        }}
      />
    </>
  );
}
