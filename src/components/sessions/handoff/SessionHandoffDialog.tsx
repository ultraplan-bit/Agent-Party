import { memo } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowRightLeft,
  Copy,
  GitBranch,
  History,
  Loader2,
  RotateCcw,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { fieldClass } from "@/components/ui/input";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { cn } from "@/lib/utils";
import type {
  HandoffBudgetPreset,
  HandoffPreview,
  TargetHandoffCapability,
} from "@/types";
import { isSessionAppId } from "../utils";
import { HANDOFF_PRIMARY_TARGETS } from "./useSessionHandoff";

export interface SessionHandoffDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  targetProvider: string;
  onTargetChange: (target: string) => void;
  targets: TargetHandoffCapability[];
  budgetPreset: HandoffBudgetPreset;
  onBudgetChange: (preset: HandoffBudgetPreset) => void;
  includeGitSnapshot: boolean;
  onIncludeGitSnapshotChange: (value: boolean) => void;
  redactSecrets: boolean;
  onRedactSecretsChange: (value: boolean) => void;
  preferSwitchBack: boolean;
  onPreferSwitchBackChange: (value: boolean) => void;
  openTerminalAfter: boolean;
  onOpenTerminalAfterChange: (value: boolean) => void;
  userInstruction: string;
  onUserInstructionChange: (value: string) => void;
  preview: HandoffPreview | null;
  previewLoading: boolean;
  previewError: string | null;
  editedPrompt: string | null;
  onEditedPromptChange: (value: string | null) => void;
  onCopy: (text: string, message: string) => void;
  onExecute: (openTerminal: boolean) => void;
}

export const SessionHandoffDialog = memo(function SessionHandoffDialog({
  open,
  onOpenChange,
  targetProvider,
  onTargetChange,
  targets,
  budgetPreset,
  onBudgetChange,
  includeGitSnapshot,
  onIncludeGitSnapshotChange,
  redactSecrets,
  onRedactSecretsChange,
  preferSwitchBack,
  onPreferSwitchBackChange,
  openTerminalAfter,
  onOpenTerminalAfterChange,
  userInstruction,
  onUserInstructionChange,
  preview,
  previewLoading,
  previewError,
  editedPrompt,
  onEditedPromptChange,
  onCopy,
  onExecute,
}: SessionHandoffDialogProps) {
  const { t } = useTranslation();
  const targetLabel = isSessionAppId(targetProvider)
    ? APP_DISPLAY_NAME[targetProvider]
    : targetProvider;
  const activePrompt = editedPrompt ?? preview?.promptText ?? "";
  const isEdited =
    editedPrompt !== null && editedPrompt !== (preview?.promptText ?? "");
  const capability =
    targets.find((item) => item.providerId === targetProvider) ??
    preview?.targetCapability;
  const canProtocolDeliver =
    capability?.support === "protocol_direct" && capability.installed;

  const stats = preview?.stats;
  const switchBack = preview?.switchBack;
  const omittedText =
    stats && stats.omittedRanges.length > 0
      ? stats.omittedRanges
          .map((r) =>
            r.startTurn === r.endTurn
              ? `#${r.startTurn}`
              : `#${r.startTurn}–${r.endTurn}`,
          )
          .join(", ")
      : null;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[86vh] max-w-[780px] flex-col gap-4 rounded-dialog border-border bg-surface p-6 shadow-v7-lg sm:rounded-dialog">
        <div className="space-y-1">
          <DialogTitle className="text-section font-semibold text-fg-1">
            {t("sessionManager.handoff.dialogTitle", {
              defaultValue: "预览与编辑交接上下文",
            })}
          </DialogTitle>
          <DialogDescription className="text-caption text-fg-2">
            {t("sessionManager.handoff.dialogDesc", {
              defaultValue:
                "通过结构化协议直接为目标 Agent 创建或续接会话并注入上下文，不写入临时文件，也不改写原会话。",
            })}
          </DialogDescription>
        </div>

        {/* 目标 Agent + 预算档位 */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-caption text-fg-2">
              {t("sessionManager.handoff.targetLabel", {
                defaultValue: "目标 Agent",
              })}
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              {HANDOFF_PRIMARY_TARGETS.map((id) => {
                const selected = targetProvider === id;
                const cap = targets.find((item) => item.providerId === id);
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => onTargetChange(id)}
                    className={cn(
                      "inline-flex items-center gap-1.5 rounded-[8px] border px-2.5 py-1 text-caption transition-colors",
                      selected
                        ? "border-fg-1 bg-selected font-medium text-fg-1"
                        : "border-border bg-surface text-fg-2 hover:bg-hover hover:text-fg-1",
                    )}
                  >
                    <AppGlyph
                      app={id}
                      size={14}
                      badgeClassName="bg-transparent"
                    />
                    <span>{APP_DISPLAY_NAME[id]}</span>
                    {cap && !cap.installed && (
                      <span className="text-fg-3">
                        {t("sessionManager.handoff.cliMissingBadge", {
                          defaultValue: "未安装",
                        })}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </div>

          <SegmentedControl<HandoffBudgetPreset>
            size="sm"
            aria-label={t("sessionManager.handoff.budgetLabel", {
              defaultValue: "上下文预算",
            })}
            value={budgetPreset}
            onValueChange={onBudgetChange}
            items={[
              {
                value: "compact",
                label: t("sessionManager.handoff.budgetCompact", {
                  defaultValue: "精简",
                }),
              },
              {
                value: "standard",
                label: t("sessionManager.handoff.budgetStandard", {
                  defaultValue: "标准",
                }),
              },
              {
                value: "extended",
                label: t("sessionManager.handoff.budgetExtended", {
                  defaultValue: "宽松",
                }),
              },
            ]}
          />
        </div>

        {/* 切回原 Agent 增量同步提示（Paseo Ferry 机制） */}
        {switchBack && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-caption">
            <label className="inline-flex cursor-pointer items-center gap-2 text-fg-1">
              <input
                type="checkbox"
                checked={preferSwitchBack}
                onChange={(e) => onPreferSwitchBackChange(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-border accent-action"
              />
              <History className="h-3.5 w-3.5 text-emerald-600 dark:text-emerald-400" />
              <span>
                {t("sessionManager.handoff.switchBackHint", {
                  defaultValue:
                    "切回增量模式：续接同任务链中已有的 {{target}} 会话（仅同步第 #{{turn}} 轮起的新进展）",
                  target: targetLabel,
                  turn: switchBack.deltaStartTurn,
                })}
              </span>
            </label>
            <span className="font-mono text-fg-3">
              {switchBack.priorSessionId.slice(0, 12)}
            </span>
          </div>
        )}

        {/* 选项开关 + 统计摘要 */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] border border-border bg-subtle/50 px-3 py-2 text-caption">
          <div className="flex flex-wrap items-center gap-4">
            <label className="inline-flex cursor-pointer items-center gap-1.5 text-fg-1">
              <input
                type="checkbox"
                checked={includeGitSnapshot}
                onChange={(e) => onIncludeGitSnapshotChange(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-border accent-action"
              />
              <GitBranch className="h-3.5 w-3.5 text-fg-2" />
              {t("sessionManager.handoff.includeGit", {
                defaultValue: "附带当前 Git 工作区状态",
              })}
            </label>
            <label className="inline-flex cursor-pointer items-center gap-1.5 text-fg-1">
              <input
                type="checkbox"
                checked={redactSecrets}
                onChange={(e) => onRedactSecretsChange(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-border accent-action"
              />
              <ShieldCheck className="h-3.5 w-3.5 text-fg-2" />
              {t("sessionManager.handoff.redactSecrets", {
                defaultValue: "凭据脱敏",
              })}
            </label>
          </div>

          {stats && (
            <div className="flex flex-wrap items-center gap-x-2.5 gap-y-0.5 tabular-nums text-fg-2">
              <span>~{stats.estimatedTokens.toLocaleString()} tokens</span>
              <span>{(stats.payloadBytes / 1024).toFixed(1)} KB</span>
              <span>
                {stats.includedTurns}/{stats.totalTurns}{" "}
                {t("sessionManager.handoff.turnsUnit", { defaultValue: "轮" })}
              </span>
              {omittedText && (
                <span className="text-amber-600 dark:text-amber-400">
                  {t("sessionManager.handoff.omittedLabel", {
                    defaultValue: "已省略 {{ranges}}",
                    ranges: omittedText,
                  })}
                </span>
              )}
              {stats.redactionCount > 0 && (
                <span>
                  {t("sessionManager.handoff.redactedCount", {
                    defaultValue: "已脱敏 {{count}} 处",
                    count: stats.redactionCount,
                  })}
                </span>
              )}
            </div>
          )}
        </div>

        {/* 给新 Agent 的附加指示（永不截断） */}
        <div className="space-y-1">
          <label
            htmlFor="handoff-user-instruction"
            className="block text-caption font-medium text-fg-1"
          >
            {t("sessionManager.handoff.instructionLabel", {
              defaultValue: "给新 Agent 的指令（可选，永不被裁剪）",
            })}
          </label>
          <input
            id="handoff-user-instruction"
            type="text"
            value={userInstruction}
            onChange={(e) => onUserInstructionChange(e.target.value)}
            placeholder={t("sessionManager.handoff.instructionPlaceholder", {
              defaultValue:
                "留空则让新 Agent 只读吸收上下文并确认下一步；也可直接填写接下来要做的任务",
            })}
            className={cn(fieldClass, "h-8 w-full px-2.5 text-caption")}
          />
        </div>

        {/* 可编辑的交接上下文正文 */}
        <div className="flex min-h-0 flex-1 flex-col gap-1">
          <div className="flex items-center justify-between">
            <span className="text-caption font-medium text-fg-1">
              {t("sessionManager.handoff.previewBodyLabel", {
                defaultValue: "交接正文（发送前可自由增删）",
              })}
            </span>
            {isEdited && (
              <button
                type="button"
                onClick={() => onEditedPromptChange(null)}
                className="inline-flex items-center gap-1 text-caption text-fg-2 hover:text-fg-1"
              >
                <RotateCcw className="h-3 w-3" />
                {t("sessionManager.handoff.resetEdit", {
                  defaultValue: "恢复自动生成内容",
                })}
              </button>
            )}
          </div>
          {previewLoading && !activePrompt ? (
            <div className="flex h-52 items-center justify-center gap-2 rounded-[8px] border border-border bg-subtle/40 text-caption text-fg-2">
              <Loader2 className="h-4 w-4 animate-spin" />
              {t("sessionManager.handoff.buildingPreview", {
                defaultValue: "正在裁剪历史并采集工作区状态…",
              })}
            </div>
          ) : previewError ? (
            <div className="rounded-[8px] border border-border bg-subtle/40 p-3 text-caption text-danger-text">
              {previewError}
            </div>
          ) : (
            <textarea
              value={activePrompt}
              onChange={(e) => onEditedPromptChange(e.target.value)}
              spellCheck={false}
              className={cn(
                fieldClass,
                "min-h-[200px] flex-1 resize-none p-3 font-mono text-caption leading-relaxed",
              )}
            />
          )}
        </div>

        {capability && !canProtocolDeliver && capability.reason && (
          <p className="m-0 text-caption text-amber-600 dark:text-amber-400">
            {capability.reason}
          </p>
        )}

        {/* 底部动作栏 */}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex flex-wrap items-center gap-3">
            <Button
              variant="neutral"
              size="regular"
              disabled={!activePrompt}
              onClick={() =>
                onCopy(
                  activePrompt,
                  t("sessionManager.handoff.copiedContext", {
                    defaultValue: "已复制交接上下文",
                  }),
                )
              }
            >
              <Copy className="h-3.5 w-3.5" />
              {t("sessionManager.handoff.copyOnly", {
                defaultValue: "仅复制交接上下文",
              })}
            </Button>
            <label className="inline-flex cursor-pointer items-center gap-1.5 text-caption text-fg-2">
              <input
                type="checkbox"
                checked={openTerminalAfter}
                onChange={(e) => onOpenTerminalAfterChange(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-border accent-action"
              />
              <Terminal className="h-3.5 w-3.5" />
              {t("sessionManager.handoff.autoOpenTerminal", {
                defaultValue: "完成后自动在终端接管",
              })}
            </label>
          </div>
          <div className="flex items-center gap-2">
            <Button
              variant="neutral"
              size="regular"
              onClick={() => onOpenChange(false)}
            >
              {t("common.cancel", { defaultValue: "取消" })}
            </Button>
            <Button
              variant="solid"
              size="regular"
              disabled={!activePrompt || !canProtocolDeliver}
              onClick={() => onExecute(openTerminalAfter)}
            >
              <ArrowRightLeft className="h-3.5 w-3.5" />
              {t("sessionManager.handoff.confirmTransfer", {
                defaultValue: "转移到 {{target}}",
                target: targetLabel,
              })}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
});
