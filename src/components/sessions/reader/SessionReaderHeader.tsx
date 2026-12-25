import { memo, useContext, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Folder,
  MoreHorizontal,
  Play,
  SquareTerminal,
} from "lucide-react";
import { AppGlyph } from "@/components/shell/AppGlyph";
import {
  AppPageHeader,
  WindowControlsContext,
} from "@/components/shell/AppPageHeader";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { DRAG_REGION_ATTR } from "@/lib/platform";
import { cn } from "@/lib/utils";
import type { SessionMeta } from "@/types";
import { sessionMenuItemClass } from "../SessionItem";
import {
  buildCdResumeCommand,
  canDeleteSession,
  nativeDeleteHintKey,
  isSessionAppId,
} from "../utils";
import { useReaderT } from "./i18n";
import { readerIconButton } from "./readerStyles";
export { SessionReaderToolbar } from "./SessionReaderToolbar";

// ─── 页头：返回、标题、上一个 / 下一个、恢复、⋯ ───────────────────────────

export interface SessionReaderHeaderProps {
  session: SessionMeta;
  title: string;
  appName: string;
  launchTerminal: string | null;
  hasPrev: boolean;
  hasNext: boolean;
  canCopyMarkdown: boolean;
  includeThinking: boolean;
  onIncludeThinkingChange: (value: boolean) => void;
  onPrev: () => void;
  onNext: () => void;
  onBack: () => void;
  onLaunch: () => void;
  onCopy: (text: string, message: string) => void;
  onCopyMarkdown: () => void;
  onExportMarkdown: () => void;
  onOpenTerminalSettings: () => void;
  onReload: () => void;
  onDelete: () => void;
  handoffAction?: ReactNode;
}

export const SessionReaderHeader = memo(function SessionReaderHeader({
  session,
  title,
  appName,
  launchTerminal,
  hasPrev,
  hasNext,
  canCopyMarkdown,
  includeThinking,
  onIncludeThinkingChange,
  onPrev,
  onNext,
  onBack,
  onLaunch,
  onCopy,
  onCopyMarkdown,
  onExportMarkdown,
  onOpenTerminalSettings,
  onReload,
  onDelete,
  handoffAction,
}: SessionReaderHeaderProps) {
  const { t } = useTranslation();
  const rt = useReaderT();
  const appId = isSessionAppId(session.providerId) ? session.providerId : null;
  const isCodex = session.providerId === "codex";
  const command = session.resumeCommand;
  const deletable = canDeleteSession(session);

  const launchLabel = launchTerminal
    ? t("sessionManager.resumeIn", {
        defaultValue: "在 {{terminal}} 中恢复",
        terminal: launchTerminal,
      })
    : null;

  const copyResume = () =>
    command &&
    onCopy(
      command,
      launchTerminal
        ? t("sessionManager.resumeCommandCopied", {
            defaultValue: "已复制恢复命令",
          })
        : t("sessionManager.resumeCopiedNoLaunch", {
            defaultValue:
              "已复制恢复命令。这个平台暂不支持一键恢复，请在项目目录下粘贴到终端运行",
          }),
    );

  let resume: ReactNode;
  if (command && launchLabel) {
    resume = (
      <div className="flex shrink-0">
        <Button
          variant="solid"
          size="regular"
          onClick={onLaunch}
          className="rounded-e-none pe-3.5 ps-3"
        >
          <Play className="h-3.5 w-3.5" strokeWidth={2} />
          {launchLabel}
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="solid"
              size="regular"
              aria-label={t("sessionManager.moreResumeOptions", {
                defaultValue: "更多恢复方式",
              })}
              className="w-8 rounded-s-none border-s border-s-white/25 px-0"
            >
              <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="start"
            className="w-[300px] max-w-[calc(100vw-32px)] rounded-panel p-1 shadow-v7-md"
          >
            <DropdownMenuItem
              className={sessionMenuItemClass}
              onSelect={onLaunch}
            >
              <Play className="h-3.5 w-3.5 text-fg-2" strokeWidth={1.5} />
              {launchLabel}
            </DropdownMenuItem>
            <DropdownMenuItem
              className={sessionMenuItemClass}
              title={command}
              onSelect={copyResume}
            >
              <Copy className="h-3.5 w-3.5 text-fg-2" strokeWidth={1.5} />
              <span className="shrink-0">
                {t("sessionManager.copyResumeCommand", {
                  defaultValue: "复制恢复命令",
                })}
              </span>
              <span
                aria-hidden="true"
                className="min-w-0 flex-1 truncate text-right font-mono text-caption text-fg-3"
              >
                {command}
              </span>
            </DropdownMenuItem>
            {session.projectDir && (
              <DropdownMenuItem
                className={sessionMenuItemClass}
                onSelect={() =>
                  onCopy(
                    buildCdResumeCommand(session.projectDir!, command),
                    t("sessionManager.cdResumeCopied", {
                      defaultValue: "已复制「进入目录并恢复」命令",
                    }),
                  )
                }
              >
                <Folder className="h-3.5 w-3.5 text-fg-2" strokeWidth={1.5} />
                {t("sessionManager.copyCdResume", {
                  defaultValue: "复制「进入目录并恢复」命令",
                })}
              </DropdownMenuItem>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem
              className={sessionMenuItemClass}
              onSelect={onOpenTerminalSettings}
            >
              <SquareTerminal
                className="h-3.5 w-3.5 text-fg-2"
                strokeWidth={1.5}
              />
              {t("sessionManager.changeTerminal", {
                defaultValue: "更换首选终端…",
              })}
            </DropdownMenuItem>
            {isCodex && (
              <p className="-mx-1 -mb-1 mt-1 border-t border-border px-3.5 pb-2.5 pt-2 text-caption text-fg-2">
                {t("sessionManager.codexResumeNote", {
                  defaultValue:
                    "切换过供应商后，旧会话可能无法继续：Codex 按供应商分开保存历史。",
                })}
              </p>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    );
  } else {
    // 不能一键恢复：有命令就复制；没有命令按钮禁用，信息栏下面写原因
    resume = (
      <Button
        variant="solid"
        size="regular"
        aria-disabled={command ? undefined : true}
        aria-describedby={command ? undefined : "session-resume-note"}
        onClick={command ? copyResume : undefined}
        className={cn(
          "shrink-0 pe-3.5 ps-3",
          !command && "cursor-not-allowed opacity-45 hover:bg-action",
        )}
      >
        {command || !launchTerminal ? (
          <Copy className="h-3.5 w-3.5" strokeWidth={2} />
        ) : (
          <Play className="h-3.5 w-3.5" strokeWidth={2} />
        )}
        {launchLabel && !command
          ? launchLabel
          : t("sessionManager.copyResumeCommand", {
              defaultValue: "复制恢复命令",
            })}
      </Button>
    );
  }

  const moreMenu = (
    <DropdownMenu>
      <HoverTip content={t("common.more", { defaultValue: "更多" })}>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            id="session-reader-more"
            aria-label={t("sessionManager.moreFor", {
              defaultValue: "{{title}} 的更多操作",
              title,
            })}
            className={cn(readerIconButton, "h-8 w-8")}
          >
            <MoreHorizontal className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </DropdownMenuTrigger>
      </HoverTip>
      <DropdownMenuContent
        align="end"
        className="w-[230px] rounded-panel p-1 shadow-v7-md"
      >
        <DropdownMenuItem
          className={sessionMenuItemClass}
          disabled={!canCopyMarkdown}
          onSelect={onCopyMarkdown}
        >
          {t("sessionManager.copyAsMarkdown", {
            defaultValue: "复制整段为 Markdown",
          })}
        </DropdownMenuItem>
        <DropdownMenuItem
          className={sessionMenuItemClass}
          disabled={!canCopyMarkdown}
          onSelect={onExportMarkdown}
        >
          {rt("exportMarkdown")}
        </DropdownMenuItem>
        <DropdownMenuCheckboxItem
          // 左边留出勾选标记的位置，避免和文字重叠
          className={cn(sessionMenuItemClass, "ps-8")}
          checked={includeThinking}
          onCheckedChange={(value) => onIncludeThinkingChange(value === true)}
          onSelect={(event) => event.preventDefault()}
        >
          {rt("copyWithThinking")}
        </DropdownMenuCheckboxItem>
        <DropdownMenuItem
          className={sessionMenuItemClass}
          onSelect={() =>
            onCopy(
              session.sessionId,
              t("sessionManager.sessionIdCopied", {
                defaultValue: "已复制会话 ID",
              }),
            )
          }
        >
          {t("sessionManager.copySessionId", { defaultValue: "复制会话 ID" })}
        </DropdownMenuItem>
        <DropdownMenuItem
          className={sessionMenuItemClass}
          disabled={!session.sourcePath}
          onSelect={() =>
            session.sourcePath &&
            onCopy(
              session.sourcePath,
              t("sessionManager.sourcePathCopied", {
                defaultValue: "已复制源文件路径",
              }),
            )
          }
        >
          {t("sessionManager.copySourcePath", {
            defaultValue: "复制源文件路径",
          })}
        </DropdownMenuItem>
        <DropdownMenuItem className={sessionMenuItemClass} onSelect={onReload}>
          {t("sessionManager.reload", { defaultValue: "重新读取" })}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          className={cn(
            sessionMenuItemClass,
            deletable ? "text-danger-text" : "text-fg-3",
          )}
          disabled={!deletable}
          onSelect={onDelete}
        >
          {t("sessionManager.deleteEllipsis", { defaultValue: "删除…" })}
        </DropdownMenuItem>
        {!deletable &&
          ["mcode", "dsh", "copilot", "workbuddy", "codebuddy"].includes(
            session.providerId,
          ) && (
            <p className="px-2.5 pb-1.5 text-caption text-fg-2">
              {t(
                nativeDeleteHintKey(session) ??
                  "sessionManager.mcodeDeleteHint",
                {
                  defaultValue: "请在 MiniMax Code 中删除",
                },
              )}
            </p>
          )}
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const windowControls = useContext(WindowControlsContext);
  const titleDragAttr = windowControls
    ? { "data-tauri-drag-region": true }
    : DRAG_REGION_ATTR;
  return (
    <AppPageHeader
      variant="app"
      truncateTitle
      leading={
        <HoverTip content={t("sessionManager.back", { defaultValue: "返回" })}>
          <button
            type="button"
            id="session-reader-back"
            aria-label={t("sessionManager.backToList", {
              defaultValue: "返回会话列表",
            })}
            onClick={onBack}
            className={readerIconButton}
          >
            <ArrowLeft className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </HoverTip>
      }
      icon={
        appId ? (
          <AppGlyph app={appId} size={16} badgeClassName="bg-app" />
        ) : undefined
      }
      title={
        <span {...titleDragAttr} title={title}>
          {title}
        </span>
      }
      titleExtra={
        <span className="sr-only">
          {t("sessionManager.sessionOf", {
            defaultValue: "{{app}} 的会话",
            app: appName,
          })}
        </span>
      }
      actions={
        <>
          <div className="flex shrink-0 items-center">
            <HoverTip
              content={t("sessionManager.prevShort", {
                defaultValue: "上一个",
              })}
            >
              <button
                type="button"
                aria-label={t("sessionManager.prevSession", {
                  defaultValue: "上一个会话",
                })}
                disabled={!hasPrev}
                onClick={onPrev}
                className={cn(readerIconButton, "h-8 w-8")}
              >
                <ChevronLeft className="h-4 w-4" strokeWidth={1.5} />
              </button>
            </HoverTip>
            <HoverTip
              content={t("sessionManager.nextShort", {
                defaultValue: "下一个",
              })}
            >
              <button
                type="button"
                aria-label={t("sessionManager.nextSession", {
                  defaultValue: "下一个会话",
                })}
                disabled={!hasNext}
                onClick={onNext}
                className={cn(readerIconButton, "h-8 w-8")}
              >
                <ChevronRight className="h-4 w-4" strokeWidth={1.5} />
              </button>
            </HoverTip>
          </div>
          {handoffAction}
          {resume}
          {moreMenu}
        </>
      }
    />
  );
});
