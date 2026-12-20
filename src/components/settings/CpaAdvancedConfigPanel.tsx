import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { parse as parseYaml, stringify as stringifyYaml } from "yaml";
import {
  AlertCircle,
  Code2,
  GitCompare,
  Loader2,
  RefreshCw,
  RotateCcw,
  Save,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Badge } from "@/components/ui/badge";
import { HelpTip } from "@/components/ui/help-tip";
import { useCpaFullConfig, usePutCpaFullConfig } from "@/lib/query/cpa";
import { useUnsavedChangesTracker } from "@/lib/unsavedChanges";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";

export interface CpaAdvancedConfigPanelProps {
  residentRunning: boolean;
}

type EditorFormat = "yaml" | "json";

interface DiffLine {
  kind: "same" | "added" | "removed";
  text: string;
}

function computeLineDiff(beforeText: string, afterText: string): DiffLine[] {
  const a = beforeText.split(/\r?\n/);
  const b = afterText.split(/\r?\n/);
  const m = a.length;
  const n = b.length;

  if (m * n > 200_000) {
    const out: DiffLine[] = [];
    const maxLen = Math.max(m, n);
    for (let i = 0; i < maxLen; i += 1) {
      if (a[i] === b[i]) {
        if (a[i] !== undefined) out.push({ kind: "same", text: a[i] });
      } else {
        if (a[i] !== undefined) out.push({ kind: "removed", text: a[i] });
        if (b[i] !== undefined) out.push({ kind: "added", text: b[i] });
      }
    }
    return out;
  }

  const dp: Uint32Array[] = Array.from(
    { length: m + 1 },
    () => new Uint32Array(n + 1),
  );
  for (let i = m - 1; i >= 0; i -= 1) {
    for (let j = n - 1; j >= 0; j -= 1) {
      if (a[i] === b[j]) {
        dp[i][j] = dp[i + 1][j + 1] + 1;
      } else {
        dp[i][j] = Math.max(dp[i + 1][j], dp[i][j + 1]);
      }
    }
  }

  const result: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      result.push({ kind: "same", text: a[i] });
      i += 1;
      j += 1;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      result.push({ kind: "removed", text: a[i] });
      i += 1;
    } else {
      result.push({ kind: "added", text: b[j] });
      j += 1;
    }
  }
  while (i < m) {
    result.push({ kind: "removed", text: a[i] });
    i += 1;
  }
  while (j < n) {
    result.push({ kind: "added", text: b[j] });
    j += 1;
  }
  return result;
}

function serializeConfig(
  config: Record<string, unknown>,
  format: EditorFormat,
): string {
  return format === "yaml"
    ? stringifyYaml(config, { indent: 2 })
    : JSON.stringify(config, null, 2);
}

function parseConfigText(
  text: string,
  format: EditorFormat,
): Record<string, unknown> {
  const parsed = format === "yaml" ? parseYaml(text) : JSON.parse(text);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Configuration root must be an object/mapping");
  }
  return parsed as Record<string, unknown>;
}

export function CpaAdvancedConfigPanel({
  residentRunning,
}: CpaAdvancedConfigPanelProps) {
  const { t } = useTranslation();
  const fullConfigQuery = useCpaFullConfig(residentRunning);
  const putConfig = usePutCpaFullConfig();

  const [format, setFormat] = useState<EditorFormat>("yaml");
  const [draftText, setDraftText] = useState("");
  const [baselineText, setBaselineText] = useState("");
  const [parseError, setParseError] = useState<string | null>(null);
  const [reviewingDiff, setReviewingDiff] = useState(false);

  const isDirty = draftText !== baselineText;
  const unsavedHandlers = useUnsavedChangesTracker(isDirty);

  useEffect(() => {
    if (!fullConfigQuery.data) return;
    const text = serializeConfig(fullConfigQuery.data.config, format);
    setBaselineText(text);
    setDraftText(text);
    setParseError(null);
    setReviewingDiff(false);
  }, [fullConfigQuery.data, format]);

  const handleSwitchFormat = (nextFormat: EditorFormat) => {
    if (nextFormat === format) return;
    try {
      const parsed = parseConfigText(draftText, format);
      const converted = serializeConfig(parsed, nextFormat);
      const nextBaseline = fullConfigQuery.data
        ? serializeConfig(fullConfigQuery.data.config, nextFormat)
        : baselineText;
      setFormat(nextFormat);
      setBaselineText(nextBaseline);
      setDraftText(converted);
      setParseError(null);
    } catch (err) {
      setParseError(extractErrorMessage(err));
    }
  };

  const diffLines = useMemo(() => {
    if (!reviewingDiff) return [];
    return computeLineDiff(baselineText, draftText);
  }, [reviewingDiff, baselineText, draftText]);

  const diffStats = useMemo(() => {
    let added = 0;
    let removed = 0;
    for (const line of diffLines) {
      if (line.kind === "added") added += 1;
      else if (line.kind === "removed") removed += 1;
    }
    return { added, removed, total: added + removed };
  }, [diffLines]);

  const handlePreviewDiff = () => {
    try {
      parseConfigText(draftText, format);
      setParseError(null);
      setReviewingDiff(true);
    } catch (err) {
      setParseError(extractErrorMessage(err));
    }
  };

  const handleDiscard = () => {
    setDraftText(baselineText);
    setParseError(null);
    setReviewingDiff(false);
  };

  const handleSave = async () => {
    let parsed: Record<string, unknown>;
    try {
      parsed = parseConfigText(draftText, format);
      setParseError(null);
    } catch (err) {
      setParseError(extractErrorMessage(err));
      return;
    }

    try {
      await putConfig.mutateAsync({
        config: parsed,
        etag: fullConfigQuery.data?.etag ?? null,
      });
      setBaselineText(draftText);
      setReviewingDiff(false);
      toast.success(
        t("cpaConfigEditor.saved", { defaultValue: "CPA 高级配置已保存" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  if (!residentRunning) {
    return (
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "flex flex-1")}>
        <div className="flex flex-1 items-center justify-center rounded-panel border border-dashed border-border bg-surface p-8 text-body text-fg-2">
          {t("cpaAuth.residentNotRunning", { defaultValue: "CPA 未运行" })}
        </div>
      </div>
    );
  }

  return (
    <div
      className={cn(
        WORKSPACE_CONTAINER_CLASS,
        "flex min-h-0 flex-1 flex-col gap-3",
      )}
      {...unsavedHandlers}
    >
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <SegmentedControl
            size="sm"
            aria-label="Config Format"
            value={format}
            onValueChange={(v) => handleSwitchFormat(v as EditorFormat)}
            items={[
              { value: "yaml", label: "YAML" },
              { value: "json", label: "JSON" },
            ]}
          />
          {fullConfigQuery.data?.etag && (
            <Badge variant="outline" className="font-mono text-[10px]">
              ETag: {fullConfigQuery.data.etag}
            </Badge>
          )}
          {isDirty && (
            <Badge variant="secondary" className="text-[10px]">
              {t("cpaConfigEditor.modified", { defaultValue: "已修改" })}
            </Badge>
          )}
          <HelpTip
            title={t("cpaConfigEditor.title", {
              defaultValue: "CPA 高级配置预览与编辑（JSON / YAML）",
            })}
          >
            {t("cpaConfigEditor.description", {
              defaultValue:
                "直接查看并编辑 /v8/management/config 完整配置，写入前将展示 Diff 对比并携带 ETag 并发校验。",
            })}
          </HelpTip>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {isDirty && (
            <Button
              variant="ghost"
              size="compact"
              disabled={putConfig.isPending}
              onClick={handleDiscard}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              {t("common.reset", { defaultValue: "还原" })}
            </Button>
          )}
          <Button
            variant="ghost"
            size="compact"
            disabled={fullConfigQuery.isFetching}
            onClick={() => void fullConfigQuery.refetch()}
          >
            {fullConfigQuery.isFetching ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            {t("common.refresh")}
          </Button>
          {reviewingDiff ? (
            <>
              <Button
                variant="neutral"
                size="compact"
                onClick={() => setReviewingDiff(false)}
              >
                <Code2 className="h-3.5 w-3.5" />
                {t("cpaConfigEditor.backToEdit", { defaultValue: "返回编辑" })}
              </Button>
              <Button
                variant="solid"
                size="compact"
                disabled={!isDirty || putConfig.isPending}
                onClick={() => void handleSave()}
              >
                {putConfig.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Save className="h-3.5 w-3.5" />
                )}
                {t("cpaConfigEditor.confirmSave", {
                  defaultValue: "确认写入 CPA",
                })}
              </Button>
            </>
          ) : (
            <Button
              variant="solid"
              size="compact"
              disabled={!isDirty}
              onClick={handlePreviewDiff}
            >
              <GitCompare className="h-3.5 w-3.5" />
              {t("cpaConfigEditor.reviewAndSave", {
                defaultValue: "对比变更并保存",
              })}
            </Button>
          )}
        </div>
      </div>

      {parseError && (
        <div
          role="alert"
          className="flex shrink-0 items-start gap-2 rounded-control border border-danger/40 bg-danger/5 px-3 py-2 text-caption text-danger-text"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span className="break-all">{parseError}</span>
        </div>
      )}

      {fullConfigQuery.isPending ? (
        <div className="flex min-h-0 flex-1 items-center justify-center rounded-panel border border-border bg-subtle text-caption text-fg-2">
          <Loader2 className="me-2 h-4 w-4 animate-spin" />
          {t("common.loading")}
        </div>
      ) : reviewingDiff ? (
        <div className="flex min-h-0 flex-1 flex-col gap-2">
          <div className="flex shrink-0 items-center gap-3 text-caption text-fg-2">
            <span>
              {t("cpaConfigEditor.diffSummary", {
                count: diffStats.total,
                defaultValue: `共 ${diffStats.total} 行变更`,
              })}
            </span>
            <span className="font-mono text-success">+{diffStats.added}</span>
            <span className="font-mono text-danger-text">
              -{diffStats.removed}
            </span>
          </div>
          <div className="min-h-0 flex-1 overflow-auto rounded-panel border border-border bg-subtle py-1 font-mono text-[11px] leading-relaxed">
            {diffLines.map((line, idx) => (
              <div
                key={idx}
                className={cn(
                  "px-3 py-0.5 whitespace-pre-wrap break-all",
                  line.kind === "added" && "bg-success/15 text-success",
                  line.kind === "removed" && "bg-danger/15 text-danger-text",
                  line.kind === "same" && "text-fg-2",
                )}
              >
                <span className="me-2 inline-block w-3 select-none opacity-70">
                  {line.kind === "added"
                    ? "+"
                    : line.kind === "removed"
                      ? "-"
                      : " "}
                </span>
                {line.text}
              </div>
            ))}
          </div>
        </div>
      ) : (
        <Textarea
          value={draftText}
          onChange={(e) => {
            setDraftText(e.target.value);
            setParseError(null);
          }}
          spellCheck={false}
          className="min-h-0 flex-1 resize-none rounded-panel font-mono text-xs leading-relaxed"
        />
      )}
    </div>
  );
}
