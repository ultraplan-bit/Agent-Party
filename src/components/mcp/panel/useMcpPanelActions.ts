import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { McpApps, McpServer } from "@/types";
import {
  mcpApi,
  type LocalMcpImportItem,
  type McpAppSyncOutcome,
} from "@/lib/api/mcp";
import { mcpPresets } from "@/config/mcpPresets";
import {
  buildCatalogServerSpec,
  type McpCatalogEntry,
} from "@/config/mcpCatalog";
import { connectionOf, validateDraft } from "../mcpDraft";
import { appsOf } from "../editor/mcpEditorTypes";
import { settingsApi } from "@/lib/api";
import { copyText } from "@/lib/clipboard";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";
import { showUndoToast } from "../AppMatrix";
import {
  applyBatchTagOperation,
  type BatchTagMode,
} from "@/components/resources/BatchResourceTagsDialog";
import { type AppIdWith, appHas } from "@/config/appSpecs";
import { WRITE_THEN_SAVE_APPS, failKey } from "./mcpPanelState";
import type { McpPanelState } from "./useMcpPanelState";
export function useMcpPanelActions(
  state: Pick<
    McpPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "setDrawer"
    | "setSmartPaste"
    | "deleteId"
    | "setDeleteId"
    | "setImportReport"
    | "setImportFilesOpen"
    | "setLocalImport"
    | "usageId"
    | "setEditingTagsId"
    | "setBatchTagsOpen"
    | "batchMode"
    | "fails"
    | "setFails"
    | "setAppFails"
    | "writeLockRef"
    | "serversMap"
    | "refetch"
    | "toggleAppMutation"
    | "bulkToggleAppMutation"
    | "deleteServerMutation"
    | "importMutation"
    | "importLocalMutation"
    | "resyncMutation"
    | "updateTagsMutation"
    | "upsertServerMutation"
    | "interactionBlocked"
    | "beginWrite"
    | "endWrite"
    | "activeTags"
    | "filteredServerEntries"
    | "selectedEntries"
    | "noun"
  >,
) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    setDrawer,
    setSmartPaste,
    deleteId,
    setDeleteId,
    setImportReport,
    setImportFilesOpen,
    setLocalImport,
    usageId,
    setEditingTagsId,
    setBatchTagsOpen,
    batchMode,
    fails,
    setFails,
    setAppFails,
    writeLockRef,
    serversMap,
    refetch,
    toggleAppMutation,
    bulkToggleAppMutation,
    deleteServerMutation,
    importMutation,
    importLocalMutation,
    resyncMutation,
    updateTagsMutation,
    upsertServerMutation,
    interactionBlocked,
    beginWrite,
    endWrite,
    activeTags,
    filteredServerEntries,
    selectedEntries,
    noun,
  } = state;
  const recordResult = (
    id: string,
    app: AppIdWith<"mcp">,
    desired: boolean,
    error?: unknown,
  ) => {
    setFails((prev) => {
      const next = { ...prev };
      const key = failKey(id, app);
      if (error === undefined) delete next[key];
      else {
        const detail = extractErrorMessage(error);
        next[key] = {
          desired,
          error: translateMcpBackendError(detail, t) || detail,
        };
      }
      return next;
    });
  };

  const writeOne = async (
    id: string,
    app: AppIdWith<"mcp">,
    enabled: boolean,
  ) => {
    if (!appIds.includes(app) || !beginWrite(usageId === id)) return;
    try {
      await toggleAppMutation.mutateAsync({ serverId: id, app, enabled });
      recordResult(id, app, enabled);
    } catch (error) {
      recordResult(id, app, enabled, error);
    } finally {
      endWrite();
    }
  };

  /** 依次写一组（服务器, 应用）；返回成功写入的那些 */
  const writeMany = async (
    pairs: Array<{ id: string; app: AppIdWith<"mcp"> }>,
    enabled: boolean,
  ) => {
    const byApp = new Map<AppIdWith<"mcp">, string[]>();
    for (const pair of pairs) {
      byApp.set(pair.app, [...(byApp.get(pair.app) ?? []), pair.id]);
    }
    const succeeded: Array<{ id: string; app: AppIdWith<"mcp"> }> = [];
    let failed = 0;
    for (const [app, ids] of byApp) {
      try {
        const result = await bulkToggleAppMutation.mutateAsync({
          serverIds: ids,
          app,
          enabled,
        });
        for (const id of result.succeeded) {
          recordResult(id, app, enabled);
          succeeded.push({ id, app });
        }
        for (const failure of result.failed) {
          failed += 1;
          recordResult(failure.item, app, enabled, failure.error);
        }
      } catch (error) {
        failed += ids.length;
        for (const id of ids) recordResult(id, app, enabled, error);
      }
    }
    return { succeeded, failed };
  };

  /**
   * 记下重新同步的逐应用结果。成功的应用清掉它的失败记录——数据库里的开关已经写进去了；
   * MiniMax Code 例外：它写失败时开关没有入库，重新同步补不上，行上的失败要留着按想要的值重试。
   */
  const applyResyncOutcomes = (outcomes: McpAppSyncOutcome[]) => {
    const okApps = new Set<AppIdWith<"mcp">>();
    const failedApps: Partial<Record<AppIdWith<"mcp">, string>> = {};
    for (const outcome of outcomes) {
      if (!appHas(outcome.app, "mcp")) continue;
      if (outcome.ok) okApps.add(outcome.app);
      else failedApps[outcome.app] = outcome.error || t("common.error");
    }
    setAppFails((prev) => {
      const next = { ...prev, ...failedApps };
      for (const app of okApps) delete next[app];
      return next;
    });
    setFails((prev) => {
      const next = { ...prev };
      for (const key of Object.keys(next)) {
        const app = key.split("\u0000")[1] as AppIdWith<"mcp">;
        if (okApps.has(app) && !WRITE_THEN_SAVE_APPS.has(app)) delete next[key];
      }
      return next;
    });
    return outcomes.filter((outcome) => !outcome.ok);
  };

  const rowFailsFor = (app: AppIdWith<"mcp">) =>
    Object.entries(fails).filter(([key]) => key.endsWith(`\u0000${app}`));

  const retryApp = async (app: AppIdWith<"mcp">) => {
    if (!beginWrite()) return;
    try {
      const entries = rowFailsFor(app);
      let ok = true;
      if (WRITE_THEN_SAVE_APPS.has(app) && entries.length > 0) {
        // MiniMax Code / Pi 写失败时开关没入库：按每行想要的值再写一次
        for (const [key, failure] of entries) {
          const id = key.split("\u0000")[0];
          const { failed } = await writeMany([{ id, app }], failure.desired);
          if (failed) ok = false;
        }
      } else {
        // 其余应用的开关已经入库：按这里的开关把这个应用整个重写一遍
        try {
          const outcomes = await resyncMutation.mutateAsync([app]);
          ok = applyResyncOutcomes(outcomes).length === 0;
        } catch (error) {
          ok = false;
          setAppFails((prev) => ({
            ...prev,
            [app]: extractErrorMessage(error) || String(error),
          }));
        }
      }
      if (ok) {
        toast.success(
          t("mcpPage.toast.written", { app: APP_DISPLAY_NAME[app] }),
          { closeButton: true },
        );
      }
    } finally {
      endWrite();
    }
  };

  const handleResyncAll = async () => {
    if (appIds.length === 0 || !beginWrite()) return;
    try {
      const outcomes = await resyncMutation.mutateAsync(appIds);
      const failed = applyResyncOutcomes(outcomes);
      if (failed.length === 0) {
        toast.success(t("mcpPage.toast.resynced", { count: outcomes.length }), {
          closeButton: true,
        });
      } else {
        toast.warning(
          t("mcpPage.toast.resyncPartial", {
            count: failed.length,
            apps: failed
              .map((outcome) =>
                appHas(outcome.app, "mcp")
                  ? APP_DISPLAY_NAME[outcome.app]
                  : outcome.app,
              )
              .join(t("mcpPage.listSeparator")),
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const bulkToggleEntries = async (
    entries: Array<[string, McpServer]>,
    app: AppIdWith<"mcp">,
    enabled: boolean,
  ) => {
    if (!appIds.includes(app) || !beginWrite()) return;
    try {
      const targets = entries
        .filter(([, server]) => Boolean(server.apps[app]) !== enabled)
        .map(([id]) => ({ id, app }));
      if (targets.length === 0) return;
      const { succeeded, failed } = await writeMany(targets, enabled);
      const appName = APP_DISPLAY_NAME[app];
      let text = enabled
        ? t("appMatrix.toast.enabled", {
            app: appName,
            count: succeeded.length,
            noun,
          })
        : t("appMatrix.toast.disabled", {
            app: appName,
            count: succeeded.length,
            noun,
          });
      if (failed) text += t("appMatrix.toast.partialFail", { count: failed });
      showUndoToast(
        text,
        t("appMatrix.undo"),
        succeeded.length
          ? () => {
              void (async () => {
                if (!beginWrite()) return;
                try {
                  const result = await writeMany(succeeded, !enabled);
                  if (result.failed) {
                    toast[result.succeeded.length ? "warning" : "error"](
                      t("common.bulkToggleFailed", { count: result.failed }),
                      { closeButton: true },
                    );
                  } else {
                    toast.success(t("appMatrix.toast.undone"), {
                      closeButton: true,
                    });
                  }
                } finally {
                  endWrite();
                }
              })();
            }
          : undefined,
        failed ? (succeeded.length ? "warning" : "error") : "success",
      );
    } finally {
      endWrite();
    }
  };

  const handleBulk = async (app: AppIdWith<"mcp">, enabled: boolean) => {
    if (!batchMode) return;
    await bulkToggleEntries(selectedEntries, app, enabled);
  };

  const handleTagBulk = async (app: AppIdWith<"mcp">, enabled: boolean) => {
    if (activeTags.length === 0) return;
    await bulkToggleEntries(filteredServerEntries, app, enabled);
  };

  const handleRowAll = async (id: string, server: McpServer, on: boolean) => {
    if (!beginWrite()) return;
    try {
      const targets = appIds
        .filter((app) => Boolean(server.apps[app]) !== on)
        .map((app) => ({ id, app }));
      if (targets.length === 0) return;
      const { failed } = await writeMany(targets, on);
      if (!failed) {
        toast.success(
          on
            ? t("mcpPage.toast.rowAllOn", { id, count: appIds.length })
            : t("mcpPage.toast.rowAllOff", { id }),
          { closeButton: true },
        );
      }
    } finally {
      endWrite();
    }
  };

  // ─── 其他操作 ───────────────────────────────────────────────────────
  const openAdd = () => {
    if (writeLockRef.current || interactionBlocked) return;
    setDrawer({ mode: "add" });
  };

  const openAddWithPreset = (preset: McpCatalogEntry) => {
    if (writeLockRef.current || interactionBlocked) return;
    setDrawer({ mode: "add", preset });
  };

  /**
   * 市场卡片点击安装：无需填写环境变量/请求头且未重名、配置完整时直接安装，不弹表单；
   * 需要用户填密钥/请求头或再次安装需改名时再打开表单。
   */
  const installFromDiscover = async (preset: McpCatalogEntry) => {
    if (writeLockRef.current || interactionBlocked) return;
    const needsConfig =
      Boolean(preset.requiredEnv?.length) ||
      Boolean(preset.requiredHeaders?.length) ||
      Boolean(serversMap?.[preset.id]);
    if (needsConfig) {
      setDrawer({ mode: "add", preset });
      return;
    }
    const spec = buildCatalogServerSpec(preset);
    const existingIds = Object.keys(serversMap ?? {});
    const draftErrors = validateDraft(preset.id, connectionOf(spec), {
      checkName: true,
      existingIds,
    });
    if (Object.keys(draftErrors).length > 0) {
      setDrawer({ mode: "add", preset });
      return;
    }
    if (!beginWrite()) return;
    try {
      const resolvedDesc = preset.descriptionKey
        ? t(preset.descriptionKey, {
            defaultValue: preset.description ?? "",
          })
        : (preset.description ?? "");
      const enabledApps = agentApp ? [agentApp] : libraryOnly ? [] : appIds;
      const server: McpServer = {
        id: preset.id,
        name: preset.name || preset.id,
        server: spec,
        apps: { ...appsOf(undefined, enabledApps), openclaw: false },
        ...(resolvedDesc ? { description: resolvedDesc } : {}),
        ...(preset.tags.length > 0 ? { tags: preset.tags } : {}),
        ...(preset.homepage ? { homepage: preset.homepage } : {}),
        ...(preset.docs || preset.repoUrl
          ? { docs: preset.docs ?? preset.repoUrl }
          : {}),
      };
      await upsertServerMutation.mutateAsync(server);
      toast.success(
        t("mcpPage.discover.installedToast", {
          name: preset.name || preset.id,
          defaultValue: "Installed {{name}}",
        }),
        { closeButton: true },
      );
    } catch (error) {
      const detail = extractErrorMessage(error) || String(error);
      toast.error(t("common.error"), {
        description: translateMcpBackendError(detail, t) || detail,
        closeButton: true,
      });
    } finally {
      endWrite();
    }
  };

  const openSmartPaste = (initialText = "") => {
    if (writeLockRef.current || interactionBlocked) return;
    setSmartPaste({ open: true, initialText });
  };

  const handleApplySmartPaste = (rawText: string) => {
    setSmartPaste({ open: false, initialText: "" });
    setDrawer({ mode: "add", initialPasteText: rawText });
  };

  const openEdit = (id: string) => {
    if (writeLockRef.current || interactionBlocked) return;
    setDrawer({ mode: "edit", id });
  };

  const openEditTags = (id: string) => {
    if (writeLockRef.current || interactionBlocked) return;
    setEditingTagsId(id);
  };

  const handleSaveMcpTags = async (id: string, tags: string[]) => {
    if (!beginWrite(true)) return;
    try {
      await updateTagsMutation.mutateAsync({ id, tags });
      setEditingTagsId(null);
      toast.success(t("resourceTags.saved"), { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleBatchUpdateMcpTags = async (
    mode: BatchTagMode,
    tags: string[],
  ) => {
    if (selectedEntries.length === 0 || !beginWrite(true)) return;
    let updated = 0;
    let failed = 0;
    try {
      for (const [id, server] of selectedEntries) {
        const { nextTags, changed } = applyBatchTagOperation(
          server.tags,
          mode,
          tags,
        );
        if (!changed) continue;
        try {
          await updateTagsMutation.mutateAsync({ id, tags: nextTags });
          updated += 1;
        } catch {
          failed += 1;
        }
      }
      setBatchTagsOpen(false);
      if (failed > 0) {
        toast.warning(
          t("resourceTags.batchPartialFailed", {
            updated,
            failed,
          }),
          { closeButton: true },
        );
      } else if (updated === 0) {
        toast.info(t("resourceTags.batchNoChange"), { closeButton: true });
      } else {
        toast.success(t("resourceTags.batchSaved", { count: updated }), {
          closeButton: true,
        });
      }
    } finally {
      endWrite();
    }
  };

  const handleImport = async () => {
    if (appIds.length === 0 || !beginWrite()) return;
    const before = new Set(Object.keys(serversMap ?? {}));
    let error: string | undefined;
    try {
      await importMutation.mutateAsync(appIds);
    } catch (err) {
      // 后端是 best-effort：部分应用读失败时其余的已经入库
      error = extractErrorMessage(err) || String(err);
    }
    try {
      const { data } = await refetch();
      const added = Object.keys(data ?? {})
        .filter((id) => !before.has(id))
        .sort();
      setImportFilesOpen(false);
      setImportReport({ added, hadExisting: before.size > 0, error });
    } finally {
      endWrite();
    }
  };

  const handleImportFromPath = async (
    targetPath: string,
    originHint?: "file" | "folder",
  ) => {
    if (!beginWrite()) return;
    try {
      const scan = await mcpApi.scanFromPath(targetPath);
      const inferredOrigin =
        originHint ??
        (/\.(?:json|jsonc|toml|ya?ml)$/i.test(targetPath) ? "file" : "folder");
      if (scan.servers.length === 0) {
        toast.info(
          t(
            inferredOrigin === "folder"
              ? "mcpPage.localImport.noServersInFolder"
              : "mcpPage.localImport.noServersFound",
          ),
          {
            description: scan.warnings[0],
            closeButton: true,
          },
        );
        return;
      }
      setLocalImport({ origin: inferredOrigin, scan, sourcePath: targetPath });
    } catch (err) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(err) || String(err),
      });
    } finally {
      endWrite();
    }
  };

  const handleImportFromFile = async () => {
    if (!beginWrite()) return;
    try {
      const filePath = await mcpApi.openConfigFileDialog();
      if (!filePath) return;
      const scan = await mcpApi.scanFromPath(filePath);
      if (scan.servers.length === 0) {
        toast.info(t("mcpPage.localImport.noServersFound"), {
          description: scan.warnings[0],
          closeButton: true,
        });
        return;
      }
      setLocalImport({ origin: "file", scan, sourcePath: filePath });
    } catch (err) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(err) || String(err),
      });
    } finally {
      endWrite();
    }
  };

  const handleImportFromFolder = async () => {
    if (!beginWrite()) return;
    try {
      const folderPath = await settingsApi.selectConfigDirectory();
      if (!folderPath) return;
      const scan = await mcpApi.scanFromPath(folderPath);
      if (scan.servers.length === 0) {
        toast.info(t("mcpPage.localImport.noServersInFolder"), {
          description: scan.warnings[0],
          closeButton: true,
        });
        return;
      }
      setLocalImport({ origin: "folder", scan, sourcePath: folderPath });
    } catch (err) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(err) || String(err),
      });
    } finally {
      endWrite();
    }
  };

  const handleScanExternalClients = async () => {
    if (!beginWrite()) return;
    try {
      const scan = await mcpApi.scanExternalConfigs();
      if (scan.servers.length === 0) {
        toast.info(t("mcpPage.localImport.noExternalClientsFound"), {
          description: scan.warnings[0],
          closeButton: true,
        });
        return;
      }
      setLocalImport({ origin: "clients", scan });
    } catch (err) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(err) || String(err),
      });
    } finally {
      endWrite();
    }
  };

  const handleConfirmLocalImport = async (
    items: LocalMcpImportItem[],
    apps: McpApps,
  ) => {
    if (!beginWrite(true)) return;
    try {
      const result = await importLocalMutation.mutateAsync({ items, apps });
      setLocalImport(null);
      if (result.errors.length > 0) {
        toast.warning(
          t("mcpPage.localImport.partialFailed", {
            added: result.added.length,
            updated: result.updated.length,
            failed: result.errors.length,
          }),
          {
            description: result.errors.join("; "),
            closeButton: true,
          },
        );
      } else if (result.updated.length > 0) {
        toast.success(
          t("mcpPage.toast.batchAddedReplaced", {
            count: result.added.length,
            replaced: result.updated.length,
          }),
          { closeButton: true },
        );
      } else if (result.added.length > 0) {
        toast.success(
          t("mcpPage.toast.batchAdded", { count: result.added.length }),
          { closeButton: true },
        );
      } else {
        toast.info(t("mcpPage.import.none"), { closeButton: true });
      }
    } catch (err) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(err) || String(err),
      });
    } finally {
      endWrite();
    }
  };

  const copyJson = async (servers: Record<string, McpServer>, text: string) => {
    const mcpServers = Object.fromEntries(
      Object.entries(servers).map(([id, server]) => [id, server.server]),
    );
    try {
      await copyText(JSON.stringify({ mcpServers }, null, 2));
      toast.success(text, { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const openDocs = async (server: McpServer, id: string) => {
    const preset = mcpPresets.find((item) => item.id === id);
    const url =
      server.docs || preset?.docs || server.homepage || preset?.homepage;
    if (!url) return;
    try {
      await settingsApi.openExternal(url);
    } catch {
      // ignore
    }
  };

  const confirmDelete = async () => {
    if (!deleteId || !beginWrite(true)) return;
    const id = deleteId;
    try {
      await deleteServerMutation.mutateAsync(id);
      setDeleteId(null);
      setDrawer(null);
      setFails((prev) =>
        Object.fromEntries(
          Object.entries(prev).filter(
            ([key]) => !key.startsWith(`${id}\u0000`),
          ),
        ),
      );
      toast.success(t("mcpPage.toast.deleted", { id }), { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      endWrite();
    }
  };
  return {
    writeOne,
    retryApp,
    handleResyncAll,
    handleBulk,
    handleTagBulk,
    handleRowAll,
    openAdd,
    openAddWithPreset,
    installFromDiscover,
    openSmartPaste,
    handleApplySmartPaste,
    openEdit,
    openEditTags,
    handleSaveMcpTags,
    handleBatchUpdateMcpTags,
    handleImport,
    handleImportFromPath,
    handleImportFromFile,
    handleImportFromFolder,
    handleScanExternalClients,
    handleConfirmLocalImport,
    copyJson,
    openDocs,
    confirmDelete,
  };
}
export type McpPanelActions = ReturnType<typeof useMcpPanelActions>;
