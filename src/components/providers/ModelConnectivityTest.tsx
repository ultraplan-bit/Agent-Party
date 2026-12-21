import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Loader2,
  Play,
  XCircle,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Input } from "@/components/ui/input";
import {
  testModelConnectivity,
  testProviderModelConnectivity,
  type ModelConnectivityPreset,
  type ModelConnectivityProtocol,
  type ModelConnectivityTestRequest,
  type ModelConnectivityTestResult,
} from "@/lib/api/connectivity-check";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { cn } from "@/lib/utils";
import {
  DEFAULT_MODEL_TEST_PROMPT,
  extractProviderModelTestContext,
  getModelTestPresets,
} from "@/utils/modelConnectivity";

const selectClass =
  "h-9 w-full rounded-control border border-border bg-surface px-2.5 text-sm text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50";

export interface ModelConnectivityDraftTarget {
  protocol: ModelConnectivityProtocol;
  baseUrl: string;
  apiKey: string;
  authScheme?: string;
  isFullUrl?: boolean;
  defaultModel?: string;
  modelOptions?: string[];
  defaultPreset?: ModelConnectivityPreset;
  customUserAgent?: string;
  extraHeaders?: Record<string, string>;
  extraBody?: Record<string, unknown>;
}

interface ModelConnectivityTestBodyProps {
  protocol: ModelConnectivityProtocol;
  defaultModel: string;
  modelOptions?: string[];
  defaultPreset?: ModelConnectivityPreset;
  canRun: boolean;
  disabledReason?: string;
  scopeKey: string;
  onExecute: (params: {
    model: string;
    preset: ModelConnectivityPreset;
    prompt: string;
  }) => Promise<ModelConnectivityTestResult>;
  result: ModelConnectivityTestResult | null;
  onResultChange: (result: ModelConnectivityTestResult | null) => void;
}

function ModelConnectivityTestBody({
  protocol,
  defaultModel,
  modelOptions,
  defaultPreset = "standard",
  canRun,
  disabledReason,
  scopeKey,
  onExecute,
  result,
  onResultChange,
}: ModelConnectivityTestBodyProps) {
  const { t } = useTranslation();
  const baseId = useId();
  const presets = useMemo(() => getModelTestPresets(protocol), [protocol]);
  const quickModels = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const candidate of modelOptions ?? []) {
      const trimmed = candidate.trim();
      if (trimmed && !seen.has(trimmed)) {
        seen.add(trimmed);
        out.push(trimmed);
      }
    }
    return out;
  }, [modelOptions]);

  const [model, setModel] = useState(defaultModel);
  const [modelDirty, setModelDirty] = useState(false);
  const [preset, setPreset] = useState<ModelConnectivityPreset>(defaultPreset);
  const [prompt, setPrompt] = useState(DEFAULT_MODEL_TEST_PROMPT);
  const [pending, setPending] = useState(false);
  const [clientError, setClientError] = useState("");
  const requestSeq = useRef(0);
  const prevScopeKey = useRef(scopeKey);

  // Follow parent defaultModel until the user explicitly types a different model.
  useEffect(() => {
    if (!modelDirty) {
      setModel(defaultModel);
    }
  }, [defaultModel, modelDirty]);

  // Reset state when switching target provider or form scope.
  useEffect(() => {
    if (prevScopeKey.current === scopeKey) return;
    prevScopeKey.current = scopeKey;
    requestSeq.current++;
    setPending(false);
    setClientError("");
    onResultChange(null);
    setModel(defaultModel);
    setModelDirty(false);
    setPreset(defaultPreset);
  }, [scopeKey, defaultModel, defaultPreset, onResultChange]);

  // Keep preset valid when protocol changes.
  useEffect(() => {
    if (!presets.some((item) => item.id === preset)) {
      setPreset("standard");
    }
  }, [presets, preset]);

  useEffect(() => {
    return () => {
      requestSeq.current++;
    };
  }, []);

  const activePreset =
    presets.find((item) => item.id === preset) ?? presets[0];

  const handleRun = async () => {
    const trimmedModel = model.trim();
    if (!trimmedModel) {
      setClientError(t("modelTest.modelRequired"));
      return;
    }
    const token = ++requestSeq.current;
    setClientError("");
    setPending(true);
    onResultChange(null);
    try {
      const response = await onExecute({
        model: trimmedModel,
        preset: activePreset.id,
        prompt: prompt.trim() || DEFAULT_MODEL_TEST_PROMPT,
      });
      if (token !== requestSeq.current) return;
      onResultChange(response);
    } catch (err) {
      if (token !== requestSeq.current) return;
      setClientError(
        typeof err === "string"
          ? err
          : err instanceof Error
            ? err.message
            : t("modelTest.requestFailed"),
      );
    } finally {
      if (token === requestSeq.current) {
        setPending(false);
      }
    }
  };

  return (
    <div className="space-y-3">
      <div className="grid gap-2.5 sm:grid-cols-2">
        <div className="space-y-1">
          <label
            htmlFor={`${baseId}-model`}
            className="block text-xs font-medium text-fg-2"
          >
            {t("modelTest.modelLabel")}
          </label>
          <Input
            id={`${baseId}-model`}
            list={quickModels.length > 0 ? `${baseId}-model-options` : undefined}
            value={model}
            placeholder={
              protocol === "anthropic"
                ? "claude-sonnet-4-6"
                : protocol === "gemini"
                  ? "gemini-2.5-pro"
                  : "gpt-5.4"
            }
            onChange={(event) => {
              setModel(event.target.value);
              setModelDirty(true);
              setClientError("");
            }}
          />
          {quickModels.length > 0 && (
            <datalist id={`${baseId}-model-options`}>
              {quickModels.map((item) => (
                <option key={item} value={item} />
              ))}
            </datalist>
          )}
          {quickModels.length > 1 && (
            <div className="flex flex-wrap items-center gap-1 pt-0.5">
              {quickModels.slice(0, 6).map((item) => {
                const selected = model.trim() === item;
                return (
                  <button
                    key={item}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => {
                      setModel(item);
                      setModelDirty(true);
                      setClientError("");
                    }}
                    className={cn(
                      "inline-flex max-w-[180px] truncate rounded-md border px-2 py-0.5 font-mono text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      selected
                        ? "border-primary/45 bg-primary/10 text-fg-1"
                        : "border-border/80 bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                    )}
                  >
                    {item}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="space-y-1">
          <label
            htmlFor={`${baseId}-preset`}
            className="block text-xs font-medium text-fg-2"
          >
            {t("modelTest.presetLabel")}
          </label>
          <select
            id={`${baseId}-preset`}
            className={selectClass}
            value={activePreset.id}
            onChange={(event) =>
              setPreset(event.target.value as ModelConnectivityPreset)
            }
          >
            {presets.map((option) => (
              <option key={option.id} value={option.id}>
                {t(option.labelKey)}
              </option>
            ))}
          </select>
        </div>

        <div className="space-y-1 sm:col-span-2">
          <label
            htmlFor={`${baseId}-prompt`}
            className="block text-xs font-medium text-fg-2"
          >
            {t("modelTest.promptLabel")}
          </label>
          <Input
            id={`${baseId}-prompt`}
            value={prompt}
            placeholder={DEFAULT_MODEL_TEST_PROMPT}
            onChange={(event) => setPrompt(event.target.value)}
            onKeyDown={(event) => {
              if (
                event.key === "Enter" &&
                !event.nativeEvent.isComposing &&
                canRun &&
                !pending
              ) {
                event.preventDefault();
                void handleRun();
              }
            }}
          />
        </div>
      </div>

      <p className="text-xs text-fg-3">{t(activePreset.descriptionKey)}</p>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs text-fg-2">
          {disabledReason || t("modelTest.realRequestHint")}
        </p>
        <Button
          type="button"
          size="compact"
          variant="outline"
          disabled={pending || !canRun}
          onClick={() => void handleRun()}
        >
          {pending ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <Play className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          {t(pending ? "modelTest.testing" : "modelTest.runTest")}
        </Button>
      </div>

      {clientError && (
        <p role="alert" className="text-xs text-danger-text">
          {clientError}
        </p>
      )}

      {result && <ModelTestResultBox result={result} />}
    </div>
  );
}

function ModelTestResultBox({
  result,
}: {
  result: ModelConnectivityTestResult;
}) {
  const { t } = useTranslation();
  const metrics = [
    result.httpStatus ? `HTTP ${result.httpStatus}` : null,
    typeof result.ttfbMs === "number"
      ? t("modelTest.ttfb", { ms: result.ttfbMs })
      : null,
    t("modelTest.totalTime", { ms: result.totalMs }),
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div
      role="status"
      className={cn(
        "space-y-1.5 rounded-control border p-2.5 text-xs",
        result.success
          ? "border-border bg-subtle/60 text-fg-1"
          : "border-danger-text/30 bg-danger-soft text-danger-text",
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span
          className={cn(
            "inline-flex items-center gap-1.5 font-medium",
            result.success ? "text-success-text" : "text-danger-text",
          )}
        >
          {result.success ? (
            <CheckCircle2 className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          ) : (
            <XCircle className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          )}
          {t(result.success ? "modelTest.success" : "modelTest.failed")}
        </span>
        <span className="tabular-nums text-fg-2">{metrics}</span>
      </div>
      {result.success && result.replyPreview && (
        <p className="break-words rounded bg-surface px-2 py-1 font-mono text-xs text-fg-1">
          {result.replyPreview}
        </p>
      )}
      {!result.success && result.errorMessage && (
        <p className="break-words font-mono text-xs">{result.errorMessage}</p>
      )}
      {result.endpointUrl && (
        <p
          className={cn(
            "break-all font-mono text-[11px]",
            result.success ? "text-fg-3" : "text-danger-text/80",
          )}
        >
          {result.protocol} · {result.endpointUrl}
        </p>
      )}
    </div>
  );
}

export interface InlineModelConnectivityTestProps {
  target: ModelConnectivityDraftTarget;
  scopeKey: string;
}

/**
 * 供应商编辑表单内联可折叠「测试模型连通性」区块。
 * 使用当前未保存的草稿地址 / API Key / 协议 / 模型直接测试；折叠时不重复展示额外按钮。
 */
export function InlineModelConnectivityTest({
  target,
  scopeKey,
}: InlineModelConnectivityTestProps) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const [result, setResult] = useState<ModelConnectivityTestResult | null>(
    null,
  );

  const hasBaseUrl = target.baseUrl.trim().length > 0;
  const hasAuth =
    target.apiKey.trim().length > 0 ||
    Object.keys(target.extraHeaders ?? {}).some((key) => {
      const lower = key.toLowerCase();
      return (
        lower === "authorization" ||
        lower === "x-api-key" ||
        lower === "x-goog-api-key"
      );
    });
  const canRun = hasBaseUrl && hasAuth;
  const disabledReason = !hasBaseUrl
    ? t("modelTest.baseUrlRequired")
    : !hasAuth
      ? t("modelTest.apiKeyRequired")
      : undefined;

  const handleExecute = async ({
    model,
    preset,
    prompt,
  }: {
    model: string;
    preset: ModelConnectivityPreset;
    prompt: string;
  }) => {
    const request: ModelConnectivityTestRequest = {
      protocol: target.protocol,
      baseUrl: target.baseUrl.trim(),
      apiKey: target.apiKey.trim(),
      authScheme: target.authScheme,
      isFullUrl: target.isFullUrl,
      model,
      preset,
      prompt,
      customUserAgent: target.customUserAgent?.trim() || undefined,
      extraHeaders: target.extraHeaders,
      extraBody: target.extraBody,
    };
    return testModelConnectivity(request);
  };

  return (
    <div className={cn(SURFACE_CARD_CLASS, "px-4 py-3")}>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="sm"
          variant={null}
          className="h-8 me-auto flex-1 justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
          aria-expanded={expanded}
          onClick={() => setExpanded((prev) => !prev)}
        >
          {expanded ? (
            <ChevronDown aria-hidden="true" className="h-4 w-4 shrink-0" />
          ) : (
            <ChevronRight aria-hidden="true" className="h-4 w-4 shrink-0" />
          )}
          <Activity
            aria-hidden="true"
            className="h-3.5 w-3.5 shrink-0 text-fg-2"
          />
          {t("modelTest.title")}
        </Button>
        {!expanded && result && (
          <span
            className={cn(
              "shrink-0 text-xs tabular-nums",
              result.success ? "text-success-text" : "text-danger-text",
            )}
          >
            {result.success
              ? `${result.ttfbMs ?? result.totalMs} ms`
              : t("modelTest.failed")}
            {result.httpStatus ? ` · HTTP ${result.httpStatus}` : null}
          </span>
        )}
      </div>

      {expanded && (
        <div className="mt-3 border-t border-border/70 pt-3">
          <ModelConnectivityTestBody
            protocol={target.protocol}
            defaultModel={target.defaultModel ?? ""}
            modelOptions={target.modelOptions}
            defaultPreset={target.defaultPreset}
            canRun={canRun}
            disabledReason={disabledReason}
            scopeKey={scopeKey}
            onExecute={handleExecute}
            result={result}
            onResultChange={setResult}
          />
        </div>
      )}
    </div>
  );
}

export interface ModelConnectivityTestDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appId: AppId;
  provider: Provider | null;
}

/**
 * 供应商卡片「更多」菜单触发的模型连通性测试弹窗。
 */
export function ModelConnectivityTestDialog({
  open,
  onOpenChange,
  appId,
  provider,
}: ModelConnectivityTestDialogProps) {
  const { t } = useTranslation();
  const [result, setResult] = useState<ModelConnectivityTestResult | null>(
    null,
  );

  const context = useMemo(
    () =>
      provider ? extractProviderModelTestContext(appId, provider) : null,
    [appId, provider],
  );

  useEffect(() => {
    if (!open) {
      setResult(null);
    }
  }, [open]);

  if (!provider || !context) return null;

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        width={540}
        closeLabel={t("common.close")}
        dismissOnOutsideClick
      >
        <SheetHeader>
          <SheetTitle>
            {t("modelTest.dialogTitle", { name: provider.name })}
          </SheetTitle>
          <SheetDescription>
            {t("modelTest.dialogDescription")}
          </SheetDescription>
        </SheetHeader>
        <SheetBody>
          <ModelConnectivityTestBody
            protocol={context.protocol}
            defaultModel={context.defaultModel}
            modelOptions={context.availableModels}
            defaultPreset={context.defaultPreset}
            canRun={true}
            scopeKey={`${appId}:${provider.id}:${open ? "open" : "closed"}`}
            onExecute={({ model, preset, prompt }) =>
              testProviderModelConnectivity({
                appType: appId,
                providerId: provider.id,
                model,
                preset,
                prompt,
              })
            }
            result={result}
            onResultChange={setResult}
          />
        </SheetBody>
        <SheetFooter>
          <Button
            variant="neutral"
            size="regular"
            onClick={() => onOpenChange(false)}
          >
            {t("common.close")}
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  );
}
