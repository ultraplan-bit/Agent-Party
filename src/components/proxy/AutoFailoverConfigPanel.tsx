import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Save, Loader2, Info } from "lucide-react";
import { toast } from "@/lib/toast";
import { useAppProxyConfig, useUpdateAppProxyConfig } from "@/lib/query/proxy";
import {
  useCpaRoutingPolicy,
  useSetCpaRoutingPolicy,
} from "@/lib/query/cpa";
import type { CpaRoutingStrategy } from "@/lib/api/cpa";

export interface AutoFailoverConfigPanelProps {
  appType: string;
  disabled?: boolean;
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
  const [formData, setFormData] = useState({
    autoFailoverEnabled: false,
    maxRetries: "3",
    maxRetryInterval: "0",
    strategy: "fill-first" as CpaRoutingStrategy,
    streamingFirstByteTimeout: "60",
    streamingIdleTimeout: "120",
    nonStreamingTimeout: "600",
  });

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

        {/* CPA 路由调度与重试配置 */}
        <div className="space-y-4 rounded-lg border border-white/10 bg-subtle p-4">
          <h4 className="text-sm font-semibold">
            {t("proxy.autoFailover.retrySettings", "重试与超时设置")}
          </h4>

          <div className="space-y-2">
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
                  },
                  {
                    value: "round-robin",
                    label: t("cpaPolicy.strategyRoundRobin"),
                  },
                ]}
              />
            </div>
            <p className="text-xs text-fg-2">{t("cpaPolicy.strategyHint")}</p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="space-y-2">
              <Label htmlFor={`maxRetries-${appType}`}>
                {t("proxy.autoFailover.maxRetries", "最大重试次数")}
              </Label>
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
              <Input
                id={`maxRetryInterval-${appType}`}
                type="number"
                min="0"
                max="300"
                value={formData.maxRetryInterval}
                onChange={(e) =>
                  setFormData({ ...formData, maxRetryInterval: e.target.value })
                }
                disabled={isDisabled}
              />
              <p className="text-xs text-fg-2">
                {t("cpaPolicy.maxRetryIntervalHint")}
              </p>
            </div>
          </div>
        </div>

        {/* 超时配置 */}
        <div className="space-y-4 rounded-lg border border-white/10 bg-subtle p-4">
          <h4 className="text-sm font-semibold">
            {t("proxy.autoFailover.timeoutSettings", "超时配置")}
          </h4>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div className="space-y-2">
              <Label htmlFor={`streamingFirstByte-${appType}`}>
                {t(
                  "proxy.autoFailover.streamingFirstByte",
                  "流式首字节超时（秒）",
                )}
              </Label>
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
        </div>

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
