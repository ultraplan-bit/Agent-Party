import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import {
  Activity,
  Fingerprint,
  Globe,
  Image as ImageIcon,
  Loader2,
  Lock,
  Plus,
  Puzzle,
  RefreshCw,
  RotateCcw,
  Save,
  Server,
  Shield,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import type {
  CpaDisableImageGenerationMode,
  CpaPayloadConfig,
  CpaPluginStoreAuthApplyTo,
  CpaPluginStoreAuthType,
} from "@/lib/api/cpa";
import { useCpaFullConfig, usePatchCpaConfig } from "@/lib/query/cpa";
import { useUnsavedChangesTracker } from "@/lib/unsavedChanges";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { Switch } from "@/components/ui/switch";
import { Checkbox } from "@/components/ui/checkbox";
import { Badge } from "@/components/ui/badge";
import { DirtySaveBar } from "@/components/ui/dirty-save-bar";
import { EmptyState } from "@/components/ui/empty-state";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "./SettingsLayout";
import { CpaPayloadRulesEditor } from "./CpaPayloadRulesEditor";
import {
  buildCpaVisualConfigPatch,
  parseCpaVisualConfig,
  PLUGIN_STORE_AUTH_APPLY_TO,
  PLUGIN_STORE_AUTH_TYPES,
  validateCpaVisualConfig,
  type CpaSecretKeyAction,
  type CpaVisualConfigDraft,
  type PluginStoreAuthRuleDraft,
} from "./cpaVisualConfigModel";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export interface CpaVisualConfigPanelProps {
  residentRunning: boolean;
  isRemoteMode: boolean;
  onOpenLogs?: () => void;
}

type SectionId =
  | "network"
  | "server"
  | "management"
  | "observability"
  | "oauth"
  | "plugins"
  | "multimedia"
  | "headers"
  | "payload";

function asRecord(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : {};
}

export function CpaVisualConfigPanel({
  residentRunning,
  isRemoteMode,
  onOpenLogs,
}: CpaVisualConfigPanelProps) {
  const { t } = useTranslation();
  const fullConfigQuery = useCpaFullConfig(residentRunning);
  const patchConfig = usePatchCpaConfig();

  const baseline = useMemo(
    () => parseCpaVisualConfig(fullConfigQuery.data?.config),
    [fullConfigQuery.data?.config],
  );

  const [draft, setDraft] = useState<CpaVisualConfigDraft>(baseline);
  const [hasEdits, setHasEdits] = useState(false);

  const scrollBodyRef = useRef<HTMLDivElement>(null);
  const sectionRefs = useRef<Partial<Record<SectionId, HTMLDivElement | null>>>(
    {},
  );

  useEffect(() => {
    if (!hasEdits) {
      setDraft(baseline);
    }
  }, [baseline, hasEdits]);

  const patch = useMemo(
    () => buildCpaVisualConfigPatch(baseline, draft, { isRemoteMode }),
    [baseline, draft, isRemoteMode],
  );
  const isDirty = Object.keys(patch).length > 0;
  const validationErrors = useMemo(
    () => validateCpaVisualConfig(draft),
    [draft],
  );
  const hasValidationErrors = Object.keys(validationErrors).length > 0;

  const unsavedHandlers = useUnsavedChangesTracker(isDirty);

  const updateField = <K extends keyof CpaVisualConfigDraft>(
    key: K,
    value: CpaVisualConfigDraft[K],
  ) => {
    setDraft((prev) => ({ ...prev, [key]: value }));
    setHasEdits(true);
  };

  const handleReset = () => {
    setDraft(baseline);
    setHasEdits(false);
  };

  const handleSave = async () => {
    if (!isDirty || hasValidationErrors) return;
    try {
      await patchConfig.mutateAsync(patch);
      setHasEdits(false);
      toast.success(
        t("cpaVisualConfig.saved", { defaultValue: "CPA 可视化配置已保存" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const scrollToSection = (id: SectionId) => {
    const container = scrollBodyRef.current;
    const target = sectionRefs.current[id];
    if (!container || !target) return;
    const containerRect = container.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    const paddingTop =
      Number.parseFloat(getComputedStyle(container).paddingTop) || 0;
    const top = Math.max(
      0,
      container.scrollTop + (targetRect.top - containerRect.top) - paddingTop,
    );
    if (typeof container.scrollTo === "function") {
      container.scrollTo({ top, behavior: "smooth" });
    } else {
      container.scrollTop = top;
    }
  };

  const payloadConfig = asRecord(
    asRecord(fullConfigQuery.data?.config?.requests).payload,
  ) as CpaPayloadConfig;

  const quickJumpItems: Array<{
    id: SectionId;
    label: string;
    icon: typeof Globe;
  }> = [
    {
      id: "network",
      label: t("cpaVisualConfig.nav.network", { defaultValue: "网络代理" }),
      icon: Globe,
    },
    {
      id: "server",
      label: t("cpaVisualConfig.nav.server", { defaultValue: "服务器与 TLS" }),
      icon: Server,
    },
    {
      id: "management",
      label: t("cpaVisualConfig.nav.management", { defaultValue: "管理面板" }),
      icon: Shield,
    },
    {
      id: "observability",
      label: t("cpaVisualConfig.nav.observability", {
        defaultValue: "可观测性与 pprof",
      }),
      icon: Activity,
    },
    {
      id: "oauth",
      label: t("cpaVisualConfig.nav.oauth", {
        defaultValue: "OAuth 与额度回退",
      }),
      icon: Lock,
    },
    {
      id: "plugins",
      label: t("cpaVisualConfig.nav.plugins", {
        defaultValue: "插件与商店鉴权",
      }),
      icon: Puzzle,
    },
    {
      id: "multimedia",
      label: t("cpaVisualConfig.nav.multimedia", { defaultValue: "多媒体" }),
      icon: ImageIcon,
    },
    {
      id: "headers",
      label: t("cpaVisualConfig.nav.headers", {
        defaultValue: "请求头与指纹伪装",
      }),
      icon: Fingerprint,
    },
    {
      id: "payload",
      label: t("cpaVisualConfig.nav.payload", { defaultValue: "Payload 规则" }),
      icon: SlidersHorizontal,
    },
  ];

  if (!residentRunning) {
    return (
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "flex flex-1 pb-5 pt-4")}>
        <EmptyState
          variant="dashed"
          icon={<Server className="h-5 w-5" strokeWidth={1.6} />}
          title={t("cpaAuth.residentNotRunning", { defaultValue: "CPA 未运行" })}
          className="flex-1"
        />
      </div>
    );
  }

  return (
    <div
      className="relative flex min-h-0 flex-1 flex-col overflow-hidden"
      {...unsavedHandlers}
    >
      {/* Sticky Quick Jump & Action Toolbar */}
      <div className="shrink-0 border-b border-border bg-surface/90 py-2.5 backdrop-blur-sm">
        <div
          className={cn(
            WORKSPACE_CONTAINER_CLASS,
            "flex flex-wrap items-center justify-between gap-2",
          )}
        >
          <div className="flex flex-wrap items-center gap-1">
            {quickJumpItems.map((item) => {
              const Icon = item.icon;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => scrollToSection(item.id)}
                  className="inline-flex items-center gap-1 rounded-control px-2 py-1 text-[11px] font-medium text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
                >
                  <Icon className="h-3 w-3" />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </div>

          <div className="flex items-center gap-2">
            {isDirty && (
              <Badge variant="secondary" className="text-[10px]">
                {t("cpaConfigEditor.modified", { defaultValue: "已修改" })}
              </Badge>
            )}
            {isDirty && (
              <Button
                variant="ghost"
                size="compact"
                type="button"
                disabled={patchConfig.isPending}
                onClick={handleReset}
              >
                <RotateCcw className="h-3.5 w-3.5" />
                {t("common.reset", { defaultValue: "还原" })}
              </Button>
            )}
            <Button
              variant="ghost"
              size="compact"
              type="button"
              disabled={fullConfigQuery.isFetching}
              onClick={() => {
                setHasEdits(false);
                void fullConfigQuery.refetch();
              }}
            >
              {fullConfigQuery.isFetching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              {t("common.refresh")}
            </Button>
            <Button
              variant="solid"
              size="compact"
              type="button"
              disabled={
                !isDirty || hasValidationErrors || patchConfig.isPending
              }
              onClick={() => void handleSave()}
            >
              {patchConfig.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Save className="h-3.5 w-3.5" />
              )}
              {t("common.save")}
            </Button>
          </div>
        </div>
      </div>

      {/* Scrollable Sections Body */}
      <div
        ref={scrollBodyRef}
        className="min-h-0 flex-1 overflow-y-auto scroll-stable py-5"
      >
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-6 pb-8")}>
          {/* 1. Network & Requests */}
          <div
            ref={(el) => {
              sectionRefs.current.network = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.network", {
                defaultValue: "网络与代理（requests）",
              })}
            >
              <SettingsCard>
                <SettingsRow
                  label={t("cpaVisualConfig.proxyUrl", {
                    defaultValue: "CPA 全局上游代理（requests.proxy-url）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.proxyUrl", {
                      defaultValue: "CPA 全局上游代理（requests.proxy-url）",
                    }),
                    body: t("cpaVisualConfig.proxyUrlHint", {
                      defaultValue:
                        "支持 http:// / https:// / socks5:// 代理，留空表示直连。单凭据或单分组配置的 proxy-url 会优先覆盖此项。",
                    }),
                  }}
                  control={
                    <div className="flex items-center gap-1.5">
                      <Input
                        value={draft.proxyUrl}
                        onChange={(e) =>
                          updateField("proxyUrl", e.target.value)
                        }
                        placeholder="socks5://127.0.0.1:1080"
                        className="h-8 w-64 font-mono text-xs"
                      />
                      {draft.proxyUrl && (
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          onClick={() => updateField("proxyUrl", "")}
                        >
                          {t("common.clear", { defaultValue: "清空" })}
                        </Button>
                      )}
                    </div>
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.passthroughHeaders", {
                    defaultValue:
                      "透传上游响应头（requests.passthrough-headers）",
                  })}
                  help={{
                    title: t("cpaAdvanced.passthroughHeaders", {
                      defaultValue:
                        "透传上游响应头（requests.passthrough-headers）",
                    }),
                    body: t("cpaVisualConfig.passthroughHeadersHint", {
                      defaultValue:
                        "将上游模型服务返回的非敏感响应头直接透传给下游客户端。",
                    }),
                  }}
                  checked={draft.passthroughHeaders}
                  onCheckedChange={(v) => updateField("passthroughHeaders", v)}
                />
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 2. Server & TLS */}
          <div
            ref={(el) => {
              sectionRefs.current.server = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.server", {
                defaultValue: "服务器与 TLS（server）",
              })}
            >
              <SettingsCard>
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.commercialMode", {
                    defaultValue: "商业 / 高并发模式（server.commercial-mode）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.commercialMode", {
                      defaultValue:
                        "商业 / 高并发模式（server.commercial-mode）",
                    }),
                    body: t("cpaVisualConfig.commercialModeHint", {
                      defaultValue:
                        "关闭高开销非必要请求中间件以降低高并发场景下的内存占用（修改后通常需重启 CPA 生效）。",
                    }),
                  }}
                  checked={draft.commercialMode}
                  onCheckedChange={(v) => updateField("commercialMode", v)}
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.tlsEnable", {
                    defaultValue: "启用 HTTPS / TLS（server.tls.enable）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.tlsEnable", {
                      defaultValue: "启用 HTTPS / TLS（server.tls.enable）",
                    }),
                    body: t("cpaVisualConfig.tlsEnableHint", {
                      defaultValue:
                        "为 CPA 监听端口启用 TLS 加密；需同步填写有效证书与私钥路径并重启 CPA。",
                    }),
                  }}
                  checked={draft.tlsEnable}
                  onCheckedChange={(v) => updateField("tlsEnable", v)}
                />
                {draft.tlsEnable && (
                  <>
                    <SettingsRow
                      label={t("cpaVisualConfig.tlsCert", {
                        defaultValue: "TLS 证书路径（server.tls.cert）",
                      })}
                      control={
                        <Input
                          value={draft.tlsCert}
                          onChange={(e) =>
                            updateField("tlsCert", e.target.value)
                          }
                          placeholder="/path/to/fullchain.pem"
                          className="h-8 w-72 font-mono text-xs"
                        />
                      }
                    />
                    <SettingsRow
                      label={t("cpaVisualConfig.tlsKey", {
                        defaultValue: "TLS 私钥路径（server.tls.key）",
                      })}
                      control={
                        <Input
                          value={draft.tlsKey}
                          onChange={(e) =>
                            updateField("tlsKey", e.target.value)
                          }
                          placeholder="/path/to/privkey.pem"
                          className="h-8 w-72 font-mono text-xs"
                        />
                      }
                    />
                  </>
                )}
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 3. Management & Control Panel */}
          <div
            ref={(el) => {
              sectionRefs.current.management = el;
            }}
          >
            <SettingsBlock
              title={
                <span className="inline-flex items-center gap-2">
                  <span>
                    {t("cpaVisualConfig.sections.management", {
                      defaultValue: "远程管理与控制面板（management）",
                    })}
                  </span>
                  {!isRemoteMode && (
                    <Badge
                      variant="outline"
                      className="text-[10px] font-normal"
                    >
                      {t("cpaVisualConfig.localReadOnlyBadge", {
                        defaultValue: "本地只读",
                      })}
                    </Badge>
                  )}
                </span>
              }
              help={
                !isRemoteMode
                  ? {
                      title: t("cpaVisualConfig.sections.management", {
                        defaultValue: "远程管理与控制面板（management）",
                      }),
                      body: t("cpaVisualConfig.localManagementLocked", {
                        defaultValue:
                          "本地内置 CPA 的管理接口与随机管理密钥由 Agent Party 自动托管（仅监听回环地址），此处为只读状态；连接远程 CPA v8 时可完整编辑。",
                      }),
                    }
                  : undefined
              }
            >
              <SettingsCard>
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.rmAllowRemote", {
                    defaultValue:
                      "允许远程访问管理接口（management.allow-remote）",
                  })}
                  checked={draft.rmAllowRemote}
                  disabled={!isRemoteMode}
                  onCheckedChange={(v) => updateField("rmAllowRemote", v)}
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.rmDisableControlPanel", {
                    defaultValue:
                      "禁用内置控制面板（management.disable-control-panel）",
                  })}
                  checked={draft.rmDisableControlPanel}
                  disabled={!isRemoteMode}
                  onCheckedChange={(v) =>
                    updateField("rmDisableControlPanel", v)
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.rmDisableAutoUpdatePanel", {
                    defaultValue:
                      "禁用控制面板自动更新（management.disable-auto-update-panel）",
                  })}
                  checked={draft.rmDisableAutoUpdatePanel}
                  disabled={!isRemoteMode}
                  onCheckedChange={(v) =>
                    updateField("rmDisableAutoUpdatePanel", v)
                  }
                />
                <SettingsRow
                  label={t("cpaVisualConfig.rmPanelRepo", {
                    defaultValue:
                      "控制面板仓库地址（management.panel-github-repository）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.rmPanelRepo", {
                      defaultValue:
                        "控制面板仓库地址（management.panel-github-repository）",
                    }),
                    body: t("cpaVisualConfig.rmPanelRepoHint", {
                      defaultValue:
                        "如设置为 https://github.com/cpamp-hq/cpamp 可直接使用 CPAMP Panel Lite。",
                    }),
                  }}
                  control={
                    <Input
                      value={draft.rmPanelRepo}
                      disabled={!isRemoteMode}
                      onChange={(e) =>
                        updateField("rmPanelRepo", e.target.value)
                      }
                      placeholder="https://github.com/cpamp-hq/cpamp"
                      className="h-8 w-72 font-mono text-xs"
                    />
                  }
                />
                {isRemoteMode && (
                  <SettingsRow
                    label={t("cpaVisualConfig.rmSecretKey", {
                      defaultValue: "远程管理密钥（management.secret-key）",
                    })}
                    help={{
                      title: t("cpaVisualConfig.rmSecretKey", {
                        defaultValue: "远程管理密钥（management.secret-key）",
                      }),
                      body: draft.rmSecretKeyConfigured
                        ? t("cpaVisualConfig.rmSecretKeyConfigured", {
                            defaultValue:
                              "当前已配置管理密钥。替换后请同步更新「路由与网关」中的远程管理密钥。",
                          })
                        : t("cpaVisualConfig.rmSecretKeyUnset", {
                            defaultValue: "当前未配置远程管理密钥。",
                          }),
                    }}
                    control={
                      <div className="flex flex-col items-end gap-2">
                        <SegmentedControl
                          size="sm"
                          aria-label="Management Secret Key Action"
                          value={draft.rmSecretKeyAction}
                          onValueChange={(v) =>
                            updateField(
                              "rmSecretKeyAction",
                              v as CpaSecretKeyAction,
                            )
                          }
                          items={[
                            {
                              value: "unchanged",
                              label: t("cpaVisualConfig.secretKeep", {
                                defaultValue: "保持不变",
                              }),
                            },
                            {
                              value: "replace",
                              label: t("cpaVisualConfig.secretReplace", {
                                defaultValue: "替换密钥",
                              }),
                            },
                            {
                              value: "clear",
                              label: t("cpaVisualConfig.secretClear", {
                                defaultValue: "清空",
                              }),
                            },
                          ]}
                        />
                        {draft.rmSecretKeyAction === "replace" && (
                          <div className="space-y-1">
                            <Input
                              type="password"
                              value={draft.rmSecretKey}
                              onChange={(e) =>
                                updateField("rmSecretKey", e.target.value)
                              }
                              placeholder={t("cpaVisualConfig.rmSecretKeyPlaceholder", {
                                defaultValue: "Enter a new management.secret-key",
                              })}
                              className="h-8 w-64 font-mono text-xs"
                            />
                            {validationErrors.rmSecretKey && (
                              <p className="text-[11px] text-danger-text">
                                {validationErrors.rmSecretKey}
                              </p>
                            )}
                          </div>
                        )}
                      </div>
                    }
                  />
                )}
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 4. Observability, Usage Queue & pprof */}
          <div
            ref={(el) => {
              sectionRefs.current.observability = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.observability", {
                defaultValue: "可观测性、用量队列与 pprof（observability）",
              })}
              actions={
                onOpenLogs ? (
                  <Button
                    variant="ghost"
                    size="compact"
                    type="button"
                    onClick={onOpenLogs}
                  >
                    {t("cpaVisualConfig.openLogsTab", {
                      defaultValue: "前往日志与诊断",
                    })}
                  </Button>
                ) : null
              }
            >
              <SettingsCard>
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.usageStatsEnabled", {
                    defaultValue:
                      "启用 CPA 用量统计（observability.usage.usage-statistics-enabled）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.usageStatsEnabled", {
                      defaultValue:
                        "启用 CPA 用量统计（observability.usage.usage-statistics-enabled）",
                    }),
                    body: t("cpaVisualConfig.usageStatsEnabledHint", {
                      defaultValue:
                        "记录请求 token 与耗时统计，本地模式需保持开启以驱动本机 SQLite 用量报表。",
                    }),
                  }}
                  checked={draft.usageStatisticsEnabled}
                  onCheckedChange={(v) =>
                    updateField("usageStatisticsEnabled", v)
                  }
                />
                <SettingsRow
                  label={t("cpaVisualConfig.redisRetention", {
                    defaultValue:
                      "用量队列保留时长（redis-usage-queue-retention-seconds，秒）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.redisRetention", {
                      defaultValue:
                        "用量队列保留时长（redis-usage-queue-retention-seconds，秒）",
                    }),
                    body: t("cpaVisualConfig.redisRetentionHint", {
                      defaultValue:
                        "CPA 内存/Redis 用量事件队列保留窗口，默认 300 秒（0 使用默认值）。",
                    }),
                  }}
                  control={
                    <div className="space-y-1 text-end">
                      <Input
                        type="number"
                        min={0}
                        value={draft.redisUsageQueueRetentionSeconds}
                        onChange={(e) =>
                          updateField(
                            "redisUsageQueueRetentionSeconds",
                            e.target.value,
                          )
                        }
                        placeholder="300"
                        className="h-8 w-28 font-mono text-xs"
                      />
                      {validationErrors.redisUsageQueueRetentionSeconds && (
                        <p className="text-[11px] text-danger-text">
                          {validationErrors.redisUsageQueueRetentionSeconds}
                        </p>
                      )}
                    </div>
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.pprofEnable", {
                    defaultValue:
                      "启用 Go pprof 性能分析（observability.pprof.enable）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.pprofEnable", {
                      defaultValue:
                        "启用 Go pprof 性能分析（observability.pprof.enable）",
                    }),
                    body: t("cpaVisualConfig.pprofEnableHint", {
                      defaultValue:
                        "仅在排查内存/CPU 热点时开启，避免向公网暴露 pprof 地址。",
                    }),
                  }}
                  checked={draft.pprofEnable}
                  onCheckedChange={(v) => updateField("pprofEnable", v)}
                />
                {draft.pprofEnable && (
                  <SettingsRow
                    label={t("cpaVisualConfig.pprofAddr", {
                      defaultValue:
                        "pprof 监听地址（observability.pprof.addr）",
                    })}
                    control={
                      <Input
                        value={draft.pprofAddr}
                        onChange={(e) =>
                          updateField("pprofAddr", e.target.value)
                        }
                        placeholder="127.0.0.1:8316"
                        className="h-8 w-48 font-mono text-xs"
                      />
                    }
                  />
                )}
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 5. OAuth, Refresh Workers & Quota Fallback */}
          <div
            ref={(el) => {
              sectionRefs.current.oauth = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.oauth", {
                defaultValue:
                  "OAuth 认证、并发与额度回退（oauth & quota-exceeded）",
              })}
            >
              <SettingsCard>
                <SettingsRow
                  label={t("cpaVisualConfig.authDir", {
                    defaultValue: "OAuth 凭据存储目录（oauth.auth-dir）",
                  })}
                  help={
                    !isRemoteMode
                      ? {
                          title: t("cpaVisualConfig.authDir", {
                            defaultValue:
                              "OAuth 凭据存储目录（oauth.auth-dir）",
                          }),
                          body: t("cpaVisualConfig.managedLocalDir", {
                            defaultValue:
                              "本地内置模式下由 Agent Party 自动托管目录路径",
                          }),
                        }
                      : undefined
                  }
                  control={
                    <Input
                      value={draft.authDir}
                      disabled={!isRemoteMode}
                      onChange={(e) => updateField("authDir", e.target.value)}
                      placeholder="~/.cli-proxy-api"
                      className="h-8 w-72 font-mono text-xs"
                    />
                  }
                />
                <SettingsRow
                  label={t("cpaVisualConfig.authAutoRefreshWorkers", {
                    defaultValue:
                      "OAuth 自动刷新并发 Worker 数（oauth.auth-auto-refresh-workers）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.authAutoRefreshWorkers", {
                      defaultValue:
                        "OAuth 自动刷新并发 Worker 数（oauth.auth-auto-refresh-workers）",
                    }),
                    body: t("cpaVisualConfig.authAutoRefreshWorkersHint", {
                      defaultValue:
                        "多账号池场景下控制后台并发刷新 OAuth Token 的协程数（0 使用默认）。",
                    }),
                  }}
                  control={
                    <div className="space-y-1 text-end">
                      <Input
                        type="number"
                        min={0}
                        value={draft.authAutoRefreshWorkers}
                        onChange={(e) =>
                          updateField("authAutoRefreshWorkers", e.target.value)
                        }
                        placeholder="0"
                        className="h-8 w-24 font-mono text-xs"
                      />
                      {validationErrors.authAutoRefreshWorkers && (
                        <p className="text-[11px] text-danger-text">
                          {validationErrors.authAutoRefreshWorkers}
                        </p>
                      )}
                    </div>
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.wsAuth", {
                    defaultValue:
                      "AI Studio WebSocket 鉴权（oauth.providers.aistudio.ws-auth）",
                  })}
                  checked={draft.wsAuth}
                  onCheckedChange={(v) => updateField("wsAuth", v)}
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.quotaSwitchProject", {
                    defaultValue:
                      "额度超限时自动切换项目（quota-exceeded.switch-project）",
                  })}
                  checked={draft.quotaSwitchProject}
                  onCheckedChange={(v) => updateField("quotaSwitchProject", v)}
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.quotaSwitchPreviewModel", {
                    defaultValue:
                      "额度超限时回退预览模型（quota-exceeded.switch-preview-model）",
                  })}
                  checked={draft.quotaSwitchPreviewModel}
                  onCheckedChange={(v) =>
                    updateField("quotaSwitchPreviewModel", v)
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.antigravityCredits", {
                    defaultValue:
                      "Antigravity Credits 额度回退（antigravity-credits）",
                  })}
                  checked={draft.quotaAntigravityCredits}
                  onCheckedChange={(v) =>
                    updateField("quotaAntigravityCredits", v)
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.agSignatureCache", {
                    defaultValue:
                      "Antigravity 签名缓存（signature-cache-enabled）",
                  })}
                  checked={draft.agSignatureCache}
                  onCheckedChange={(v) => updateField("agSignatureCache", v)}
                />
                <SettingsSwitchRow
                  label={t("cpaAdvanced.agSignatureBypassStrict", {
                    defaultValue:
                      "Antigravity 严格签名跳过（signature-bypass-strict）",
                  })}
                  checked={draft.agSignatureBypassStrict}
                  onCheckedChange={(v) =>
                    updateField("agSignatureBypassStrict", v)
                  }
                />
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 6. Plugins & Plugin Store Auth */}
          <div
            ref={(el) => {
              sectionRefs.current.plugins = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.plugins", {
                defaultValue: "插件引擎与商店鉴权（plugins）",
              })}
            >
              <SettingsCard>
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.pluginsEnabled", {
                    defaultValue: "启用 CPA 插件引擎（plugins.enabled）",
                  })}
                  checked={draft.pluginsEnabled}
                  onCheckedChange={(v) => updateField("pluginsEnabled", v)}
                />
                <SettingsRow
                  label={t("cpaVisualConfig.pluginsDir", {
                    defaultValue: "插件目录（plugins.dir）",
                  })}
                  control={
                    <Input
                      value={draft.pluginsDir}
                      disabled={!isRemoteMode}
                      onChange={(e) =>
                        updateField("pluginsDir", e.target.value)
                      }
                      placeholder="./plugins"
                      className="h-8 w-72 font-mono text-xs"
                    />
                  }
                />
                <div className="space-y-1.5 border-t border-border px-4 py-3">
                  <div className="text-caption font-medium text-fg-1">
                    {t("cpaVisualConfig.pluginStoreSources", {
                      defaultValue:
                        "插件商店源列表（plugins.store-sources，每行一个 URL）",
                    })}
                  </div>
                  <Textarea
                    value={draft.pluginStoreSourcesText}
                    onChange={(e) =>
                      updateField("pluginStoreSourcesText", e.target.value)
                    }
                    placeholder="https://raw.githubusercontent.com/.../registry.json"
                    rows={3}
                    spellCheck={false}
                    className="font-mono text-xs"
                  />
                </div>

                {/* Plugin Store Auth Rules Editor (from CPAMP) */}
                <div className="space-y-2.5 border-t border-border px-4 py-3">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1 text-caption font-medium text-fg-1">
                      <span>
                        {t("cpaVisualConfig.pluginStoreAuth", {
                          defaultValue:
                            "插件商店私有源鉴权规则（plugins.store-auth）",
                        })}
                      </span>
                      <HelpTip
                        title={t("cpaVisualConfig.pluginStoreAuth", {
                          defaultValue:
                            "插件商店私有源鉴权规则（plugins.store-auth）",
                        })}
                      >
                        {t("cpaVisualConfig.pluginStoreAuthHint", {
                          defaultValue:
                            "为私有插件源或 GitHub Release 产物配置按域名/前缀匹配的环境变量凭据规则。",
                        })}
                      </HelpTip>
                    </div>
                    <Button
                      variant="neutral"
                      size="compact"
                      type="button"
                      onClick={() =>
                        updateField("pluginStoreAuth", [
                          ...draft.pluginStoreAuth,
                          {
                            id: `store-auth-${Date.now()}`,
                            match: "",
                            applyTo: ["registry", "metadata", "artifact"],
                            type: "bearer",
                            tokenEnv: "",
                            usernameEnv: "",
                            passwordEnv: "",
                            headerName: "",
                            headerValueEnv: "",
                            allowInsecure: false,
                          },
                        ])
                      }
                    >
                      <Plus className="h-3.5 w-3.5" />
                      {t("cpaVisualConfig.addStoreAuthRule", {
                        defaultValue: "新增鉴权规则",
                      })}
                    </Button>
                  </div>

                  {draft.pluginStoreAuth.length === 0 ? (
                    <p className="text-caption text-fg-3">
                      {t("cpaVisualConfig.noStoreAuthRules", {
                        defaultValue: "尚未配置插件商店鉴权规则",
                      })}
                    </p>
                  ) : (
                    <div className="space-y-2.5">
                      {draft.pluginStoreAuth.map((rule, idx) => (
                        <PluginStoreAuthRuleCard
                          key={rule.id}
                          rule={rule}
                          index={idx}
                          onChange={(next) =>
                            updateField(
                              "pluginStoreAuth",
                              draft.pluginStoreAuth.map((r, i) =>
                                i === idx ? next : r,
                              ),
                            )
                          }
                          onDelete={() =>
                            updateField(
                              "pluginStoreAuth",
                              draft.pluginStoreAuth.filter((_, i) => i !== idx),
                            )
                          }
                        />
                      ))}
                    </div>
                  )}
                </div>
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 7. Multimedia */}
          <div
            ref={(el) => {
              sectionRefs.current.multimedia = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.multimedia", {
                defaultValue: "多媒体与图像/视频（multimedia）",
              })}
            >
              <SettingsCard>
                <SettingsRow
                  label={t("cpaVisualConfig.disableImageGeneration", {
                    defaultValue:
                      "图像生成策略（multimedia.disable-image-generation）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.disableImageGeneration", {
                      defaultValue:
                        "图像生成策略（multimedia.disable-image-generation）",
                    }),
                    body: t("cpaVisualConfig.disableImageGenerationHint", {
                      defaultValue:
                        "支持 4 种模式：允许（false）、完全禁用（true）、仅禁用对话内生图（chat）、透传原始请求（passthrough）。",
                    }),
                  }}
                  control={
                    <SegmentedControl
                      size="sm"
                      aria-label="Disable Image Generation Mode"
                      value={draft.disableImageGeneration}
                      onValueChange={(v) =>
                        updateField(
                          "disableImageGeneration",
                          v as CpaDisableImageGenerationMode,
                        )
                      }
                      items={[
                        {
                          value: "false",
                          label: t("cpaVisualConfig.imgGenAllow", {
                            defaultValue: "允许",
                          }),
                        },
                        {
                          value: "true",
                          label: t("cpaVisualConfig.imgGenDisable", {
                            defaultValue: "全部禁用",
                          }),
                        },
                        {
                          value: "chat",
                          label: t("cpaVisualConfig.imgGenChat", {
                            defaultValue: "仅禁对话",
                          }),
                        },
                        {
                          value: "passthrough",
                          label: t("cpaVisualConfig.imgGenPassthrough", {
                            defaultValue: "透传",
                          }),
                        },
                      ]}
                    />
                  }
                />
                <SettingsRow
                  label={t("cpaVisualConfig.gptImage2BaseModel", {
                    defaultValue:
                      "GPT Image 2 基础模型（multimedia.gpt-image-2-base-model）",
                  })}
                  control={
                    <Input
                      value={draft.gptImage2BaseModel}
                      onChange={(e) =>
                        updateField("gptImage2BaseModel", e.target.value)
                      }
                      placeholder={t("cpaVisualConfig.gptImage2BaseModelPlaceholder", {
                        defaultValue: "Leave empty to use the CPA default",
                      })}
                      className="h-8 w-64 font-mono text-xs"
                    />
                  }
                />
                <SettingsRow
                  label={t("cpaVisualConfig.videoCacheTtl", {
                    defaultValue:
                      "视频结果鉴权缓存时长（multimedia.video-result-auth-cache-ttl）",
                  })}
                  control={
                    <Input
                      value={draft.videoResultAuthCacheTtl}
                      onChange={(e) =>
                        updateField("videoResultAuthCacheTtl", e.target.value)
                      }
                      placeholder="30m / 1h"
                      className="h-8 w-36 font-mono text-xs"
                    />
                  }
                />
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 8. Upstream Headers & Fingerprint Cloaking */}
          <div
            ref={(el) => {
              sectionRefs.current.headers = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.headers", {
                defaultValue: "上游请求头与指纹伪装（Claude & Codex）",
              })}
            >
              <SettingsCard>
                <div className="bg-subtle/40 px-4 py-2 text-[11px] font-semibold text-fg-2">
                  Claude（upstream.claude）
                </div>
                <SettingsSwitchRow
                  label={t("cpaAdvanced.disableClaudeCloak", {
                    defaultValue:
                      "关闭 Claude Cloak 伪装模式（disable-claude-cloak-mode）",
                  })}
                  checked={draft.disableClaudeCloakMode}
                  onCheckedChange={(v) =>
                    updateField("disableClaudeCloakMode", v)
                  }
                />
                <SettingsSwitchRow
                  label={t("cpaVisualConfig.claudeStabilizeDevice", {
                    defaultValue:
                      "稳定设备指纹配置（header-defaults.stabilize-device-profile）",
                  })}
                  help={{
                    title: t("cpaVisualConfig.claudeStabilizeDevice", {
                      defaultValue:
                        "稳定设备指纹配置（header-defaults.stabilize-device-profile）",
                    }),
                    body: t("cpaVisualConfig.claudeStabilizeDeviceHint", {
                      defaultValue:
                        "固定 Claude 客户端设备指纹参数，避免频繁波动触发风控。",
                    }),
                  }}
                  checked={draft.claudeStabilizeDeviceProfile}
                  onCheckedChange={(v) =>
                    updateField("claudeStabilizeDeviceProfile", v)
                  }
                />
                <div className="grid gap-3 border-t border-border px-4 py-3 sm:grid-cols-2">
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>User-Agent（user-agent）</span>
                    <Input
                      value={draft.claudeUserAgent}
                      onChange={(e) =>
                        updateField("claudeUserAgent", e.target.value)
                      }
                      placeholder="claude-cli/2.1.x ..."
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>{t("cpaVisualConfig.claudePackageVersion")}</span>
                    <Input
                      value={draft.claudePackageVersion}
                      onChange={(e) =>
                        updateField("claudePackageVersion", e.target.value)
                      }
                      placeholder="0.55.0"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>{t("cpaVisualConfig.claudeRuntimeVersion")}</span>
                    <Input
                      value={draft.claudeRuntimeVersion}
                      onChange={(e) =>
                        updateField("claudeRuntimeVersion", e.target.value)
                      }
                      placeholder="v22.14.0"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>{t("cpaVisualConfig.claudeOs")}</span>
                    <Input
                      value={draft.claudeOs}
                      onChange={(e) => updateField("claudeOs", e.target.value)}
                      placeholder="MacOS / Linux / Windows"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>{t("cpaVisualConfig.claudeArch")}</span>
                    <Input
                      value={draft.claudeArch}
                      onChange={(e) =>
                        updateField("claudeArch", e.target.value)
                      }
                      placeholder="arm64 / x64"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>{t("cpaVisualConfig.claudeTimeout")}</span>
                    <Input
                      value={draft.claudeTimeout}
                      onChange={(e) =>
                        updateField("claudeTimeout", e.target.value)
                      }
                      placeholder="600"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                </div>

                <div className="border-t border-border bg-subtle/40 px-4 py-2 text-[11px] font-semibold text-fg-2">
                  Codex（oauth.providers.codex）
                </div>
                <SettingsSwitchRow
                  label={t("cpaAdvanced.codexIdentityConfuse", {
                    defaultValue: "Codex 身份混淆（identity-confuse）",
                  })}
                  checked={draft.codexIdentityConfuse}
                  onCheckedChange={(v) =>
                    updateField("codexIdentityConfuse", v)
                  }
                />
                <div className="grid gap-3 border-t border-border px-4 py-3 sm:grid-cols-2">
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>
                      {t("cpaVisualConfig.codexUserAgent", {
                        defaultValue: "Codex User-Agent (header-defaults.user-agent)",
                      })}
                    </span>
                    <Input
                      value={draft.codexUserAgent}
                      onChange={(e) =>
                        updateField("codexUserAgent", e.target.value)
                      }
                      placeholder="codex_cli_rs/..."
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                  <label className="space-y-1 text-caption text-fg-2">
                    <span>
                      {t("cpaVisualConfig.codexBetaFeatures", {
                        defaultValue: "Codex Beta Features (header-defaults.beta-features)",
                      })}
                    </span>
                    <Input
                      value={draft.codexBetaFeatures}
                      onChange={(e) =>
                        updateField("codexBetaFeatures", e.target.value)
                      }
                      placeholder="feature_a,feature_b"
                      className="h-8 font-mono text-xs"
                    />
                  </label>
                </div>
              </SettingsCard>
            </SettingsBlock>
          </div>

          {/* 9. Payload Rules */}
          <div
            ref={(el) => {
              sectionRefs.current.payload = el;
            }}
          >
            <SettingsBlock
              title={t("cpaVisualConfig.sections.payload", {
                defaultValue: "Payload 参数改写与过滤规则（requests.payload）",
              })}
            >
              <SettingsCard>
                <div className="px-4 py-3.5">
                  <CpaPayloadRulesEditor
                    payloadConfig={payloadConfig}
                    disabled={!residentRunning}
                  />
                </div>
              </SettingsCard>
            </SettingsBlock>
          </div>
        </div>
      </div>

      {isDirty && (
        <div className="pointer-events-none absolute inset-x-0 bottom-4 z-20">
          <div className={WORKSPACE_CONTAINER_CLASS}>
            <DirtySaveBar
              dirty={isDirty}
              saving={patchConfig.isPending}
              disabled={hasValidationErrors}
              message={t("cpaVisualConfig.unsavedHint", {
                defaultValue: "有尚未保存的 CPA 可视化配置更改",
              })}
              errorMessage={
                hasValidationErrors
                  ? Object.values(validationErrors)[0]
                  : null
              }
              resetLabel={t("common.reset", { defaultValue: "还原" })}
              saveLabel={t("common.save")}
              onReset={handleReset}
              onSave={() => void handleSave()}
            />
          </div>
        </div>
      )}
    </div>
  );
}

function PluginStoreAuthRuleCard({
  rule,
  index,
  onChange,
  onDelete,
}: {
  rule: PluginStoreAuthRuleDraft;
  index: number;
  onChange: (next: PluginStoreAuthRuleDraft) => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const toggleApplyTo = (
    scope: CpaPluginStoreAuthApplyTo,
    checked: boolean,
  ) => {
    const next = checked
      ? Array.from(new Set([...rule.applyTo, scope]))
      : rule.applyTo.filter((item) => item !== scope);
    onChange({ ...rule, applyTo: next });
  };

  return (
    <div className="space-y-2.5 rounded-panel border border-border bg-subtle/40 p-3 text-caption">
      <div className="flex items-center justify-between gap-2">
        <span className="font-medium text-fg-2">#{index + 1}</span>
        <Button
          variant="ghost"
          size="icon-compact"
          type="button"
          onClick={onDelete}
        >
          <Trash2 className="h-3.5 w-3.5 text-danger-text" />
        </Button>
      </div>

      <div className="grid gap-2.5 sm:grid-cols-2">
        <label className="space-y-1 text-fg-2">
          <span>{t("cpaVisualConfig.pluginStoreMatch", { defaultValue: "URL / host match (match)*" })}</span>
          <Input
            value={rule.match}
            onChange={(e) => onChange({ ...rule, match: e.target.value })}
            placeholder="https://plugins.internal.example.com/*"
            className="h-8 font-mono text-xs"
          />
        </label>

        <div className="space-y-1 text-fg-2">
          <span className="block">{t("cpaVisualConfig.pluginStoreAuthType", { defaultValue: "Authentication type (type)" })}</span>
          <Select
            value={rule.type}
            onValueChange={(value) =>
              onChange({
                ...rule,
                type: value as CpaPluginStoreAuthType,
              })
            }
          >
            <SelectTrigger
              size="sm"
              aria-label="Plugin Store Auth Type"
              className="font-mono"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PLUGIN_STORE_AUTH_TYPES.map((t) => (
                <SelectItem key={t} value={t} className="font-mono">
                  {t}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-4 text-[11px] text-fg-2">
        <span className="text-fg-3">{t("cpaVisualConfig.pluginStoreApplyTo", { defaultValue: "Applies to (apply-to):" })}</span>
        {PLUGIN_STORE_AUTH_APPLY_TO.map((scope) => (
          <label
            key={scope}
            className="inline-flex cursor-pointer items-center gap-1.5"
          >
            <Checkbox
              checked={rule.applyTo.includes(scope)}
              onCheckedChange={(checked) =>
                toggleApplyTo(scope, checked === true)
              }
            />
            <span className="font-mono">{scope}</span>
          </label>
        ))}
        <label className="ms-auto inline-flex cursor-pointer items-center gap-1.5">
          <Switch
            checked={rule.allowInsecure}
            onCheckedChange={(v) => onChange({ ...rule, allowInsecure: v })}
          />
          <span>{t("cpaVisualConfig.pluginStoreAllowInsecure", { defaultValue: "Allow insecure" })}</span>
        </label>
      </div>

      {(rule.type === "bearer" || rule.type === "github-token") && (
        <label className="block space-y-1 text-fg-2">
          <span>{t("cpaVisualConfig.pluginStoreTokenEnv", { defaultValue: "Token environment variable (token-env)" })}</span>
          <Input
            value={rule.tokenEnv}
            onChange={(e) => onChange({ ...rule, tokenEnv: e.target.value })}
            placeholder="GITHUB_TOKEN / CPA_STORE_TOKEN"
            className="h-8 font-mono text-xs"
          />
        </label>
      )}

      {rule.type === "basic" && (
        <div className="grid gap-2.5 sm:grid-cols-2">
          <label className="space-y-1 text-fg-2">
            <span>{t("cpaVisualConfig.pluginStoreUsernameEnv", { defaultValue: "Username environment variable (username-env)" })}</span>
            <Input
              value={rule.usernameEnv}
              onChange={(e) =>
                onChange({ ...rule, usernameEnv: e.target.value })
              }
              placeholder="STORE_USER"
              className="h-8 font-mono text-xs"
            />
          </label>
          <label className="space-y-1 text-fg-2">
            <span>{t("cpaVisualConfig.pluginStorePasswordEnv", { defaultValue: "Password environment variable (password-env)" })}</span>
            <Input
              value={rule.passwordEnv}
              onChange={(e) =>
                onChange({ ...rule, passwordEnv: e.target.value })
              }
              placeholder="STORE_PASS"
              className="h-8 font-mono text-xs"
            />
          </label>
        </div>
      )}

      {rule.type === "header" && (
        <div className="grid gap-2.5 sm:grid-cols-2">
          <label className="space-y-1 text-fg-2">
            <span>{t("cpaVisualConfig.pluginStoreHeaderName", { defaultValue: "Custom header name (header-name)" })}</span>
            <Input
              value={rule.headerName}
              onChange={(e) =>
                onChange({ ...rule, headerName: e.target.value })
              }
              placeholder="X-API-Key"
              className="h-8 font-mono text-xs"
            />
          </label>
          <label className="space-y-1 text-fg-2">
            <span>{t("cpaVisualConfig.pluginStoreHeaderValueEnv", { defaultValue: "Header value environment variable (header-value-env)" })}</span>
            <Input
              value={rule.headerValueEnv}
              onChange={(e) =>
                onChange({ ...rule, headerValueEnv: e.target.value })
              }
              placeholder="STORE_API_KEY"
              className="h-8 font-mono text-xs"
            />
          </label>
        </div>
      )}
    </div>
  );
}
