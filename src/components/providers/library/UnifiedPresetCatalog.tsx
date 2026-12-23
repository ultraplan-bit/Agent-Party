import { useMemo, useRef, useState } from "react";
import { ClipboardPaste, Plus, Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ProviderIcon } from "@/components/ProviderIcon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { PROTOCOL_LABELS } from "./providerCompatibility";
import {
  UNIFIED_PRESET_GROUP_ORDER,
  UNIFIED_PROVIDER_PRESETS,
  groupUnifiedPresets,
  matchUnifiedPresetRow,
  sortUnifiedPresetRows,
  unifiedPresetDomain,
  unifiedPresetRowName,
  unifiedVersionLabel,
  type UnifiedPresetGroup,
  type UnifiedPresetRowItem,
  type UnifiedProviderPreset,
} from "./unifiedProviderPresets";
import {
  parseUnifiedProviderPaste,
  type ParsedUnifiedPaste,
} from "./unifiedSmartPaste";
import { protocolToCpaBucket } from "./cpaBucketMapping";

type CatalogCategory = "all" | UnifiedPresetGroup;

const GROUP_LABELS: Record<CatalogCategory, { key: string; fallback: string }> =
  {
    all: { key: "providerPreset.group.all", fallback: "全部" },
    vendor: { key: "providerPreset.group.vendor", fallback: "模型厂商" },
    cloud: { key: "providerPreset.group.cloud", fallback: "云服务商" },
    local: { key: "providerPreset.group.local", fallback: "本地推理" },
    gateway: { key: "providerLibrary.groupGateway", fallback: "自建网关" },
  };

const GROUP_HINTS: Record<
  UnifiedPresetGroup,
  { key: string; fallback: string }
> = {
  vendor: {
    key: "providerPreset.groupHint.vendor",
    fallback:
      "厂商官方 API 与编程套餐。同一家的国内/海外、按量/套餐版本合成一行，下一步可随时切换。",
  },
  cloud: {
    key: "providerPreset.groupHint.cloud",
    fallback: "用云服务商账号调用模型，支持区域与资源占位配置。",
  },
  local: {
    key: "providerPreset.groupHint.local",
    fallback: "本机运行的推理服务（如 Ollama、LM Studio），密钥填占位值即可。",
  },
  gateway: {
    key: "providerLibrary.groupHintGateway",
    fallback: "NewAPI、自建中转或聚合网关，支持在同一处切换协议端点。",
  },
};

function rowSubtitle(
  row: UnifiedPresetRowItem,
  hits: number[],
  t: (key: string, opts?: Record<string, unknown>) => string,
): string {
  if (row.versions.length === 1) {
    const first = row.versions[0];
    return (
      first.description ||
      unifiedPresetDomain(first) ||
      PROTOCOL_LABELS[first.protocol]
    );
  }
  const subset =
    hits.length > 0 && hits.length < row.versions.length
      ? hits.map((index) => row.versions[index])
      : row.versions;
  const labels = Array.from(
    new Set(subset.map((version) => unifiedVersionLabel(version, t))),
  );
  return (
    labels.slice(0, 3).join(" · ") +
    (labels.length > 3 ? ` 等 ${labels.length} 个版本` : "")
  );
}

function PresetCard({
  icon,
  name,
  detail,
  protocolBadge,
  multiProtocol,
  onClick,
}: {
  icon: React.ReactNode;
  name: string;
  detail: string;
  protocolBadge?: string;
  multiProtocol?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="group flex w-full items-center gap-3 rounded-panel border border-border bg-surface px-3.5 py-3 text-start transition-colors hover:border-action-border hover:bg-action-soft/35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {icon}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5">
          <span className="truncate text-body font-medium text-fg-1">
            {name}
          </span>
          {protocolBadge && (
            <span className="shrink-0 rounded-full border border-border bg-subtle px-1.5 py-0.5 text-[10px] leading-none text-fg-2">
              {multiProtocol ? `${protocolBadge} · 多协议` : protocolBadge}
            </span>
          )}
        </div>
        <p className="mt-0.5 truncate text-caption text-fg-2">{detail}</p>
      </div>
    </button>
  );
}

export function UnifiedPresetCatalog({
  initialPasteOpen = false,
  cpaCompatibleOnly = false,
  onPickPreset,
  onPickCustom,
  onSmartPaste,
}: {
  initialPasteOpen?: boolean;
  cpaCompatibleOnly?: boolean;
  onPickPreset: (preset: UnifiedProviderPreset) => void;
  onPickCustom: () => void;
  onSmartPaste: (parsed: ParsedUnifiedPaste) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CatalogCategory>("all");
  const [pasteOpen, setPasteOpen] = useState(initialPasteOpen);
  const [pasteText, setPasteText] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);

  const groupedRows = useMemo(() => {
    const source = cpaCompatibleOnly
      ? UNIFIED_PROVIDER_PRESETS.filter(
          (preset) =>
            preset.authType === "static_key" &&
            Boolean(protocolToCpaBucket(preset.protocol)),
        )
      : UNIFIED_PROVIDER_PRESETS;
    return groupUnifiedPresets(source);
  }, [cpaCompatibleOnly]);

  const matchedRows = useMemo(() => {
    const found = groupedRows.flatMap((row) => {
      const match = matchUnifiedPresetRow(row, query, t);
      return match ? [{ row, hits: match.versions }] : [];
    });
    return sortUnifiedPresetRows(found, t);
  }, [groupedRows, query, t]);

  const countFor = (cat: CatalogCategory): number => {
    if (cat === "all") return matchedRows.length;
    return matchedRows.filter((item) => item.row.versions[0].group === cat)
      .length;
  };

  const visibleRows = useMemo(() => {
    if (category === "all") return matchedRows;
    return matchedRows.filter(
      (item) => item.row.versions[0].group === category,
    );
  }, [category, matchedRows]);

  const sections = useMemo(() => {
    return UNIFIED_PRESET_GROUP_ORDER.map((group) => ({
      group,
      items: visibleRows.filter((item) => item.row.versions[0].group === group),
    })).filter((sec) => sec.items.length > 0);
  }, [visibleRows]);

  const handleApplyPaste = (raw: string) => {
    const parsed = parseUnifiedProviderPaste(raw);
    if (parsed.detectedFields.length === 0) {
      toast.warning(
        t("providerForm.smartPasteNoMatch", {
          defaultValue:
            "未识别到可用的接口地址、密钥或配置字段，请检查粘贴内容。",
        }),
      );
      return;
    }
    setPasteText("");
    setPasteOpen(false);
    onSmartPaste(parsed);
  };

  const searching = query.trim().length > 0;

  const customCard = (
    <PresetCard
      icon={
        <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-control border border-dashed border-border bg-subtle text-fg-2 group-hover:border-action-border group-hover:bg-action-soft group-hover:text-action-text">
          <Plus className="h-4 w-4" aria-hidden="true" />
        </div>
      }
      name={t("providerLibrary.customConnection", {
        defaultValue: "自定义连接",
      })}
      detail={t("providerLibrary.customConnectionDetail", {
        defaultValue: "手动填写任意协议、Base URL 与 API Key / Token",
      })}
      onClick={onPickCustom}
    />
  );

  const renderPresetCard = ({
    row,
    hits,
  }: {
    row: UnifiedPresetRowItem;
    hits: number[];
  }) => {
    const first = row.versions[0];
    const target = row.versions[hits[0] ?? 0];
    const hasMultiProtocol = row.versions.some(
      (v) => (v.protocolOptions?.length ?? 0) > 1,
    );
    return (
      <PresetCard
        key={row.key}
        icon={
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-control border border-border bg-surface">
            <ProviderIcon
              icon={first.icon}
              name={unifiedPresetRowName(row, t)}
              size={22}
            />
          </div>
        }
        name={unifiedPresetRowName(row, t)}
        detail={rowSubtitle(row, hits, t)}
        protocolBadge={PROTOCOL_LABELS[first.protocol]}
        multiProtocol={hasMultiProtocol}
        onClick={() => onPickPreset(target)}
      />
    );
  };

  const navCategories: CatalogCategory[] = [
    "all",
    ...UNIFIED_PRESET_GROUP_ORDER,
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Search & inline Smart Paste bar */}
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 space-y-2.5 pb-3 pt-3")}>
        <div className="flex flex-wrap items-center gap-2">
          <SearchField
            ref={searchRef}
            value={query}
            onValueChange={setQuery}
            clearLabel={t("providerPreset.clearSearch", {
              defaultValue: "清空搜索",
            })}
            placeholder={t("providerLibrary.catalogSearchPlaceholder", {
              defaultValue:
                "搜索厂商、云服务或域名，例如 deepseek、智谱、bedrock、ollama",
            })}
            aria-label={t("providerPreset.searchAriaLabel", {
              defaultValue: "搜索预设供应商",
            })}
            containerClassName="min-w-52 flex-1"
            pageShortcut
          />
          <Button
            type="button"
            variant={pasteOpen ? "solid" : "neutral"}
            size="regular"
            onClick={() => setPasteOpen((prev) => !prev)}
          >
            <ClipboardPaste className="h-4 w-4" aria-hidden="true" />
            {t("providerForm.smartPasteButton", { defaultValue: "智能粘贴" })}
          </Button>
        </div>

        {!pasteOpen && (
          <div className="flex items-center gap-2 rounded-panel border border-action-border/55 bg-action-soft/35 px-3 py-2">
            <Sparkles
              className="h-3.5 w-3.5 shrink-0 text-action-text"
              aria-hidden="true"
            />
            <Input
              value={pasteText}
              onChange={(event) => setPasteText(event.target.value)}
              onPaste={(event) => {
                const text = event.clipboardData.getData("text");
                if (
                  text &&
                  parseUnifiedProviderPaste(text).detectedFields.length > 0
                ) {
                  event.preventDefault();
                  handleApplyPaste(text);
                }
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && pasteText.trim()) {
                  event.preventDefault();
                  handleApplyPaste(pasteText);
                }
              }}
              placeholder={t("providerForm.smartPasteQuickBarPlaceholder")}
              className="h-control-sm border-transparent bg-transparent px-1 text-caption shadow-none focus:border-transparent focus:ring-0"
            />
            {pasteText.trim() && (
              <Button
                type="button"
                variant="solid"
                size="compact"
                onClick={() => handleApplyPaste(pasteText)}
              >
                {t("providerForm.smartPasteApply")}
              </Button>
            )}
          </div>
        )}

        {pasteOpen && (
          <div className="space-y-2 rounded-panel border border-action-border bg-action-soft/35 p-3">
            <div className="flex items-center gap-1.5 text-caption font-medium text-action-text">
              <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
              <span>
                {t("providerLibrary.smartPasteTitle", {
                  defaultValue:
                    "本地智能解析（支持 curl / .env / PowerShell / JSON / Codex TOML / 多地址文本）",
                })}
              </span>
            </div>
            <textarea
              value={pasteText}
              onChange={(event) => setPasteText(event.target.value)}
              onPaste={(event) => {
                const text = event.clipboardData.getData("text");
                if (
                  text &&
                  parseUnifiedProviderPaste(text).detectedFields.length > 0
                ) {
                  event.preventDefault();
                  handleApplyPaste(text);
                }
              }}
              rows={3}
              aria-label={t("providerLibrary.smartPasteInputAria", {
                defaultValue: "粘贴配置片段",
              })}
              placeholder={t("providerLibrary.smartPastePlaceholder", {
                defaultValue:
                  "直接粘贴 curl 命令、export ANTHROPIC_BASE_URL=...、JSON 或中转站发来的地址与密钥，粘贴即自动识别协议与厂商...",
              })}
              className="w-full rounded-control border border-border bg-surface px-3 py-2 font-mono text-xs text-fg-1 placeholder:text-fg-3 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-caption text-fg-2">
                {t("providerLibrary.smartPasteHint", {
                  defaultValue:
                    "完全在本地解析，不上传密钥；多条地址将自动归入备用端点。",
                })}
              </span>
              <div className="flex items-center gap-1.5">
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  onClick={() => {
                    setPasteText("");
                    setPasteOpen(false);
                  }}
                >
                  {t("common.cancel")}
                </Button>
                <Button
                  type="button"
                  variant="solid"
                  size="compact"
                  disabled={!pasteText.trim()}
                  onClick={() => handleApplyPaste(pasteText)}
                >
                  {t("providerForm.smartPasteApply", {
                    defaultValue: "解析并填充",
                  })}
                </Button>
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Left category rail + right preset grid */}
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "flex min-h-0 flex-1 gap-4 pb-6")}>
        <div
          role="group"
          aria-label={t("providerPreset.categoriesLabel", {
            defaultValue: "供应商分类",
          })}
          className="hidden w-[164px] shrink-0 flex-col gap-1 overflow-y-auto md:flex"
        >
          {navCategories.map((cat) => {
            const active = category === cat;
            const count = countFor(cat);
            const meta = GROUP_LABELS[cat];
            return (
              <button
                key={cat}
                type="button"
                aria-pressed={active}
                onClick={() => setCategory(cat)}
                className={cn(
                  "flex items-center justify-between rounded-control border px-3 py-1.5 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  active
                    ? "border-action-border bg-action-soft font-medium text-action-text"
                    : "border-transparent text-fg-2 hover:bg-subtle hover:text-fg-1",
                  searching && count === 0 && !active && "opacity-45",
                )}
              >
                <span className="truncate">
                  {t(meta.key, { defaultValue: meta.fallback })}
                </span>
                <span className="tabular-nums text-[11px] opacity-75">
                  {count}
                </span>
              </button>
            );
          })}
        </div>

        <div className="min-w-0 flex-1 overflow-y-auto scroll-stable pe-1">
          {/* Compact category pills on narrow viewports */}
          <div className="mb-3 flex flex-wrap gap-1.5 md:hidden">
            {navCategories.map((cat) => {
              const active = category === cat;
              const meta = GROUP_LABELS[cat];
              return (
                <button
                  key={cat}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setCategory(cat)}
                  className={cn(
                    "inline-flex h-7 items-center gap-1 rounded-full border px-2.5 text-caption transition-colors",
                    active
                      ? "border-action-border bg-action-soft font-medium text-action-text"
                      : "border-border bg-surface text-fg-2 hover:bg-subtle",
                  )}
                >
                  <span>{t(meta.key, { defaultValue: meta.fallback })}</span>
                  <span className="tabular-nums opacity-75">
                    {countFor(cat)}
                  </span>
                </button>
              );
            })}
          </div>

          {category !== "all" && (
            <p className="mb-3 text-caption text-fg-2">
              {t(GROUP_HINTS[category].key, {
                defaultValue: GROUP_HINTS[category].fallback,
              })}
            </p>
          )}

          {searching && visibleRows.length === 0 ? (
            <div className="flex flex-col items-center gap-2 rounded-panel border border-dashed border-border bg-subtle/50 px-6 py-10 text-center">
              <p className="text-body text-fg-1">
                {t("providerPreset.noResults", {
                  query: query.trim(),
                  defaultValue: `没有找到「${query.trim()}」`,
                })}
              </p>
              <p className="text-caption text-fg-2">
                {t("providerPreset.noResultsHint", {
                  defaultValue: "可以直接使用自定义连接，手动填写地址与密钥。",
                })}
              </p>
              <Button
                type="button"
                variant="neutral"
                size="compact"
                className="mt-1"
                onClick={onPickCustom}
              >
                {t("providerLibrary.useCustomConnection", {
                  defaultValue: "使用自定义连接",
                })}
              </Button>
            </div>
          ) : category === "all" ? (
            <div className="space-y-5">
              <div className="grid gap-2.5 sm:grid-cols-2">{customCard}</div>
              {sections.map((section) => {
                const meta = GROUP_LABELS[section.group];
                return (
                  <section
                    key={section.group}
                    aria-labelledby={`unified-preset-sec-${section.group}`}
                    className="space-y-2"
                  >
                    <h3
                      id={`unified-preset-sec-${section.group}`}
                      className="text-caption font-medium text-fg-2"
                    >
                      {t(meta.key, { defaultValue: meta.fallback })}
                    </h3>
                    <div className="grid gap-2.5 sm:grid-cols-2">
                      {section.items.map(renderPresetCard)}
                    </div>
                  </section>
                );
              })}
            </div>
          ) : (
            <div className="grid gap-2.5 sm:grid-cols-2">
              {visibleRows.map(renderPresetCard)}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
