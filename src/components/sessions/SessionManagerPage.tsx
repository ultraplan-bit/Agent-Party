import { SessionEmptyState } from "./manager/SessionEmptyState";
import { SessionReader } from "./reader/SessionReader";
import { SessionDeleteDialog, SessionSourcesDialog } from "./SessionDialogs";
import { getSessionKey } from "./utils";
import { SessionManagerPageProps } from "./manager/sessionManagerState";
import { useSessionManagerState } from "./manager/useSessionManagerState";
import { useSessionListVirtualizer } from "./manager/useSessionListVirtualizer";
import { useSessionManagerActions } from "./manager/useSessionManagerActions";
import { SessionVirtualRows } from "./manager/SessionVirtualRows";
import { SessionManagerHeader } from "./manager/SessionManagerHeader";
import { SessionListPane } from "./manager/SessionListPane";
export function SessionManagerPage({
  appId,
  fromApp,
  onOpenTerminalSettings,
}: SessionManagerPageProps) {
  const state = useSessionManagerState(appId);
  const virtual = useSessionListVirtualizer(state);
  const actions = useSessionManagerActions(
    state,
    virtual,
    onOpenTerminalSettings,
  );
  const {
    availableApps,
    refetch,
    sessions,
    readerKey,
    setReaderKey,
    whereOpen,
    setWhereOpen,
    availableDeleteTargets,
    trimmedQuery,
    orderedSessions,
    readerSession,
    readerIndex,
    readerInitialFind,
    transcript,
    isDeleting,
    terminalName,
    appName,
  } = state;
  const {
    handleCopy,
    handleLaunch,
    backToList,
    openDelete,
    cancelDelete,
    handleDeleteConfirm,
    reloadMessages,
    handleRootKeyDown,
  } = actions;
  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={handleRootKeyDown}
      onWheel={(event) => event.stopPropagation()}
    >
      {/* 阅读页自己画页头（返回、会话名和会话的操作并在一条里），这里只在列表时画 */}
      <SessionManagerHeader
        state={state}
        actions={actions}
        onOpenTerminalSettings={onOpenTerminalSettings}
      />
      <div id="main-content" className="flex min-h-0 flex-1 flex-col">
        {readerSession && (
          <SessionReader
            key={readerKey}
            session={readerSession}
            appName={appName(readerSession.providerId)}
            transcript={transcript}
            listQuery={trimmedQuery}
            initialFind={readerInitialFind}
            launchTerminal={terminalName}
            hasPrev={readerIndex > 0}
            hasNext={
              readerIndex >= 0 && readerIndex < orderedSessions.length - 1
            }
            onPrev={() =>
              readerIndex > 0 &&
              setReaderKey(getSessionKey(orderedSessions[readerIndex - 1]))
            }
            onNext={() =>
              readerIndex >= 0 &&
              readerIndex < orderedSessions.length - 1 &&
              setReaderKey(getSessionKey(orderedSessions[readerIndex + 1]))
            }
            onBack={backToList}
            onLaunch={() => void handleLaunch(readerSession)}
            onCopy={handleCopy}
            onOpenTerminalSettings={onOpenTerminalSettings ?? (() => undefined)}
            onReload={() => void reloadMessages()}
            onDelete={() => openDelete([readerSession], "reader")}
            onRefreshSessions={() => refetch()}
            onNavigateToSession={(providerId, sessionId) => {
              const findMatch = (list: typeof sessions) =>
                list.find(
                  (item) =>
                    item.providerId === providerId &&
                    item.sessionId === sessionId,
                );
              const existing = findMatch(sessions);
              if (existing) {
                setReaderKey(getSessionKey(existing));
                return;
              }
              void refetch().then((res) => {
                const found = findMatch(res.data ?? []);
                if (found) {
                  setReaderKey(getSessionKey(found));
                }
              });
            }}
          />
        )}

        {/* 列表在阅读页打开时只是藏起来，返回后滚动位置还在 */}
        <SessionListPane
          state={state}
          virtual={virtual}
          actions={actions}
          fromApp={fromApp}
          emptyState={<SessionEmptyState state={state} actions={actions} />}
        >
          <SessionVirtualRows
            state={state}
            virtual={virtual}
            actions={actions}
          />
        </SessionListPane>
      </div>

      <SessionDeleteDialog
        targets={availableDeleteTargets}
        pending={isDeleting}
        onConfirm={() => void handleDeleteConfirm()}
        onCancel={cancelDelete}
      />
      <SessionSourcesDialog
        apps={availableApps}
        open={whereOpen}
        onClose={() => setWhereOpen(false)}
      />
    </div>
  );
}
