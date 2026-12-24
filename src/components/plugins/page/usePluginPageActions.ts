import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  installedFromCatalog,
  isPluginCancelling,
  isPluginWriteBusy,
  markPluginCancelling,
  pluginPatches,
  usePluginWrites,
} from "@/hooks/usePlugins";
import {
  PLUGIN_ACTION_CANCELLED,
  PLUGIN_AUTH_REQUIRED,
  PLUGIN_CLI_NAME,
  PLUGIN_IN_USE,
  PLUGIN_LOGIN_COMMAND,
  PLUGIN_NEEDS_TERMINAL_CONFIRM,
  PLUGIN_PNPM_MISSING,
  PLUGIN_UPDATE_NEEDS_REINSTALL,
  pluginsApi,
  type PluginActionOutcome,
  type PluginApp,
  type PluginEntry,
  type PluginMarketplace,
} from "@/lib/api/plugins";
import type { TFunction } from "i18next";
import { pluginLabel } from "./pluginPageData";

type WriteMessages = {
  success: (outcome: PluginActionOutcome) => string;
  successDescription?: (outcome: PluginActionOutcome) => string;
  failure: string;
  cancelled?: string;
  /** 后端返回已知错误码时换成的说明；没给或不认识时显示原始报错。 */
  describeError?: (error: string) => string | undefined;
};

interface PluginPageActionsOptions {
  t: TFunction;
  app: PluginApp;
  appName: string;
  restartNote: string;
  source: string;
  setSource: (source: string) => void;
  setAddOpen: (open: boolean) => void;
  installedQuery: { data: PluginEntry[] | undefined };
}
export function usePluginPageActions({
  t,
  app,
  appName,
  restartNote,
  source,
  setSource,
  setAddOpen,
  installedQuery,
}: PluginPageActionsOptions) {
  const { busy, cancelling, run: runWrite } = usePluginWrites(app);

  const cancel = async (entry: PluginEntry) => {
    const action = busy[entry.id];
    if (action !== "install" && action !== "update") return;
    if (isPluginCancelling(app, entry.id)) return;
    markPluginCancelling(app, entry.id);
    try {
      await pluginsApi.cancelAction(app, entry.id);
    } catch (error) {
      console.error(
        `[usePluginPageActions] Failed to cancel ${action} for ${entry.id}`,
        error,
      );
    }
  };

  /** 跑一次写操作，成功失败各弹一条。乐观更新和后台对账在 usePluginWrites 里。 */
  const run = async (
    write: Parameters<typeof runWrite>[0],
    messages: WriteMessages,
  ) => {
    if (isPluginWriteBusy(app, write.key)) return false;
    const result = await runWrite(write);
    if (result.ok && result.outcome) {
      toast.success(messages.success(result.outcome), {
        description:
          messages.successDescription?.(result.outcome) ?? restartNote,
        closeButton: true,
      });
    } else {
      const error = extractErrorMessage(result.error) || String(result.error);
      if (error === PLUGIN_ACTION_CANCELLED) {
        toast.info(
          messages.cancelled ??
            t("pluginsPage.toast.actionCancelled", {
              defaultValue: "Operation cancelled",
            }),
          { closeButton: true },
        );
        return false;
      }
      toast.error(messages.failure, {
        description:
          messages.describeError?.(error) ??
          (error === PLUGIN_AUTH_REQUIRED
            ? t("pluginsPage.toast.authRequired", {
                app: appName,
                command: PLUGIN_LOGIN_COMMAND[app] ?? `${app} login`,
              })
            : error === PLUGIN_IN_USE
              ? t("pluginsPage.toast.pluginInUse", {
                  app: appName,
                  cli: PLUGIN_CLI_NAME[app],
                })
              : error === PLUGIN_PNPM_MISSING
                ? t("pluginsPage.toast.pnpmMissing", {
                    app: appName,
                  })
                : error),
        closeButton: true,
      });
    }
    return result.ok;
  };

  const install = (entry: PluginEntry) =>
    run(
      {
        key: entry.id,
        action: "install",
        task: () => pluginsApi.install(app, entry.id),
        // 安装要联网、可能失败，不先挪；装好立即放进已安装，版本等对账时补齐
        onSuccess: (outcome) =>
          pluginPatches.add(
            installedFromCatalog(app, entry, !outcome.needsConfiguration),
          ),
        reconcile: ["installed"],
      },
      {
        success: () =>
          t("pluginsPage.toast.installed", { name: pluginLabel(entry) }),
        successDescription: (outcome) =>
          outcome.needsConfiguration
            ? t("pluginsPage.toast.installedNeedsConfig", { app: appName })
            : restartNote,
        failure: t("pluginsPage.toast.installFailed", {
          name: pluginLabel(entry),
        }),
        cancelled: t("pluginsPage.toast.installCancelled", {
          name: pluginLabel(entry),
          defaultValue: `Cancelled installing ${pluginLabel(entry)}`,
        }),
        describeError: (error) =>
          error === PLUGIN_NEEDS_TERMINAL_CONFIRM
            ? t("pluginsPage.toast.installNeedsTerminal", {
                command:
                  app === "dsh"
                    ? `dsh plugin --profile web add ${entry.id}`
                    : `${PLUGIN_CLI_NAME[app]} plugin install ${entry.id}`,
              })
            : undefined,
      },
    );

  const toggle = (entry: PluginEntry, enabled: boolean) =>
    run(
      {
        key: entry.id,
        action: "toggle",
        task: () => pluginsApi.setEnabled(app, entry.id, enabled),
        optimistic: {
          apply: pluginPatches.setEnabled(entry, enabled),
          revert: pluginPatches.setEnabled(entry, entry.enabled),
        },
        reconcile: ["installed"],
      },
      {
        success: () =>
          t(
            enabled
              ? "pluginsPage.toast.enabled"
              : "pluginsPage.toast.disabled",
            { name: pluginLabel(entry) },
          ),
        failure: t("pluginsPage.toast.toggleFailed", {
          name: pluginLabel(entry),
        }),
      },
    );

  const update = (entry: PluginEntry) =>
    run(
      {
        key: entry.id,
        action: "update",
        task: () => pluginsApi.update(app, entry.id),
        reconcile: ["installed"],
      },
      {
        success: (outcome) =>
          t(
            outcome.changed
              ? "pluginsPage.toast.updated"
              : "pluginsPage.toast.upToDate",
            { name: pluginLabel(entry) },
          ),
        failure: t("pluginsPage.toast.updateFailed", {
          name: pluginLabel(entry),
        }),
        cancelled: t("pluginsPage.toast.updateCancelled", {
          name: pluginLabel(entry),
          defaultValue: `Cancelled updating ${pluginLabel(entry)}`,
        }),
        describeError: (error) =>
          error === PLUGIN_UPDATE_NEEDS_REINSTALL
            ? t("pluginsPage.toast.updateNeedsReinstall")
            : error === PLUGIN_NEEDS_TERMINAL_CONFIRM
              ? t("pluginsPage.toast.installNeedsTerminal", {
                  command:
                    app === "gemini"
                      ? `gemini extensions update ${entry.id}`
                      : app === "dsh"
                        ? `dsh plugin --profile web update ${entry.id}`
                        : `${PLUGIN_CLI_NAME[app]} plugin update ${entry.id}`,
                })
              : undefined,
      },
    );

  const uninstall = (entry: PluginEntry) => {
    const index = (installedQuery.data ?? []).findIndex(
      (e) => e.id === entry.id && (e.scope ?? null) === (entry.scope ?? null),
    );
    return run(
      {
        key: entry.id,
        action: "uninstall",
        task: () => pluginsApi.uninstall(app, entry.id),
        optimistic: {
          apply: pluginPatches.remove(entry),
          revert: pluginPatches.add(entry, index < 0 ? undefined : index),
        },
        reconcile: ["installed"],
      },
      {
        success: () =>
          t("pluginsPage.toast.uninstalled", { name: pluginLabel(entry) }),
        failure: t("pluginsPage.toast.uninstallFailed", {
          name: pluginLabel(entry),
        }),
      },
    );
  };

  // 市场变了目录才会变；移除市场时 Claude Code 可能连带卸掉它的插件
  const refreshMarketplaces = () =>
    run(
      {
        key: "market:*",
        action: "refresh",
        task: () => pluginsApi.refreshMarketplaces(app),
        reconcile: ["catalog", "marketplaces", "installed"],
      },
      {
        success: () => t("pluginsPage.toast.refreshed"),
        failure: t("pluginsPage.toast.refreshFailed"),
      },
    );

  const addMarketplace = async () => {
    const trimmed = source.trim();
    if (!trimmed) return;
    const ok = await run(
      {
        key: "market:+",
        action: "add",
        task: () => pluginsApi.addMarketplace(app, trimmed),
        reconcile: ["catalog", "marketplaces"],
      },
      {
        success: () => t("pluginsPage.toast.marketAdded", { source: trimmed }),
        failure: t("pluginsPage.toast.marketAddFailed"),
      },
    );
    // 失败时保留对话框和输入，改了再试
    if (ok) {
      setAddOpen(false);
      setSource("");
    }
  };

  const removeMarketplace = (market: PluginMarketplace) =>
    run(
      {
        key: `market:${market.name}`,
        action: "remove",
        task: () => pluginsApi.removeMarketplace(app, market.name),
        reconcile: ["catalog", "marketplaces", "installed"],
      },
      {
        success: () =>
          t("pluginsPage.toast.marketRemoved", { name: market.name }),
        failure: t("pluginsPage.toast.marketRemoveFailed", {
          name: market.name,
        }),
      },
    );

  return {
    busy,
    cancelling,
    install,
    cancel,
    toggle,
    update,
    uninstall,
    refreshMarketplaces,
    addMarketplace,
    removeMarketplace,
  };
}
