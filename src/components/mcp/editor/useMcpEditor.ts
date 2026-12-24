import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { McpServer, McpServerSpec } from "@/types";
import { mcpPresets, getMcpPresetWithDescription } from "@/config/mcpPresets";
import { buildCatalogServerSpec } from "@/config/mcpCatalog";
import {
  profilesApi,
  SCOPE_RESPONSE_KEY,
  type Profile,
  type ProfileConfig,
  type ProfileScope,
} from "@/lib/api/profiles";
import {
  APP_PROFILE_SCOPE,
  hasScopeSnapshot,
} from "@/components/profiles/scope";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";
import { useUpsertMcpServer } from "@/hooks/useMcp";
import { mcpApi } from "@/lib/api/mcp";
import {
  connectionOf,
  jsonTextOf,
  parseJsonText,
  recognizePaste,
  secretCountOf,
  specOf,
  transportOf,
  uniqueId,
  validateDraft,
  type JsonParseError,
  type KeyValueRow,
  type McpDraftConnection,
  type McpDraftErrors,
  type PasteFormat,
} from "../mcpDraft";
import { APP_IDS_WITH, type AppIdWith } from "@/config/appSpecs";
import {
  AppsState,
  SSE_AS_HTTP_APPS,
  SSE_REJECTED_APPS,
  MetaDraft,
  BatchItem,
  McpFormModalProps,
  emptyMeta,
  metaOf,
  appsOf,
} from "./mcpEditorTypes";
export function useMcpEditor({
  editingId,
  initialData,
  initialPreset,
  initialPasteText,
  existingServers = {},
  agentApp,
  visibleAppIds = APP_IDS_WITH.mcp,
  defaultEnabledApps,
  hideDeployment = false,
  libraryOnly = false,
  onSavedIds,
  onSave,
}: Omit<McpFormModalProps, "onClose">) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const upsertMutation = useUpsertMcpServer();
  const isEdit = Boolean(editingId);
  const existingIds = useMemo(
    () => Object.keys(existingServers),
    [existingServers],
  );
  const profileScope: ProfileScope | undefined =
    !hideDeployment && !libraryOnly && agentApp ? APP_PROFILE_SCOPE[agentApp] : undefined;
  const { data: profilesData } = useQuery({
    queryKey: ["profiles"],
    queryFn: () => profilesApi.list(),
    enabled: Boolean(profileScope),
    staleTime: 30_000,
    retry: false,
  });
  const managedProfiles = useMemo<Profile[]>(() => {
    if (!profileScope || !profilesData) return [];
    return profilesData.profiles.filter(
      (profile) =>
        profileScope !== "claude-desktop" &&
        hasScopeSnapshot(profile, profileScope),
    );
  }, [profileScope, profilesData]);
  const activeGlobalProfileId = profileScope
    ? (profilesData?.current[SCOPE_RESPONSE_KEY[profileScope]]?.id ?? null)
    : null;
  const [selectedProfileIds, setSelectedProfileIds] = useState<string[]>([]);
  const profilesInitializedRef = useRef(false);

  useEffect(() => {
    if (!profileScope || !profilesData || profilesInitializedRef.current) {
      return;
    }
    profilesInitializedRef.current = true;
    if (isEdit && editingId) {
      setSelectedProfileIds(
        managedProfiles
          .filter((profile) =>
            (profile.payload.mcp[profileScope] ?? []).includes(editingId),
          )
          .map((profile) => profile.id),
      );
    } else if (
      activeGlobalProfileId &&
      managedProfiles.some((profile) => profile.id === activeGlobalProfileId)
    ) {
      setSelectedProfileIds([activeGlobalProfileId]);
    }
  }, [
    activeGlobalProfileId,
    editingId,
    isEdit,
    managedProfiles,
    profileScope,
    profilesData,
  ]);

  const toggleProfileSelection = (profileId: string, checked: boolean) => {
    profilesInitializedRef.current = true;
    setSelectedProfileIds((prev) =>
      checked
        ? prev.includes(profileId)
          ? prev
          : [...prev, profileId]
        : prev.filter((id) => id !== profileId),
    );
  };

  const syncProfilesForSavedIds = async (savedIds: string[]) => {
    if (
      !profileScope ||
      managedProfiles.length === 0 ||
      savedIds.length === 0
    ) {
      return;
    }
    const selectedSet = new Set(selectedProfileIds);
    let updatedAny = false;
    const failedProfiles: string[] = [];

    for (const profile of managedProfiles) {
      const before = profile.payload.mcp[profileScope] ?? [];
      const shouldInclude = selectedSet.has(profile.id);
      const after = isEdit
        ? shouldInclude
          ? [...new Set([...before, ...savedIds])]
          : before.filter((id) => !savedIds.includes(id))
        : shouldInclude
          ? [...new Set([...before, ...savedIds])]
          : before;
      const unchanged =
        before.length === after.length &&
        before.every((id, idx) => id === after[idx]);
      if (unchanged) continue;

      const config: ProfileConfig = {
        providerId: profile.payload.providers[profileScope] ?? null,
        ...(profile.target === "project" && profileScope === "claude"
          ? {
              claudeProjectConnection:
                profile.payload.claudeProjectConnection ?? "inherit",
            }
          : {}),
        model: profile.payload.models?.[profileScope] ?? "",
        modelSettings: profile.payload.modelSettings?.[profileScope] ?? {},
        modelCatalog: profile.payload.modelCatalog?.[profileScope] ?? null,
        nativeConfig: profile.payload.nativeConfig?.[profileScope],
        mcpIds: after,
        skillIds: [...(profile.payload.skills[profileScope] ?? [])],
        promptId: profile.payload.prompts[profileScope] || null,
      };
      try {
        await profilesApi.saveConfig(profile.id, profileScope, config);
        updatedAny = true;
      } catch {
        failedProfiles.push(profile.name);
      }
    }

    if (updatedAny) {
      await queryClient.invalidateQueries({ queryKey: ["profiles"] });
    }
    if (failedProfiles.length > 0) {
      toast.warning(
        t("mcpPage.drawer.profileSyncFailed", {
          profiles: failedProfiles.join(t("mcpPage.listSeparator")),
        }),
        { closeButton: true },
      );
    }
  };

  const [name, setName] = useState(() =>
    editingId
      ? editingId
      : initialPreset
        ? uniqueId(initialPreset.id, Object.keys(existingServers))
        : "",
  );
  const [conn, setConn] = useState<McpDraftConnection>(() =>
    connectionOf(
      initialData?.server ??
        (initialPreset
          ? buildCatalogServerSpec(initialPreset)
          : { type: "stdio" }),
    ),
  );
  const [apps, setApps] = useState<AppsState>(() =>
    appsOf(initialData, defaultEnabledApps ?? visibleAppIds),
  );
  const [meta, setMeta] = useState<MetaDraft>(() => {
    if (initialData) return metaOf(initialData);
    if (!initialPreset) return emptyMeta();
    const resolvedDesc = initialPreset.descriptionKey
      ? t(initialPreset.descriptionKey, {
          defaultValue: initialPreset.description ?? "",
        })
      : (initialPreset.description ?? "");
    return {
      name:
        initialPreset.name && initialPreset.name !== initialPreset.id
          ? initialPreset.name
          : "",
      description: resolvedDesc,
      tags: initialPreset.tags.join(", "),
      homepage: initialPreset.homepage ?? "",
      docs: initialPreset.docs ?? initialPreset.repoUrl ?? "",
    };
  });
  const [metaOpen, setMetaOpen] = useState(false);
  const [tab, setTab] = useState<"form" | "json">("form");
  const [jsonText, setJsonText] = useState("");
  const [jsonError, setJsonError] = useState<JsonParseError | null>(null);
  const [revealJson, setRevealJson] = useState(false);
  const [revealed, setRevealed] = useState<Record<string, boolean>>({});
  const [attempted, setAttempted] = useState(false);
  const [template, setTemplate] = useState<string | null>(() =>
    initialPreset && mcpPresets.some((item) => item.id === initialPreset.id)
      ? initialPreset.id
      : null,
  );
  const [pasteText, setPasteText] = useState("");
  const [paste, setPaste] = useState<
    | { ok: true; format: PasteFormat; name: string; count: number }
    | { ok: false }
    | null
  >(null);
  const [batch, setBatch] = useState<{
    format: PasteFormat;
    items: BatchItem[];
  } | null>(null);
  const [batchError, setBatchError] = useState(false);
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);

  const errors: McpDraftErrors = useMemo(
    () =>
      validateDraft(name, conn, {
        checkName: !isEdit,
        existingIds,
      }),
    [conn, existingIds, isEdit, name],
  );
  // 重名即时提示（R6）；其他错误点了「添加 / 保存」才出现
  const visibleErrors: McpDraftErrors = attempted
    ? errors
    : errors.name === "nameExists"
      ? { name: errors.name }
      : {};

  // JSON 页签里的改动要到切回表单才进草稿，这里按当前文字判断
  const isSse = useMemo(() => {
    if (tab === "json") {
      const parsed = parseJsonText(jsonText, conn);
      return parsed.ok && transportOf(parsed.spec) === "sse";
    }
    return conn.transport === "sse";
  }, [conn, jsonText, tab]);
  // 隐藏的应用编辑时原样保留、照样写入，所以按全部启用状态判断
  const sseAppsIn = (list: readonly AppIdWith<"mcp">[]) =>
    isSse && !batch ? list.filter((app) => apps[app]) : [];
  const sseAsHttpApps = sseAppsIn(SSE_AS_HTTP_APPS);
  const sseRejectedApps = sseAppsIn(SSE_REJECTED_APPS);
  const appNames = (list: AppIdWith<"mcp">[]) =>
    list.map((app) => APP_DISPLAY_NAME[app]).join(t("mcpPage.listSeparator"));

  const fieldErrorText = (code?: string) => {
    if (!code) return "";
    return t(`mcpPage.drawer.errors.${code}`, { name: name.trim() });
  };

  const formatLabel = (format: PasteFormat) =>
    t(`mcpPage.drawer.pasteFormats.${format}`);

  // ─── 模板 / 粘贴 ─────────────────────────────────────────────────────
  const pickTemplate = (id: string) => {
    const preset = mcpPresets.find((item) => item.id === id);
    if (!preset) return;
    const withDesc = getMcpPresetWithDescription(preset, t);
    setTemplate(id);
    setName(uniqueId(preset.id, existingIds));
    setConn(connectionOf(withDesc.server));
    setMeta({
      name: withDesc.name && withDesc.name !== preset.id ? withDesc.name : "",
      description: withDesc.description ?? "",
      tags: (withDesc.tags ?? []).join(", "),
      homepage: withDesc.homepage ?? "",
      docs: withDesc.docs ?? "",
    });
    setBatch(null);
    setPaste(null);
    setTab("form");
    setJsonError(null);
    setAttempted(false);
  };

  const handlePaste = (text: string) => {
    const result = recognizePaste(text);
    if (!result) {
      setPasteText(text);
      setPaste(null);
      return;
    }
    if (!result.ok) {
      setPasteText(text);
      setPaste({ ok: false });
      return;
    }
    // 识别成功就清空输入框：凭据不留在明文框里，内容进表单或批量列表
    setPasteText("");
    setTemplate(null);
    if (isEdit) {
      // 编辑态智能粘贴：保持已锁定的服务器键名和元信息不变，直接覆盖连接配置
      const [item] = result.items;
      setConn(connectionOf(item.spec));
      setBatch(null);
      setTab("form");
      setJsonError(null);
      setAttempted(false);
      setRevealed({});
      setPaste({
        ok: true,
        format: result.format,
        name: editingId ?? item.name,
        count: 1,
      });
      return;
    }
    if (result.items.length === 1) {
      const [item] = result.items;
      setName(item.name);
      setConn(connectionOf(item.spec));
      setMeta(emptyMeta());
      setBatch(null);
      setTab("form");
      setJsonError(null);
      setAttempted(false);
      setRevealed({});
      setPaste({
        ok: true,
        format: result.format,
        name: item.name,
        count: 1,
      });
      return;
    }
    setBatch({
      format: result.format,
      items: result.items.map((item) => {
        const exists = existingIds.includes(item.name);
        return { ...item, exists, include: !exists };
      }),
    });
    setBatchError(false);
    setPaste({
      ok: true,
      format: result.format,
      name: "",
      count: result.items.length,
    });
  };

  const appliedInitialPasteRef = useRef<string | null>(null);
  useEffect(() => {
    if (!initialPasteText || appliedInitialPasteRef.current === initialPasteText) {
      return;
    }
    appliedInitialPasteRef.current = initialPasteText;
    handlePaste(initialPasteText);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialPasteText]);

  const handleLoadFromFile = async () => {
    try {
      const filePath = await mcpApi.openConfigFileDialog();
      if (!filePath) return;
      const scan = await mcpApi.scanFromPath(filePath);
      if (scan.servers.length === 0) {
        toast.info(t("mcpPage.localImport.noServersFound"), {
          closeButton: true,
        });
        return;
      }
      const detectedFormat = (
        [
          "mcpServers",
          "vscode",
          "opencode",
          "zed",
          "codex",
          "codexToml",
          "yaml",
          "single",
          "named",
        ].includes(scan.servers[0].format)
          ? scan.servers[0].format
          : "mcpServers"
      ) as PasteFormat;
      setPasteText("");
      setTemplate(null);
      if (isEdit || scan.servers.length === 1) {
        const [item] = scan.servers;
        if (!isEdit) {
          setName(item.id);
          setMeta(emptyMeta());
        }
        setConn(connectionOf(item.spec));
        setBatch(null);
        setTab("form");
        setJsonError(null);
        setAttempted(false);
        setRevealed({});
        setPaste({
          ok: true,
          format: detectedFormat,
          name: isEdit ? (editingId ?? item.id) : item.id,
          count: 1,
        });
        return;
      }
      setBatch({
        format: detectedFormat,
        items: scan.servers.map((item) => {
          const exists = existingIds.includes(item.id);
          return {
            name: item.id,
            spec: item.spec,
            exists,
            include: !exists,
          };
        }),
      });
      setBatchError(false);
      setPaste({
        ok: true,
        format: detectedFormat,
        name: "",
        count: scan.servers.length,
      });
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    }
  };

  // ─── 表单 ⇄ JSON ─────────────────────────────────────────────────────
  const switchTab = (next: "form" | "json") => {
    if (next === tab) return;
    if (next === "json") {
      setJsonText(jsonTextOf(conn, revealJson));
      setJsonError(null);
      setTab("json");
      return;
    }
    const parsed = parseJsonText(jsonText, conn);
    if (!parsed.ok) {
      setJsonError(parsed.error);
      return;
    }
    setConn(connectionOf(parsed.spec));
    setJsonError(null);
    setTab("form");
  };

  const handleJsonChange = (text: string) => {
    setJsonText(text);
    const parsed = parseJsonText(text, conn);
    setJsonError(parsed.ok ? null : parsed.error);
  };

  const toggleRevealJson = () => {
    // 先把当前文字里的改动收进草稿，再换显示方式
    const parsed = parseJsonText(jsonText, conn);
    const base = parsed.ok ? connectionOf(parsed.spec) : conn;
    if (parsed.ok) setConn(base);
    const next = !revealJson;
    setRevealJson(next);
    setJsonText(jsonTextOf(base, next));
  };

  const jsonErrorText = (error: JsonParseError) =>
    error.kind === "notObject"
      ? t("mcpPage.drawer.jsonNotObject")
      : error.kind === "maskedUnknown"
        ? t("mcpPage.drawer.jsonMaskedUnknown", { key: error.key })
        : error.line
          ? t("mcpPage.drawer.jsonSyntaxLine", { line: error.line })
          : t("mcpPage.drawer.jsonSyntax");

  // ─── 连接字段编辑 ───────────────────────────────────────────────────
  const patchConn = (patch: Partial<McpDraftConnection>) =>
    setConn((prev) => ({ ...prev, ...patch }));

  const updateRows = (
    field: "env" | "headers",
    updater: (rows: KeyValueRow[]) => KeyValueRow[],
  ) => setConn((prev) => ({ ...prev, [field]: updater(prev[field]) }));

  // ─── 提交 ───────────────────────────────────────────────────────────
  const focusSoon = (id: string) =>
    window.setTimeout(() => document.getElementById(id)?.focus(), 0);

  const buildEntry = (
    id: string,
    spec: McpServerSpec,
    base?: McpServer,
    metaDraft?: MetaDraft,
  ): McpServer => {
    // 只用「写入到」里能看到的勾选覆盖原值：隐藏只影响界面，覆盖已有服务器时隐藏
    // 应用的开关原样带回，否则会被当成关掉、从那些应用的配置里删掉；不支持 MCP 的
    // 应用（OpenClaw 等）沿用原值，新建时为 false
    const visibleApps = hideDeployment || libraryOnly
      ? {}
      : Object.fromEntries(visibleAppIds.map((app) => [app, apps[app]]));
    const entry: McpServer = {
      ...(base ? { ...base } : {}),
      id,
      name: id,
      server: spec,
      apps: {
        openclaw: false,
        ...(base?.apps ?? appsOf(undefined, [])),
        ...visibleApps,
      } as McpServer["apps"],
    };
    if (!metaDraft) {
      entry.name = base?.name || id;
      return entry;
    }
    entry.name = metaDraft.name.trim() || id;
    const assign = (key: "description" | "homepage" | "docs") => {
      const value = metaDraft[key].trim();
      if (value) entry[key] = value;
      else delete entry[key];
    };
    assign("description");
    assign("homepage");
    assign("docs");
    const tags = metaDraft.tags
      .split(/[,，]/)
      .map((tag) => tag.trim())
      .filter(Boolean);
    if (tags.length) entry.tags = tags;
    else delete entry.tags;
    return entry;
  };

  const reportSaveError = (error: unknown) => {
    const detail = extractErrorMessage(error);
    const mapped = translateMcpBackendError(detail, t);
    toast.error(mapped || detail || t("mcp.error.saveFailed"), {
      duration: 6000,
    });
  };

  const submitBatch = async () => {
    if (!batch) return;
    const chosen = batch.items.filter((item) => item.include);
    if (libraryOnly && chosen.some((item) => existingServers[item.name])) {
      toast.error(t("profiles.resources.existingMcp", {
        defaultValue: "An MCP ID already exists. Select it from the profile resource list or use a new ID; importing here never overwrites shared resources.",
      }));
      return;
    }
    if (chosen.length === 0) {
      setBatchError(true);
      return;
    }
    savingRef.current = true;
    setSaving(true);
    let added = 0;
    let replaced = 0;
    const savedIds: string[] = [];
    const failed: string[] = [];
    try {
      for (const item of chosen) {
        const base = item.exists ? existingServers[item.name] : undefined;
        try {
          await upsertMutation.mutateAsync(
            buildEntry(item.name, item.spec, base),
          );
          savedIds.push(item.name);
          if (item.exists) replaced += 1;
          else added += 1;
        } catch (error) {
          failed.push(item.name);
          reportSaveError(error);
        }
      }
      if (savedIds.length > 0) {
        await syncProfilesForSavedIds(savedIds);
        await onSavedIds?.(savedIds);
        if (failed.length) {
          setBatch((current) => current ? {
            ...current,
            items: current.items.map((item) => savedIds.includes(item.name) ? { ...item, include: false } : item),
          } : current);
        }
      }
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
    if (added + replaced > 0) {
      toast.success(
        replaced
          ? t("mcpPage.toast.batchAddedReplaced", {
              count: added,
              replaced,
            })
          : t("mcpPage.toast.batchAdded", { count: added }),
        { closeButton: true },
      );
    }
    if (failed.length === 0) await onSave();
  };

  const submitSingle = async () => {
    let current = conn;
    if (tab === "json") {
      const parsed = parseJsonText(jsonText, conn);
      if (!parsed.ok) {
        setJsonError(parsed.error);
        focusSoon("mcp-json");
        return;
      }
      current = connectionOf(parsed.spec);
      setConn(current);
    }
    const errs = validateDraft(name, current, {
      checkName: !isEdit,
      existingIds,
    });
    setAttempted(true);
    if (errs.name || errs.command || errs.url) {
      if (tab === "json" && !errs.name) {
        setJsonError(null);
        setTab("form");
      }
      focusSoon(errs.name ? "mcp-name" : errs.command ? "mcp-cmd" : "mcp-url");
      return;
    }
    const id = isEdit ? (editingId as string) : name.trim();
    savingRef.current = true;
    setSaving(true);
    try {
      await upsertMutation.mutateAsync(
        buildEntry(id, specOf(current), initialData, meta),
      );
      await syncProfilesForSavedIds([id]);
      await onSavedIds?.([id]);
      toast.success(
        isEdit
          ? t("mcpPage.toast.saved", { id })
          : t("mcpPage.toast.added", { id }),
        { closeButton: true },
      );
      await onSave();
    } catch (error) {
      reportSaveError(error);
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  };

  const handleSubmit = () => {
    if (savingRef.current) return;
    void (batch ? submitBatch() : submitSingle());
  };

  // ─── 渲染 ───────────────────────────────────────────────────────────
  const title = isEdit
    ? t("mcpPage.drawer.editTitle")
    : t("mcpPage.drawer.addTitle");

  const batchChosen = batch?.items.filter((item) => item.include) ?? [];
  const batchNew = batchChosen.filter((item) => !item.exists).length;
  const batchOver = batchChosen.length - batchNew;
  const submitLabel = batch
    ? batchChosen.length === 0
      ? t("common.add")
      : batchOver
        ? t("mcpPage.drawer.addManyReplace", {
            count: batchNew,
            replaced: batchOver,
          })
        : t("mcpPage.drawer.addMany", { count: batchNew })
    : isEdit
      ? t("common.save")
      : t("common.add");
  const extraKeys = Object.keys(conn.extra);
  const hasSecrets = secretCountOf(conn) > 0;
  return {
    upsertMutation,
    isEdit,
    existingIds,
    name,
    setName,
    conn,
    setConn,
    apps,
    setApps,
    meta,
    setMeta,
    metaOpen,
    setMetaOpen,
    tab,
    setTab,
    jsonText,
    setJsonText,
    jsonError,
    setJsonError,
    revealJson,
    setRevealJson,
    revealed,
    setRevealed,
    attempted,
    setAttempted,
    template,
    setTemplate,
    pasteText,
    setPasteText,
    paste,
    setPaste,
    batch,
    setBatch,
    batchError,
    setBatchError,
    saving,
    setSaving,
    savingRef,
    errors,
    visibleErrors,
    isSse,
    sseAppsIn,
    sseAsHttpApps,
    sseRejectedApps,
    appNames,
    fieldErrorText,
    formatLabel,
    pickTemplate,
    handlePaste,
    handleLoadFromFile,
    switchTab,
    handleJsonChange,
    toggleRevealJson,
    jsonErrorText,
    patchConn,
    updateRows,
    focusSoon,
    buildEntry,
    reportSaveError,
    submitBatch,
    submitSingle,
    handleSubmit,
    title,
    batchChosen,
    batchNew,
    batchOver,
    submitLabel,
    extraKeys,
    hasSecrets,
    managedProfiles,
    activeGlobalProfileId,
    selectedProfileIds,
    toggleProfileSelection,
  };
}
export type McpEditor = ReturnType<typeof useMcpEditor>;
