import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  FolderOpen,
  GitBranch,
  Loader2,
  Plus,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Trash2,
} from "lucide-react";
import { toast } from "@/lib/toast";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import {
  promptsApi,
  settingsApi,
  type Prompt,
  type PromptBatchImportItem,
  type PromptImportCandidate,
  type PromptImportConflictStrategy,
  type PromptImportScanResult,
  type PromptRepo,
} from "@/lib/api";
import { BUILTIN_PROMPT_TEMPLATES } from "@/config/promptTemplates";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { SearchField } from "@/components/ui/search-field";
import {
  ResourceTagBadges,
  ResourceTagFilterBar,
  collectTagCounts,
  matchesSelectedTags,
} from "@/components/resources/ResourceTagFilterBar";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";

type DiscoverSource = "templates" | "github" | "local";

interface PromptDiscoverViewProps {
  existingPrompts: Record<string, Prompt>;
  disabled?: boolean;
  onImported: () => Promise<unknown> | void;
  initialSource?: DiscoverSource;
  /** A profile owns import IDs and draft selection; shared entries are never overwritten. */
  onImportCandidates?: (items: PromptImportCandidate[]) => Promise<void>;
  onBusyChange?: (busy: boolean) => void;
}

const PROMPT_REPOS_QUERY_KEY = ["prompts", "repos"] as const;
const PROMPT_SCAN_SELECTION_KEY = ["promptDiscovery", "selection"] as const;

type RepoScanParams = {
  spec: string;
  branch?: string;
  subpath?: string;
  mirrorUrl?: string;
  repoId?: string;
};

const scanParamsForRepo = (repo: PromptRepo): RepoScanParams => ({
  spec: `${repo.owner}/${repo.name}`,
  branch: repo.branch,
  subpath: repo.subpath,
  mirrorUrl: repo.mirrorUrl,
  repoId: repo.id,
});

export function PromptDiscoverView({
  existingPrompts,
  disabled = false,
  onImported,
  initialSource,
  onImportCandidates,
  onBusyChange,
}: PromptDiscoverViewProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [source, setSource] = useState<DiscoverSource>(() =>
    initialSource ?? (queryClient.getQueryData(PROMPT_SCAN_SELECTION_KEY) ? "github" : "templates"),
  );
  const [strategy, setStrategy] =
    useState<PromptImportConflictStrategy>("skip");
  const [importing, setImporting] = useState(false);

  // Built-in templates state
  const [templateSearch, setTemplateSearch] = useState("");
  const [templateTags, setTemplateTags] = useState<string[]>([]);
  const [selectedTemplateIds, setSelectedTemplateIds] = useState<Set<string>>(
    new Set(),
  );
  const [expandedId, setExpandedId] = useState<string | null>(null);

  // GitHub repo state
  const [repoSpec, setRepoSpec] = useState("");
  const [repoBranch, setRepoBranch] = useState("");
  const [repoSubpath, setRepoSubpath] = useState("");
  const [repoMirror, setRepoMirror] = useState("");
  const [repoBusy, setRepoBusy] = useState(false);
  const [scanParams, setScanParams] = useState<RepoScanParams | null>(
    () =>
      queryClient.getQueryData<RepoScanParams>(PROMPT_SCAN_SELECTION_KEY) ??
      null,
  );
  const [repoScanSearch, setRepoScanSearch] = useState("");
  const [selectedRepoItemIds, setSelectedRepoItemIds] = useState<Set<string>>(
    new Set(),
  );

  // Local directory state
  const [localPath, setLocalPath] = useState("");
  const [localBusy, setLocalBusy] = useState(false);
  const [localScan, setLocalScan] = useState<PromptImportScanResult | null>(
    null,
  );
  const [localScanSearch, setLocalScanSearch] = useState("");
  const [selectedLocalItemIds, setSelectedLocalItemIds] = useState<Set<string>>(
    new Set(),
  );

  const busy = importing || repoBusy || localBusy;
  useEffect(() => { onBusyChange?.(busy); }, [busy, onBusyChange]);

  const reposQuery = useQuery({
    queryKey: PROMPT_REPOS_QUERY_KEY,
    queryFn: () => promptsApi.getPromptRepos(),
    networkMode: "always",
  });
  const repos = reposQuery.data ?? [];
  const selectedRepo = scanParams?.repoId
    ? repos.find((repo) => repo.id === scanParams.repoId && repo.enabled)
    : undefined;
  const fallbackRepo = repos.find((repo) => repo.enabled);
  const activeScanParams =
    scanParams && !scanParams.repoId
      ? scanParams
      : selectedRepo
        ? scanParamsForRepo(selectedRepo)
        : fallbackRepo
          ? scanParamsForRepo(fallbackRepo)
          : null;
  const scanEnabled = source === "github" && activeScanParams !== null;
  const repoScanQuery = useQuery({
    queryKey: ["promptDiscovery", "scan", activeScanParams],
    queryFn: () => promptsApi.scanPromptRepo(activeScanParams!),
    enabled: scanEnabled,
    networkMode: "always",
    staleTime: Infinity,
    retry: false,
  });
  const repoScan = scanEnabled ? repoScanQuery.data : undefined;
  const repoScanning = scanEnabled && repoScanQuery.isFetching;
  const repoControlsDisabled = repoBusy || repoScanning || disabled;

  const templateCandidates = useMemo<PromptImportCandidate[]>(() => {
    return BUILTIN_PROMPT_TEMPLATES.map((tpl) => ({
      id: tpl.id,
      name: t(`prompts.discover.templates.${tpl.i18nKey}.name`),
      description: t(`prompts.discover.templates.${tpl.i18nKey}.description`),
      content: tpl.content,
      tags: tpl.tags,
      sourcePath: `${tpl.id}.md`,
      sourceLabel: t("prompts.discover.sourceTemplates"),
      existsInLibrary: Boolean(existingPrompts[tpl.id]),
    }));
  }, [existingPrompts, t]);

  const templateTagOptions = useMemo(
    () => collectTagCounts(templateCandidates),
    [templateCandidates],
  );

  const filteredTemplates = useMemo(() => {
    const query = templateSearch.trim().toLocaleLowerCase();
    return templateCandidates.filter((item) => {
      if (!matchesSelectedTags(item.tags, templateTags)) return false;
      if (!query) return true;
      return [item.name, item.description, item.id, ...item.tags].some((v) =>
        v?.toLocaleLowerCase().includes(query),
      );
    });
  }, [templateCandidates, templateSearch, templateTags]);

  const runBatchImport = async (items: PromptImportCandidate[]) => {
    if (items.length === 0 || importing || disabled) return;
    setImporting(true);
    try {
      const payload: PromptBatchImportItem[] = items.map((item) => ({
        id: item.id,
        name: item.name,
        content: item.content,
        description: item.description,
        tags: item.tags,
      }));
      if (onImportCandidates) {
        await onImportCandidates(items);
      } else {
        const result = await promptsApi.importPromptsBatch(payload, strategy);
        toast.success(
          t("prompts.discover.importSummary", {
            imported: result.imported,
            overwritten: result.overwritten,
            skipped: result.skipped,
          }),
          { closeButton: true },
        );
      }
      await onImported();
      if (source === "templates") {
        setSelectedTemplateIds(new Set());
      } else if (source === "github" && repoScan) {
        const importedIds = new Set(items.map((item) => item.id));
        queryClient.setQueryData<PromptImportScanResult>(
          ["promptDiscovery", "scan", activeScanParams],
          {
            ...repoScan,
            items: repoScan.items.map((item) =>
              importedIds.has(item.id)
                ? { ...item, existsInLibrary: true }
                : item,
            ),
          },
        );
        setSelectedRepoItemIds(new Set());
      } else if (source === "local" && localScan) {
        const importedIds = new Set(items.map((item) => item.id));
        setLocalScan({
          ...localScan,
          items: localScan.items.map((item) =>
            importedIds.has(item.id)
              ? { ...item, existsInLibrary: true }
              : item,
          ),
        });
        setSelectedLocalItemIds(new Set());
      }
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("prompts.discover.importFailed"),
      );
    } finally {
      setImporting(false);
    }
  };

  const handleAddRepo = async () => {
    if (!repoSpec.trim() || repoBusy) return;
    setRepoBusy(true);
    try {
      const added = await promptsApi.addPromptRepo({
        spec: repoSpec.trim(),
        branch: repoBranch.trim() || undefined,
        subpath: repoSubpath.trim() || undefined,
        mirrorUrl: repoMirror.trim() || undefined,
      });
      await queryClient.cancelQueries({ queryKey: PROMPT_REPOS_QUERY_KEY });
      queryClient.setQueryData<PromptRepo[]>(
        PROMPT_REPOS_QUERY_KEY,
        (previous = []) => [
          ...previous.filter((repo) => repo.id !== added.id),
          added,
        ],
      );
      toast.success(t("prompts.discover.repoAdded", { repo: added.id }), {
        closeButton: true,
      });
      setRepoSpec("");
      setRepoBranch("");
      setRepoSubpath("");
      await handleScanRepo(scanParamsForRepo(added));
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("prompts.discover.repoAddFailed"),
      );
    } finally {
      setRepoBusy(false);
    }
  };

  const handleScanRepo = async (params: RepoScanParams) => {
    if (!params.spec.trim()) return;
    setRepoBusy(true);
    setScanParams(params);
    queryClient.setQueryData(PROMPT_SCAN_SELECTION_KEY, params);
    try {
      const scan = await queryClient.fetchQuery({
        queryKey: ["promptDiscovery", "scan", params],
        queryFn: () => promptsApi.scanPromptRepo(params),
        networkMode: "always",
        staleTime: 0,
        retry: false,
      });
      setRepoScanSearch("");
      setSelectedRepoItemIds(
        new Set(
          scan.items
            .filter((item) => !item.existsInLibrary)
            .map((item) => item.id),
        ),
      );
      if (scan.items.length === 0) {
        toast.info(t("prompts.discover.scanEmpty"), { closeButton: true });
      }
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("prompts.discover.scanFailed"),
      );
    } finally {
      setRepoBusy(false);
    }
  };

  const handleToggleRepo = async (repo: PromptRepo, enabled: boolean) => {
    try {
      await promptsApi.togglePromptRepo(repo.id, enabled);
      if (enabled) {
        const params = scanParamsForRepo(repo);
        setScanParams(params);
        queryClient.setQueryData(PROMPT_SCAN_SELECTION_KEY, params);
      }
      await queryClient.invalidateQueries({ queryKey: PROMPT_REPOS_QUERY_KEY });
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("common.error"));
    }
  };

  const handleRemoveRepo = async (repo: PromptRepo) => {
    try {
      await promptsApi.removePromptRepo(repo.id);
      if (scanParams?.repoId === repo.id) {
        setScanParams(null);
        queryClient.removeQueries({
          queryKey: PROMPT_SCAN_SELECTION_KEY,
          exact: true,
        });
      }
      queryClient.removeQueries({
        queryKey: ["promptDiscovery", "scan", scanParamsForRepo(repo)],
        exact: true,
      });
      await queryClient.invalidateQueries({ queryKey: PROMPT_REPOS_QUERY_KEY });
      toast.success(t("prompts.discover.repoRemoved", { repo: repo.id }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("common.error"));
    }
  };

  const handlePickLocalDirectory = async () => {
    try {
      const picked = await settingsApi.pickDirectory();
      if (!picked) return;
      setLocalPath(picked);
      await handleScanLocalDirectory(picked);
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("common.error"));
    }
  };

  const handleScanLocalDirectory = async (pathOverride?: string) => {
    const targetPath = (pathOverride ?? localPath).trim();
    if (!targetPath || localBusy) return;
    setLocalBusy(true);
    try {
      const scan = await promptsApi.scanPromptDirectory(targetPath);
      setLocalScan(scan);
      setLocalScanSearch("");
      setSelectedLocalItemIds(
        new Set(
          scan.items
            .filter((item) => !item.existsInLibrary)
            .map((item) => item.id),
        ),
      );
      if (scan.items.length === 0) {
        toast.info(t("prompts.discover.scanEmpty"), { closeButton: true });
      }
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("prompts.discover.scanFailed"),
      );
    } finally {
      setLocalBusy(false);
    }
  };

  const renderCandidateList = ({
    items,
    searchValue,
    onSearchChange,
    selectedIds,
    onSelectedIdsChange,
    sourceLabel,
    skipped,
  }: {
    items: PromptImportCandidate[];
    searchValue: string;
    onSearchChange: (value: string) => void;
    selectedIds: Set<string>;
    onSelectedIdsChange: (next: Set<string>) => void;
    sourceLabel?: string;
    skipped?: number;
  }) => {
    const query = searchValue.trim().toLocaleLowerCase();
    const visible = items.filter((item) => {
      if (!query) return true;
      return [
        item.name,
        item.id,
        item.description,
        item.sourcePath,
        ...item.tags,
      ].some((v) => v?.toLocaleLowerCase().includes(query));
    });
    const visibleSelectedCount = visible.filter((item) =>
      selectedIds.has(item.id),
    ).length;
    const allVisibleSelected =
      visible.length > 0 && visibleSelectedCount === visible.length;
    const chosenItems = items.filter((item) => selectedIds.has(item.id));

    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2 rounded-panel border border-border bg-subtle px-3.5 py-2.5">
          <label className="flex cursor-pointer items-center gap-2 text-caption">
            <Checkbox
              aria-label={t("resourceUsage.selectAll")}
              checked={
                allVisibleSelected
                  ? true
                  : visibleSelectedCount > 0
                    ? "indeterminate"
                    : false
              }
              disabled={disabled || importing || visible.length === 0}
              onCheckedChange={(checked) => {
                const next = new Set(selectedIds);
                for (const item of visible) {
                  if (checked) next.add(item.id);
                  else next.delete(item.id);
                }
                onSelectedIdsChange(next);
              }}
            />
            {t("resourceUsage.selectedCount", { count: chosenItems.length })}
          </label>
          {sourceLabel && (
            <span className="truncate font-mono text-caption text-fg-2">
              {sourceLabel}
            </span>
          )}
          {typeof skipped === "number" && skipped > 0 && (
            <span className="text-caption text-fg-3">
              {t("prompts.discover.skippedHint", { count: skipped })}
            </span>
          )}
          <div className="ms-auto flex flex-wrap items-center gap-2">
            <div className="w-[200px]">
              <SearchField
                value={searchValue}
                onValueChange={onSearchChange}
                clearLabel={t("prompts.clearSearch")}
                aria-label={t("prompts.discover.searchCandidatesAria")}
                placeholder={t("prompts.discover.searchPlaceholder")}
              />
            </div>
            {!onImportCandidates && (
              <div className="flex items-center gap-1.5 text-caption text-fg-2">
                <span>{t("prompts.discover.conflictLabel")}</span>
                <Select
                  value={strategy}
                  disabled={disabled || importing}
                  onValueChange={(value) =>
                    setStrategy(value as PromptImportConflictStrategy)
                  }
                >
                  <SelectTrigger
                    size="sm"
                    aria-label={t("prompts.discover.conflictLabel")}
                    className="w-auto min-w-[116px]"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="skip">
                      {t("prompts.discover.conflictSkip")}
                    </SelectItem>
                    <SelectItem value="overwrite">
                      {t("prompts.discover.conflictOverwrite")}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>
            )}
            <Button
              type="button"
              variant="solid"
              size="compact"
              disabled={disabled || importing || chosenItems.length === 0}
              onClick={() => void runBatchImport(chosenItems)}
            >
              {importing ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {t("prompts.discover.importSelected", {
                count: chosenItems.length,
              })}
            </Button>
          </div>
        </div>

        {visible.length === 0 ? (
          <div
            className={cn(
              "px-6 py-10 text-center text-body text-fg-2",
              SURFACE_CARD_CLASS,
            )}
          >
            {t("prompts.discover.noMatchingCandidates")}
          </div>
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto scroll-stable">
            <ul
              aria-label={t("prompts.discover.candidatesListAria")}
              className="m-0 grid list-none gap-3 p-0 md:grid-cols-2"
            >
              {visible.map((item) => {
                const expanded =
                  expandedId === `${item.sourceLabel}:${item.id}`;
                const checked = selectedIds.has(item.id);
                const exists =
                  item.existsInLibrary || Boolean(existingPrompts[item.id]);
                return (
                  <li
                    key={`${item.sourcePath}:${item.id}`}
                    className={cn(
                      "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
                      SURFACE_CARD_CLASS,
                      checked && "border-action-border bg-action-soft/20",
                    )}
                  >
                    <div className="space-y-2">
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex min-w-0 items-start gap-2">
                          <Checkbox
                            className="mt-0.5"
                            aria-label={t("resourceUsage.selectResource", {
                              name: item.name,
                            })}
                            checked={checked}
                            disabled={disabled || importing}
                            onCheckedChange={(value) => {
                              const next = new Set(selectedIds);
                              if (value === true) next.add(item.id);
                              else next.delete(item.id);
                              onSelectedIdsChange(next);
                            }}
                          />
                          <div className="min-w-0">
                            <span className="block truncate text-body font-semibold text-fg-1">
                              {item.name}
                            </span>
                            <span className="block truncate font-mono text-caption text-fg-3">
                              {item.id}
                            </span>
                          </div>
                        </div>
                        {exists && (
                          <span className="inline-flex shrink-0 items-center rounded-full bg-success-soft px-2 py-0.5 text-badge font-medium text-success-text">
                            {t("prompts.discover.alreadyInLibrary")}
                          </span>
                        )}
                      </div>

                      {item.description && (
                        <p className="m-0 whitespace-normal break-words text-caption leading-relaxed text-fg-2">
                          {item.description}
                        </p>
                      )}

                      {item.tags.length > 0 && (
                        <ResourceTagBadges tags={item.tags} />
                      )}

                      <div className="truncate font-mono text-badge text-fg-3">
                        {item.sourcePath}
                      </div>

                      {expanded && (
                        <pre className="mt-1 max-h-56 overflow-auto whitespace-pre-wrap rounded-control border border-border bg-subtle p-3 font-mono text-caption text-fg-1">
                          {item.content}
                        </pre>
                      )}
                    </div>

                    <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                      <Button
                        type="button"
                        variant="quiet"
                        size="compact"
                        onClick={() =>
                          setExpandedId(
                            expanded ? null : `${item.sourceLabel}:${item.id}`,
                          )
                        }
                      >
                        {expanded ? (
                          <ChevronDown className="h-3.5 w-3.5" />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5" />
                        )}
                        {t("prompts.discover.preview")}
                      </Button>
                      <Button
                        type="button"
                        variant={exists ? "neutral" : "solid"}
                        size="compact"
                        disabled={disabled || importing}
                        onClick={() => void runBatchImport([item])}
                      >
                        {t("prompts.discover.importOne")}
                      </Button>
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 pt-3">
      <div className="flex flex-wrap items-center gap-3">
        <SegmentedControl<DiscoverSource>
          size="sm"
          aria-label={t("prompts.discover.sourceAria")}
          value={source}
          onValueChange={setSource}
          items={[
            {
              value: "templates",
              label: t("prompts.discover.sourceTemplates"),
            },
            {
              value: "github",
              label: t("prompts.discover.sourceGithub", {
                count: repos.length,
              }),
            },
            {
              value: "local",
              label: t("prompts.discover.sourceLocal"),
            },
          ]}
        />
        <span className="text-caption text-fg-2">
          {source === "templates"
            ? t("prompts.discover.templatesHint")
            : source === "github"
              ? t("prompts.discover.githubHint")
              : t("prompts.discover.localHint")}
        </span>
      </div>

      {source === "templates" && (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <Sparkles className="h-4 w-4 text-fg-2" aria-hidden="true" />
            <span className="text-caption font-medium text-fg-2">
              {t("prompts.discover.curatedBadge")}
            </span>
          </div>
          {templateTagOptions.length > 0 && (
            <ResourceTagFilterBar
              compact
              tags={templateTagOptions}
              selectedTags={templateTags}
              onToggleTag={(tag) =>
                setTemplateTags((prev) =>
                  prev.includes(tag)
                    ? prev.filter((item) => item !== tag)
                    : [...prev, tag],
                )
              }
              onClearTags={() => setTemplateTags([])}
              matchedCount={filteredTemplates.length}
              onSelectMatched={() =>
                setSelectedTemplateIds(
                  new Set(filteredTemplates.map((item) => item.id)),
                )
              }
            />
          )}
          {renderCandidateList({
            items: filteredTemplates,
            searchValue: templateSearch,
            onSearchChange: setTemplateSearch,
            selectedIds: selectedTemplateIds,
            onSelectedIdsChange: setSelectedTemplateIds,
          })}
        </>
      )}

      {source === "github" && (
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto scroll-stable">
          <div className="rounded-panel border border-border bg-surface p-4">
            <div className="grid gap-3 md:grid-cols-2">
              <div className="space-y-1 md:col-span-2">
                <label
                  htmlFor="prompt-repo-spec"
                  className="block text-caption font-medium text-fg-2"
                >
                  {t("prompts.discover.repoSpecLabel")}
                </label>
                <Input
                  id="prompt-repo-spec"
                  value={repoSpec}
                  disabled={repoControlsDisabled}
                  placeholder={t("prompts.discover.repoSpecPlaceholder")}
                  onChange={(event) => setRepoSpec(event.target.value)}
                />
              </div>
              <div className="space-y-1">
                <label
                  htmlFor="prompt-repo-branch"
                  className="block text-caption font-medium text-fg-2"
                >
                  {t("prompts.discover.branchLabel")}
                </label>
                <Input
                  id="prompt-repo-branch"
                  value={repoBranch}
                  disabled={repoControlsDisabled}
                  placeholder={t("prompts.discover.branchPlaceholder")}
                  onChange={(event) => setRepoBranch(event.target.value)}
                />
              </div>
              <div className="space-y-1">
                <label
                  htmlFor="prompt-repo-subpath"
                  className="block text-caption font-medium text-fg-2"
                >
                  {t("prompts.discover.subpathLabel")}
                </label>
                <Input
                  id="prompt-repo-subpath"
                  value={repoSubpath}
                  disabled={repoControlsDisabled}
                  placeholder={t("prompts.discover.subpathPlaceholder")}
                  onChange={(event) => setRepoSubpath(event.target.value)}
                />
              </div>
              <div className="space-y-1 md:col-span-2">
                <label
                  htmlFor="prompt-repo-mirror"
                  className="block text-caption font-medium text-fg-2"
                >
                  {t("prompts.discover.mirrorLabel")}
                </label>
                <Input
                  id="prompt-repo-mirror"
                  value={repoMirror}
                  disabled={repoControlsDisabled}
                  placeholder={t("prompts.discover.mirrorPlaceholder")}
                  onChange={(event) => setRepoMirror(event.target.value)}
                />
                <p className="flex items-center gap-1.5 text-caption text-fg-3">
                  <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                  <span>{t("prompts.discover.mirrorSecurityHint")}</span>
                </p>
              </div>
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <Button
                type="button"
                variant="solid"
                size="compact"
                disabled={repoControlsDisabled || !repoSpec.trim()}
                onClick={() => void handleAddRepo()}
              >
                {repoBusy ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Plus className="h-3.5 w-3.5" />
                )}
                {t("prompts.discover.addAndScanRepo")}
              </Button>
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={repoControlsDisabled || !repoSpec.trim()}
                onClick={() =>
                  void handleScanRepo({
                    spec: repoSpec.trim(),
                    branch: repoBranch.trim() || undefined,
                    subpath: repoSubpath.trim() || undefined,
                    mirrorUrl: repoMirror.trim() || undefined,
                  })
                }
              >
                <RefreshCw className="h-3.5 w-3.5" />
                {t("prompts.discover.scanOnce")}
              </Button>
            </div>
          </div>

          {repos.length > 0 && (
            <div className="rounded-panel border border-border bg-surface">
              <div className="border-b border-border px-4 py-2 text-caption font-medium text-fg-2">
                {t("prompts.discover.savedReposTitle")}
              </div>
              <ul className="m-0 list-none divide-y divide-border p-0">
                {repos.map((repo) => (
                  <li
                    key={repo.id}
                    className="flex flex-wrap items-center gap-2 px-4 py-2.5 text-body"
                  >
                    <Checkbox
                      aria-label={t("prompts.discover.toggleRepoAria", {
                        repo: repo.id,
                      })}
                      checked={repo.enabled}
                      disabled={repoControlsDisabled}
                      onCheckedChange={(checked) =>
                        void handleToggleRepo(repo, checked === true)
                      }
                    />
                    <GitBranch
                      className="h-3.5 w-3.5 shrink-0 text-fg-3"
                      aria-hidden="true"
                    />
                    <span className="font-mono text-caption font-medium text-fg-1">
                      {repo.owner}/{repo.name}@{repo.branch}
                      {repo.subpath ? `/${repo.subpath}` : ""}
                    </span>
                    {repo.mirrorUrl && (
                      <span className="rounded-full bg-subtle px-2 py-0.5 font-mono text-badge text-fg-2">
                        {repo.mirrorUrl}
                      </span>
                    )}
                    <div className="ms-auto flex items-center gap-1.5">
                      <Button
                        type="button"
                        variant="neutral"
                        size="compact"
                        disabled={repoControlsDisabled || !repo.enabled}
                        onClick={() =>
                          void handleScanRepo(scanParamsForRepo(repo))
                        }
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                        {t("prompts.discover.scanRepo")}
                      </Button>
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        aria-label={t("prompts.discover.openRepoAria", {
                          repo: `${repo.owner}/${repo.name}`,
                        })}
                        onClick={() =>
                          void settingsApi
                            .openExternal(
                              `https://github.com/${repo.owner}/${repo.name}`,
                            )
                            .catch(() => undefined)
                        }
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        className="text-danger-text hover:text-danger-text"
                        aria-label={t("prompts.discover.removeRepoAria", {
                          repo: repo.id,
                        })}
                        disabled={repoControlsDisabled}
                        onClick={() => void handleRemoveRepo(repo)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {repoScanning && (
            <p role="status" className="text-caption text-fg-2">
              {t("common.loading")}
            </p>
          )}
          {scanEnabled && repoScanQuery.isError && (
            <p role="alert" className="text-caption text-danger-text">
              {extractErrorMessage(repoScanQuery.error) ||
                t("prompts.discover.scanFailed")}
            </p>
          )}
          {repoScan?.failures.map((failure) => (
            <p
              key={failure}
              role="alert"
              className="text-caption text-danger-text"
            >
              {failure}
            </p>
          ))}
          {repoScan && (
            <p role="status" className="text-caption text-fg-2">
              {t("prompts.discover.scanSummary", {
                count: repoScan.items.length,
              })}
            </p>
          )}
          {repoScan &&
            renderCandidateList({
              items: repoScan.items,
              searchValue: repoScanSearch,
              onSearchChange: setRepoScanSearch,
              selectedIds: selectedRepoItemIds,
              onSelectedIdsChange: setSelectedRepoItemIds,
              sourceLabel: repoScan.sourceLabel,
              skipped: repoScan.skipped,
            })}
        </div>
      )}

      {source === "local" && (
        <div className="flex min-h-0 flex-1 flex-col gap-4">
          <div className="rounded-panel border border-border bg-surface p-4">
            <label
              htmlFor="prompt-local-dir"
              className="mb-1.5 block text-caption font-medium text-fg-2"
            >
              {t("prompts.discover.localDirLabel")}
            </label>
            <div className="flex flex-wrap items-center gap-2">
              <Input
                id="prompt-local-dir"
                className="min-w-[240px] flex-1"
                value={localPath}
                disabled={localBusy || disabled}
                placeholder={t("prompts.discover.localDirPlaceholder")}
                onChange={(event) => setLocalPath(event.target.value)}
              />
              <Button
                type="button"
                variant="neutral"
                size="regular"
                disabled={localBusy || disabled}
                onClick={() => void handlePickLocalDirectory()}
              >
                <FolderOpen className="h-4 w-4" />
                {t("prompts.discover.chooseFolder")}
              </Button>
              <Button
                type="button"
                variant="solid"
                size="regular"
                disabled={localBusy || disabled || !localPath.trim()}
                onClick={() => void handleScanLocalDirectory()}
              >
                {localBusy ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <RefreshCw className="h-4 w-4" />
                )}
                {t("prompts.discover.scanDirectory")}
              </Button>
            </div>
            <p className="mt-2 text-caption text-fg-3">
              {t("prompts.discover.frontmatterHelp")}
            </p>
          </div>

          {localScan &&
            renderCandidateList({
              items: localScan.items,
              searchValue: localScanSearch,
              onSearchChange: setLocalScanSearch,
              selectedIds: selectedLocalItemIds,
              onSelectedIdsChange: setSelectedLocalItemIds,
              sourceLabel: localScan.sourceLabel,
              skipped: localScan.skipped,
            })}
        </div>
      )}
    </div>
  );
}
