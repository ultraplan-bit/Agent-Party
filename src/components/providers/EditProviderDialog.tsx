import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Loader2, Maximize2, Minimize2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Notice } from "@/components/ui/notice";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { useUnsavedChangesTracker } from "@/lib/unsavedChanges";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import {
  openclawApi,
  providersApi,
  vscodeApi,
  type AppId,
} from "@/lib/api";
import type {
  EditorConflictPolicy,
  EndpointChanges,
  ProviderEditorSave,
  ProviderEditorView,
} from "@/lib/api/providers";
import { useLiveEditConflict } from "@/components/providers/LiveEditConflictDialog";
import { toastEditorViewFailed } from "@/components/providers/forms/hooks/useDraftEditorProjection";
import { appHas } from "@/config/appSpecs";
import { extractErrorMessage } from "@/utils/errorUtils";
import { useProviderConnectionMode } from "./useProviderConnectionMode";

interface EditProviderDialogProps {
  open: boolean;
  inline?: boolean;
  provider: Provider | null;
  onOpenChange: (open: boolean) => void;
  onSubmit: (payload: {
    provider: Provider;
    originalId?: string;
    editorSave?: ProviderEditorSave;
    endpointChanges?: EndpointChanges;
  }) => Promise<void> | void;
  appId: AppId;
  isProxyTakeover?: boolean; // 代理接管模式下不读取 live（避免显示被接管后的代理配置）
  /** 正在编辑的是当前生效的那家（切换式应用）：页头下提示保存后立即生效 */
  isCurrent?: boolean;
  /** 从供应商页哪一格打开的，见 ProviderForm 的同名参数 */
  modeView?: AppMode;
}

/** 直连时保存当前供应商会写进的配置文件 */
const LIVE_FILE: Partial<Record<AppId, string>> = {
  claude: "~/.claude/settings.json",
  codex: "~/.codex/config.toml",
  gemini: "~/.gemini/.env",
};
const SWITCH_APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "claude-desktop",
];

const asRecord = (value: unknown): Record<string, unknown> | null =>
  typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;

export function EditProviderDialog({
  open,
  inline = false,
  provider,
  onOpenChange,
  onSubmit,
  appId,
  isProxyTakeover = false,
  isCurrent = false,
  modeView,
}: EditProviderDialogProps) {
  const { t, i18n } = useTranslation();
  const { connectionsOnly, pending: resolvingConnectionMode } =
    useProviderConnectionMode(appId, open, modeView, provider?.id);
  // 表单用了聚合的简化布局：页头应用名后标「聚合模式」
  const [detailsOpen, setDetailsOpen] = useState(
    () =>
      inline &&
      (provider?.category === "official" ||
        provider?.category === "cloud_provider"),
  );
  const [inlineError, setInlineError] = useState<string | null>(null);
  const [stackLayout, setStackLayout] = useState(false);
  const [expandedFullScreen, setExpandedFullScreen] = useState(false);
  const inspectorUnsavedHandlers = useUnsavedChangesTracker(
    open && !inline && !expandedFullScreen,
  );

  useEffect(() => {
    if (!open) setExpandedFullScreen(false);
  }, [open, provider?.id]);

  const formSessionSequence = useRef(0);
  const formSessionToken = useMemo(
    () => ++formSessionSequence.current,
    [appId, open, provider?.id],
  );
  const currentFormSessionToken = useRef(formSessionToken);
  currentFormSessionToken.current = formSessionToken;
  // The host stays mounted between edits. A pending save from a closed form
  // must neither disable the next editor nor clear its own pending submission.
  const [formSubmittingState, setFormSubmittingState] = useState({
    token: formSessionToken,
    submitting: false,
  });
  const isFormSubmitting =
    formSubmittingState.token === formSessionToken &&
    formSubmittingState.submitting;
  const handleSubmittingChange = useCallback(
    (submitting: boolean) => {
      if (currentFormSessionToken.current === formSessionToken) {
        setFormSubmittingState({ token: formSessionToken, submitting });
      }
    },
    [formSessionToken],
  );
  const [formReadyState, setFormReadyState] = useState({
    token: formSessionToken,
    ready: !appHas(appId, "piFamily"),
  });
  const isFormReady =
    formReadyState.token === formSessionToken
      ? formReadyState.ready
      : !appHas(appId, "piFamily");
  const handleSubmitReadyChange = useCallback(
    (ready: boolean) => {
      if (currentFormSessionToken.current === formSessionToken) {
        setFormReadyState({ token: formSessionToken, ready });
      }
    },
    [formSessionToken],
  );

  // 默认使用传入的 provider.settingsConfig，若当前编辑对象是"当前生效供应商"，则尝试读取实时配置替换初始值
  const [liveSettings, setLiveSettings] = useState<Record<
    string,
    unknown
  > | null>(null);

  // A provider/app change starts a fresh load even while the dialog remains open.
  const [loadedLiveSession, setLoadedLiveSession] = useState<number | null>(
    null,
  );
  const hasLoadedLive = loadedLiveSession === formSessionToken;
  const setHasLoadedLive = useCallback(
    (loaded: boolean) => {
      setLoadedLiveSession(loaded ? formSessionToken : null);
    },
    [formSessionToken],
  );

  // Claude：底部 JSON 显示「切到这个供应商之后 settings.json 的样子」，保存时拿它做三方比较。
  const [editorView, setEditorView] = useState<ProviderEditorView | null>(null);
  const { submitWithConflictRetry, conflictDialog } =
    useLiveEditConflict(formSessionToken);

  const closeDialog = useCallback(() => {
    onOpenChange(false);
  }, [onOpenChange]);

  const handlePanelClose = useCallback(() => {
    closeDialog();
  }, [closeDialog]);

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      if (!open || !provider) {
        setLiveSettings(null);
        setEditorView(null);
        setHasLoadedLive(false);
        return;
      }

      // 关键修复：只在首次打开时加载一次
      if (hasLoadedLive) {
        return;
      }
      if (resolvingConnectionMode) return;

      // 切换式应用：编辑任何供应商都显示切换投影（关键字段、独有字段来自这一行，其余
      // 来自 live），代理模式下也一样，关键字段显示的是这个供应商自己的值。
      if (connectionsOnly) {
        setLiveSettings(null);
        setEditorView(null);
        setHasLoadedLive(true);
        return;
      }

      if (appHas(appId, "editorView")) {
        try {
          const view = await providersApi.getEditorView(
            appId,
            asRecord(provider.settingsConfig) ?? {},
            provider.category,
            provider.id,
            appId === "codex" ? provider.meta : undefined,
          );
          if (!cancelled) {
            setEditorView(view);
            setLiveSettings(view.settings);
          }
        } catch (error) {
          // 读不了配置文件（比如手改坏了）：退回显示保存的供应商配置。
          if (!cancelled) {
            setEditorView(null);
            setLiveSettings(null);
            toastEditorViewFailed(t, error);
          }
        } finally {
          if (!cancelled) {
            setHasLoadedLive(true);
          }
        }
        return;
      }

      // 代理接管模式：Live 配置已被代理改写，读取 live 会导致编辑界面展示代理地址/占位符等内容
      // 因此直接回退到 SSOT（数据库）配置，避免用户困惑与误保存
      if (isProxyTakeover) {
        if (!cancelled) {
          setLiveSettings(null);
          setHasLoadedLive(true);
        }
        return;
      }

      // OpenCode uses additive mode, while Pi's (and Oh My Pi's) native models
      // file is owned by its provider service. Neither has a per-provider generic
      // live snapshot that may replace the DB aggregate in this form.
      if (
        appId === "opencode" ||
        appId === "pi" ||
        appId === "mcode" ||
        appId === "kimi" ||
        appId === "dsh" ||
        appId === "omp" ||
        appId === "copilot" ||
        appId === "workbuddy"
      ) {
        if (!cancelled) {
          setLiveSettings(null);
          setHasLoadedLive(true);
        }
        return;
      }

      if (appId === "openclaw") {
        try {
          const live = await openclawApi.getLiveProvider(provider.id);
          if (!cancelled && live && typeof live === "object") {
            setLiveSettings(live);
          } else if (!cancelled) {
            setLiveSettings(null);
          }
        } catch {
          if (!cancelled) {
            setLiveSettings(null);
          }
        } finally {
          if (!cancelled) {
            setHasLoadedLive(true);
          }
        }
        return;
      }

      try {
        const currentId = await providersApi.getCurrent(appId);
        if (currentId && provider.id === currentId) {
          try {
            const live = (await vscodeApi.getLiveProviderSettings(
              appId,
            )) as Record<string, unknown>;
            if (!cancelled && live && typeof live === "object") {
              setLiveSettings(live);
              setHasLoadedLive(true);
            }
          } catch {
            // 读取实时配置失败则回退到 SSOT（不打断编辑流程）
            if (!cancelled) {
              setLiveSettings(null);
              setHasLoadedLive(true);
            }
          }
        } else {
          if (!cancelled) {
            setLiveSettings(null);
            setHasLoadedLive(true);
          }
        }
      } finally {
        // no-op
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [
    open,
    provider?.id,
    appId,
    hasLoadedLive,
    isProxyTakeover,
    connectionsOnly,
    resolvingConnectionMode,
    setHasLoadedLive,
  ]); // 只依赖 provider.id，不依赖整个 provider 对象

  const initialSettingsConfig = useMemo(
    () =>
      (connectionsOnly || !hasLoadedLive ? null : liveSettings) ??
      asRecord(provider?.settingsConfig) ??
      {},
    [connectionsOnly, hasLoadedLive, liveSettings, provider?.settingsConfig],
  ); // 只依赖表单初始化所需字段，不依赖整个 provider

  // Freeze the completed initial projection for this edit session. Background
  // provider/endpoint refreshes must not reset the form's unsaved values.
  const initialData = useMemo(() => {
    if (!provider) return null;
    return {
      name: provider.name,
      notes: provider.notes,
      websiteUrl: provider.websiteUrl,
      settingsConfig: initialSettingsConfig,
      category: provider.category,
      meta: provider.meta,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };
  }, [formSessionToken, hasLoadedLive]);

  const handleSubmit = useCallback(
    async (values: ProviderFormValues) => {
      if (!provider) return;

      // 注意：values.settingsConfig 已经是最终的配置字符串
      // ProviderForm 已经为不同的 app 类型（Claude/Codex/Gemini）正确组装了配置
      const parsedConfig = JSON.parse(values.settingsConfig) as Record<
        string,
        unknown
      >;
      const nextProviderId =
        (appId === "opencode" || appId === "openclaw" || appId === "pi") &&
        values.providerKey?.trim()
          ? values.providerKey.trim()
          : provider.id;

      const updatedProvider: Provider = {
        ...provider,
        id: nextProviderId,
        name: values.name.trim(),
        notes: values.notes?.trim() || undefined,
        websiteUrl: values.websiteUrl?.trim() || undefined,
        settingsConfig: parsedConfig,
        icon: values.icon?.trim() || undefined,
        iconColor: values.iconColor?.trim() || undefined,
        ...(values.presetCategory ? { category: values.presetCategory } : {}),
        // 保留或更新 meta 字段
        ...(values.meta ? { meta: values.meta } : {}),
      };

      const submit = async (onConflict: EditorConflictPolicy) => {
        await onSubmit({
          provider: updatedProvider,
          ...(inline && connectionsOnly && values.endpointChanges
            ? { endpointChanges: values.endpointChanges }
            : {}),
          originalId: provider.id,
          ...(connectionsOnly
            ? {
                editorSave: {
                  base: asRecord(provider.settingsConfig) ?? {},
                  connectionOnly: true,
                },
              }
            : editorView
              ? { editorSave: { base: editorView.settings, onConflict } }
              : {}),
        });
        if (currentFormSessionToken.current === formSessionToken) closeDialog();
      };
      if (inline) {
        setInlineError(null);
        try {
          await submit("refuse");
        } catch (error) {
          setInlineError(extractErrorMessage(error) || t("common.unknown"));
        }
        return;
      }
      await submitWithConflictRetry(submit);
    },
    [
      appId,
      onSubmit,
      inline,
      t,
      closeDialog,
      provider,
      editorView,
      submitWithConflictRetry,
      formSessionToken,
      connectionsOnly,
    ],
  );

  if (!provider || !initialData) {
    return null;
  }

  const waitingForEditorView =
    resolvingConnectionMode ||
    (!connectionsOnly && appHas(appId, "editorView") && !hasLoadedLive);

  if (inline && (!hasLoadedLive || waitingForEditorView)) {
    return <p role="status">{t("common.loading")}</p>;
  }

  const buttons = (
    <>
      <Button
        type="button"
        variant="neutral"
        size="regular"
        disabled={inline && isFormSubmitting}
        onClick={closeDialog}
      >
        {t("common.cancel")}
      </Button>
      <Button
        type="submit"
        form="provider-form"
        variant="solid"
        size="regular"
        disabled={isFormSubmitting || !isFormReady}
      >
        {isFormSubmitting && <Loader2 className="h-4 w-4 animate-spin" />}
        {t(inline ? "profiles.editor.saveProvider" : "common.save")}
      </Button>
    </>
  );
  const providerForm = waitingForEditorView ? (
    <div className="py-12 text-center text-body text-fg-2">
      {t("common.loading")}
    </div>
  ) : (
    <ProviderForm
      key={formSessionToken}
      appId={appId}
      providerId={provider.id}
      submitLabel={t("common.save")}
      onSubmit={handleSubmit}
      onCancel={closeDialog}
      onSubmittingChange={handleSubmittingChange}
      onSubmitReadyChange={handleSubmitReadyChange}
      initialData={initialData}
      showButtons={false}
      inlineValidation={inline}
      inlineEdit={
        inline
          ? { detailsOpen, showDetails: () => setDetailsOpen(true) }
          : undefined
      }
      isProxyTakeover={isProxyTakeover}
      connectionsOnly={connectionsOnly}
      inactiveFields={editorView?.inactive}
      modeView={modeView}
      onStackLayoutChange={setStackLayout}
    />
  );

  if (inline) {
    return (
      <section
        data-unsaved-ignore
        aria-label={t("provider.editProviderNamed", { name: provider.name })}
        className="space-y-3 rounded-control border border-border bg-subtle p-4"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="min-w-0 text-sm font-semibold text-fg-1 [overflow-wrap:anywhere]">
            {t("provider.editProviderNamed", { name: provider.name })}
          </h2>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-expanded={detailsOpen}
            onClick={() => setDetailsOpen((expanded) => !expanded)}
          >
            {t("profiles.editor.providerDetails")}
            <ChevronDown
              aria-hidden="true"
              className={detailsOpen ? "h-4 w-4 rotate-180" : "h-4 w-4"}
            />
          </Button>
        </div>
        {providerForm}
        {inlineError && (
          <p role="alert" className="text-sm text-danger-text">
            {t("notifications.updateFailed", { error: inlineError })}
          </p>
        )}
        <div className="flex flex-wrap items-center justify-end gap-2">
          <p className="me-auto min-w-0 flex-1 basis-72 text-xs leading-relaxed text-fg-2">
            {t("profiles.editor.providerLibraryHint")}
          </p>
          {buttons}
        </div>
      </section>
    );
  }

  const liveFile = !isProxyTakeover ? LIVE_FILE[appId] : undefined;
  const currentNotice = connectionsOnly ? (
    <Notice
      tone="neutral"
      title={t("provider.connectionProviderSavedNotice", {
        defaultValue: i18n.language.startsWith("zh")
          ? "已保存 API 与默认模型，常规启用时生效；方案里的模型设置可单独覆盖。"
          : "API and default models are saved and applied on regular activation; Profile model settings can override them.",
      })}
    />
  ) : isCurrent && SWITCH_APPS.includes(appId) ? (
    <Notice
      tone="neutral"
      title={
        liveFile ? (
          <>
            {t("provider.editCurrentNoticeFile")}{" "}
            <code className="font-mono text-caption">{liveFile}</code>
            {t("provider.editCurrentNoticeFileEnd")}
          </>
        ) : (
          t("provider.editCurrentNotice")
        )
      }
    />
  ) : null;

  const subtitleText = stackLayout
    ? t("provider.formSubtitleStack", {
        app: APP_DISPLAY_NAME[appId],
        defaultValue: "{{app}}（聚合模式）",
      })
    : APP_DISPLAY_NAME[appId];

  if (!expandedFullScreen) {
    return (
      <>
        <Sheet
          open={open && !waitingForEditorView}
          modal={false}
          onOpenChange={(nextOpen) => {
            if (!nextOpen) handlePanelClose();
          }}
        >
          <SheetContent
            width={560}
            closeLabel={t("common.close")}
            dismissOnOutsideClick
          >
            <SheetHeader className="border-b border-border/70 pb-3">
              <div className="flex items-start justify-between gap-2 pe-6">
                <div className="min-w-0">
                  <SheetTitle className="truncate">
                    {t("provider.editProviderNamed", { name: provider.name })}
                  </SheetTitle>
                  <SheetDescription>{subtitleText}</SheetDescription>
                </div>
                <HoverTip content={t("provider.expandFullEditor")}>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    aria-label={t("provider.expandFullEditor")}
                    onClick={() => setExpandedFullScreen(true)}
                  >
                    <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.75} />
                  </Button>
                </HoverTip>
              </div>
            </SheetHeader>
            <SheetBody
              className="space-y-4 px-5 py-4"
              {...inspectorUnsavedHandlers}
            >
              {currentNotice}
              {providerForm}
            </SheetBody>
            <SheetFooter>{buttons}</SheetFooter>
          </SheetContent>
        </Sheet>
        {conflictDialog}
      </>
    );
  }

  return (
    <FullScreenPanel
      // Keep the list visible until the initial projection is ready.
      // Showing a loading page first causes a flash for fast local reads.
      isOpen={open && !waitingForEditorView}
      trackUnsavedChanges
      title={t("provider.editProviderNamed", { name: provider.name })}
      subtitle={subtitleText}
      backLabel={t("provider.backToList")}
      actions={
        <HoverTip content={t("provider.collapseToInspector")}>
          <Button
            type="button"
            variant="quiet"
            size="icon-compact"
            aria-label={t("provider.collapseToInspector")}
            onClick={() => setExpandedFullScreen(false)}
          >
            <Minimize2 className="h-3.5 w-3.5" strokeWidth={1.75} />
          </Button>
        </HoverTip>
      }
      onClose={handlePanelClose}
      contentClassName="mx-auto max-w-[920px] pb-8 pt-5"
      footer={buttons}
    >
      {currentNotice}
      {providerForm}
      {conflictDialog}
    </FullScreenPanel>
  );
}
