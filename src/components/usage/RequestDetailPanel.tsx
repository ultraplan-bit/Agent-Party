import { useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { ChevronDown, ChevronUp, Copy, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Notice } from "@/components/ui/notice";
import { useRequestDetail } from "@/lib/query/usage";
import { copyText } from "@/lib/clipboard";
import { toast } from "@/lib/toast";
import { isTextEditableTarget } from "@/utils/domUtils";
import { isUnpricedUsage, type RequestLog } from "@/types/usage";
import { cn } from "@/lib/utils";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  SPEED_ESTIMATE_MIN_OUTPUT_TOKENS,
  SPEED_MIN_OUTPUT_TOKENS,
  fmtInt,
  formatEstimatedTokensPerSecond,
  formatOutputTokensPerSecond,
  formatTokensCompact,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "./format";
import { appDisplayName } from "./RequestLogTable";
import { getUsageProviderLabel } from "./providerLabel";

interface RequestDetailPanelProps {
  /** 要看的请求；null 时关闭详情抽屉 */
  requestId: string | null;
  onClose: () => void;
  /** 当前列表页的请求 ID 顺序，用于支持 ↑/↓ 快速翻阅相邻请求 */
  requestIds?: string[];
  onSelectRequest?: (requestId: string) => void;
}

const CONTENT_AREA_ID = "content-area";

interface DetailRow {
  key: string;
  label: string;
  value: ReactNode;
  mono?: boolean;
  strong?: boolean;
  muted?: boolean;
  title?: string;
  /** 行尾给一个复制按钮：显示被截断时也复制完整原文 */
  copy?: { text: string; label: string; copied: string };
}

function CopyRowButton({ copy }: { copy: NonNullable<DetailRow["copy"]> }) {
  const { t } = useTranslation();
  const handleCopy = async () => {
    try {
      await copyText(copy.text);
      toast.success(copy.copied);
    } catch (error) {
      toast.error(t("prompts.copyFailed"), { description: String(error) });
    }
  };
  return (
    <HoverTip content={copy.label}>
      <Button
        type="button"
        variant="quiet"
        size="icon-compact"
        className="h-6 w-6 shrink-0"
        aria-label={copy.label}
        onClick={() => void handleCopy()}
      >
        <Copy className="h-3.5 w-3.5" strokeWidth={1.5} />
      </Button>
    </HoverTip>
  );
}

function DetailSection({ title, rows }: { title: string; rows: DetailRow[] }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h3 className="m-0 text-caption font-semibold uppercase tracking-wide text-fg-3">
        {title}
      </h3>
      <dl className="m-0 rounded-panel border border-border bg-surface/80 py-1">
        {rows.map((row) => (
          <div
            key={row.key}
            className={cn(
              "flex min-h-8 items-center gap-3 px-3 py-1",
              row.key === "total" && "mt-1 border-t border-border pt-2",
            )}
          >
            <dt className="shrink-0 text-caption text-fg-2">{row.label}</dt>
            <dd
              className={cn(
                "m-0 min-w-0 flex-1 truncate text-end tabular-nums",
                row.mono ? "font-mono text-caption" : "text-body",
                row.strong && "font-semibold",
                row.muted ? "text-fg-3" : "text-fg-1",
              )}
              title={
                row.title ??
                (typeof row.value === "string" ? row.value : undefined)
              }
            >
              {row.value}
            </dd>
            {row.copy && <CopyRowButton copy={row.copy} />}
          </div>
        ))}
      </dl>
    </section>
  );
}

/** 顶部直观摘要条：Token 构成与耗时分布（首字 vs 生成） */
function RequestAnatomyStrip({ request }: { request: RequestLog }) {
  const { t, i18n } = useTranslation();
  const { money } = useMoneyFormat();
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const totalTokens =
    request.freshInputTokens +
    request.outputTokens +
    request.cacheCreationTokens +
    request.cacheReadTokens;
  const unpriced = isUnpricedUsage(request);
  const latency = parseFiniteNumber(request.latencyMs);
  const firstToken = parseFiniteNumber(request.firstTokenMs);
  const hasTimingSplit =
    latency != null && latency > 0 && firstToken != null && firstToken >= 0 && firstToken <= latency;
  const ttftPct = hasTimingSplit ? (firstToken! / latency!) * 100 : 0;

  const tokenParts = [
    {
      key: "fresh",
      label: t("usage.freshInput"),
      value: request.freshInputTokens,
      color: "var(--direct-fill)",
    },
    {
      key: "output",
      label: t("usage.outputTokens"),
      value: request.outputTokens,
      color: "var(--stack-fill)",
    },
    {
      key: "write",
      label: t("usage.logColumns.cacheWrite"),
      value: request.cacheCreationTokens,
      color: "var(--warning)",
    },
    {
      key: "read",
      label: t("usage.cacheReadTokens"),
      value: request.cacheReadTokens,
      color: "var(--chart-usage)",
    },
  ];

  const isSuccess = request.statusCode >= 200 && request.statusCode < 300;

  return (
    <div className="flex flex-col gap-3 rounded-panel border border-border bg-subtle/40 p-3.5">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span className="truncate font-mono text-body font-semibold text-fg-1">
              {request.model}
            </span>
            <span
              className={cn(
                "shrink-0 rounded-[4px] px-1.5 py-px text-badge font-medium tabular-nums",
                isSuccess
                  ? "bg-success-soft text-success-text"
                  : "bg-danger-soft text-danger-text",
              )}
            >
              {request.statusCode}
            </span>
          </div>
          <p className="m-0 mt-0.5 text-caption text-fg-3">
            {appDisplayName(request.appType)} ·{" "}
            {getUsageProviderLabel(request.providerName, t).shortLabel}
          </p>
        </div>
        <div className="shrink-0 text-end tabular-nums">
          <div className="text-section font-semibold text-fg-1">
            {unpriced ? t("usage.unpriced") : money(request.totalCostUsd, 4)}
          </div>
          <div className="text-caption text-fg-3">
            {formatTokensCompact(totalTokens, locale)} tokens
          </div>
        </div>
      </div>

      {totalTokens > 0 && (
        <div className="flex flex-col gap-1.5">
          <div className="flex h-1.5 w-full overflow-hidden rounded-full bg-subtle">
            {tokenParts.map((part) => {
              if (part.value <= 0) return null;
              return (
                <div
                  key={part.key}
                  title={`${part.label}: ${fmtInt(part.value, locale)}`}
                  style={{
                    width: `${Math.max((part.value / totalTokens) * 100, 1.5)}%`,
                    backgroundColor: part.color,
                  }}
                  className="h-full"
                />
              );
            })}
          </div>
          <div className="flex flex-wrap gap-x-3 gap-y-1 text-[11px] tabular-nums text-fg-3">
            {tokenParts
              .filter((part) => part.value > 0)
              .map((part) => (
                <span key={part.key} className="inline-flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="h-1.5 w-1.5 rounded-[2px]"
                    style={{ backgroundColor: part.color }}
                  />
                  {part.label} {formatTokensCompact(part.value, locale)}
                </span>
              ))}
          </div>
        </div>
      )}

      {hasTimingSplit && (
        <div className="flex flex-col gap-1 border-t border-border/70 pt-2">
          <div className="flex items-center justify-between text-[11px] tabular-nums text-fg-3">
            <span>
              {t("usage.firstToken")} {(firstToken! / 1000).toFixed(2)}s
            </span>
            <span>
              {t("usage.detail.duration")} {(latency! / 1000).toFixed(2)}s
            </span>
          </div>
          <div className="flex h-1.5 w-full overflow-hidden rounded-full bg-subtle">
            <div
              className="h-full bg-warning"
              style={{ width: `${Math.max(ttftPct, 2)}%` }}
            />
            <div
              className="h-full bg-chart-usage"
              style={{ width: `${Math.max(100 - ttftPct, 2)}%` }}
            />
          </div>
        </div>
      )}
    </div>
  );
}

function useDetailSections(request: RequestLog) {
  const { t, i18n } = useTranslation();
  const { money, moneyTitle } = useMoneyFormat();
  const usd = (value: string) => money(value, 4);
  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const freshInput = request.freshInputTokens;
  const isCacheInclusive = request.inputTokens !== freshInput;
  const unpriced = isUnpricedUsage(request);
  const multiplier = parseFiniteNumber(request.costMultiplier);
  const isProxy = !request.dataSource || request.dataSource === "proxy";
  const tps = formatOutputTokensPerSecond(request);
  const estimatedTps = formatEstimatedTokensPerSecond(request);
  const latency = parseFiniteNumber(request.latencyMs);
  const firstToken = parseFiniteNumber(request.firstTokenMs);

  const basic: DetailRow[] = [
    {
      key: "time",
      label: t("usage.time"),
      value: new Date(request.createdAt * 1000).toLocaleString(locale),
    },
    {
      key: "app",
      label: t("usage.app"),
      value: appDisplayName(request.appType),
    },
    {
      key: "provider",
      label: t("usage.provider"),
      value: getUsageProviderLabel(request.providerName, t).shortLabel,
    },
    { key: "model", label: t("usage.model"), value: request.model, mono: true },
  ];
  if (isProxy) {
    basic.splice(3, 0, {
      key: "providerId",
      label: t("usage.detail.providerId"),
      value: request.providerId,
      mono: true,
    });
  }
  if (request.requestModel && request.requestModel !== request.model) {
    basic.push({
      key: "requestModel",
      label: t("usage.requestModel"),
      value: request.requestModel,
      mono: true,
    });
  }
  if (request.pricingModel && request.pricingModel !== request.model) {
    basic.push({
      key: "pricingModel",
      label: t("usage.pricingModel"),
      value: request.pricingModel,
      mono: true,
    });
  }
  if (isProxy) {
    basic.push({
      key: "source",
      label: t("usage.detail.source"),
      value: t("usage.detail.sourceProxy", { code: request.statusCode }),
      title: request.dataSource ?? "proxy",
    });
  }
  basic.push({
    key: "requestId",
    label: t("usage.requestId"),
    value: request.requestId,
    mono: true,
    copy: {
      text: request.requestId,
      label: t("usage.detail.copyRequestId"),
      copied: t("usage.detail.requestIdCopied"),
    },
  });

  const tokens: DetailRow[] = [
    {
      key: "fresh",
      label: t("usage.freshInput"),
      value: isCacheInclusive
        ? `${fmtInt(freshInput, locale)} (${t("usage.rawInputLabel")}: ${fmtInt(request.inputTokens, locale)})`
        : fmtInt(freshInput, locale),
    },
    {
      key: "output",
      label: t("usage.outputTokens"),
      value: fmtInt(request.outputTokens, locale),
    },
    {
      key: "read",
      label: t("usage.cacheReadTokens"),
      value: fmtInt(request.cacheReadTokens, locale),
    },
    {
      key: "write",
      label: t("usage.pricing.cacheWrite"),
      value: fmtInt(request.cacheCreationTokens, locale),
    },
  ];

  const cost: DetailRow[] = [
    {
      key: "input",
      label: t("usage.freshInput"),
      value: usd(request.inputCostUsd),
    },
    {
      key: "output",
      label: t("usage.outputTokens"),
      value: usd(request.outputCostUsd),
    },
    {
      key: "read",
      label: t("usage.cacheReadTokens"),
      value: usd(request.cacheReadCostUsd),
    },
    {
      key: "write",
      label: t("usage.pricing.cacheWrite"),
      value: usd(request.cacheCreationCostUsd),
    },
  ];
  if (multiplier != null && multiplier !== 1) {
    cost.push({
      key: "multiplier",
      label: t("usage.costMultiplier"),
      value: `×${request.costMultiplier}`,
    });
  }
  cost.push({
    key: "total",
    label:
      multiplier != null && multiplier !== 1
        ? `${t("usage.detail.total")} (${t("usage.withMultiplier")})`
        : t("usage.detail.total"),
    value: unpriced ? t("usage.unpriced") : usd(request.totalCostUsd),
    strong: !unpriced,
    muted: unpriced,
    title: unpriced ? undefined : moneyTitle(request.totalCostUsd, 6),
  });

  let performance: DetailRow[];
  if (!isProxy) {
    if (latency == null || latency <= 0) {
      performance = [
        {
          key: "speed",
          label: t("usage.speed"),
          value: t("usage.detail.noTimingSession"),
          muted: true,
        },
      ];
    } else {
      performance = [
        estimatedTps != null
          ? {
              key: "speed",
              label: t("usage.speed"),
              value: t("usage.speedEstimatedValue", { value: estimatedTps }),
            }
          : {
              key: "speed",
              label: t("usage.speed"),
              value:
                request.outputTokens < SPEED_ESTIMATE_MIN_OUTPUT_TOKENS
                  ? t("usage.detail.speedEstimateTooFew")
                  : "—",
              muted: true,
            },
        {
          key: "duration",
          label: t("usage.detail.durationEstimated"),
          value: `${(latency / 1000).toFixed(1)}s`,
          title: `${fmtInt(latency, locale)} ms`,
        },
      ];
      if (firstToken != null) {
        performance.splice(1, 0, {
          key: "ttft",
          label: t("usage.detail.firstTokenEstimated"),
          value: `${(firstToken / 1000).toFixed(1)}s`,
        });
      }
    }
  } else {
    const speedRow: DetailRow =
      tps != null
        ? {
            key: "speed",
            label: t("usage.speed"),
            value: t("usage.speedValue", { value: tps }),
          }
        : firstToken == null
          ? {
              key: "speed",
              label: t("usage.speed"),
              value: t("usage.detail.noFirstToken"),
              muted: true,
            }
          : request.outputTokens < SPEED_MIN_OUTPUT_TOKENS
            ? {
                key: "speed",
                label: t("usage.speed"),
                value: t("usage.detail.speedTooFew"),
                muted: true,
              }
            : {
                key: "speed",
                label: t("usage.speed"),
                value: "—",
                muted: true,
              };
    performance = [speedRow];
    if (firstToken != null) {
      performance.push({
        key: "ttft",
        label: t("usage.detail.firstToken"),
        value: `${(firstToken / 1000).toFixed(1)}s`,
      });
    }
    if (latency != null) {
      performance.push({
        key: "duration",
        label: t("usage.detail.duration"),
        value: `${(latency / 1000).toFixed(1)}s`,
        title: `${fmtInt(latency, locale)} ms`,
      });
    }
  }

  return { basic, tokens, cost, performance };
}

function RequestDetailBody({ request }: { request: RequestLog }) {
  const { t } = useTranslation();
  const { currency } = useMoneyFormat();
  const sections = useDetailSections(request);
  return (
    <div className="flex flex-col gap-5">
      <RequestAnatomyStrip request={request} />
      {request.errorMessage && (
        <section className="flex flex-col gap-1.5">
          <h3 className="m-0 text-caption font-semibold uppercase tracking-wide text-danger-text">
            {t("usage.errorMessage")}
          </h3>
          <p className="m-0 whitespace-pre-wrap break-words rounded-panel bg-danger-soft px-3.5 py-2.5 font-mono text-caption text-fg-1">
            {request.errorMessage}
          </p>
        </section>
      )}
      <DetailSection title={t("usage.basicInfo")} rows={sections.basic} />
      <DetailSection
        title={t("usage.detail.tokensTitle")}
        rows={sections.tokens}
      />
      <DetailSection
        title={t("usage.detail.costTitle", { currency })}
        rows={sections.cost}
      />
      <DetailSection
        title={t("usage.detail.performance")}
        rows={sections.performance}
      />
    </div>
  );
}

/**
 * macOS 右侧滑出 Inspector 抽屉：宽屏保留左侧列表参照，支持 ↑ / ↓ 快速翻阅相邻请求，
 * 按 Esc 或点遮罩关闭。
 */
export function RequestDetailPanel({
  requestId,
  onClose,
  requestIds = [],
  onSelectRequest,
}: RequestDetailPanelProps) {
  const { t } = useTranslation();
  const prefersReducedMotion = useReducedMotion();
  const isOpen = requestId != null;
  const {
    data: request,
    isLoading,
    error,
    refetch,
  } = useRequestDetail(requestId ?? "");

  const currentIndex =
    requestId != null ? requestIds.indexOf(requestId) : -1;
  const canPrev = currentIndex > 0 && !!onSelectRequest;
  const canNext =
    currentIndex >= 0 &&
    currentIndex < requestIds.length - 1 &&
    !!onSelectRequest;

  const goPrev = () => {
    if (canPrev) onSelectRequest!(requestIds[currentIndex - 1]);
  };
  const goNext = () => {
    if (canNext) onSelectRequest!(requestIds[currentIndex + 1]);
  };

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || isTextEditableTarget(event.target)) return;
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      } else if (event.key === "ArrowUp" && canPrev) {
        event.preventDefault();
        onSelectRequest!(requestIds[currentIndex - 1]);
      } else if (event.key === "ArrowDown" && canNext) {
        event.preventDefault();
        onSelectRequest!(requestIds[currentIndex + 1]);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [canNext, canPrev, currentIndex, isOpen, onClose, onSelectRequest, requestIds]);

  const host =
    typeof document !== "undefined"
      ? document.getElementById(CONTENT_AREA_ID)
      : null;

  return createPortal(
    <AnimatePresence>
      {isOpen && (
        <div
          className={cn(
            "inset-0 z-[60] flex justify-end",
            host ? "absolute" : "fixed",
          )}
        >
          {/* 轻透明背景：保留左侧表格参照，点击即可收起 */}
          <motion.div
            aria-hidden="true"
            initial={prefersReducedMotion ? false : { opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={prefersReducedMotion ? { opacity: 0 } : { opacity: 0 }}
            transition={{ duration: prefersReducedMotion ? 0 : 0.16 }}
            onClick={onClose}
            className="absolute inset-0 bg-overlay/35"
          />
          <motion.aside
            role="dialog"
            aria-modal="true"
            aria-label={t("usage.requestDetail")}
            initial={prefersReducedMotion ? false : { x: "100%" }}
            animate={{ x: 0 }}
            exit={prefersReducedMotion ? { opacity: 0 } : { x: "100%" }}
            transition={{
              duration: prefersReducedMotion ? 0 : 0.22,
              ease: [0.22, 1, 0.36, 1],
            }}
            className="relative z-10 flex h-full w-full max-w-[520px] flex-col border-s border-border bg-surface/95 backdrop-blur-md shadow-v7-lg"
          >
            <header className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-border px-4">
              <div className="flex min-w-0 items-center gap-2">
                <h2 className="m-0 truncate text-strong font-semibold text-fg-1">
                  {t("usage.requestDetail")}
                </h2>
                {currentIndex >= 0 && requestIds.length > 1 && (
                  <span className="rounded-[4px] bg-subtle px-1.5 py-0.5 text-badge tabular-nums text-fg-3">
                    {currentIndex + 1} / {requestIds.length}
                  </span>
                )}
              </div>
              <div className="flex items-center gap-1">
                {requestIds.length > 1 && onSelectRequest && (
                  <div className="me-1 flex items-center rounded-control border border-border bg-subtle/40 p-0.5">
                    <HoverTip
                      content={t("usage.detail.prevRequest", {
                        defaultValue: "上一条 (↑)",
                      })}
                    >
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        className="h-6 w-6"
                        disabled={!canPrev}
                        aria-label={t("usage.detail.prevRequest", {
                          defaultValue: "上一条",
                        })}
                        onClick={goPrev}
                      >
                        <ChevronUp className="h-3.5 w-3.5" />
                      </Button>
                    </HoverTip>
                    <HoverTip
                      content={t("usage.detail.nextRequest", {
                        defaultValue: "下一条 (↓)",
                      })}
                    >
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        className="h-6 w-6"
                        disabled={!canNext}
                        aria-label={t("usage.detail.nextRequest", {
                          defaultValue: "下一条",
                        })}
                        onClick={goNext}
                      >
                        <ChevronDown className="h-3.5 w-3.5" />
                      </Button>
                    </HoverTip>
                  </div>
                )}
                <HoverTip content={t("common.close", { defaultValue: "关闭" })}>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    className="h-7 w-7"
                    aria-label={t("common.close", { defaultValue: "关闭" })}
                    onClick={onClose}
                  >
                    <X className="h-4 w-4" strokeWidth={1.5} />
                  </Button>
                </HoverTip>
              </div>
            </header>

            <div className="min-h-0 flex-1 overflow-y-auto scroll-stable px-4 py-4">
              {isLoading ? (
                <div className="h-[320px] animate-pulse rounded-panel bg-subtle" />
              ) : request ? (
                <RequestDetailBody request={request} />
              ) : error ? (
                <Notice
                  tone="danger"
                  title={t("usage.requestLoadFailed")}
                  actions={
                    <Button
                      variant="neutral"
                      size="compact"
                      onClick={() => refetch()}
                    >
                      {t("common.retry")}
                    </Button>
                  }
                >
                  {extractErrorMessage(error) || String(error)}
                </Notice>
              ) : (
                <p className="py-10 text-center text-body text-fg-3">
                  {t("usage.requestNotFound")}
                </p>
              )}
            </div>
          </motion.aside>
        </div>
      )}
    </AnimatePresence>,
    host ?? document.body,
  );
}
