import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { LocalMcpImportItem, McpScanResult } from "@/lib/api/mcp";
import type { McpApps } from "@/types";
import type { AppIdWith } from "@/config/appSpecs";
import { cn } from "@/lib/utils";
import { MatrixSearch, NeutralBadge } from "./AppMatrix";
import {
  CHECKBOX_CLASS,
  DisclosureButton,
  MiniSegmented,
  V7Dialog,
} from "./formBits";
import { summaryOf, transportOf } from "./mcpDraft";

export type McpLocalImportOrigin = "file" | "folder" | "clients";

interface McpLocalImportDialogProps {
  origin: McpLocalImportOrigin;
  scan: McpScanResult;
  sourcePath?: string;
  visibleAppIds: AppIdWith<"mcp">[];
  defaultEnabledApps?: AppIdWith<"mcp">[];
  libraryOnly?: boolean;
  isImporting: boolean;
  onImport: (items: LocalMcpImportItem[], apps: McpApps) => void;
  onClose: () => void;
}

function buildMcpApps(selected: Set<AppIdWith<"mcp">>): McpApps {
  return {
    claude: selected.has("claude"),
    codex: selected.has("codex"),
    gemini: selected.has("gemini"),
    grokbuild: selected.has("grokbuild"),
    opencode: selected.has("opencode"),
    openclaw: false,
    hermes: selected.has("hermes"),
    pi: selected.has("pi"),
    omp: selected.has("omp"),
    mcode: selected.has("mcode"),
    kimi: selected.has("kimi"),
    dsh: selected.has("dsh"),
    workbuddy: selected.has("workbuddy"),
    codebuddy: selected.has("codebuddy"),
    agy: selected.has("agy"),
    copilot: selected.has("copilot"),
  };
}

/**
 * 本地 MCP 导入预览与选择弹窗（支持 .mcp.json / TOML / YAML 文件、项目文件夹、
 * 以及其他本机客户端扫描结果）。
 */
export function McpLocalImportDialog({
  origin,
  scan,
  sourcePath,
  visibleAppIds,
  defaultEnabledApps,
  libraryOnly = false,
  isImporting,
  onImport,
  onClose,
}: McpLocalImportDialogProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [warningsOpen, setWarningsOpen] = useState(false);

  // Deduplicate rows by `(id, sourcePath)` key while keeping per-row selection and overwrite flags.
  const rows = useMemo(
    () =>
      scan.servers.map((server, index) => ({
        key: `${server.id}\u0000${index}`,
        server,
      })),
    [scan.servers],
  );

  // Default: select all non-existing servers (and skip already-existing ones unless user toggles Overwrite).
  const [selected, setSelected] = useState<Set<string>>(() => {
    const initial = new Set<string>();
    const seenIds = new Set<string>();
    for (const row of rows) {
      if (!row.server.exists && !seenIds.has(row.server.id)) {
        initial.add(row.key);
        seenIds.add(row.server.id);
      }
    }
    return initial;
  });

  const [overwriteKeys, setOverwriteKeys] = useState<Set<string>>(
    () => new Set(),
  );

  const appChoices = libraryOnly ? [] : visibleAppIds;
  const [apps, setApps] = useState<Set<AppIdWith<"mcp">>>(
    () => new Set(defaultEnabledApps ?? []),
  );

  const normalized = query.trim().toLowerCase();
  const visible = rows.filter(({ server }) => {
    if (!normalized) return true;
    return [
      server.id,
      server.sourceLabel,
      summaryOf(server.spec),
      transportOf(server.spec),
    ].some((value) => value.toLowerCase().includes(normalized));
  });

  const toggleRow = (key: string, checked: boolean, exists: boolean) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (checked) next.add(key);
      else next.delete(key);
      return next;
    });
    if (exists) {
      setOverwriteKeys((prev) => {
        const next = new Set(prev);
        if (checked) next.add(key);
        else next.delete(key);
        return next;
      });
    }
  };

  const selectAllNew = () => {
    const next = new Set<string>();
    const seenIds = new Set<string>();
    for (const row of rows) {
      if (seenIds.has(row.server.id)) continue;
      if (!row.server.exists || overwriteKeys.has(row.key)) {
        next.add(row.key);
        seenIds.add(row.server.id);
      }
    }
    // If every discovered item already exists, selecting all enables overwrite for all unique IDs.
    if (next.size === 0) {
      const nextOver = new Set<string>();
      for (const row of rows) {
        if (seenIds.has(row.server.id)) continue;
        next.add(row.key);
        if (row.server.exists) nextOver.add(row.key);
        seenIds.add(row.server.id);
      }
      setOverwriteKeys(nextOver);
    }
    setSelected(next);
  };

  const selectNone = () => {
    setSelected(new Set());
    setOverwriteKeys(new Set());
  };

  const chosenRows = rows.filter((row) => selected.has(row.key));
  const overwriteCount = chosenRows.filter(
    (row) => row.server.exists && overwriteKeys.has(row.key),
  ).length;
  const newCount = chosenRows.length - overwriteCount;

  const submit = () => {
    const items: LocalMcpImportItem[] = chosenRows.map(({ key, server }) => ({
      id: server.id,
      spec: server.spec,
      overwrite: server.exists && overwriteKeys.has(key),
    }));
    const enabledSet = new Set<AppIdWith<"mcp">>(
      appChoices.filter((app) => apps.has(app)),
    );
    onImport(items, buildMcpApps(enabledSet));
  };

  const titleKey =
    origin === "file"
      ? "mcpPage.localImport.titleFile"
      : origin === "folder"
        ? "mcpPage.localImport.titleFolder"
        : "mcpPage.localImport.titleClients";

  return (
    <V7Dialog
      open
      width={600}
      onOpenChange={(open) => {
        if (!open && !isImporting) onClose();
      }}
    >
      <div className="flex shrink-0 flex-col gap-1">
        <DialogTitle className="text-section">{t(titleKey)}</DialogTitle>
        <DialogDescription className="text-caption text-fg-2">
          {sourcePath
            ? t("mcpPage.localImport.leadPath", {
                count: rows.length,
                files: scan.scannedFiles.length,
                path: sourcePath,
              })
            : t("mcpPage.localImport.leadScanned", {
                count: rows.length,
                files: scan.scannedFiles.length,
              })}
        </DialogDescription>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <MatrixSearch
          className="flex-1"
          value={query}
          onValueChange={setQuery}
          placeholder={t("mcpPage.localImport.searchPlaceholder")}
          ariaLabel={t("mcpPage.localImport.searchAria")}
        />
        <Button
          type="button"
          variant="quiet"
          size="compact"
          onClick={selectAllNew}
        >
          {t("skillsPage.import.selectAll")}
        </Button>
        <Button
          type="button"
          variant="quiet"
          size="compact"
          onClick={selectNone}
        >
          {t("skillsPage.import.selectNone")}
        </Button>
      </div>

      <ul className="m-0 max-h-[260px] min-h-0 list-none overflow-y-auto rounded-panel border border-border p-0">
        {visible.map(({ key, server }, index) => {
          const inputId = `mcp-local-imp-${index}`;
          const isChecked = selected.has(key);
          const isOverwrite = server.exists && overwriteKeys.has(key);
          const transport = transportOf(server.spec);
          const summary = summaryOf(server.spec);
          return (
            <li
              key={key}
              className={cn(
                "flex items-center gap-2.5 py-2 pe-3 ps-3.5",
                index > 0 && "border-t border-border",
              )}
            >
              <input
                id={inputId}
                type="checkbox"
                className={CHECKBOX_CLASS}
                checked={isChecked}
                onChange={(event) =>
                  toggleRow(key, event.target.checked, server.exists)
                }
              />
              <label htmlFor={inputId} className="flex min-w-0 flex-1 flex-col">
                <span className="flex min-w-0 items-center gap-1.5">
                  <span className="truncate text-body font-medium">
                    {server.id}
                  </span>
                  <NeutralBadge mono>{transport}</NeutralBadge>
                  <NeutralBadge>{server.sourceLabel}</NeutralBadge>
                  {server.disabledInSource && (
                    <span className="shrink-0 text-caption text-fg-3">
                      {t("mcpPage.localImport.disabledInSource")}
                    </span>
                  )}
                </span>
                {summary && (
                  <span
                    className="truncate font-mono text-caption text-fg-2"
                    title={server.sourcePath}
                  >
                    {summary}
                  </span>
                )}
              </label>
              {server.exists ? (
                <MiniSegmented
                  label={t("mcpPage.drawer.batchExistsGroup", {
                    name: server.id,
                  })}
                  items={[
                    {
                      value: "skip",
                      label: t("mcpPage.drawer.batchSkip"),
                    },
                    {
                      value: "over",
                      label: t("mcpPage.drawer.batchOverwrite"),
                    },
                  ]}
                  value={isChecked && isOverwrite ? "over" : "skip"}
                  onValueChange={(value) => {
                    toggleRow(key, value === "over", true);
                  }}
                />
              ) : (
                <span className="shrink-0 whitespace-nowrap text-caption text-fg-3">
                  {t("mcpPage.drawer.batchNew")}
                </span>
              )}
            </li>
          );
        })}
      </ul>

      {scan.warnings.length > 0 && (
        <div className="flex shrink-0 flex-col gap-1.5">
          <DisclosureButton
            open={warningsOpen}
            controls="mcp-local-import-warnings"
            onToggle={() => setWarningsOpen((v) => !v)}
          >
            {t("mcpPage.localImport.warningsTitle", {
              count: scan.warnings.length,
            })}
          </DisclosureButton>
          {warningsOpen && (
            <ul
              id="mcp-local-import-warnings"
              className="m-0 max-h-28 list-none overflow-y-auto rounded-panel bg-subtle px-3 py-2 text-caption text-fg-2"
            >
              {scan.warnings.map((warning, i) => (
                <li key={i} className="[overflow-wrap:anywhere]">
                  {warning}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {!libraryOnly && appChoices.length > 0 && (
        <section className="flex shrink-0 flex-col gap-2">
          <div className="flex items-baseline justify-between gap-2">
            <h3 className="m-0 text-body font-semibold">
              {t("mcpPage.localImport.appsTitle")}
            </h3>
            <span className="text-caption text-fg-3">
              {t("mcpPage.localImport.appsHint")}
            </span>
          </div>
          <div className="grid grid-cols-2 gap-x-4 gap-y-2">
            {appChoices.map((app) => (
              <label
                key={app}
                className="flex h-6 cursor-pointer items-center gap-2 text-body"
              >
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={apps.has(app)}
                  onChange={(event) =>
                    setApps((prev) => {
                      const next = new Set(prev);
                      if (event.target.checked) next.add(app);
                      else next.delete(app);
                      return next;
                    })
                  }
                />
                <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
                <span className="truncate">{APP_DISPLAY_NAME[app]}</span>
              </label>
            ))}
          </div>
        </section>
      )}

      <div className="flex shrink-0 justify-end gap-2 pt-1">
        <Button
          type="button"
          variant="neutral"
          size="regular"
          disabled={isImporting}
          onClick={onClose}
        >
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          variant="solid"
          size="regular"
          disabled={chosenRows.length === 0 || isImporting}
          onClick={submit}
        >
          {overwriteCount > 0
            ? t("mcpPage.localImport.submitReplace", {
                count: newCount,
                replaced: overwriteCount,
              })
            : t("mcpPage.localImport.submit", { count: chosenRows.length })}
        </Button>
      </div>
    </V7Dialog>
  );
}
