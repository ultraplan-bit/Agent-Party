import React, { useEffect, useMemo, useRef, useState } from "react";
import { useIsMutating } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, FileText } from "lucide-react";
import { toast } from "@/lib/toast";
import { settingsApi, type AppId, type Prompt } from "@/lib/api";
import { usePromptActions } from "@/hooks/usePromptActions";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { ManagedProfileNotice } from "@/components/resources/ManagedProfileNotice";
import {
  ResourceTagFilterBar,
  collectTagCounts,
} from "@/components/resources/ResourceTagFilterBar";
import { ResourceTagsDialog } from "@/components/resources/ResourceTagsDialog";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import PromptFormPanel from "./PromptFormPanel";
import {
  PromptEmptyState,
  PromptLibrary,
  filterPromptEntries,
} from "./PromptLibrary";
import { PromptUsageSheet } from "./PromptUsageSheet";
import { PromptPageFrame } from "./PromptPageFrame";
import {
  PI_PROMPT_SAVE_MUTATION_KEY,
  PiPromptTemplates,
  PiSystemPromptFiles,
  type PiPromptTemplatesHandle,
} from "./PiNativePromptResources";
import { copyText, promptFileName } from "./promptUtils";

export interface PromptPanelProps {
  appId: AppId;
  apps: AppId[];
  onAppChange: (app: AppId) => void;
  /** Single-Agent mode inside AgentPage's Prompts tab. */
  agentApp?: AppId;
  /** Pure shared library mode inside GlobalPage. */
  libraryOnly?: boolean;
  /** Jump to the Agent's Profiles tab from the managed-profile banner. */
  onOpenProfiles?: () => void;
  open?: boolean;
  onInteractionBlockedChange?: (blocked: boolean) => void;
  onNavigationBlockedChange?: (blocked: boolean) => void;
}
type Tab = "library" | "system" | "templates";
const PromptPanel: React.FC<PromptPanelProps> = ({
  appId,
  apps,
  onAppChange,
  agentApp,
  libraryOnly = false,
  onOpenProfiles,
  open = true,
  onInteractionBlockedChange,
  onNavigationBlockedChange,
}) => {
  const { t } = useTranslation();
  const effectiveApp = agentApp ?? appId;
  const available = Boolean(agentApp) || apps.includes(effectiveApp);
  const actions = usePromptActions(effectiveApp, available && !libraryOnly);
  const { prompts, library, target, pending } = actions;
  const [editing, setEditing] = useState<{
    id?: string;
    prompt?: Prompt;
  } | null>(null);
  const [usageId, setUsageId] = useState<string | null>(null);
  const usagePrompt = usageId ? prompts[usageId] : undefined;
  const [deleting, setDeleting] = useState<Prompt | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [editingTagsId, setEditingTagsId] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("library");
  const [nativeEditing, setNativeEditing] = useState(false);
  const [previewExpanded, setPreviewExpanded] = useState(false);
  const templateRef = useRef<PiPromptTemplatesHandle>(null);
  const nativeSaving =
    useIsMutating({ mutationKey: PI_PROMPT_SAVE_MUTATION_KEY }) > 0;
  const refreshRef = useRef(actions.refresh);
  refreshRef.current = actions.refresh;
  const blocked =
    pending ||
    nativeSaving ||
    nativeEditing ||
    editingTagsId !== null ||
    Boolean(editing || usagePrompt || deleting || removing);
  const loading = library.isPending;
  const controlsDisabled =
    blocked || loading || (library.isError && !library.data);
  const activeTab =
    effectiveApp === "pi" &&
    !libraryOnly &&
    (available || nativeEditing || nativeSaving)
      ? tab
      : "library";
  const snapshot = available && !libraryOnly ? target.data : undefined;
  const appliedPrompt = snapshot?.appliedPromptId
    ? prompts[snapshot.appliedPromptId]
    : undefined;
  const tagOptions = useMemo(
    () => collectTagCounts(Object.values(prompts)),
    [prompts],
  );
  const activeTags = useMemo(() => {
    const valid = new Set(tagOptions.map((item) => item.tag));
    return selectedTags.filter((tag) => valid.has(tag));
  }, [selectedTags, tagOptions]);
  const toggleTag = (tag: string) => {
    setSelectedTags((prev) =>
      prev.includes(tag) ? prev.filter((item) => item !== tag) : [...prev, tag],
    );
  };
  const clearTags = () => setSelectedTags([]);
  const editingTagsPrompt = editingTagsId ? prompts[editingTagsId] : undefined;
  useEffect(() => {
    if (!agentApp && !libraryOnly && !blocked && !available && apps[0]) {
      setTab("library");
      onAppChange(apps[0]);
    }
  }, [agentApp, apps, available, blocked, libraryOnly, onAppChange]);
  useEffect(() => {
    if (!available) setRemoving(null);
  }, [available]);
  useEffect(() => {
    onInteractionBlockedChange?.(controlsDisabled);
    onNavigationBlockedChange?.(blocked);
  }, [
    blocked,
    controlsDisabled,
    onInteractionBlockedChange,
    onNavigationBlockedChange,
  ]);
  useEffect(
    () => () => {
      onInteractionBlockedChange?.(false);
      onNavigationBlockedChange?.(false);
    },
    [onInteractionBlockedChange, onNavigationBlockedChange],
  );
  useEffect(() => {
    if (!open) return;
    const refresh = () => {
      void refreshRef.current();
    };
    window.addEventListener("prompt-imported", refresh);
    return () => window.removeEventListener("prompt-imported", refresh);
  }, [open]);
  useTauriEvent("profile-applied", () => {
    void refreshRef.current();
  });
  const save = async (id: string, prompt: Prompt) => {
    const saved = await actions.savePrompt(id, prompt);
    if (saved) toast.success(t("prompts.library.saved"));
    return saved;
  };
  const savePromptTags = async (id: string, tags: string[]) => {
    const prompt = prompts[id];
    if (!prompt) return;
    const saved = await actions.savePrompt(id, { ...prompt, tags });
    if (saved) {
      setEditingTagsId(null);
      toast.success(t("resourceTags.saved"));
    }
  };
  const applyToAgent = async (id: string) => {
    if (!agentApp || !snapshot) return false;
    const applied = await actions.applyPrompt(
      id,
      snapshot.revision,
      snapshot.content ?? "",
    );
    if (applied) {
      toast.success(
        t("prompts.appliedToAgentToast", {
          app: APP_DISPLAY_NAME[agentApp],
        }),
      );
    }
    return applied;
  };
  const saveAndApply = async (id: string, prompt: Prompt) => {
    const saved = await actions.savePrompt(id, prompt);
    if (!saved) return false;
    if (!agentApp || !snapshot) {
      toast.success(t("prompts.library.saved"));
      return true;
    }
    const applied = await actions.applyPrompt(
      id,
      snapshot.revision,
      snapshot.content ?? "",
    );
    if (applied) {
      toast.success(
        t("prompts.appliedToAgentToast", {
          app: APP_DISPLAY_NAME[agentApp],
        }),
      );
    } else {
      toast.success(t("prompts.library.saved"));
    }
    return true;
  };
  const importFile = async () => {
    if (
      controlsDisabled ||
      !available ||
      target.isError ||
      target.isFetching ||
      !snapshot?.content?.trim()
    )
      return;
    if (await actions.importFromFile())
      toast.success(t("prompts.library.imported"));
  };
  const fileName = promptFileName(effectiveApp);
  const changeApp = (app: AppId) => {
    if (!blocked && apps.includes(app)) {
      setTab("library");
      onAppChange(app);
    }
  };
  const copyContent = async (id: string) => {
    if (await copyText(prompts[id].content))
      toast.success(t("prompts.copiedContent", { name: prompts[id].name }));
    else toast.error(t("prompts.copyFailed"));
  };
  const remove = async () => {
    if (!removing || !available) return;
    if (await actions.removeApplication(removing)) {
      setRemoving(null);
      toast.success(t("prompts.library.removed"));
    }
  };
  const deletePrompt = async () => {
    if (!deleting) return;
    if (await actions.deletePrompt(deleting.id)) {
      setDeleting(null);
      toast.success(t("prompts.library.deleted"));
    }
  };
  return (
    <PromptPageFrame
      app={effectiveApp}
      apps={apps}
      onAppChange={changeApp}
      embedded={Boolean(agentApp)}
      libraryOnly={libraryOnly}
      headerTitle={libraryOnly ? t("nav.promptsLibrary") : undefined}
      appSwitchDisabled={blocked}
      count={Object.keys(prompts).length}
      help={{
        title: t("prompts.library.title"),
        text: t("prompts.library.help"),
      }}
      primary={
        activeTab === "system"
          ? null
          : {
              label: t(
                activeTab === "templates"
                  ? "pi.prompts.newTemplate"
                  : "prompts.add",
              ),
              disabled:
                controlsDisabled || (activeTab === "templates" && !available),
              onClick: () =>
                activeTab === "templates"
                  ? templateRef.current?.openCreate()
                  : setEditing({}),
            }
      }
      moreItems={
        libraryOnly
          ? [
              {
                key: "refresh",
                label: t("common.refresh"),
                reason: blocked ? t("common.saving") : undefined,
                onSelect: () => void actions.refresh(),
              },
            ]
          : [
              {
                key: "import",
                label: t("prompts.importCurrent", { file: fileName }),
                reason:
                  !available ||
                  controlsDisabled ||
                  target.isFetching ||
                  target.isError
                    ? t("prompts.library.targetUnavailable")
                    : !snapshot?.content?.trim()
                      ? t("prompts.importReason.empty", { file: fileName })
                      : undefined,
                onSelect: () => void importFile(),
              },
              {
                key: "open-folder",
                label: t("prompts.openFolder"),
                reason: !available
                  ? t("prompts.library.targetUnavailable")
                  : blocked
                    ? t("common.saving")
                    : undefined,
                onSelect: () => {
                  if (!available) return;
                  void settingsApi
                    .openConfigFolder(effectiveApp)
                    .catch(() => toast.error(t("prompts.openFolderFailed")));
                },
              },
              {
                key: "refresh",
                label: t("common.refresh"),
                reason: blocked ? t("common.saving") : undefined,
                onSelect: () => void actions.refresh(),
              },
              {
                key: "copy-path",
                label: t("prompts.copyFilePath"),
                reason: !snapshot
                  ? t("prompts.library.targetUnavailable")
                  : undefined,
                onSelect: () => {
                  if (snapshot) void copyText(snapshot.path);
                },
              },
            ]
      }
      segments={
        effectiveApp === "pi" &&
        !libraryOnly &&
        (available || nativeEditing || nativeSaving) ? (
          <SegmentedControl
            size="sm"
            aria-label={t("pi.prompts.kindLabel")}
            value={activeTab}
            onValueChange={(value: Tab) => {
              if (!blocked) {
                setTab(value);
                setSearch("");
              }
            }}
            items={[
              { value: "library", label: t("prompts.library.title") },
              { value: "system", label: t("pi.prompts.systemTab") },
              { value: "templates", label: t("pi.prompts.templatesTab") },
            ]}
          />
        ) : undefined
      }
      target={
        activeTab === "library" && available && !libraryOnly && !agentApp
          ? {
              label: t("resourceUsage.globalTitle"),
              path: snapshot?.displayPath ?? fileName,
            }
          : null
      }
      search={
        activeTab === "system"
          ? null
          : {
              value: search,
              onChange: setSearch,
              placeholder: t(
                activeTab === "templates"
                  ? "pi.prompts.searchTemplates"
                  : "prompts.searchPlaceholder",
              ),
              ariaLabel: t(
                activeTab === "templates"
                  ? "pi.prompts.searchTemplatesLabel"
                  : "prompts.searchAriaLabel",
              ),
              resultCount:
                activeTab === "library"
                  ? filterPromptEntries(
                      Object.entries(prompts),
                      search,
                      activeTags,
                    ).length
                  : undefined,
            }
      }
      notices={
        activeTab === "library" ? (
          libraryOnly ? (
            <p className="text-sm text-fg-2">{t("prompts.library.saveHint")}</p>
          ) : agentApp ? (
            <>
              <ManagedProfileNotice
                app={agentApp}
                resource="prompts"
                onOpenProfiles={onOpenProfiles}
              />
              {target.isError ? (
                <p role="alert" className="text-sm text-danger-text">
                  {t("prompts.library.targetUnavailable")}{" "}
                  <Button
                    variant="link"
                    size="compact"
                    onClick={() => void target.refetch()}
                  >
                    {t("common.retry")}
                  </Button>
                </p>
              ) : (
                <div className="rounded-panel border border-border bg-surface px-4 py-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <FileText
                      aria-hidden="true"
                      className="h-4 w-4 shrink-0 text-fg-2"
                    />
                    <span className="text-body font-medium text-fg-1">
                      {t("prompts.activeFileTitle")}
                    </span>
                    <code className="rounded bg-subtle px-1.5 py-0.5 font-mono text-caption text-fg-1">
                      {snapshot?.displayPath ?? fileName}
                    </code>
                    <span className="text-caption text-fg-2">
                      {snapshot?.appliedPromptId
                        ? appliedPrompt
                          ? t(
                              snapshot.matchesLibrary
                                ? "prompts.library.current"
                                : "prompts.library.currentPending",
                              { name: appliedPrompt.name },
                            )
                          : t("prompts.library.deletedSource")
                        : snapshot?.content?.trim()
                          ? t("prompts.library.externalFile")
                          : t("prompts.activeFileEmpty")}
                    </span>
                    <div className="ms-auto flex flex-wrap items-center gap-1.5">
                      {snapshot?.content?.trim() ? (
                        <>
                          <Button
                            type="button"
                            variant="quiet"
                            size="compact"
                            onClick={() =>
                              setPreviewExpanded((expanded) => !expanded)
                            }
                          >
                            {previewExpanded ? (
                              <ChevronDown className="h-3.5 w-3.5" />
                            ) : (
                              <ChevronRight className="h-3.5 w-3.5" />
                            )}
                            {t("prompts.previewFile")}
                          </Button>
                          {!snapshot.appliedPromptId && (
                            <Button
                              type="button"
                              variant="neutral"
                              size="compact"
                              disabled={controlsDisabled || target.isFetching}
                              onClick={() => void importFile()}
                            >
                              {t("prompts.importExisting")}
                            </Button>
                          )}
                        </>
                      ) : null}
                      {snapshot?.appliedPromptId &&
                        (snapshot.managed || snapshot.content === null) && (
                          <Button
                            type="button"
                            variant="neutral"
                            size="compact"
                            disabled={blocked || target.isFetching}
                            onClick={() => setRemoving(snapshot.revision)}
                          >
                            {t("prompts.library.remove")}
                          </Button>
                        )}
                    </div>
                  </div>
                  {previewExpanded && snapshot?.content?.trim() && (
                    <pre className="mt-2.5 max-h-48 overflow-auto whitespace-pre-wrap rounded-control border border-border bg-subtle p-3 font-mono text-caption text-fg-1">
                      {snapshot.content}
                    </pre>
                  )}
                </div>
              )}
            </>
          ) : (
            <>
              <p className="text-sm text-fg-2">
                {t("prompts.library.saveHint")}
              </p>
              {!available ? (
                <p className="text-sm text-fg-2">
                  {t("common.noAvailableAgentsHint")}
                </p>
              ) : target.isError ? (
                <p role="alert" className="text-sm text-danger-text">
                  {t("prompts.library.targetUnavailable")}{" "}
                  <Button
                    variant="link"
                    size="compact"
                    onClick={() => void target.refetch()}
                  >
                    {t("common.retry")}
                  </Button>
                </p>
              ) : snapshot?.appliedPromptId ? (
                <div className="flex flex-wrap items-center gap-2 text-sm">
                  <span>
                    {appliedPrompt
                      ? t(
                          snapshot.matchesLibrary
                            ? "prompts.library.current"
                            : "prompts.library.currentPending",
                          { name: appliedPrompt.name },
                        )
                      : t("prompts.library.deletedSource")}
                  </span>
                  {snapshot.managed || snapshot.content === null ? (
                    <Button
                      variant="neutral"
                      size="compact"
                      disabled={blocked || target.isFetching}
                      onClick={() => setRemoving(snapshot.revision)}
                    >
                      {t("prompts.library.remove")}
                    </Button>
                  ) : (
                    <span className="text-fg-2">
                      {t("prompts.library.externalChanges")}
                    </span>
                  )}
                </div>
              ) : snapshot?.content?.trim() ? (
                <p className="text-sm text-fg-2">
                  {t("prompts.library.externalFile")}
                </p>
              ) : null}
            </>
          )
        ) : undefined
      }
    >
      {activeTab === "system" ? (
        <PiSystemPromptFiles
          available={available}
          onEditingChange={setNativeEditing}
        />
      ) : activeTab === "templates" ? (
        <PiPromptTemplates
          ref={templateRef}
          available={available}
          onEditingChange={setNativeEditing}
          search={search}
          onClearSearch={() => setSearch("")}
        />
      ) : library.isError && !library.data ? (
        <div role="alert" className="py-10 text-center">
          <p>{t("prompts.loadFailed")}</p>
          <Button variant="neutral" onClick={() => void library.refetch()}>
            {t("common.retry")}
          </Button>
        </div>
      ) : loading ? (
        <p role="status" className="py-10 text-center">
          {t("prompts.loading")}
        </p>
      ) : Object.keys(prompts).length === 0 ? (
        <PromptEmptyState
          displayPath={snapshot?.displayPath ?? fileName}
          fileText={libraryOnly ? null : (snapshot?.content ?? null)}
          disabled={controlsDisabled}
          onImport={() => void importFile()}
          onAdd={() => setEditing({})}
        />
      ) : (
        <>
          {tagOptions.length > 0 ? (
            <ResourceTagFilterBar
              compact
              tags={tagOptions}
              selectedTags={activeTags}
              onToggleTag={toggleTag}
              onClearTags={clearTags}
            />
          ) : (
            <p className="mb-2 text-caption text-fg-3">
              {t("resourceTags.emptyHint")}
            </p>
          )}
          <PromptLibrary
            prompts={prompts}
            searchQuery={search}
            listLabel={t("prompts.library.title")}
            disabled={controlsDisabled}
            libraryOnly={libraryOnly}
            appliedPromptId={agentApp ? snapshot?.appliedPromptId : undefined}
            appliedMatchesLibrary={Boolean(snapshot?.matchesLibrary)}
            activeTags={activeTags}
            onToggleTag={toggleTag}
            onApply={
              agentApp && snapshot ? (id) => void applyToAgent(id) : undefined
            }
            onClearSearch={() => {
              setSearch("");
              clearTags();
            }}
            onUsage={setUsageId}
            onEdit={(id) => setEditing({ id, prompt: prompts[id] })}
            onEditTags={setEditingTagsId}
            onDelete={(id) => setDeleting(prompts[id])}
            onCopyContent={(id) => void copyContent(id)}
          />
        </>
      )}
      {editing && (
        <PromptFormPanel
          key={editing.id ?? "new"}
          editingId={editing.id}
          initialData={editing.prompt}
          agentAppName={agentApp ? APP_DISPLAY_NAME[agentApp] : undefined}
          suggestedTags={tagOptions.map((item) => item.tag)}
          onSave={save}
          onSaveAndApply={agentApp && snapshot ? saveAndApply : undefined}
          onClose={() => setEditing(null)}
        />
      )}
      {editingTagsPrompt && (
        <ResourceTagsDialog
          open
          resourceName={editingTagsPrompt.name}
          initialTags={editingTagsPrompt.tags ?? []}
          suggestedTags={tagOptions.map((item) => item.tag)}
          saving={pending}
          onSave={(tags) => void savePromptTags(editingTagsPrompt.id, tags)}
          onClose={() => setEditingTagsId(null)}
        />
      )}
      {usagePrompt && (
        <PromptUsageSheet
          prompt={usagePrompt}
          apps={apps}
          initialApp={effectiveApp}
          onClose={() => setUsageId(null)}
        />
      )}
      <ConfirmDialog
        isOpen={Boolean(deleting)}
        title={t("prompts.library.deleteTitle")}
        message={t("prompts.library.deleteHint", { name: deleting?.name })}
        pending={pending}
        onConfirm={() => void deletePrompt()}
        onCancel={() => setDeleting(null)}
      />
      <ConfirmDialog
        isOpen={Boolean(removing) && available}
        title={t("prompts.library.remove")}
        message={t("prompts.library.removeHint", {
          path: snapshot?.displayPath,
        })}
        pending={pending}
        onConfirm={() => void remove()}
        onCancel={() => setRemoving(null)}
      />
    </PromptPageFrame>
  );
};
export default PromptPanel;
