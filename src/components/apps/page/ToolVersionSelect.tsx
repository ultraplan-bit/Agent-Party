import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Loader2, RefreshCw, Search } from "lucide-react";
import type { ToolVersionList } from "@/lib/api/settings";
import { cn } from "@/lib/utils";
import { fieldClass } from "@/components/ui/input";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";

const VALID_CUSTOM_VERSION_RE = /^[0-9A-Za-z][0-9A-Za-z._+-]{0,127}$/;
const MAX_RENDERED_VERSIONS = 80;

interface ToolVersionSelectProps {
  toolLabel: string;
  currentVersion: string | null;
  latestVersion: string | null;
  selectedVersion: string | null;
  onSelectVersion: (version: string | null) => void;
  versionList: ToolVersionList | undefined;
  isLoading: boolean;
  error: string | undefined;
  onLoadVersions: (force?: boolean) => void;
  disabled?: boolean;
}

export function ToolVersionSelect({
  toolLabel,
  currentVersion,
  latestVersion,
  selectedVersion,
  onSelectVersion,
  versionList,
  isLoading,
  error,
  onLoadVersions,
  disabled = false,
}: ToolVersionSelectProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  const effectiveLatest = versionList?.latest ?? latestVersion;
  const trimmedQuery = query.trim();

  const filteredVersions = useMemo(() => {
    const entries = versionList?.versions ?? [];
    if (!trimmedQuery) {
      return entries.slice(0, MAX_RENDERED_VERSIONS);
    }
    const lower = trimmedQuery.toLowerCase();
    return entries
      .filter(
        (entry) =>
          entry.version.toLowerCase().includes(lower) ||
          entry.tags.some((tag) => tag.toLowerCase().includes(lower)),
      )
      .slice(0, MAX_RENDERED_VERSIONS);
  }, [versionList, trimmedQuery]);

  const canUseCustomVersion =
    trimmedQuery.length > 0 &&
    trimmedQuery !== "latest" &&
    VALID_CUSTOM_VERSION_RE.test(trimmedQuery) &&
    !filteredVersions.some((entry) => entry.version === trimmedQuery);

  const handleOpenChange = (nextOpen: boolean) => {
    setOpen(nextOpen);
    if (nextOpen) {
      setQuery("");
      onLoadVersions(false);
    }
  };

  const pickVersion = (version: string | null) => {
    if (
      version === null ||
      (currentVersion && version === currentVersion) ||
      (!currentVersion && version === "latest") ||
      (currentVersion &&
        version === "latest" &&
        effectiveLatest === currentVersion)
    ) {
      onSelectVersion(null);
    } else {
      onSelectVersion(version);
    }
    setOpen(false);
  };

  const displayLabel =
    selectedVersion === "latest"
      ? effectiveLatest
        ? `${t("appsPage.versionLatest")} (${effectiveLatest})`
        : t("appsPage.versionLatest")
      : selectedVersion
        ? selectedVersion
        : currentVersion ?? t("appsPage.versionLatest");

  const hasCustomSelection = selectedVersion !== null;

  return (
    <Popover open={open} onOpenChange={handleOpenChange}>
      <PopoverTrigger asChild>
        <button
          type="button"
          disabled={disabled}
          aria-label={t("appsPage.versionSelectLabel", { name: toolLabel })}
          aria-haspopup="listbox"
          aria-expanded={open}
          className={cn(
            fieldClass,
            "flex h-7 max-w-[148px] items-center justify-between gap-1 px-2 text-caption font-mono tabular-nums",
            hasCustomSelection &&
              "border-action-text/50 text-action-text",
            !hasCustomSelection && !currentVersion && "text-fg-2",
          )}
        >
          <span className="truncate">{displayLabel}</span>
          <ChevronDown className="h-3 w-3 shrink-0 opacity-55" />
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        className="w-[232px] overflow-hidden p-0"
        onOpenAutoFocus={(event) => {
          // Focus stays predictable when opened via click or keyboard.
          event.preventDefault();
        }}
      >
        <div className="flex items-center gap-1.5 border-b border-border/80 px-2.5 py-1.5">
          <Search className="h-3.5 w-3.5 shrink-0 text-fg-3" />
          <input
            type="text"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("appsPage.versionSearchPlaceholder")}
            aria-label={t("appsPage.versionSearchPlaceholder")}
            className="w-full bg-transparent text-caption text-fg-1 outline-none placeholder:text-fg-3"
          />
        </div>

        <div
          role="listbox"
          aria-label={t("appsPage.versionSelectLabel", { name: toolLabel })}
          className="max-h-60 overflow-y-auto p-1"
        >
          {(!trimmedQuery ||
            "latest".includes(trimmedQuery.toLowerCase()) ||
            t("appsPage.versionLatest")
              .toLowerCase()
              .includes(trimmedQuery.toLowerCase())) && (
            <button
              type="button"
              role="option"
              aria-selected={
                selectedVersion === "latest" ||
                (!currentVersion && selectedVersion === null)
              }
              onClick={() => pickVersion("latest")}
              className="relative flex w-full items-center justify-between gap-2 rounded-[6px] py-1.5 pl-7 pr-2 text-start text-caption text-fg-1 transition-colors hover:bg-subtle focus-visible:bg-subtle focus-visible:outline-none"
            >
              <span className="absolute left-2 flex h-3.5 w-3.5 items-center justify-center">
                {(selectedVersion === "latest" ||
                  (!currentVersion && selectedVersion === null)) && (
                  <Check className="h-3.5 w-3.5" />
                )}
              </span>
              <span className="font-medium">{t("appsPage.versionLatest")}</span>
              {effectiveLatest && (
                <span className="truncate font-mono text-badge text-fg-3">
                  {effectiveLatest}
                </span>
              )}
            </button>
          )}

          {isLoading ? (
            <div className="flex items-center justify-center gap-1.5 py-5 text-caption text-fg-3">
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <span>{t("appsPage.versionLoading")}</span>
            </div>
          ) : error ? (
            <div className="space-y-2 px-2 py-3 text-center">
              <p className="text-caption text-danger-text">
                {t("appsPage.versionLoadFailed")}
              </p>
              <button
                type="button"
                onClick={() => onLoadVersions(true)}
                className="inline-flex items-center gap-1 rounded-control bg-subtle px-2 py-1 text-caption text-fg-1 hover:bg-subtle/80"
              >
                <RefreshCw className="h-3 w-3" />
                {t("common.retry")}
              </button>
            </div>
          ) : (
            <>
              {filteredVersions.map((entry) => {
                const isCurrent = currentVersion === entry.version;
                const isSelected =
                  selectedVersion === entry.version ||
                  (selectedVersion === null && isCurrent);
                return (
                  <button
                    key={entry.version}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    onClick={() => pickVersion(entry.version)}
                    className="relative flex w-full items-center justify-between gap-2 rounded-[6px] py-1.5 pl-7 pr-2 text-start text-caption text-fg-1 transition-colors hover:bg-subtle focus-visible:bg-subtle focus-visible:outline-none"
                  >
                    <span className="absolute left-2 flex h-3.5 w-3.5 items-center justify-center">
                      {isSelected && <Check className="h-3.5 w-3.5" />}
                    </span>
                    <span className="truncate font-mono tabular-nums">
                      {entry.version}
                    </span>
                    <span className="flex shrink-0 items-center gap-1">
                      {isCurrent && (
                        <span className="rounded-full bg-subtle px-1.5 py-0.5 text-[10px] font-medium text-fg-2">
                          {t("appsPage.versionCurrent")}
                        </span>
                      )}
                      {entry.tags.slice(0, 1).map((tag) => (
                        <span
                          key={tag}
                          className="rounded-full bg-action-text/10 px-1.5 py-0.5 text-[10px] font-medium text-action-text"
                        >
                          {tag}
                        </span>
                      ))}
                    </span>
                  </button>
                );
              })}

              {!canUseCustomVersion &&
                filteredVersions.length === 0 &&
                trimmedQuery.length > 0 && (
                  <div className="py-4 text-center text-caption text-fg-3">
                    {t("appsPage.versionEmpty")}
                  </div>
                )}

              {canUseCustomVersion && (
                <button
                  type="button"
                  role="option"
                  aria-selected={selectedVersion === trimmedQuery}
                  onClick={() => pickVersion(trimmedQuery)}
                  className="relative flex w-full items-center gap-2 rounded-[6px] py-1.5 pl-7 pr-2 text-start text-caption text-action-text transition-colors hover:bg-subtle focus-visible:bg-subtle focus-visible:outline-none"
                >
                  <span className="truncate font-mono">
                    {t("appsPage.versionUseCustom", { version: trimmedQuery })}
                  </span>
                </button>
              )}
            </>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}
