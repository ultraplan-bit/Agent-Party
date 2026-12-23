import { type CSSProperties, type ReactNode } from "react";
import { ArrowDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage } from "@/utils/errorUtils";
import { ReaderContext } from "./context";
import { SessionOutline } from "./SessionOutline";
import {
  SessionReaderHeader,
  SessionReaderToolbar,
} from "./SessionReaderHeader";
import { useSessionReader } from "./useSessionReader";
import { createSessionRowRenderer } from "./sessionRowRenderer";
import type { SessionReaderProps } from "./readerState";
import { useSessionHandoff } from "../handoff/useSessionHandoff";
import { SessionHandoffButton } from "../handoff/SessionHandoffButton";
import { SessionHandoffBanner } from "../handoff/SessionHandoffBanner";
import { SessionHandoffDialog } from "../handoff/SessionHandoffDialog";
export { type SessionReaderProps } from "./readerState";

export function SessionReader({
  session,
  appName,
  transcript,
  listQuery,
  initialFind,
  launchTerminal,
  hasPrev,
  hasNext,
  onPrev,
  onNext,
  onBack,
  onLaunch,
  onCopy,
  onOpenTerminalSettings,
  onReload,
  onDelete,
  onRefreshSessions,
  onNavigateToSession,
}: SessionReaderProps) {
  const {
    t,
    rt,
    scrollRef,
    findInputRef,
    findButtonRef,
    filter,
    setFilter,
    expandAll,
    showInjected,
    setShowInjected,
    includeThinking,
    setIncludeThinking,
    findOpen,
    findQuery,
    setFindQuery,
    setFindIndex,
    flashKey,
    setAtBottom,
    outlineOpen,
    toggleOutline,
    style,
    failed,
    messages,
    turns,
    turnIndex,
    model,
    title,
    rows,
    agentStartKeys,
    findTotal,
    findCurrent,
    activeKey,
    virtualizer,
    jumpToQuestion,
    jumpToReply,
    jumpToChapter,
    toggleTurn,
    toggleStep,
    handleExpandAll,
    copyTurn,
    copyMarkdown,
    exportMarkdownFile,
    openFind,
    closeFind,
    stepFind,
    scrollToLatest,
    context,
    noResumeReason,
    loadingFirst,
    progress,
    activeTurn,
    showLatest,
  } = useSessionReader({
    session,
    appName,
    transcript,
    listQuery,
    initialFind,
    onCopy,
  });
  const handoff = useSessionHandoff({
    session,
    title,
    onCopy,
    onRefreshSessions,
    onNavigateToSession,
  });
  const renderRow = createSessionRowRenderer({
    filter,
    messages,
    turns,
    agentStartKeys,
    toggleTurn,
    toggleStep,
    copyTurn,
  });

  let body: ReactNode;
  if (failed) {
    body = (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 pb-10 text-center">
        <p className="m-0 text-section text-fg-1">
          {t("sessionManager.readFailed", { defaultValue: "无法读取这个会话" })}
        </p>
        <code className="max-w-[560px] whitespace-pre-wrap rounded-[8px] bg-subtle px-2.5 py-1.5 text-left font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
          {extractErrorMessage(transcript.error) || String(transcript.error)}
        </code>
        <div className="mt-2 flex gap-2">
          <Button variant="neutral" size="regular" onClick={onReload}>
            {t("common.retry", { defaultValue: "重试" })}
          </Button>
          {session.sourcePath && (
            <Button
              variant="neutral"
              size="regular"
              onClick={() =>
                onCopy(
                  session.sourcePath!,
                  t("sessionManager.sourcePathCopied", {
                    defaultValue: "已复制源文件路径",
                  }),
                )
              }
            >
              {t("sessionManager.copySourcePath", {
                defaultValue: "复制源文件路径",
              })}
            </Button>
          )}
        </div>
      </div>
    );
  } else if (loadingFirst) {
    body = (
      <div
        role="status"
        className="flex flex-1 items-center justify-center text-body text-fg-2"
      >
        {t("sessionManager.loadingMessages", {
          defaultValue: "加载会话内容中...",
        })}
      </div>
    );
  } else if (rows.length === 0) {
    body = (
      <div className="flex flex-1 items-center justify-center px-6 text-body text-fg-2">
        {filter === "changes" && messages.length > 0
          ? rt("noChanges")
          : t("sessionManager.emptySession", {
              defaultValue: "这个会话没有可显示的消息",
            })}
      </div>
    );
  } else {
    body = (
      <div
        ref={scrollRef}
        role="region"
        aria-label={rt("conversationRegion")}
        onScroll={(event) => {
          const el = event.currentTarget;
          const bottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 24;
          setAtBottom((current) => (current === bottom ? current : bottom));
        }}
        className="min-h-0 flex-1 overflow-y-auto scroll-stable overscroll-contain px-6"
      >
        <div
          className="relative w-full"
          style={{ height: virtualizer.getTotalSize() }}
        >
          {virtualizer.getVirtualItems().map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            const active = row.key === activeKey || row.key === flashKey;
            return (
              <div
                key={item.key}
                data-index={item.index}
                data-row-kind={row.kind}
                ref={virtualizer.measureElement}
                className="absolute left-0 top-0 w-full"
                style={{ transform: `translateY(${item.start}px)` }}
              >
                <div
                  className={cn(
                    "mx-auto w-full max-w-[820px] rounded-panel transition-shadow motion-reduce:transition-none",
                    active && "ring-2 ring-ring ring-offset-2 ring-offset-app",
                  )}
                >
                  {renderRow(row)}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    );
  }

  return (
    <ReaderContext.Provider value={context}>
      <div
        data-reader-style={style.id}
        className="flex min-h-0 flex-1 flex-col"
        style={
          { "--reader-accent": `var(${style.accentVar})` } as CSSProperties
        }
      >
        <SessionReaderHeader
          session={session}
          title={title}
          appName={appName}
          launchTerminal={launchTerminal}
          hasPrev={hasPrev}
          hasNext={hasNext}
          canCopyMarkdown={!failed && rows.length > 0}
          includeThinking={includeThinking}
          onIncludeThinkingChange={setIncludeThinking}
          onPrev={onPrev}
          onNext={onNext}
          onBack={onBack}
          onLaunch={onLaunch}
          onCopy={onCopy}
          onCopyMarkdown={copyMarkdown}
          onExportMarkdown={exportMarkdownFile}
          onOpenTerminalSettings={onOpenTerminalSettings}
          onReload={onReload}
          onDelete={onDelete}
          handoffAction={
            <SessionHandoffButton
              disabled={!handoff.canHandoff || failed}
              running={handoff.runState.phase === "running"}
              canFork={handoff.canFork}
              targetProvider={handoff.targetProvider}
              targets={handoff.targets}
              onSelectTarget={handoff.setTargetProvider}
              onQuickHandoff={() => void handoff.executeHandoff()}
              onOpenPreview={() => handoff.openPreviewDialog()}
              onCopyContext={() => void handoff.copyHandoffOnly()}
              onForkSession={() => void handoff.forkCurrentSession()}
            />
          }
        />
        <SessionReaderToolbar
          session={session}
          failed={failed}
          turnIndex={turnIndex}
          messageCount={messages.length}
          model={model}
          progress={progress}
          noResumeReason={noResumeReason}
          filter={filter}
          onFilterChange={setFilter}
          expandAll={expandAll}
          onExpandAllChange={handleExpandAll}
          showInjected={showInjected}
          onShowInjectedChange={setShowInjected}
          outlineOpen={outlineOpen}
          onToggleOutline={toggleOutline}
          find={{
            open: findOpen,
            query: findQuery,
            current: findCurrent,
            total: findTotal,
          }}
          findInputRef={findInputRef}
          findButtonRef={findButtonRef}
          onOpenFind={openFind}
          onCloseFind={closeFind}
          onFindQueryChange={(value) => {
            setFindQuery(value);
            setFindIndex(1);
          }}
          onStepFind={stepFind}
          canExportMarkdown={!failed && rows.length > 0}
          onExportMarkdown={exportMarkdownFile}
          lineage={handoff.lineage}
          onNavigateToSession={onNavigateToSession}
        />
        <SessionHandoffBanner
          state={handoff.runState}
          onDismiss={handoff.dismissRunState}
          onCancel={() => void handoff.cancelRunningHandoff()}
          onCopy={onCopy}
          onLaunchTerminal={(cmd) => void handoff.launchTargetTerminal(cmd)}
          onOpenNewSession={(providerId, sessionId) =>
            void handoff.openTargetSession(providerId, sessionId)
          }
          onOpenPreview={() => handoff.openPreviewDialog()}
        />
        <SessionHandoffDialog
          open={handoff.dialogOpen}
          onOpenChange={handoff.setDialogOpen}
          targetProvider={handoff.targetProvider}
          onTargetChange={handoff.setTargetProvider}
          targets={handoff.targets}
          budgetPreset={handoff.budgetPreset}
          onBudgetChange={handoff.setBudgetPreset}
          includeGitSnapshot={handoff.includeGitSnapshot}
          onIncludeGitSnapshotChange={handoff.setIncludeGitSnapshot}
          redactSecrets={handoff.redactSecrets}
          onRedactSecretsChange={handoff.setRedactSecrets}
          preferSwitchBack={handoff.preferSwitchBack}
          onPreferSwitchBackChange={handoff.setPreferSwitchBack}
          openTerminalAfter={handoff.openTerminalAfter}
          onOpenTerminalAfterChange={handoff.setOpenTerminalAfter}
          userInstruction={handoff.userInstruction}
          onUserInstructionChange={handoff.setUserInstruction}
          preview={handoff.preview}
          previewLoading={handoff.previewLoading}
          previewError={handoff.previewError}
          editedPrompt={handoff.editedPrompt}
          onEditedPromptChange={handoff.setEditedPrompt}
          onCopy={onCopy}
          onExecute={(openTerminal) =>
            void handoff.executeHandoff({
              edited: handoff.editedPrompt,
              openTerminal,
            })
          }
        />
        <div className="flex min-h-0 flex-1">
          <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
            {body}
            {showLatest && (
              <Button
                variant="neutral"
                size="regular"
                aria-label={t("sessionManager.jumpLatest", {
                  defaultValue: "跳到最新消息",
                })}
                onClick={scrollToLatest}
                className="absolute bottom-4 end-6 gap-1.5 pe-3 ps-2.5 shadow-v7-md"
              >
                <ArrowDown className="h-3.5 w-3.5" strokeWidth={2} />
                {t("sessionManager.latest", { defaultValue: "最新" })}
              </Button>
            )}
          </div>
          {outlineOpen && !failed && turns.length > 0 && (
            <SessionOutline
              turns={turns}
              activeTurn={activeTurn}
              onJumpQuestion={jumpToQuestion}
              onJumpReply={jumpToReply}
              onJumpChapter={jumpToChapter}
            />
          )}
        </div>
      </div>
    </ReaderContext.Provider>
  );
}
