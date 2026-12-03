import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import {
  ChevronDown,
  ChevronRight,
  Info,
  Loader2,
  RotateCcw,
  Save,
} from "lucide-react";
import { toast } from "@/lib/toast";
import { useAppProxyConfig, useUpdateAppProxyConfig } from "@/lib/query/proxy";
import { useCpaRoutingPolicy, useSetCpaRoutingPolicy } from "@/lib/query/cpa";
import type { CpaRoutingStrategy } from "@/lib/api/cpa";
import { cn } from "@/lib/utils";

export interface AutoFailoverConfigPanelProps {
  appType: string;
  disabled?: boolean;
}

interface FailoverFormValues {
  autoFailoverEnabled: boolean;
  maxRetries: string;
  maxRetryInterval: string;
  strategy: CpaRoutingStrategy;
  streamingFirstByteTimeout: string;
  streamingIdleTimeout: string;
  nonStreamingTimeout: string;
}

interface ScenarioPreset {
  id: "balanced" | "reasoning" | "fastFailover" | "roundRobin";
  values: Omit<FailoverFormValues, "autoFailoverEnabled">;
}

const SCENARIO_PRESETS: readonly ScenarioPreset[] = [
  {
    id: "balanced",
    values: {
      strategy: "fill-first",
      maxRetries: "3",
      maxRetryInterval: "0",
      streamingFirstByteTimeout: "60",
      streamingIdleTimeout: "120",
      nonStreamingTimeout: "600",
    },
  },
  {
    id: "reasoning",
    values: {
      strategy: "fill-first",
      maxRetries: "2",
      maxRetryInterval: "5",
      streamingFirstByteTimeout: "120",
      streamingIdleTimeout: "300",
      nonStreamingTimeout: "1200",
    },
  },
  {
    id: "fastFailover",
    values: {
      strategy: "fill-first",
      maxRetries: "5",
      maxRetryInterval: "0",
      streamingFirstByteTimeout: "20",
      streamingIdleTimeout: "60",
      nonStreamingTimeout: "300",
    },
  },
  {
    id: "roundRobin",
    values: {
      strategy: "round-robin",
      maxRetries: "4",
      maxRetryInterval: "2",
      streamingFirstByteTimeout: "45",
      streamingIdleTimeout: "120",
      nonStreamingTimeout: "600",
    },
  },
];

const RECOMMENDED_DEFAULT = SCENARIO_PRESETS[0].values;

const QUICK_RETRIES = ["0", "1", "3", "5"] as const;
const QUICK_RETRY_INTERVAL = ["0", "3", "10", "30"] as const;
const QUICK_FIRST_BYTE = ["20", "45", "60", "120"] as const;
const QUICK_IDLE = ["0", "60", "120", "300"] as const;
const QUICK_NON_STREAMING = ["180", "300", "600", "1200"] as const;

function matchesPreset(
  form: FailoverFormValues,
  preset: ScenarioPreset["values"],
): boolean {
  return (
    form.strategy === preset.strategy &&
    form.maxRetries === preset.maxRetries &&
    form.maxRetryInterval === preset.maxRetryInterval &&
    form.streamingFirstByteTimeout === preset.streamingFirstByteTimeout &&
    form.streamingIdleTimeout === preset.streamingIdleTimeout &&
    form.nonStreamingTimeout === preset.nonStreamingTimeout
  );
}

function QuickChips({
  options,
  value,
  suffix = "",
  zeroLabel,
  disabled,
  onSelect,
}: {
  options: readonly string[];
  value: string;
  suffix?: string;
  zeroLabel?: string;
  disabled?: boolean;
  onSelect: (val: string) => void;
}) {
  return (
    <div className="flex flex-wrap gap-1.5">
      {options.map((option) => {
        const active = value.trim() === option;
        return (
          <button
            key={option}
            type="button"
            disabled={disabled}
            onClick={() => onSelect(option)}
            className={cn(
              "rounded-control border px-2 py-0.5 text-caption transition-colors",
              active
                ? "border-fg-1 bg-fg-1 text-app font-medium"
                : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
              disabled && "opacity-50 pointer-events-none",
            )}
          >
            {option === "0" && zeroLabel ? zeroLabel : `${option}${suffix}`}
          </button>
        );
      })}
    </div>
  );
}

export function AutoFailoverConfigPanel({
  appType,
  disabled = false,
}: AutoFailoverConfigPanelProps) {
  const { t } = useTranslation();
  const { data: config, isLoading, error } = useAppProxyConfig(appType);
  const { data: cpaPolicy } = useCpaRoutingPolicy(appType);
  const updateConfig = useUpdateAppProxyConfig();
  const updateCpaPolicy = useSetCpaRoutingPolicy();

  // 使用字符串状态以支持完全清空数字输入框
  const [formData, setFormData] = useState<FailoverFormValues>({
    autoFailoverEnabled: false,
    ...RECOMMENDED_DEFAULT,
  });
  const [detailsOpen, setDetailsOpen] = useState(false);

  useEffect(() => {
    if (config) {
      setFormData((prev) => ({
        ...prev,
        autoFailoverEnabled: config.autoFailoverEnabled,
        maxRetries: String(config.maxRetries),
        streamingFirstByteTimeout: String(config.streamingFirstByteTimeout),
        streamingIdleTimeout: String(config.streamingIdleTimeout),
        nonStreamingTimeout: String(config.nonStreamingTimeout),
      }));
    }
  }, [config]);

  useEffect(() => {
    if (cpaPolicy) {
      setFormData((prev) => ({
        ...prev,
        strategy: cpaPolicy.strategy,
        maxRetryInterval: String(cpaPolicy.maxRetryInterval),
      }));
    }
  }, [cpaPolicy]);

  const handleSave = async () => {
    if (!config) return;
    const parseNum = (val: string) => {
      const trimmed = val.trim();
      if (!/^-?\d+$/.test(trimmed)) return NaN;
      return parseInt(trimmed, 10);
    };

    const ranges = {
      maxRetries: { min: 0, max: 10 },
      maxRetryInterval: { min: 0, max: 300 },
      streamingFirstByteTimeout: { min: 1, max: 120 },
      streamingIdleTimeout: { min: 0, max: 600 },
      nonStreamingTimeout: { min: 60, max: 1200 },
    };

    const raw = {
      maxRetries: parseNum(formData.maxRetries),
      maxRetryInterval: parseNum(formData.maxRetryInterval),
      streamingFirstByteTimeout: parseNum(formData.streamingFirstByteTimeout),
      streamingIdleTimeout: parseNum(formData.streamingIdleTimeout),
      nonStreamingTimeout: parseNum(formData.nonStreamingTimeout),
    };

    const errors: string[] = [];
    const checkRange = (
      value: number,
      range: { min: number; max: number },
      label: string,
    ) => {
      if (isNaN(value) || value < range.min || value > range.max) {
        errors.push(`${label}: ${range.min}-${range.max}`);
      }
    };

    checkRange(
      raw.maxRetries,
      ranges.maxRetries,
      t("proxy.autoFailover.maxRetries", "最大重试次数"),
    );
    checkRange(
      raw.maxRetryInterval,
      ranges.maxRetryInterval,
      t("cpaPolicy.maxRetryInterval"),
    );
    checkRange(
      raw.streamingFirstByteTimeout,
      ranges.streamingFirstByteTimeout,
      t("proxy.autoFailover.streamingFirstByte", "流式首字节超时"),
    );
    checkRange(
      raw.streamingIdleTimeout,
      ranges.streamingIdleTimeout,
      t("proxy.autoFailover.streamingIdle", "流式静默超时"),
    );
    checkRange(
      raw.nonStreamingTimeout,
      ranges.nonStreamingTimeout,
      t("proxy.autoFailover.nonStreaming", "非流式超时"),
    );

    if (errors.length > 0) {
      setDetailsOpen(true);
      toast.error(
        t("proxy.autoFailover.validationFailed", {
          fields: errors.join("; "),
          defaultValue: `以下字段超出有效范围: ${errors.join("; ")}`,
        }),
      );
      return;
    }

    try {
      await updateConfig.mutateAsync({
        ...config,
        appType,
        autoFailoverEnabled: formData.autoFailoverEnabled,
        maxRetries: raw.maxRetries,
        streamingFirstByteTimeout: raw.streamingFirstByteTimeout,
        streamingIdleTimeout: raw.streamingIdleTimeout,
        nonStreamingTimeout: raw.nonStreamingTimeout,
      });
      await updateCpaPolicy.mutateAsync({
        appType,
        policy: {
          strategy: formData.strategy,
          maxRetryInterval: raw.maxRetryInterval,
        },
      });
      toast.success(
        t("proxy.autoFailover.configSaved", "自动故障转移配置已保存"),
        { closeButton: true },
      );
    } catch (e) {
      toast.error(
        t("proxy.autoFailover.configSaveFailed", "保存失败") + ":" + String(e),
      );
    }
  };

  const handleRestoreRecommended = () => {
    setFormData((prev) => ({
      ...prev,
      ...RECOMMENDED_DEFAULT,
    }));
  };

  const handleReset = () => {
    if (config) {
      setFormData({
        autoFailoverEnabled: config.autoFailoverEnabled,
        maxRetries: String(config.maxRetries),
        maxRetryInterval: String(cpaPolicy?.maxRetryInterval ?? 0),
        strategy: cpaPolicy?.strategy ?? "fill-first",
        streamingFirstByteTimeout: String(config.streamingFirstByteTimeout),
        streamingIdleTimeout: String(config.streamingIdleTimeout),
        nonStreamingTimeout: String(config.nonStreamingTimeout),
      });
    }
  };

  if (isLoading) {
    return (
      <div className="flex items-center justify-center p-4">
        <Loader2 className="h-6 w-6 animate-spin text-fg-2" />
      </div>
    );
  }

  const saving = updateConfig.isPending || updateCpaPolicy.isPending;
  const isDisabled = disabled || saving;
  const activeScenario = SCENARIO_PRESETS.find((preset) =>
    matchesPreset(formData, preset.values),
  )?.id;

  const detailsSummary = t("proxy.autoFailover.detailsSummary", {
    retries: formData.maxRetries,
    firstByte: formData.streamingFirstByteTimeout,
    idle: formData.streamingIdleTimeout,
  });

  return (
    <div className="border-0 rounded-none shadow-none bg-transparent">
      <div className="space-y-4">
        {error && (
          <Alert variant="destructive">
            <AlertDescription>{String(error)}</AlertDescription>
          </Alert>
        )}

        <Alert className="border-border-strong bg-subtle">
          <Info className="h-4 w-4" />
          <AlertDescription className="text-sm">
            {t(
              "proxy.autoFailover.info",
              "启用自动故障转移后，CPA 按队列优先级尝试可用供应商。重试只发生在响应开始前；聚合模式始终使用选中的供应商。",
            )}
          </AlertDescription>
        </Alert>

        {/* 场景预设卡 */}
        <div className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <Label className="text-sm font-medium">
              {t("proxy.autoFailover.scenariosTitle")}
            </Label>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={isDisabled}
              onClick={handleRestoreRecommended}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              {t("proxy.autoFailover.restoreRecommended")}
            </Button>
          </div>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {SCENARIO_PRESETS.map((preset) => {
              const selected = activeScenario === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  disabled={isDisabled}
                  aria-pressed={selected}
                  onClick={() =>
                    setFormData((prev) => ({ ...prev, ...preset.values }))
                  }
                  className={cn(
                    "flex flex-col items-start gap-1 rounded-panel border px-3.5 py-2.5 text-start transition-colors",
                    selected
                      ? "border-fg-1 bg-selected"
                      : "border-border bg-surface hover:bg-subtle",
                    isDisabled && "opacity-50 pointer-events-none",
                  )}
                >
                  <span className="text-body font-medium text-fg-1">
                    {t(`proxy.autoFailover.scenarios.${preset.id}.title`)}
                  </span>
                  <span className="text-caption text-fg-2">
                    {t(`proxy.autoFailover.scenarios.${preset.id}.desc`)}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        {/* 调度策略 */}
        <div className="space-y-2 rounded-lg border border-border bg-subtle p-4">
          <Label>{t("cpaPolicy.strategy")}</Label>
          <div>
            <SegmentedControl
              size="sm"
              aria-label={t("cpaPolicy.strategy")}
              value={formData.strategy}
              onValueChange={(value) =>
                setFormData({
                  ...formData,
                  strategy: value as CpaRoutingStrategy,
                })
              }
              items={[
                {
                  value: "fill-first",
                  label: t("cpaPolicy.strategyFillFirst"),
                  disabled: isDisabled,
                },
                {
                  value: "round-robin",
                  label: t("cpaPolicy.strategyRoundRobin"),
                  disabled: isDisabled,
                },
              ]}
            />
          </div>
          <p className="text-xs text-fg-2">{t("cpaPolicy.strategyHint")}</p>
        </div>

        {/* 细碎重试与超时参数（默认折叠） */}
        <Collapsible
          open={detailsOpen}
          onOpenChange={setDetailsOpen}
          className="rounded-lg border border-border bg-subtle px-4 py-3"
        >
          <CollapsibleTrigger asChild>
            <Button
              type="button"
              variant={null}
              size="sm"
              className="h-8 w-full justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
            >
              <span className="flex items-center gap-1.5">
                {detailsOpen ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronRight className="h-4 w-4" />
                )}
                {t("proxy.autoFailover.advancedNumericToggle")}
              </span>
              {!detailsOpen && (
                <span className="truncate font-normal text-caption text-fg-3">
                  {detailsSummary}
                </span>
              )}
            </Button>
          </CollapsibleTrigger>

          <CollapsibleContent className="space-y-4 pt-3">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-2">
                <Label htmlFor={`maxRetries-${appType}`}>
                  {t("proxy.autoFailover.maxRetries", "最大重试次数")}
                </Label>
                <QuickChips
                  options={QUICK_RETRIES}
                  value={formData.maxRetries}
                  disabled={isDisabled}
                  onSelect={(val) =>
                    setFormData({ ...formData, maxRetries: val })
                  }
                />
                <Input
                  id={`maxRetries-${appType}`}
                  type="number"
                  min="0"
                  max="10"
                  value={formData.maxRetries}
                  onChange={(e) =>
                    setFormData({ ...formData, maxRetries: e.target.value })
                  }
                  disabled={isDisabled}
                />
                <p className="text-xs text-fg-2">
                  {t(
                    "proxy.autoFailover.maxRetriesHint",
                    "请求失败时的重试次数（0-10）",
                  )}
                </p>
              </div>

              <div className="space-y-2">
                <Label htmlFor={`maxRetryInterval-${appType}`}>
                  {t("cpaPolicy.maxRetryInterval")}
                </Label>
                <QuickChips
                  options={QUICK_RETRY_INTERVAL}
                  value={formData.maxRetryInterval}
                  suffix="s"
                  zeroLabel={t("proxy.autoFailover.chipImmediate")}
                  disabled={isDisabled}
                  onSelect={(val) =>
                    setFormData({ ...formData, maxRetryInterval: val })
                  }
                />
                <Input
                  id={`maxRetryInterval-${appType}`}
                  type="number"
                  min="0"
                  max="300"
                  value={formData.maxRetryInterval}
                  onChange={(e) =>
                    setFormData({
                      ...formData,
                      maxRetryInterval: e.target.value,
                    })
                  }
                  disabled={isDisabled}
                />
                <p className="text-xs text-fg-2">
                  {t("cpaPolicy.maxRetryIntervalHint")}
                </p>
              </div>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-3 gap-4 border-t border-border pt-4">
              <div className="space-y-2">
                <Label htmlFor={`streamingFirstByte-${appType}`}>
                  {t(
                    "proxy.autoFailover.streamingFirstByte",
                    "流式首字节超时（秒）",
                  )}
                </Label>
                <QuickChips
                  options={QUICK_FIRST_BYTE}
                  value={formData.streamingFirstByteTimeout}
                  suffix="s"
                  disabled={isDisabled}
                  onSelect={(val) =>
                    setFormData({
                      ...formData,
                      streamingFirstByteTimeout: val,
                    })
                  }
                />
                <Input
                  id={`streamingFirstByte-${appType}`}
                  type="number"
                  min="1"
                  max="120"
                  value={formData.streamingFirstByteTimeout}
                  onChange={(e) =>
                    setFormData({
                      ...formData,
                      streamingFirstByteTimeout: e.target.value,
                    })
                  }
                  disabled={isDisabled}
                />
                <p className="text-xs text-fg-2">
                  {t(
                    "proxy.autoFailover.streamingFirstByteHint",
                    "等待首个数据块的最大时间，范围 1-120 秒，默认 60 秒",
                  )}
                </p>
              </div>

              <div className="space-y-2">
                <Label htmlFor={`streamingIdle-${appType}`}>
                  {t("proxy.autoFailover.streamingIdle", "流式静默超时（秒）")}
                </Label>
                <QuickChips
                  options={QUICK_IDLE}
                  value={formData.streamingIdleTimeout}
                  suffix="s"
                  zeroLabel={t("proxy.autoFailover.chipDisabled")}
                  disabled={isDisabled}
                  onSelect={(val) =>
                    setFormData({ ...formData, streamingIdleTimeout: val })
                  }
                />
                <Input
                  id={`streamingIdle-${appType}`}
                  type="number"
                  min="0"
                  max="600"
                  value={formData.streamingIdleTimeout}
                  onChange={(e) =>
                    setFormData({
                      ...formData,
                      streamingIdleTimeout: e.target.value,
                    })
                  }
                  disabled={isDisabled}
                />
                <p className="text-xs text-fg-2">
                  {t(
                    "proxy.autoFailover.streamingIdleHint",
                    "数据块之间的最大间隔，范围 60-600 秒，填 0 禁用（防止中途卡住）",
                  )}
                </p>
              </div>

              <div className="space-y-2">
                <Label htmlFor={`nonStreaming-${appType}`}>
                  {t("proxy.autoFailover.nonStreaming", "非流式超时（秒）")}
                </Label>
                <QuickChips
                  options={QUICK_NON_STREAMING}
                  value={formData.nonStreamingTimeout}
                  suffix="s"
                  disabled={isDisabled}
                  onSelect={(val) =>
                    setFormData({ ...formData, nonStreamingTimeout: val })
                  }
                />
                <Input
                  id={`nonStreaming-${appType}`}
                  type="number"
                  min="60"
                  max="1200"
                  value={formData.nonStreamingTimeout}
                  onChange={(e) =>
                    setFormData({
                      ...formData,
                      nonStreamingTimeout: e.target.value,
                    })
                  }
                  disabled={isDisabled}
                />
                <p className="text-xs text-fg-2">
                  {t(
                    "proxy.autoFailover.nonStreamingHint",
                    "非流式请求的总超时时间，范围 60-1200 秒，默认 600 秒（10 分钟）",
                  )}
                </p>
              </div>
            </div>
          </CollapsibleContent>
        </Collapsible>

        {/* 操作按钮 */}
        <div className="flex justify-end gap-2 pt-2">
          <Button
            variant="neutral"
            size="regular"
            onClick={handleReset}
            disabled={isDisabled}
          >
            {t("common.reset", "重置")}
          </Button>
          <Button
            variant="solid"
            size="regular"
            onClick={handleSave}
            disabled={isDisabled}
          >
            {saving ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" />
                {t("common.saving", "保存中...")}
              </>
            ) : (
              <>
                <Save className="h-4 w-4" />
                {t("common.save", "保存")}
              </>
            )}
          </Button>
        </div>
      </div>
    </div>
  );
}
