import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Notice } from "@/components/ui/notice";
import { Button } from "@/components/ui/button";
import { useDeployProfileToProjectMutation } from "@/lib/query/profiles";
import type {
  ProfileScope,
  ProjectDeployConflict,
  ProjectDeployResolution,
  InheritedConnection,
} from "@/lib/api/profiles";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";

function displayWarnings(warnings: string[], sensitiveMessage: string) {
  return [
    ...new Set(
      warnings.map((warning) =>
        warning.startsWith("sensitiveMcpSkipped:") ? sensitiveMessage : warning,
      ),
    ),
  ];
}

export function useProjectProfileDeployment(
  scope: ProfileScope,
  canDeploy = true,
  onApplied?: () => void,
) {
  const { t } = useTranslation();
  const mutation = useDeployProfileToProjectMutation();
  const submitting = useRef(false);
  const [pendingDeploy, setPendingDeploy] = useState<{
    id: string;
    scope: ProfileScope;
    projectPath: string;
    conflicts: ProjectDeployConflict[];
    warnings: string[];
    allowMissingConnection: boolean;
  } | null>(null);
  const [pendingConnection, setPendingConnection] = useState<{
    id: string;
    scope: ProfileScope;
    projectPath: string;
    resolution: ProjectDeployResolution | null;
    connection: InheritedConnection;
  } | null>(null);

  const deployToProject = async (
    id: string,
    projectPath: string,
    resolution: ProjectDeployResolution | null = null,
    targetScope: ProfileScope = scope,
    allowMissingConnection = false,
  ) => {
    if (submitting.current || (!canDeploy && resolution !== "skip")) return;
    submitting.current = true;
    try {
      const result = await mutation.mutateAsync({
        id,
        scope: targetScope,
        projectPath,
        resolution,
        allowMissingConnection,
      });
      if (result.status === "needsConnection") {
        setPendingDeploy(null);
        setPendingConnection({
          id,
          scope: targetScope,
          projectPath,
          resolution,
          connection: result.connection,
        });
        return;
      }
      setPendingConnection(null);
      if (result.status === "needsResolution") {
        setPendingDeploy({
          id,
          scope: targetScope,
          projectPath,
          conflicts: result.conflicts,
          warnings: result.warnings,
          allowMissingConnection,
        });
        return;
      }
      setPendingDeploy(null);
      if (result.status === "skipped") {
        toast.info(t("profiles.projectDeploy.skipped"));
        return;
      }
      const visibleWarnings = displayWarnings(
        result.warnings,
        t("profiles.projectDeploy.sensitiveMcpSkipped"),
      );
      if (visibleWarnings.length > 0) {
        toast.warning(t("profiles.projectDeploy.completedWithNotes"), {
          description: visibleWarnings.join("\n"),
          duration: 10000,
          closeButton: true,
        });
      } else {
        const connection = result.connection;
        const message =
          connection?.status === "missing"
            ? t("profiles.connection.appliedMissing", {
                defaultValue: "项目配置已应用，API 接入仍待配置",
              })
            : connection?.status === "configured" &&
                connection.mode === "proxy"
              ? t("profiles.connection.appliedProxy", {
                  defaultValue: "项目 CPA 路由配置已写入",
                })
              : connection?.status === "configured" &&
                  connection.mode === "direct"
                ? t("profiles.connection.appliedDirect", {
                    defaultValue: "项目独立 API 接入已写入",
                  })
              : connection?.status === "configured" && connection.source
                ? t("profiles.connection.appliedInherited", {
                    defaultValue: "项目配置已应用，连接继承自 {{source}}",
                    source: t(
                      `profiles.connection.sources.${connection.source}`,
                    ),
                  })
                : t("profiles.projectDeploy.success");
        if (connection?.status === "missing") toast.warning(message);
        else
          toast.success(message, {
            ...(connection?.status === "unknown"
              ? {
                  description: t("profiles.connection.unknown", {
                    defaultValue: "连接状态待确认",
                  }),
                }
              : {}),
          });
      }
      if (targetScope === "codex") {
        toast.info(t("profiles.projectDeploy.codexTrustWarning"), {
          duration: 7000,
        });
      }
      onApplied?.();
    } catch (error) {
      toast.error(
        t("profiles.projectDeploy.failed", {
          detail: extractErrorMessage(error) || t("common.unknown"),
        }),
      );
    } finally {
      submitting.current = false;
    }
  };

  return {
    deployToProject,
    pendingDeploy,
    setPendingDeploy,
    pendingConnection,
    setPendingConnection,
    isPending: mutation.isPending,
  };
}

export function ProjectProfileDeploymentNotice({
  deployment,
  deploymentDisabled = false,
  onChooseProvider,
}: {
  deployment: ReturnType<typeof useProjectProfileDeployment>;
  deploymentDisabled?: boolean;
  onChooseProvider?: (pending: {
    id: string;
    scope: ProfileScope;
    projectPath: string;
  }) => void;
}) {
  const { t } = useTranslation();
  const {
    pendingDeploy,
    setPendingDeploy,
    pendingConnection,
    setPendingConnection,
    isPending,
    deployToProject,
  } = deployment;
  const titleId = useId();
  const panel = useRef<HTMLElement>(null);
  const pending = pendingConnection ?? pendingDeploy;
  useEffect(() => {
    if (!pending) return;
    panel.current?.focus({ preventScroll: true });
    panel.current?.scrollIntoView?.({ block: "nearest" });
  }, [pending]);
  if (!pending) return null;

  const cancel = () => {
    if (isPending) return;
    setPendingConnection(null);
    setPendingDeploy(null);
  };
  return (
    <section
      ref={panel}
      tabIndex={-1}
      aria-labelledby={titleId}
      aria-busy={isPending}
      className={cn(
        "scroll-my-4 space-y-3 p-4 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        SURFACE_CARD_CLASS,
      )}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancel();
        }
      }}
    >
      <Notice
        tone="warning"
        title={
          <h2 id={titleId} className="font-medium">
            {pendingConnection
              ? t("profiles.connection.guardTitle", {
                  defaultValue: "项目尚未配置 API 接入",
                })
              : t("profiles.projectDeploy.conflictTitle")}
          </h2>
        }
      >
        <p>
          {pendingDeploy
            ? t("profiles.projectDeploy.conflictMessage", {
                files: pendingDeploy.conflicts.length,
              })
            : t("profiles.connection.guardDescription", {
                defaultValue:
                  "可以先选择项目供应商，也可以只应用模型和其他配置。补齐 API 接入后才能使用模型。",
              })}
        </p>
        <code className="mt-1 block break-all text-xs">
          {pending.projectPath}
        </code>
      </Notice>
      {pendingDeploy && (
        <div className="max-h-[35vh] space-y-2 overflow-y-auto">
          {pendingDeploy.warnings.length > 0 && (
            <div
              role="status"
              className="rounded-control border border-border p-3 text-sm"
            >
              <p className="font-medium">{t("profiles.projectDeploy.notes")}</p>
              <ul className="mt-1 list-disc space-y-1 ps-4 text-fg-2">
                {displayWarnings(
                  pendingDeploy.warnings,
                  t("profiles.projectDeploy.sensitiveMcpSkipped"),
                ).map((warning) => (
                  <li key={warning} className="break-words">
                    {warning}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {pendingDeploy.conflicts.map((conflict) => (
            <div key={conflict.path} className="rounded-control bg-subtle p-2">
              <code className="block break-all text-xs">{conflict.path}</code>
              <p className="mt-1 break-words text-xs text-fg-2">
                {conflict.reason}
              </p>
            </div>
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {isPending && (
          <span className="text-xs text-fg-2" role="status">
            {t("profiles.projectDeploy.pending")}
          </span>
        )}
        {pendingConnection && (
          <>
            <Button
              type="button"
              variant="outline"
              disabled={isPending}
              onClick={cancel}
            >
              {t("common.cancel")}
            </Button>

            <Button
              type="button"
              variant="outline"
              disabled={isPending || deploymentDisabled}
              onClick={() =>
                void deployToProject(
                  pendingConnection.id,
                  pendingConnection.projectPath,
                  pendingConnection.resolution,
                  pendingConnection.scope,
                  true,
                )
              }
            >
              {t("profiles.connection.applyConfigurationOnly", {
                defaultValue: "只应用配置",
              })}
            </Button>
            {onChooseProvider && (
              <Button
                type="button"
                disabled={isPending}
                onClick={() => {
                  onChooseProvider(pendingConnection);
                  setPendingConnection(null);
                }}
              >
                {t("profiles.connection.chooseProvider", {
                  defaultValue: "选择项目供应商",
                })}
              </Button>
            )}
          </>
        )}
        {pendingDeploy &&
          (["skip", "keepCurrent", "overwrite"] as const).map((resolution) => (
            <Button
              key={resolution}
              type="button"
              variant={resolution === "overwrite" ? "destructive" : "outline"}
              onClick={() =>
                void deployToProject(
                  pendingDeploy.id,
                  pendingDeploy.projectPath,
                  resolution,
                  pendingDeploy.scope,
                  pendingDeploy.allowMissingConnection,
                )
              }
              disabled={
                isPending || (deploymentDisabled && resolution !== "skip")
              }
            >
              {t(`profiles.projectDeploy.${resolution}`)}
            </Button>
          ))}
      </div>
    </section>
  );
}
