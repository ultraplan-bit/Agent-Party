import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ChevronLeft, Loader2, Plug, Route } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  PresetStepContext,
  type PresetStepState,
} from "@/components/providers/forms/presetStep";
import {
  extractReusableCredentials,
  type ReusableProviderItem,
} from "@/components/providers/forms/helpers/providerReuse";
import { CpaApiKeyGroupForm } from "@/components/providers/library/CpaApiKeyProvidersTab";
import { UnifiedPresetCatalog } from "@/components/providers/library/UnifiedPresetCatalog";
import { defaultCpaBucketForApp } from "@/components/providers/library/cpaBucketMapping";
import { PROTOCOL_LABELS } from "@/components/providers/library/providerCompatibility";
import type { UnifiedProviderPreset } from "@/components/providers/library/unifiedProviderPresets";
import type { ParsedUnifiedPaste } from "@/components/providers/library/unifiedSmartPaste";
import { providersQueryOptions } from "@/lib/query";
import {
  useCpaResidentStatus,
  useSaveCpaApiKeyGroup,
} from "@/lib/query/cpa";
import type { SaveCpaApiKeyGroupInput } from "@/lib/api/cpa";
import { toast } from "@/lib/toast";
import { APP_IDS, appHas } from "@/config/appSpecs";
import type { Provider, CustomEndpoint } from "@/types";
import type { AppId } from "@/lib/api";
import { providersApi } from "@/lib/api";
import type {
  EditorConflictPolicy,
  ProviderEditorSave,
} from "@/lib/api/providers";
import { useLiveEditConflict } from "@/components/providers/LiveEditConflictDialog";
import { toastEditorViewFailed } from "@/components/providers/forms/hooks/useDraftEditorProjection";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { extractCodexBaseUrl } from "@/utils/codexConfigUtils";
import { extractGrokBuildBaseUrl } from "@/utils/grokBuildConfig";
import { GROKBUILD_OFFICIAL_PROVIDER_ID } from "@/utils/providerCapabilities";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import type { AppMode } from "@/types/proxy";
import { useProviderConnectionMode } from "./useProviderConnectionMode";
import { Notice } from "@/components/ui/notice";
import { isTextEditableTarget } from "@/utils/domUtils";

interface AddProviderDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appId: AppId;
  onSubmit: (
    provider: Omit<Provider, "id"> & {
      providerKey?: string;
      suggestedDefaults?: OpenClawSuggestedDefaults;
      ensureClaudeDesktopOfficialSeed?: boolean;
      ensureGrokBuildOfficialSeed?: boolean;
      editorSave?: ProviderEditorSave;
      activateImmediately?: boolean;
    },
  ) => Promise<void> | void;
  /** 从供应商页哪一格打开的，见 ProviderForm 的同名参数 */
  modeView?: AppMode;
  /** 在供应商工作区内填写，不创建覆盖层。 */
  inline?: boolean;
  /** Profile editors save provider references without activating them globally. */
  allowImmediateActivate?: boolean;
  /** 是否允许在添加页切换目标到「CPA 网关渠道」（默认非内联弹窗开启）。 */
  allowCpaTarget?: boolean;
  /** 从空状态卡片直达某个预设时预选 */
  initialPresetId?: string | null;
}

type AddProviderTarget = "direct" | "cpa";

export function AddProviderDialog({
  open,
  onOpenChange,
  appId,
  onSubmit,
  modeView,
  inline = false,
  allowImmediateActivate = true,
  allowCpaTarget,
  initialPresetId,
}: AddProviderDialogProps) {
  const { t, i18n } = useTranslation();
  const canTargetCpa = allowCpaTarget ?? !inline;
  const [addTarget, setAddTarget] = useState<AddProviderTarget>(() =>
    canTargetCpa && modeView === "route" ? "cpa" : "direct",
  );
  const [cpaStep, setCpaStep] = useState<"pick" | "form">("pick");
  const [cpaDraft, setCpaDraft] = useState<{
    preset: UnifiedProviderPreset | null;
    paste: ParsedUnifiedPaste | null;
  } | null>(null);
  const cpaResident = useCpaResidentStatus(open && canTargetCpa);
  const saveCpaGroupMutation = useSaveCpaApiKeyGroup();
  const cpaRunning = cpaResident.data?.running === true;
  const cpaIsRemote = cpaResident.data?.mode === "remote";
  const { connectionsOnly, pending: resolvingConnectionMode } =
    useProviderConnectionMode(appId, open, modeView);
  // 两步：先选预设，再填写（每次打开都从第 1 步开始）
  const [step, setStep] = useState<"pick" | "form">("pick");
  const [pickerHost, setPickerHost] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    if (open) {
      setStep("pick");
      setCpaStep("pick");
      setCpaDraft(null);
      setAddTarget(canTargetCpa && modeView === "route" ? "cpa" : "direct");
    }
  }, [open, appId, modeView, canTargetCpa]);
  const selectorCount = useRef(0);
  const registerSelector = useCallback(() => {
    selectorCount.current += 1;
    return () => {
      selectorCount.current -= 1;
    };
  }, []);
  const otherApps = useMemo(
    () => APP_IDS.filter((id) => id !== appId),
    [appId],
  );
  const otherProviderQueries = useQueries({
    queries: otherApps.map((otherApp) => ({
      ...providersQueryOptions(otherApp),
      enabled: open && step === "pick",
    })),
  });
  const reusableProviders = useMemo<ReusableProviderItem[]>(() => {
    const items: ReusableProviderItem[] = [];
    otherApps.forEach((otherApp, index) => {
      const map = otherProviderQueries[index]?.data?.providers;
      if (!map) return;
      for (const provider of Object.values(map)) {
        const extracted = extractReusableCredentials(otherApp, provider);
        if (extracted) items.push(extracted);
      }
    });
    return items;
  }, [otherApps, otherProviderQueries]);

  const supportsImmediateActivate =
    allowImmediateActivate && !connectionsOnly && appId !== "agy";
  const activateOnSubmitRef = useRef<boolean>(supportsImmediateActivate);
  useEffect(() => {
    activateOnSubmitRef.current = supportsImmediateActivate;
  }, [supportsImmediateActivate, open, appId]);

  const handleRedirectToCpa = useCallback(
    (draft: ParsedUnifiedPaste) => {
      setAddTarget("cpa");
      setCpaDraft({ preset: null, paste: draft });
      setCpaStep("form");
      const protocolLabel = draft.protocol
        ? (PROTOCOL_LABELS[draft.protocol] ?? draft.protocol)
        : "";
      toast.info(
        t("provider.autoSwitchedToCpaToast", {
          protocol: protocolLabel,
          defaultValue: protocolLabel
            ? `检测到 ${protocolLabel} 协议，已自动切换到「添加到 CPA 网关」`
            : "检测到跨协议配置，已自动切换到「添加到 CPA 网关」",
        }),
      );
    },
    [t],
  );

  const stepState = useMemo<PresetStepState>(
    () => ({
      appId,
      step,
      setStep,
      host: pickerHost,
      registerSelector,
      reusableProviders,
      initialPresetId,
      onRedirectToCpa: canTargetCpa ? handleRedirectToCpa : undefined,
    }),
    [
      appId,
      step,
      pickerHost,
      registerSelector,
      reusableProviders,
      initialPresetId,
      canTargetCpa,
      handleRedirectToCpa,
    ],
  );
  const [isFormSubmitting, setIsFormSubmitting] = useState(false);
  // 表单用了聚合的简化布局：页头应用名后标「聚合模式」
  const [stackLayout, setStackLayout] = useState(false);

  // Claude：预设的关键字段套在当前 live 上显示（去掉当前供应商的关键字段），保存时
  // 其余部分的改动写进 live，这份底也用来三方比较。
  const [claudeLiveBase, setClaudeLiveBase] = useState<Record<
    string,
    unknown
  > | null>(null);
  const [claudeBaseLoaded, setClaudeBaseLoaded] = useState(false);
  // Codex、Gemini CLI、Grok Build：表单把预设投影到当前配置文件上显示，投影结果就是保存时
  // 三方比较的底（投影进行中或失败时为 null，保存只存供应商）。投影成它的草稿一起留着，
  // 后端按草稿分开预设带的字段和从 live 带进来的字段。
  const [draftEditorBase, setDraftEditorBase] = useState<{
    base: Record<string, unknown>;
    draft?: Record<string, unknown>;
  } | null>(null);
  const handleDraftEditorBase = useCallback(
    (base: Record<string, unknown> | null, draft?: Record<string, unknown>) =>
      setDraftEditorBase(base ? { base, draft } : null),
    [],
  );
  // 新增时表单自己把预设投影到配置文件上的应用（Claude Code 在对话框里取底，见上）。
  const projectsDraft =
    !connectionsOnly && appId !== "claude" && appHas(appId, "editorView");
  const { submitWithConflictRetry, conflictDialog } = useLiveEditConflict();

  useEffect(() => {
    if (!open || appId !== "claude" || connectionsOnly) {
      setClaudeLiveBase(null);
      setClaudeBaseLoaded(false);
      return;
    }
    if (resolvingConnectionMode) return;
    let cancelled = false;
    providersApi
      .getEditorView(appId, {})
      .then((view) => {
        if (!cancelled) setClaudeLiveBase(view.settings);
      })
      .catch((error: unknown) => {
        // 读不了 settings.json：退回只显示预设。
        if (!cancelled) {
          setClaudeLiveBase(null);
          toastEditorViewFailed(t, error);
        }
      })
      .finally(() => {
        if (!cancelled) setClaudeBaseLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [open, appId, t, connectionsOnly, resolvingConnectionMode]);

  const closeDialog = useCallback(() => {
    // 表单每次打开都会重新投影；这里清掉，免得下次打开时先用上一次的底。
    setDraftEditorBase(null);
    onOpenChange(false);
  }, [onOpenChange]);

  const handlePanelClose = useCallback(() => {
    // 第 2 步的返回回到选预设
    if (addTarget === "cpa") {
      if (cpaStep === "form") {
        setCpaStep("pick");
        return;
      }
      closeDialog();
      return;
    }
    if (step === "form") {
      setStep("pick");
      return;
    }
    closeDialog();
  }, [addTarget, cpaStep, closeDialog, step]);
  useEffect(() => {
    if (!inline || !open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        isTextEditableTarget(event.target)
      ) {
        return;
      }
      event.preventDefault();
      handlePanelClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [inline, open, handlePanelClose]);

  const formReadyToken = useMemo(
    () => Symbol("provider-form-ready"),
    [appId, open],
  );
  const currentFormReadyToken = useRef(formReadyToken);
  currentFormReadyToken.current = formReadyToken;
  const [formReadyState, setFormReadyState] = useState({
    token: formReadyToken,
    ready: !appHas(appId, "piFamily"),
  });
  const isFormReady =
    formReadyState.token === formReadyToken
      ? formReadyState.ready
      : !appHas(appId, "piFamily");
  const handleSubmitReadyChange = useCallback(
    (ready: boolean) => {
      if (currentFormReadyToken.current === formReadyToken) {
        setFormReadyState({ token: formReadyToken, ready });
      }
    },
    [formReadyToken],
  );

  const handleSubmit = useCallback(
    async (values: ProviderFormValues) => {
      const parsedConfig = JSON.parse(values.settingsConfig) as Record<
        string,
        unknown
      >;

      // 构造基础提交数据
      const providerData: Omit<Provider, "id"> & {
        providerKey?: string;
        suggestedDefaults?: OpenClawSuggestedDefaults;
        ensureClaudeDesktopOfficialSeed?: boolean;
        ensureGrokBuildOfficialSeed?: boolean;
      } = {
        name: values.name.trim(),
        notes: values.notes?.trim() || undefined,
        websiteUrl: values.websiteUrl?.trim() || undefined,
        settingsConfig: parsedConfig,
        icon: values.icon?.trim() || undefined,
        iconColor: values.iconColor?.trim() || undefined,
        ...(values.presetCategory ? { category: values.presetCategory } : {}),
        ...(values.meta ? { meta: values.meta } : {}),
      };
      if (appId === "claude-desktop" && values.presetId) {
        const presetIndex = parseInt(
          values.presetId.replace("claude-desktop-", ""),
        );
        const preset = claudeDesktopProviderPresets[presetIndex];
        providerData.ensureClaudeDesktopOfficialSeed =
          values.presetCategory === "official" &&
          preset?.category === "official";
      }

      if (appId === "grokbuild" && values.presetId) {
        providerData.ensureGrokBuildOfficialSeed =
          values.presetCategory === "official" &&
          values.presetId === GROKBUILD_OFFICIAL_PROVIDER_ID;
      }

      // Apps whose native catalog has a stable provider key use it as the
      // managed provider identity.
      if (appHas(appId, "additive") && values.providerKey) {
        providerData.providerKey = values.providerKey;
      }
      const hasCustomEndpoints =
        providerData.meta?.custom_endpoints &&
        Object.keys(providerData.meta.custom_endpoints).length > 0;

      if (!hasCustomEndpoints && values.presetCategory !== "omo") {
        const urlSet = new Set<string>();

        const addUrl = (rawUrl?: string) => {
          const url = (rawUrl || "").trim().replace(/\/+$/, "");
          if (url && url.startsWith("http")) {
            urlSet.add(url);
          }
        };

        if (values.presetId) {
          if (appId === "claude") {
            const presets = providerPresets;
            const presetIndex = parseInt(
              values.presetId.replace("claude-", ""),
            );
            if (
              !isNaN(presetIndex) &&
              presetIndex >= 0 &&
              presetIndex < presets.length
            ) {
              const preset = presets[presetIndex];
              if (preset?.endpointCandidates) {
                preset.endpointCandidates.forEach(addUrl);
              }
            }
          } else if (appId === "codex") {
            const presets = codexProviderPresets;
            const presetIndex = parseInt(values.presetId.replace("codex-", ""));
            if (
              !isNaN(presetIndex) &&
              presetIndex >= 0 &&
              presetIndex < presets.length
            ) {
              const preset = presets[presetIndex];
              if (Array.isArray(preset.endpointCandidates)) {
                preset.endpointCandidates.forEach(addUrl);
              }
            }
          } else if (appId === "gemini" || appId === "agy") {
            const presets = geminiProviderPresets;
            const presetIndex = parseInt(
              values.presetId.replace("gemini-", ""),
            );
            if (
              !isNaN(presetIndex) &&
              presetIndex >= 0 &&
              presetIndex < presets.length
            ) {
              const preset = presets[presetIndex];
              if (Array.isArray(preset.endpointCandidates)) {
                preset.endpointCandidates.forEach(addUrl);
              }
            }
          } else if (appId === "claude-desktop") {
            const presets = claudeDesktopProviderPresets;
            const presetIndex = parseInt(
              values.presetId.replace("claude-desktop-", ""),
            );
            if (
              !isNaN(presetIndex) &&
              presetIndex >= 0 &&
              presetIndex < presets.length
            ) {
              const preset = presets[presetIndex];
              if (Array.isArray(preset.endpointCandidates)) {
                preset.endpointCandidates.forEach(addUrl);
              }
              addUrl(preset.baseUrl);
            }
          }
        }

        if (appId === "claude") {
          const env = parsedConfig.env as Record<string, any> | undefined;
          if (env?.ANTHROPIC_BASE_URL) {
            addUrl(env.ANTHROPIC_BASE_URL);
          }
        } else if (appId === "claude-desktop") {
          const env = parsedConfig.env as Record<string, any> | undefined;
          if (env?.ANTHROPIC_BASE_URL) {
            addUrl(env.ANTHROPIC_BASE_URL);
          }
        } else if (appId === "codex") {
          const config = parsedConfig.config as string | undefined;
          if (config) {
            const extractedBaseUrl = extractCodexBaseUrl(config);
            if (extractedBaseUrl) {
              addUrl(extractedBaseUrl);
            }
          }
        } else if (appId === "gemini" || appId === "agy") {
          const env = parsedConfig.env as Record<string, any> | undefined;
          if (env?.GOOGLE_GEMINI_BASE_URL) {
            addUrl(env.GOOGLE_GEMINI_BASE_URL);
          }
        } else if (appId === "grokbuild") {
          const config = parsedConfig.config as string | undefined;
          if (config) {
            addUrl(extractGrokBuildBaseUrl(config));
          }
        } else if (appId === "opencode") {
          const options = parsedConfig.options as
            | Record<string, any>
            | undefined;
          if (options?.baseURL) {
            addUrl(options.baseURL);
          }
        } else if (appId === "openclaw") {
          // OpenClaw uses baseUrl directly
          if (parsedConfig.baseUrl) {
            addUrl(parsedConfig.baseUrl as string);
          }
        } else if (appId === "hermes") {
          if (parsedConfig.base_url) {
            addUrl(parsedConfig.base_url as string);
          }
        }

        const urls = Array.from(urlSet);
        if (urls.length > 0) {
          const now = Date.now();
          const customEndpoints: Record<string, CustomEndpoint> = {};
          urls.forEach((url) => {
            customEndpoints[url] = {
              url,
              addedAt: now,
              lastUsed: undefined,
            };
          });

          providerData.meta = {
            ...(providerData.meta ?? {}),
            custom_endpoints: customEndpoints,
          };
        }
      }

      // OpenClaw: pass suggestedDefaults for model registration
      if (appId === "openclaw" && values.suggestedDefaults) {
        providerData.suggestedDefaults = values.suggestedDefaults;
      }

      const editorBase =
        appId === "claude"
          ? claudeLiveBase && { base: claudeLiveBase }
          : projectsDraft
            ? draftEditorBase
            : null;
      const submit = async (onConflict: EditorConflictPolicy) => {
        await onSubmit({
          ...providerData,
          ...(supportsImmediateActivate
            ? { activateImmediately: activateOnSubmitRef.current }
            : {}),
          ...(connectionsOnly
            ? { editorSave: { base: {}, connectionOnly: true } }
            : editorBase
              ? { editorSave: { ...editorBase, onConflict } }
              : {}),
        });
        closeDialog();
      };
      await submitWithConflictRetry(submit);
    },
    [
      appId,
      onSubmit,
      closeDialog,
      claudeLiveBase,
      projectsDraft,
      draftEditorBase,
      submitWithConflictRetry,
      connectionsOnly,
      supportsImmediateActivate,
    ],
  );

  const waitingForClaudeBase =
    resolvingConnectionMode ||
    (!connectionsOnly && appId === "claude" && !claudeBaseLoaded);

  // 表单已经挂上、却没有预设选择器（没有预设可选的表单）：直接进第 2 步。
  // 子组件的 effect 先于这里执行，选择器在同一次提交里已经登记过了。
  useEffect(() => {
    if (
      open &&
      addTarget === "direct" &&
      !waitingForClaudeBase &&
      selectorCount.current === 0
    ) {
      setStep("form");
    }
  }, [open, addTarget, waitingForClaudeBase, appId]);

  const handleSaveCpaChannel = useCallback(
    async (input: SaveCpaApiKeyGroupInput) => {
      await saveCpaGroupMutation.mutateAsync(input);
      toast.success(
        t("providerLibrary.cpaTab.created", {
          defaultValue: "已创建 CPA 渠道",
        }),
      );
      closeDialog();
    },
    [saveCpaGroupMutation, t, closeDialog],
  );

  const activeStep = addTarget === "cpa" ? cpaStep : step;

  const footer =
    addTarget === "cpa" ? (
      cpaStep === "form" ? (
        <>
          <Button
            type="button"
            variant="quiet"
            size="regular"
            onClick={closeDialog}
          >
            {t("common.cancel")}
          </Button>
          <Button
            type="submit"
            form="cpa-add-provider-form"
            variant="solid"
            size="regular"
            disabled={saveCpaGroupMutation.isPending || !cpaRunning}
          >
            {saveCpaGroupMutation.isPending && (
              <Loader2 className="h-4 w-4 animate-spin" />
            )}
            {t("providerLibrary.cpaTab.createAction", {
              defaultValue: "创建 CPA 渠道",
            })}
          </Button>
        </>
      ) : null
    ) : step === "form" ? (
      <>
        <Button
          type="button"
          variant="quiet"
          size="regular"
          onClick={closeDialog}
        >
          {t("common.cancel")}
        </Button>
        {supportsImmediateActivate ? (
          <>
            <Button
              type="submit"
              form="provider-form"
              variant="neutral"
              size="regular"
              disabled={isFormSubmitting || !isFormReady}
              onClick={() => {
                activateOnSubmitRef.current = false;
              }}
            >
              {t("provider.saveOnly")}
            </Button>
            <Button
              type="submit"
              form="provider-form"
              variant="solid"
              size="regular"
              disabled={isFormSubmitting || !isFormReady}
              onClick={() => {
                activateOnSubmitRef.current = true;
              }}
            >
              {isFormSubmitting && <Loader2 className="h-4 w-4 animate-spin" />}
              {t("provider.saveAndEnable")}
            </Button>
          </>
        ) : (
          <Button
            type="submit"
            form="provider-form"
            variant="solid"
            size="regular"
            disabled={isFormSubmitting || !isFormReady}
          >
            {isFormSubmitting && <Loader2 className="h-4 w-4 animate-spin" />}
            {t("common.add")}
          </Button>
        )}
      </>
    ) : null;

  const targetSwitcherBar = canTargetCpa ? (
    <div
      className={
        activeStep === "pick"
          ? "flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border/80 bg-surface/60 px-6 py-2.5"
          : "mb-4 flex flex-wrap items-center justify-between gap-2 rounded-panel border border-border/80 bg-surface px-3.5 py-2.5"
      }
    >
      <SegmentedControl<AddProviderTarget>
        aria-label={t("provider.addTargetAria", {
          defaultValue: "选择添加目标",
        })}
        size="sm"
        value={addTarget}
        onValueChange={(next) => {
          setAddTarget(next);
          if (next === "cpa") {
            setCpaStep("pick");
            setCpaDraft(null);
          } else {
            setStep("pick");
          }
        }}
        items={[
          {
            value: "direct",
            icon: Plug,
            label: t("provider.addTargetDirect", {
              app: APP_DISPLAY_NAME[appId],
              defaultValue: `添加到 ${APP_DISPLAY_NAME[appId]}（直连）`,
            }),
          },
          {
            value: "cpa",
            icon: Route,
            label: t("provider.addTargetCpa", {
              defaultValue: "添加到 CPA 网关（路由共用）",
            }),
          },
        ]}
      />
      {addTarget === "cpa" && (
        <Badge
          variant={cpaRunning ? "outline" : "destructive"}
          className="text-badge"
        >
          {cpaRunning
            ? cpaIsRemote
              ? t("cpaGateway.tabRemote", { defaultValue: "远程 CPA" })
              : t("cpaGateway.tabLocal", { defaultValue: "本地 CPA" })
            : t("providerLibrary.cpaTab.disconnected", {
                defaultValue: "CPA 未运行",
              })}
        </Badge>
      )}
    </div>
  ) : null;

  const form = (
    <ProviderForm
      appId={appId}
      submitLabel={t("common.add")}
      modeView={modeView}
      onStackLayoutChange={setStackLayout}
      onSubmit={handleSubmit}
      onCancel={closeDialog}
      onSubmittingChange={setIsFormSubmitting}
      onSubmitReadyChange={handleSubmitReadyChange}
      showButtons={false}
      inlineValidation={inline}
      connectionsOnly={connectionsOnly}
      claudeLiveBase={
        !connectionsOnly && appId === "claude"
          ? (claudeLiveBase ?? undefined)
          : undefined
      }
      onEditorBaseChange={projectsDraft ? handleDraftEditorBase : undefined}
    />
  );

  return (
    <FullScreenPanel
      isOpen={open}
      inline={inline}
      trackUnsavedChanges={activeStep === "form"}
      title={t("provider.addNewProvider")}
      subtitle={
        addTarget === "cpa"
          ? t("provider.addTargetCpaSubtitle", {
              defaultValue: "CPA 网关渠道（所有 Agent 共用）",
            })
          : stackLayout
            ? t("provider.formSubtitleStack", {
                app: APP_DISPLAY_NAME[appId],
                defaultValue: "{{app}}（聚合模式）",
              })
            : APP_DISPLAY_NAME[appId]
      }
      backLabel={
        activeStep === "form"
          ? t("providerPreset.backToPick")
          : t("provider.backToList")
      }
      onClose={handlePanelClose}
      footer={footer}
      contentClassName={
        activeStep === "pick"
          ? "flex h-full flex-col space-y-0 p-0"
          : "mx-auto max-w-[920px] pb-8 pt-5"
      }
    >
      {inline && (
        <div
          className={`flex items-center gap-3 border-b border-border pb-4 ${activeStep === "pick" ? "px-6 pt-4" : ""}`}
        >
          <Button
            type="button"
            variant="quiet"
            size="icon-compact"
            autoFocus
            aria-label={
              activeStep === "form"
                ? t("providerPreset.backToPick")
                : t("provider.backToList")
            }
            onClick={handlePanelClose}
          >
            <ChevronLeft className="h-4 w-4" aria-hidden="true" />
          </Button>
          <div className="min-w-0">
            <h2 className="text-lg font-semibold text-fg-1">
              {t("provider.addNewProvider")}
            </h2>
            <p className="text-sm text-fg-2">{APP_DISPLAY_NAME[appId]}</p>
          </div>
        </div>
      )}
      {targetSwitcherBar}
      {addTarget === "cpa" ? (
        cpaStep === "pick" ? (
          <div className="flex min-h-0 flex-1 flex-col">
            {!cpaRunning && (
              <div className="px-6 pt-3">
                <Notice
                  tone="warning"
                  title={t("providerLibrary.cpaTab.notRunningTitle", {
                    defaultValue: "CPA 常驻内核未运行",
                  })}
                >
                  {t("providerLibrary.cpaTab.notRunningDesc", {
                    defaultValue:
                      "请先在「设置 → 本地路由」启动本地 CPA 内核或连接远程 CPA，再保存 CPA 渠道。",
                  })}
                </Notice>
              </div>
            )}
            <UnifiedPresetCatalog
              cpaCompatibleOnly
              onPickPreset={(preset) => {
                setCpaDraft({ preset, paste: null });
                setCpaStep("form");
              }}
              onPickCustom={() => {
                setCpaDraft({ preset: null, paste: null });
                setCpaStep("form");
              }}
              onSmartPaste={(parsed) => {
                setCpaDraft({ preset: null, paste: parsed });
                setCpaStep("form");
              }}
            />
          </div>
        ) : (
          <div className="space-y-4">
            {!cpaRunning && (
              <Notice
                tone="warning"
                title={t("providerLibrary.cpaTab.notRunningTitle", {
                  defaultValue: "CPA 常驻内核未运行",
                })}
              >
                {t("providerLibrary.cpaTab.notRunningDesc", {
                  defaultValue:
                    "请先在「设置 → 本地路由」启动本地 CPA 内核或连接远程 CPA，再保存 CPA 渠道。",
                })}
              </Notice>
            )}
            <CpaApiKeyGroupForm
              key={
                cpaDraft?.preset?.id ??
                (cpaDraft?.paste ? "cpa-paste" : "cpa-custom")
              }
              embedded
              showFooter={false}
              formId="cpa-add-provider-form"
              group={null}
              defaultBucket={defaultCpaBucketForApp(appId)}
              initialPreset={cpaDraft?.preset}
              initialDraft={cpaDraft?.paste}
              isSaving={saveCpaGroupMutation.isPending}
              onSave={handleSaveCpaChannel}
            />
          </div>
        )
      ) : (
        <>
          {connectionsOnly && step === "form" && (
            <Notice
              tone="neutral"
              title={t("provider.connectionProviderSavedNotice", {
                defaultValue: i18n.language.startsWith("zh")
                  ? "已保存 API 与默认模型，常规启用时生效；方案里的模型设置可单独覆盖。"
                  : "API and default models are saved and applied on regular activation; Profile model settings can override them.",
              })}
            />
          )}
          <PresetStepContext.Provider value={stepState}>
            {step === "pick" && (
              <div ref={setPickerHost} className="min-h-0 flex-1" />
            )}
            <div className={step === "pick" ? "hidden" : undefined}>
              {waitingForClaudeBase ? (
                <div className="py-12 text-center text-body text-fg-2">
                  {t("common.loading")}
                </div>
              ) : (
                form
              )}
            </div>
          </PresetStepContext.Provider>
        </>
      )}

      {conflictDialog}
    </FullScreenPanel>
  );
}
