import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { ClipboardPaste, CopyPlus, Sparkles } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api";
import { readClipboardText } from "@/lib/clipboard";
import { isMac, isPrimaryMod } from "@/lib/platform";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import type {
  AnyPreset,
  PresetEntry,
  VisiblePresetRow,
} from "./ProviderPresetSelector";
import { PresetIconBox, NeedsRouteBadge } from "./PresetIdentity";
import type { ReusableProviderItem } from "./helpers/providerReuse";
import {
  matchPresetByCredentials,
  parseProviderPaste,
} from "./helpers/smartPaste";
import {
  parseUnifiedProviderPaste,
  type ParsedUnifiedPaste,
} from "@/components/providers/library/unifiedSmartPaste";
import {
  isProtocolCompatibleWithDirectApp,
  protocolToCpaBucket,
} from "@/components/providers/library/cpaBucketMapping";
import type { SmartFillPayload } from "./presetStep";
import {
  PRESET_GROUP_ORDER,
  groupPresetRows,
  isSelectablePreset,
  loginAccountKey,
  matchPresetRow,
  presetDisplayName,
  presetDomain,
  presetGroup,
  presetMatches,
  presetRowGroup,
  presetRowName,
  presetRowNeedsRouting,
  sectionPresetRows,
  sortPresetRowsByName,
  sortPresetsByName,
  type PresetGroup,
  type PresetRowItem,
} from "./presetGroups";

type PresetTranslator = (key: string) => unknown;

export function getPresetDisplayName(
  preset: AnyPreset,
  t: PresetTranslator,
): string {
  return presetDisplayName(preset, t);
}

/** 搜索：名称、显示名、域名主体、别名（中文名、公司名） */
export function filterPresetEntries(
  entries: PresetEntry[],
  query: string,
  t: PresetTranslator,
): PresetEntry[] {
  return entries.filter(
    (entry) =>
      isSelectablePreset(entry.preset) && presetMatches(entry, query, t),
  );
}

/** 一律按名称排（中文名按拼音插进字母序） */
export function getVisiblePresetEntries(
  entries: PresetEntry[],
  { query, t }: { query: string; t: PresetTranslator },
): PresetEntry[] {
  return sortPresetsByName(filterPresetEntries(entries, query, t), t);
}

/** 同一家的多个版本合成一行，再按名称排 */
export function getVisiblePresetRows(
  entries: PresetEntry[],
  { query, t }: { query: string; t: PresetTranslator },
): VisiblePresetRow[] {
  const found = groupPresetRows(
    entries.filter((entry) => isSelectablePreset(entry.preset)),
  ).flatMap((row) => {
    const match = matchPresetRow(row, query, t);
    return match ? [{ row, hits: match.versions }] : [];
  });
  return sortPresetRowsByName(found, t);
}

type PickerCategory = "all" | PresetGroup | "reuse";

// ─── 第 1 步：选预设 ────────────────────────────────────────────────────────

interface PresetPickerProps {
  appId?: AppId;
  entries: PresetEntry[];
  selectedPresetId?: string | null;
  onPick: (id: string) => void;
  reusableProviders?: ReusableProviderItem[];
  onSmartFill?: (payload: SmartFillPayload) => void;
  onRedirectToCpa?: (draft: ParsedUnifiedPaste) => void;
}

export function PresetPicker({
  appId,
  entries,
  selectedPresetId,
  onPick,
  reusableProviders = [],
  onSmartFill,
  onRedirectToCpa,
}: PresetPickerProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<PickerCategory>("all");
  const [pasteOpen, setPasteOpen] = useState(false);
  const [pasteText, setPasteText] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const smartPasteInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const frame = requestAnimationFrame(() => searchRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, []);

  // ⌘F / Ctrl+F 回到搜索框（捕获阶段，别让后面供应商列表的同名快捷键接到）
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        isPrimaryMod(event) &&
        !event.altKey &&
        event.key.toLowerCase() === "f"
      ) {
        event.preventDefault();
        event.stopPropagation();
        searchRef.current?.focus();
      }
    };
    globalThis.addEventListener("keydown", onKeyDown, true);
    return () => globalThis.removeEventListener("keydown", onKeyDown, true);
  }, []);

  const groups = useMemo(() => {
    const byGroup = new Map<PresetGroup, PresetEntry[]>();
    for (const entry of entries) {
      const group = presetGroup(entry.preset);
      byGroup.set(group, [...(byGroup.get(group) ?? []), entry]);
    }
    return byGroup;
  }, [entries]);

  // 同一家的多个版本合成一行，数量也按行数算
  const matching = useMemo(
    () => getVisiblePresetRows(entries, { query, t }),
    [entries, query, t],
  );

  const matchingReusable = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return reusableProviders;
    return reusableProviders.filter(
      (item) =>
        item.name.toLowerCase().includes(q) ||
        item.baseUrl.toLowerCase().includes(q) ||
        APP_DISPLAY_NAME[item.sourceApp].toLowerCase().includes(q),
    );
  }, [reusableProviders, query]);

  const handleReusePick = (item: ReusableProviderItem) => {
    if (!onSmartFill) return;
    const matched = matchPresetByCredentials(entries as never, {
      baseUrl: item.baseUrl,
      apiKey: item.apiKey,
    });
    onSmartFill({
      presetId: matched?.id ?? "custom",
      name: item.name,
      baseUrl: item.baseUrl,
      apiKey: item.apiKey,
      websiteUrl: item.websiteUrl,
    });
  };

  const handleSmartPasteApply = (raw: string) => {
    if (!onSmartFill) return;
    const unifiedParsed = parseUnifiedProviderPaste(raw);
    if (
      appId &&
      onRedirectToCpa &&
      unifiedParsed.protocol &&
      !isProtocolCompatibleWithDirectApp(appId, unifiedParsed.protocol) &&
      protocolToCpaBucket(unifiedParsed.protocol)
    ) {
      setPasteText("");
      setPasteOpen(false);
      onRedirectToCpa(unifiedParsed);
      return;
    }
    const parsed = parseProviderPaste(raw);
    if (parsed.detectedFields.length === 0) {
      toast.warning(t("providerForm.smartPasteNoMatch"));
      return;
    }
    const matched = matchPresetByCredentials(entries as never, {
      baseUrl: parsed.baseUrl,
      apiKey: parsed.apiKey,
    });
    setPasteText("");
    setPasteOpen(false);
    onSmartFill({
      presetId: matched?.id ?? "custom",
      name: parsed.name,
      baseUrl: parsed.baseUrl,
      apiKey: parsed.apiKey,
      model: parsed.model,
    });
  };

  const countFor = (key: PickerCategory) => {
    if (key === "reuse") return matchingReusable.length;
    // 「自定义配置」固定在第一行，不计入数量
    if (key === "all") return matching.length;
    return matching.filter((item) => presetRowGroup(item.row) === key).length;
  };

  const shown =
    category === "all"
      ? matching
      : category === "reuse"
        ? []
        : matching.filter((item) => presetRowGroup(item.row) === category);

  const navItems: PickerCategory[] = [
    "all",
    ...PRESET_GROUP_ORDER.filter((group) => groups.has(group)),
  ];
  const searching = query.trim().length > 0;

  const customRow = (
    <PresetRow
      icon={<PresetIconBox />}
      name={t("providerPreset.custom")}
      detail={t("providerPreset.customDetail")}
      selected={selectedPresetId === "custom"}
      onClick={() => onPick("custom")}
    />
  );
  const renderRow = ({ row, hits }: VisiblePresetRow) => {
    const first = row.versions[0];
    // 搜索命中某个版本时选中那个版本，否则选第一个
    const target = row.versions[hits[0] ?? 0];
    return (
      <PresetRow
        key={row.key}
        icon={<PresetIconBox preset={first.preset} />}
        name={presetRowName(row, t)}
        detail={presetRowDetail(appId, row, hits, t)}
        needsRoute={presetRowNeedsRouting(appId, row)}
        selected={row.versions.some((entry) => entry.id === selectedPresetId)}
        onClick={() => onPick(target.id)}
      />
    );
  };

  const nothing =
    searching &&
    matching.length === 0 &&
    (category !== "reuse" || matchingReusable.length === 0);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="shrink-0 space-y-2.5 px-6 pb-3 pt-4">
        <div className="flex items-center gap-2">
          <SearchField
            ref={searchRef}
            value={query}
            onValueChange={setQuery}
            clearLabel={t("providerPreset.clearSearch")}
            placeholder={t("providerPreset.searchPlaceholder")}
            aria-label={t("providerPreset.searchAriaLabel")}
            containerClassName="flex-1"
          />
          {onSmartFill && (
            <Button
              type="button"
              variant={pasteOpen ? "solid" : "neutral"}
              size="regular"
              onClick={() => setPasteOpen((prev) => !prev)}
            >
              <ClipboardPaste className="h-4 w-4" />
              {t("providerForm.smartPasteButton")}
            </Button>
          )}
        </div>
        {onSmartFill && !pasteOpen && (
          <div className="flex items-center gap-2 rounded-panel border border-action-border bg-action-soft px-3 py-2">
            <Sparkles
              className="h-3.5 w-3.5 shrink-0 text-action-text"
              aria-hidden="true"
            />
            <Input
              ref={smartPasteInputRef}
              value={pasteText}
              onChange={(event) => setPasteText(event.target.value)}
              onPaste={(event) => {
                const text = event.clipboardData.getData("text");
                if (
                  text &&
                  (parseProviderPaste(text).detectedFields.length > 0 ||
                    parseUnifiedProviderPaste(text).detectedFields.length > 0)
                ) {
                  event.preventDefault();
                  handleSmartPasteApply(text);
                }
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && pasteText.trim()) {
                  event.preventDefault();
                  handleSmartPasteApply(pasteText);
                }
              }}
              placeholder={t("providerForm.smartPasteQuickBarPlaceholder")}
              className="h-control-sm border-transparent bg-transparent px-1 text-caption shadow-none focus:border-transparent focus:ring-0"
            />
            <Button
              type="button"
              variant="neutral"
              size="compact"
              onClick={() => {
                void (async () => {
                  const clip = await readClipboardText();
                  if (clip === null) {
                    smartPasteInputRef.current?.focus();
                    const shortcut = isMac() ? "⌘V" : "Ctrl+V";
                    toast.info(t("smartPaste.manualPasteHint", { shortcut }), {
                      closeButton: true,
                    });
                    return;
                  }
                  if (!clip.trim()) {
                    toast.info(t("smartPaste.clipboardEmpty"), {
                      closeButton: true,
                    });
                    return;
                  }
                  handleSmartPasteApply(clip);
                })();
              }}
            >
              <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("smartPaste.readClipboard")}
            </Button>
            {pasteText.trim() && (
              <Button
                type="button"
                variant="solid"
                size="compact"
                onClick={() => handleSmartPasteApply(pasteText)}
              >
                {t("providerForm.smartPasteApply")}
              </Button>
            )}
          </div>
        )}
        {pasteOpen && onSmartFill && (
          <div className="space-y-2 rounded-panel border border-action-border/60 bg-action-soft/30 p-3">
            <textarea
              value={pasteText}
              onChange={(event) => setPasteText(event.target.value)}
              onPaste={(event) => {
                const text = event.clipboardData.getData("text");
                if (
                  text &&
                  (parseProviderPaste(text).detectedFields.length > 0 ||
                    parseUnifiedProviderPaste(text).detectedFields.length > 0)
                ) {
                  event.preventDefault();
                  handleSmartPasteApply(text);
                }
              }}
              rows={3}
              placeholder={t("providerForm.smartPastePlaceholder")}
              className="w-full rounded-control border border-border bg-surface px-3 py-2 font-mono text-caption text-fg-1 placeholder:text-fg-3 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            />
            <div className="flex items-center justify-between gap-2">
              <span className="text-caption text-fg-2">
                {t("providerForm.smartPasteHint")}
              </span>
              <Button
                type="button"
                variant="solid"
                size="compact"
                disabled={!pasteText.trim()}
                onClick={() => handleSmartPasteApply(pasteText)}
              >
                {t("providerForm.smartPasteApply")}
              </Button>
            </div>
          </div>
        )}
      </div>

      <div className="flex min-h-0 flex-1 gap-4 px-6 pb-4">
        <div
          role="group"
          aria-label={t("providerPreset.categoriesLabel")}
          className="flex w-[168px] shrink-0 flex-col gap-0.5 overflow-y-auto"
        >
          {navItems.map((key) => (
            <CategoryButton
              key={key}
              label={t(`providerPreset.group.${key}`)}
              count={countFor(key)}
              active={category === key}
              dim={searching && countFor(key) === 0}
              onClick={() => setCategory(key)}
            />
          ))}
          {onSmartFill && reusableProviders.length > 0 && (
            <>
              <div className="my-2 border-t border-border" />
              <div className="px-2 pb-1 text-badge text-fg-3">
                {t("providerPreset.crossApp")}
              </div>
              <CategoryButton
                label={t("providerPreset.group.reuse")}
                count={countFor("reuse")}
                active={category === "reuse"}
                dim={searching && countFor("reuse") === 0}
                onClick={() => setCategory("reuse")}
              />
            </>
          )}
        </div>

        <div className="min-w-0 flex-1 overflow-y-auto">
          {category !== "all" && (
            <p className="mb-2 text-caption text-fg-2">
              {t(`providerPreset.groupHint.${category}`)}
            </p>
          )}

          {nothing ? (
            <div className="flex flex-col items-center gap-2 py-12 text-center">
              <p className="text-body text-fg-1">
                {t("providerPreset.noResults", { query: query.trim() })}
              </p>
              <p className="text-caption text-fg-2">
                {t("providerPreset.noResultsHint")}
              </p>
              <Button
                type="button"
                variant="neutral"
                size="compact"
                className="mt-1"
                onClick={() => onPick("custom")}
              >
                {t("providerPreset.useCustom")}
              </Button>
            </div>
          ) : category === "reuse" ? (
            <div className="grid grid-cols-2 gap-2">
              {matchingReusable.map((item) => (
                <PresetRow
                  key={`${item.sourceApp}:${item.providerId}`}
                  icon={
                    <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border bg-surface">
                      <AppGlyph app={item.sourceApp} size={18} />
                    </div>
                  }
                  name={item.name}
                  detail={`${APP_DISPLAY_NAME[item.sourceApp]}${item.baseUrl ? ` · ${item.baseUrl.replace(/^https?:\/\//, "").split("/")[0]}` : ""}`}
                  onClick={() => handleReusePick(item)}
                />
              ))}
            </div>
          ) : category === "all" ? (
            // 「全部」按左侧分类分段，段内按名称；自定义配置与跨 Agent 复用快捷入口置顶
            <div className="flex flex-col gap-4">
              <div className="grid grid-cols-2 gap-2">
                {customRow}
                {onSmartFill && matchingReusable.length > 0 && (
                  <PresetRow
                    icon={
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border bg-surface text-fg-2">
                        <CopyPlus className="h-4 w-4" strokeWidth={1.5} />
                      </div>
                    }
                    name={t("providerPreset.group.reuse")}
                    detail={t("providerPreset.reuseCount", {
                      count: matchingReusable.length,
                    })}
                    onClick={() => setCategory("reuse")}
                  />
                )}
              </div>
              {sectionPresetRows(shown).map((section) => (
                <section
                  key={section.group}
                  aria-labelledby={`preset-section-${section.group}`}
                  className="flex flex-col gap-2"
                >
                  <h3
                    id={`preset-section-${section.group}`}
                    className="px-0.5 text-caption font-medium text-fg-2"
                  >
                    {t(`providerPreset.group.${section.group}`)}
                  </h3>
                  <div className="grid grid-cols-2 gap-2">
                    {section.items.map(renderRow)}
                  </div>
                </section>
              ))}
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-2">
              {customRow}
              {shown.map(renderRow)}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * 副行：搜索命中某个版本时写「匹配：火山 Coding Plan」；账号登录类写登录说明；
 * 有多个版本的写「kimi.com · 4 个版本」；其余写域名。
 */
function presetRowDetail(
  appId: AppId | undefined,
  row: PresetRowItem,
  hits: number[],
  t: TFunction,
): string {
  const first = row.versions[0];
  if (hits.length > 0) {
    const name = presetDisplayName(row.versions[hits[0]].preset, t);
    return hits.length > 1
      ? t("providerPreset.matchedVersions", {
          name,
          n: hits.length,
          more: hits.length - 1,
        })
      : t("providerPreset.matchedVersion", { name });
  }
  if (presetRowGroup(row) === "login") {
    return t(
      `providerPreset.loginWith.${loginAccountKey(appId, first.preset)}`,
    );
  }
  if (row.family) {
    return t("providerPreset.versionCount", {
      domain: presetDomain(first.preset),
      n: row.versions.length,
    });
  }
  return presetDomain(first.preset);
}

function CategoryButton({
  label,
  count,
  active,
  dim,
  onClick,
}: {
  label: string;
  count: number;
  active: boolean;
  dim: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      className={cn(
        "flex h-8 items-center justify-between gap-2 rounded-control px-2 text-start text-body transition-colors",
        active ? "bg-selected font-medium text-fg-1" : "hover:bg-subtle",
        !active && (dim ? "text-fg-3" : "text-fg-1"),
      )}
    >
      <span className="truncate">{label}</span>
      <span className="shrink-0 text-caption tabular-nums text-fg-3">
        {count}
      </span>
    </button>
  );
}

function PresetRow({
  icon,
  name,
  detail,
  needsRoute = false,
  selected = false,
  onClick,
}: {
  icon: React.ReactNode;
  name: string;
  detail?: string;
  needsRoute?: boolean;
  selected?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={selected || undefined}
      aria-label={name}
      aria-description={detail}
      className={cn(
        "flex h-[52px] min-w-0 items-center gap-3 rounded-panel border bg-surface px-3 text-start transition-colors hover:bg-subtle",
        selected ? "border-border-strong" : "border-border",
      )}
    >
      {icon}
      <span className="min-w-0 flex-1">
        <span
          className="block truncate text-body font-medium text-fg-1"
          title={name}
        >
          {name}
        </span>
        {detail && (
          <span
            className="block truncate text-caption text-fg-2"
            title={detail}
          >
            {detail}
          </span>
        )}
      </span>
      {needsRoute && <NeedsRouteBadge />}
    </button>
  );
}
