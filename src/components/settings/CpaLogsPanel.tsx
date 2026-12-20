import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertCircle,
  ArrowDownToLine,
  Braces,
  Copy,
  FileWarning,
  Loader2,
  PanelLeftClose,
  PanelLeftOpen,
  Pause,
  Play,
  RefreshCw,
  Search,
  Settings2,
  Terminal,
  Trash2,
  WrapText,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Badge } from "@/components/ui/badge";
import { HelpTip } from "@/components/ui/help-tip";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  cpaApi,
  type CpaErrorLogFile,
  type CpaObservabilityLogsConfig,
} from "@/lib/api/cpa";
import { useCpaFullConfig, usePatchCpaConfig } from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { SettingsCard, SettingsRow } from "./SettingsLayout";

export interface CpaLogsPanelProps {
  residentRunning: boolean;
  canFallbackLocalLog: boolean;
  active?: boolean;
}

type LogsTab = "live" | "errors" | "settings";
type LogLevel = "all" | "error" | "warn" | "info";

function asRecord(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : {};
}

function formatFileSize(bytes?: number): string {
  if (bytes == null || !Number.isFinite(bytes)) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function detectLineLevel(line: string): "error" | "warn" | "debug" | "info" {
  const upper = line.toUpperCase();
  if (
    /\b(ERROR|FATAL|PANIC|ERR)\b/.test(upper) ||
    /"level"\s*:\s*"(error|fatal)"/i.test(line)
  ) {
    return "error";
  }
  if (/\b(WARN|WARNING)\b/.test(upper) || /"level"\s*:\s*"warn/i.test(line)) {
    return "warn";
  }
  if (
    /\b(DEBUG|TRACE)\b/.test(upper) ||
    /"level"\s*:\s*"(debug|trace)"/i.test(line)
  ) {
    return "debug";
  }
  return "info";
}

function tryFormatJson(text: string): string | null {
  const trimmed = text.trim();
  if (
    !trimmed ||
    (!trimmed.startsWith("{") && !trimmed.startsWith("["))
  ) {
    return null;
  }
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2);
  } catch {
    return null;
  }
}

export function CpaLogsPanel({
  residentRunning,
  canFallbackLocalLog,
  active = true,
}: CpaLogsPanelProps) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<LogsTab>("live");

  // Tab 1: Live logs
  const [liveLines, setLiveLines] = useState<string[]>([]);
  const [liveSource, setLiveSource] = useState<"api" | "file" | null>(null);
  const [liveLoading, setLiveLoading] = useState(false);
  const [liveError, setLiveError] = useState<string | null>(null);
  const [keyword, setKeyword] = useState("");
  const [levelFilter, setLevelFilter] = useState<LogLevel>("all");
  const [autoRefresh, setAutoRefresh] = useState(false);
  const [wrapLines, setWrapLines] = useState(true);
  const [clearing, setClearing] = useState(false);
  const liveScrollRef = useRef<HTMLDivElement | null>(null);

  // Tab 2: Error logs & request ID lookup
  const [errorFiles, setErrorFiles] = useState<CpaErrorLogFile[]>([]);
  const [errorsLoading, setErrorsLoading] = useState(false);
  const [errorsError, setErrorsError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [previewText, setPreviewText] = useState("");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [prettyJson, setPrettyJson] = useState(true);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [requestIdInput, setRequestIdInput] = useState("");
  const [requestLookupLoading, setRequestLookupLoading] = useState(false);

  // Tab 3: Log settings
  const fullConfigQuery = useCpaFullConfig(active && residentRunning);
  const patchConfig = usePatchCpaConfig();
  const [debugEnabled, setDebugEnabled] = useState(false);
  const [requestLogEnabled, setRequestLogEnabled] = useState(false);
  const [loggingToFile, setLoggingToFile] = useState(false);
  const [logsMaxSizeMb, setLogsMaxSizeMb] = useState("100");
  const [errorLogsMaxFiles, setErrorLogsMaxFiles] = useState("20");
  const [numbersDirty, setNumbersDirty] = useState(false);

  const scrollToBottom = useCallback(() => {
    const el = liveScrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, []);

  const loadLiveLogs = useCallback(
    async (silent = false) => {
      if (!silent) setLiveLoading(true);
      setLiveError(null);
      try {
        if (residentRunning) {
          try {
            const res = await cpaApi.fetchObservabilityLogs({ limit: 500 });
            if (res.lines.length > 0 || !canFallbackLocalLog) {
              setLiveLines(res.lines);
              setLiveSource("api");
              return;
            }
          } catch (apiErr) {
            if (!canFallbackLocalLog) {
              throw apiErr;
            }
          }
        }
        if (canFallbackLocalLog) {
          const content = await cpaApi.residentLogs(300);
          setLiveLines(content ? content.split(/\r?\n/) : []);
          setLiveSource("file");
        } else {
          setLiveLines([]);
          setLiveError(
            t("cpaCore.logsUnavailable", { defaultValue: "日志暂不可用" }),
          );
        }
      } catch (err) {
        setLiveLines([]);
        setLiveError(
          extractErrorMessage(err) ||
            t("cpaCore.logsUnavailable", { defaultValue: "日志暂不可用" }),
        );
      } finally {
        if (!silent) setLiveLoading(false);
      }
    },
    [residentRunning, canFallbackLocalLog, t],
  );

  const loadErrorFiles = useCallback(async () => {
    if (!residentRunning) {
      setErrorFiles([]);
      setErrorsError(
        t("cpaAuth.residentNotRunning", { defaultValue: "CPA 未运行" }),
      );
      return;
    }
    setErrorsLoading(true);
    setErrorsError(null);
    try {
      const files = await cpaApi.listErrorLogFiles();
      setErrorFiles(files);
    } catch (err) {
      setErrorFiles([]);
      setErrorsError(extractErrorMessage(err) || t("common.error"));
    } finally {
      setErrorsLoading(false);
    }
  }, [residentRunning, t]);

  useEffect(() => {
    if (!active) return;
    if (tab === "live") {
      void loadLiveLogs();
    } else if (tab === "errors") {
      void loadErrorFiles();
    }
  }, [active, tab, loadLiveLogs, loadErrorFiles]);

  useEffect(() => {
    if (!active || tab !== "live" || !autoRefresh) return;
    const id = window.setInterval(() => {
      void loadLiveLogs(true);
    }, 3000);
    return () => window.clearInterval(id);
  }, [active, tab, autoRefresh, loadLiveLogs]);

  useEffect(() => {
    if (autoRefresh && tab === "live") {
      scrollToBottom();
    }
  }, [liveLines, autoRefresh, tab, scrollToBottom]);

  useEffect(() => {
    if (!fullConfigQuery.data) return;
    const obs = asRecord(fullConfigQuery.data.config.observability);
    const logs = asRecord(obs.logs) as CpaObservabilityLogsConfig;
    setDebugEnabled(Boolean(logs.debug));
    setRequestLogEnabled(Boolean(logs["request-log"]));
    setLoggingToFile(Boolean(logs["logging-to-file"]));
    if (!numbersDirty) {
      setLogsMaxSizeMb(
        logs["logs-max-total-size-mb"] != null
          ? String(logs["logs-max-total-size-mb"])
          : "0",
      );
      setErrorLogsMaxFiles(
        logs["error-logs-max-files"] != null
          ? String(logs["error-logs-max-files"])
          : "10",
      );
    }
  }, [fullConfigQuery.data, numbersDirty]);

  const parsedLines = useMemo(
    () =>
      liveLines.map((text, idx) => ({
        lineNumber: idx + 1,
        text,
        level: detectLineLevel(text),
      })),
    [liveLines],
  );

  const levelCounts = useMemo(() => {
    let error = 0;
    let warn = 0;
    for (const item of parsedLines) {
      if (item.level === "error") error += 1;
      else if (item.level === "warn") warn += 1;
    }
    return { error, warn };
  }, [parsedLines]);

  const filteredLines = useMemo(() => {
    const q = keyword.trim().toLowerCase();
    return parsedLines.filter((item) => {
      if (levelFilter === "error" && item.level !== "error") return false;
      if (levelFilter === "warn" && item.level !== "warn") return false;
      if (
        levelFilter === "info" &&
        item.level !== "info" &&
        item.level !== "debug"
      ) {
        return false;
      }
      if (q && !item.text.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [parsedLines, keyword, levelFilter]);

  const filteredLiveText = useMemo(
    () => filteredLines.map((l) => l.text).join("\n"),
    [filteredLines],
  );

  const formattedPreviewJson = useMemo(
    () => tryFormatJson(previewText),
    [previewText],
  );

  const displayedPreviewText =
    prettyJson && formattedPreviewJson ? formattedPreviewJson : previewText;

  const handleCopyText = async (text: string) => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const handleClearLogs = async () => {
    if (!residentRunning || clearing) return;
    setClearing(true);
    try {
      await cpaApi.clearObservabilityLogs();
      setLiveLines([]);
      toast.success(t("cpaLogs.cleared", { defaultValue: "CPA 日志已清空" }));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    } finally {
      setClearing(false);
    }
  };

  const handleSelectErrorFile = async (filename: string) => {
    setSelectedFile(filename);
    setPreviewLoading(true);
    setPreviewText("");
    try {
      const content = await cpaApi.getErrorLogContent(filename);
      setPreviewText(content);
    } catch (err) {
      setPreviewText(extractErrorMessage(err) || t("common.error"));
    } finally {
      setPreviewLoading(false);
    }
  };

  const handleLookupRequestId = async () => {
    const id = requestIdInput.trim();
    if (!id || !residentRunning) return;
    setRequestLookupLoading(true);
    setSelectedFile(`request:${id}`);
    setPreviewText("");
    try {
      const content = await cpaApi.getRequestLogById(id);
      setPreviewText(content);
    } catch (err) {
      setPreviewText(extractErrorMessage(err) || t("common.error"));
    } finally {
      setRequestLookupLoading(false);
    }
  };

  const patchLogFields = async (
    logsPatch: Partial<CpaObservabilityLogsConfig>,
    rollback?: () => void,
  ) => {
    try {
      await patchConfig.mutateAsync({
        observability: { logs: logsPatch },
      });
      toast.success(t("proxy.settings.toast.saved", { defaultValue: "已保存" }));
    } catch (err) {
      rollback?.();
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleSaveLogNumbers = async () => {
    const maxMb = Number.parseInt(logsMaxSizeMb.trim(), 10);
    const maxErrFiles = Number.parseInt(errorLogsMaxFiles.trim(), 10);
    await patchLogFields({
      "logs-max-total-size-mb":
        Number.isFinite(maxMb) && maxMb >= 0 ? maxMb : 0,
      "error-logs-max-files":
        Number.isFinite(maxErrFiles) && maxErrFiles >= 0 ? maxErrFiles : 10,
    });
    setNumbersDirty(false);
  };

  return (
    <div
      className={cn(
        WORKSPACE_CONTAINER_CLASS,
        "flex min-h-0 flex-1 flex-col gap-3",
      )}
    >
      {/* Sub-navigation + redaction help */}
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <SegmentedControl
          size="sm"
          aria-label={t("cpaLogs.title", {
            defaultValue: "CPA 日志与故障诊断中心",
          })}
          value={tab}
          onValueChange={(v) => setTab(v as LogsTab)}
          items={[
            {
              value: "live",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <Terminal className="h-3.5 w-3.5" />
                  {t("cpaLogs.tabs.live", { defaultValue: "实时日志" })}
                </span>
              ),
            },
            {
              value: "errors",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <FileWarning className="h-3.5 w-3.5" />
                  {t("cpaLogs.tabs.errors", { defaultValue: "失败请求日志" })}
                  {errorFiles.length > 0 && (
                    <Badge
                      variant="secondary"
                      className="h-4 px-1.5 text-[10px]"
                    >
                      {errorFiles.length}
                    </Badge>
                  )}
                </span>
              ),
            },
            {
              value: "settings",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <Settings2 className="h-3.5 w-3.5" />
                  {t("cpaLogs.tabs.settings", { defaultValue: "日志设置" })}
                </span>
              ),
            },
          ]}
        />
        <HelpTip
          title={t("cpaLogs.title", { defaultValue: "CPA 日志与故障诊断中心" })}
        >
          {t("cpaCore.logsRedactedHint", {
            defaultValue:
              "所有日志内容均在 Rust 层自动脱敏，不会暴露令牌或密钥。",
          })}
        </HelpTip>
      </div>

      {/* TAB 1: LIVE LOGS */}
      {tab === "live" && (
        <div className="flex min-h-0 flex-1 flex-col gap-2.5">
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <div className="relative min-w-[200px] flex-1">
              <Search className="pointer-events-none absolute start-2.5 top-2 h-3.5 w-3.5 text-fg-3" />
              <Input
                value={keyword}
                onChange={(e) => setKeyword(e.target.value)}
                placeholder={t("cpaLogs.filterPlaceholder", {
                  defaultValue: "按关键词过滤日志行（如 429 / error / model）",
                })}
                className="h-8 pe-7 ps-8 text-xs"
              />
              {keyword && (
                <button
                  type="button"
                  aria-label={t("common.clear", { defaultValue: "清除" })}
                  onClick={() => setKeyword("")}
                  className="absolute end-2 top-2 text-fg-3 hover:text-fg-1"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>

            <SegmentedControl
              size="sm"
              aria-label={t("cpaLogs.levelFilter", {
                defaultValue: "日志级别筛选",
              })}
              value={levelFilter}
              onValueChange={(v) => setLevelFilter(v as LogLevel)}
              items={[
                {
                  value: "all",
                  label: t("common.all", { defaultValue: "全部" }),
                },
                {
                  value: "error",
                  label:
                    levelCounts.error > 0
                      ? `ERROR (${levelCounts.error})`
                      : "ERROR",
                },
                {
                  value: "warn",
                  label:
                    levelCounts.warn > 0
                      ? `WARN (${levelCounts.warn})`
                      : "WARN",
                },
                { value: "info", label: "INFO" },
              ]}
            />

            <div className="flex flex-wrap items-center gap-1.5">
              {liveSource && (
                <Badge variant="outline" className="text-[10px]">
                  {liveSource === "api" ? "CPA API" : "core.log"}
                </Badge>
              )}
              {liveLines.length > 0 && (
                <span className="text-caption tabular-nums text-fg-3">
                  {filteredLines.length}/{liveLines.length}
                </span>
              )}
              <Button
                variant={autoRefresh ? "solid" : "ghost"}
                size="compact"
                onClick={() => setAutoRefresh((v) => !v)}
              >
                {autoRefresh ? (
                  <Pause className="h-3.5 w-3.5" />
                ) : (
                  <Play className="h-3.5 w-3.5" />
                )}
                {autoRefresh
                  ? t("cpaLogs.autoRefreshOn", { defaultValue: "跟随中" })
                  : t("cpaLogs.autoRefresh", { defaultValue: "自动刷新" })}
              </Button>
              <Button
                variant={wrapLines ? "neutral" : "ghost"}
                size="compact"
                title={t("cpaLogs.toggleWrap", { defaultValue: "切换自动换行" })}
                onClick={() => setWrapLines((v) => !v)}
              >
                <WrapText className="h-3.5 w-3.5" />
              </Button>
              <Button
                variant="ghost"
                size="compact"
                title={t("cpaLogs.scrollToBottom", {
                  defaultValue: "滚到底部",
                })}
                onClick={scrollToBottom}
              >
                <ArrowDownToLine className="h-3.5 w-3.5" />
              </Button>
              <Button
                variant="ghost"
                size="compact"
                disabled={liveLoading}
                onClick={() => void loadLiveLogs()}
              >
                {liveLoading ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" />
                )}
                {t("common.refresh")}
              </Button>
              {residentRunning && (
                <Button
                  variant="ghost"
                  size="compact"
                  disabled={clearing || liveLoading}
                  onClick={() => void handleClearLogs()}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  {t("cpaLogs.clear", { defaultValue: "清空" })}
                </Button>
              )}
              <Button
                variant="neutral"
                size="compact"
                disabled={!filteredLiveText}
                onClick={() => void handleCopyText(filteredLiveText)}
              >
                <Copy className="h-3.5 w-3.5" />
                {t("common.copy", "复制")}
              </Button>
            </div>
          </div>

          <div
            ref={liveScrollRef}
            className="min-h-0 flex-1 overflow-auto rounded-panel border border-border bg-subtle font-mono text-[11px] leading-relaxed"
          >
            {liveLoading ? (
              <div className="flex h-full items-center justify-center text-fg-2">
                <Loader2 className="me-2 h-4 w-4 animate-spin" />
                {t("common.loading")}
              </div>
            ) : liveError ? (
              <div className="p-4 text-danger-text">{liveError}</div>
            ) : filteredLines.length === 0 ? (
              <div className="flex h-full items-center justify-center text-fg-3">
                {t("cpaCore.logsEmpty", { defaultValue: "暂无日志记录" })}
              </div>
            ) : (
              <div className="py-2">
                {filteredLines.map((line) => (
                  <div
                    key={line.lineNumber}
                    className={cn(
                      "flex px-3 py-0.5 hover:bg-surface/70",
                      line.level === "error" &&
                        "bg-danger/10 text-danger-text",
                      line.level === "warn" &&
                        "bg-amber-500/10 text-amber-700 dark:text-amber-300",
                      line.level === "debug" && "text-fg-3",
                      line.level === "info" && "text-fg-1",
                    )}
                  >
                    <span className="w-10 shrink-0 select-none pe-3 text-end tabular-nums text-fg-3/60">
                      {line.lineNumber}
                    </span>
                    <span
                      className={cn(
                        "min-w-0 flex-1",
                        wrapLines
                          ? "whitespace-pre-wrap break-all"
                          : "whitespace-pre",
                      )}
                    >
                      {line.text}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

      {/* TAB 2: FAILED REQUEST LOGS */}
      {tab === "errors" && (
        <div className="flex min-h-0 flex-1 flex-col gap-2.5">
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Button
              variant="ghost"
              size="compact"
              title={
                sidebarOpen
                  ? t("common.collapse", { defaultValue: "收起列表" })
                  : t("common.expand", { defaultValue: "展开列表" })
              }
              onClick={() => setSidebarOpen((v) => !v)}
            >
              {sidebarOpen ? (
                <PanelLeftClose className="h-3.5 w-3.5" />
              ) : (
                <PanelLeftOpen className="h-3.5 w-3.5" />
              )}
            </Button>
            <Input
              value={requestIdInput}
              onChange={(e) => setRequestIdInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleLookupRequestId();
              }}
              placeholder={t("cpaLogs.requestIdPlaceholder", {
                defaultValue: "输入 request_id / execution_id 查询单次请求日志",
              })}
              className="h-8 flex-1 font-mono text-xs"
            />
            <Button
              variant="neutral"
              size="compact"
              disabled={
                !residentRunning ||
                !requestIdInput.trim() ||
                requestLookupLoading
              }
              onClick={() => void handleLookupRequestId()}
            >
              {requestLookupLoading ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Search className="h-3.5 w-3.5" />
              )}
              {t("cpaLogs.lookupRequest", { defaultValue: "按 ID 查询" })}
            </Button>
            <Button
              variant="ghost"
              size="compact"
              disabled={errorsLoading}
              onClick={() => void loadErrorFiles()}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              {t("common.refresh")}
            </Button>
          </div>

          {errorsError && (
            <div className="flex shrink-0 items-center gap-2 rounded-control border border-danger/40 bg-danger/5 px-3 py-2 text-caption text-danger-text">
              <AlertCircle className="h-3.5 w-3.5 shrink-0" />
              <span>{errorsError}</span>
            </div>
          )}

          <div className="flex min-h-0 flex-1 gap-3">
            {sidebarOpen && (
              <div className="w-[280px] shrink-0 space-y-1 overflow-y-auto rounded-panel border border-border bg-subtle p-1.5 lg:w-[320px]">
                {errorsLoading ? (
                  <div className="flex items-center justify-center py-8 text-caption text-fg-2">
                    <Loader2 className="me-1.5 h-3.5 w-3.5 animate-spin" />
                    {t("common.loading")}
                  </div>
                ) : errorFiles.length === 0 ? (
                  <div className="px-2 py-8 text-center text-caption text-fg-3">
                    {t("cpaLogs.noErrorFiles", {
                      defaultValue: "暂无失败请求日志文件",
                    })}
                  </div>
                ) : (
                  errorFiles.map((file) => (
                    <button
                      key={file.name}
                      type="button"
                      onClick={() => void handleSelectErrorFile(file.name)}
                      className={cn(
                        "w-full rounded-control px-2.5 py-2 text-start transition-colors",
                        selectedFile === file.name
                          ? "bg-action-subtle font-medium text-action-text"
                          : "text-fg-2 hover:bg-surface hover:text-fg-1",
                      )}
                    >
                      <div className="break-all font-mono text-[11px]">
                        {file.name}
                      </div>
                      {file.size != null && (
                        <div className="mt-0.5 text-[10px] text-fg-3">
                          {formatFileSize(file.size)}
                        </div>
                      )}
                    </button>
                  ))
                )}
              </div>
            )}

            <div className="flex min-h-0 min-w-0 flex-1 flex-col rounded-panel border border-border bg-subtle">
              <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-3 py-1.5 text-[11px] text-fg-2">
                <span className="truncate font-mono">
                  {selectedFile ||
                    t("cpaLogs.selectFileHint", {
                      defaultValue: "选择左侧日志文件或按 request_id 查询",
                    })}
                </span>
                <div className="flex shrink-0 items-center gap-1">
                  {formattedPreviewJson && (
                    <Button
                      variant={prettyJson ? "neutral" : "ghost"}
                      size="compact"
                      onClick={() => setPrettyJson((v) => !v)}
                    >
                      <Braces className="h-3 w-3" />
                      JSON
                    </Button>
                  )}
                  <Button
                    variant="ghost"
                    size="compact"
                    disabled={!displayedPreviewText}
                    onClick={() => void handleCopyText(displayedPreviewText)}
                  >
                    <Copy className="h-3 w-3" />
                    {t("common.copy", "复制")}
                  </Button>
                </div>
              </div>
              <div className="min-h-0 flex-1 overflow-auto p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-all">
                {previewLoading || requestLookupLoading ? (
                  <span className="text-fg-2">{t("common.loading")}</span>
                ) : displayedPreviewText ? (
                  displayedPreviewText
                ) : (
                  <span className="text-fg-3">
                    {t("cpaLogs.previewEmpty", {
                      defaultValue: "暂无预览内容",
                    })}
                  </span>
                )}
              </div>
            </div>
          </div>
        </div>
      )}

      {/* TAB 3: LOG SETTINGS */}
      {tab === "settings" && (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="w-full space-y-4">
            <SettingsCard>
              <SettingsRow
                label={t("cpaLogs.settings.debug", {
                  defaultValue: "Debug 详细日志",
                })}
                help={{
                  title: t("cpaLogs.settings.debug", {
                    defaultValue: "Debug 详细日志",
                  }),
                  body: "observability.logs.debug",
                }}
                control={
                  <Switch
                    checked={debugEnabled}
                    disabled={!residentRunning || patchConfig.isPending}
                    onCheckedChange={(v) => {
                      const prev = debugEnabled;
                      setDebugEnabled(v);
                      void patchLogFields({ debug: v }, () =>
                        setDebugEnabled(prev),
                      );
                    }}
                  />
                }
              />

              <SettingsRow
                label={t("cpaLogs.settings.requestLog", {
                  defaultValue: "记录请求详细日志（request-log）",
                })}
                help={{
                  title: t("cpaLogs.settings.requestLog", {
                    defaultValue: "记录请求详细日志（request-log）",
                  }),
                  body: t("cpaLogs.settings.requestLogHint", {
                    defaultValue:
                      "开启后支持按 request_id 查询单次请求上下文（会增加磁盘占用）",
                  }),
                }}
                control={
                  <Switch
                    checked={requestLogEnabled}
                    disabled={!residentRunning || patchConfig.isPending}
                    onCheckedChange={(v) => {
                      const prev = requestLogEnabled;
                      setRequestLogEnabled(v);
                      void patchLogFields({ "request-log": v }, () =>
                        setRequestLogEnabled(prev),
                      );
                    }}
                  />
                }
              />

              <SettingsRow
                label={t("cpaLogs.settings.loggingToFile", {
                  defaultValue: "写入 CPA 内部日志文件（logging-to-file）",
                })}
                help={{
                  title: t("cpaLogs.settings.loggingToFile", {
                    defaultValue: "写入 CPA 内部日志文件（logging-to-file）",
                  }),
                  body: t("cpaLogs.settings.loggingToFileHint", {
                    defaultValue:
                      "开启后可通过 /v8/management/observability/logs 读取与清空日志",
                  }),
                }}
                control={
                  <Switch
                    checked={loggingToFile}
                    disabled={!residentRunning || patchConfig.isPending}
                    onCheckedChange={(v) => {
                      const prev = loggingToFile;
                      setLoggingToFile(v);
                      void patchLogFields({ "logging-to-file": v }, () =>
                        setLoggingToFile(prev),
                      );
                    }}
                  />
                }
              />

              <div className="grid gap-4 px-4 py-3 sm:grid-cols-2">
                <label className="space-y-1 text-caption font-medium text-fg-2">
                  <span>
                    {t("cpaLogs.settings.maxTotalSizeMb", {
                      defaultValue: "日志总大小上限 (MB，0 为不限)",
                    })}
                  </span>
                  <Input
                    type="number"
                    min={0}
                    max={10240}
                    value={logsMaxSizeMb}
                    disabled={!residentRunning}
                    onChange={(e) => {
                      setLogsMaxSizeMb(e.target.value);
                      setNumbersDirty(true);
                    }}
                    className="h-8 font-mono text-xs"
                  />
                </label>
                <label className="space-y-1 text-caption font-medium text-fg-2">
                  <span>
                    {t("cpaLogs.settings.errorLogsMaxFiles", {
                      defaultValue: "失败请求日志最大保留文件数",
                    })}
                  </span>
                  <Input
                    type="number"
                    min={0}
                    max={1000}
                    value={errorLogsMaxFiles}
                    disabled={!residentRunning}
                    onChange={(e) => {
                      setErrorLogsMaxFiles(e.target.value);
                      setNumbersDirty(true);
                    }}
                    className="h-8 font-mono text-xs"
                  />
                </label>
              </div>
            </SettingsCard>

            {numbersDirty && (
              <div className="flex justify-end">
                <Button
                  variant="solid"
                  size="regular"
                  disabled={!residentRunning || patchConfig.isPending}
                  onClick={() => void handleSaveLogNumbers()}
                >
                  {patchConfig.isPending && (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  )}
                  {t("common.save")}
                </Button>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
