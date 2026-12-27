import { useMemo } from "react";
import { Download, Plus, Server, Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { Button } from "@/components/ui/button";
import { ProviderIconBox } from "@/components/ProviderIconBox";
import type { AppId } from "@/lib/api/types";
import { appHas } from "@/config/appSpecs";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { codebuddyProviderPresets } from "@/config/codebuddyProviderPresets";

interface QuickPresetCard {
  id: string;
  name: string;
  icon?: string;
  iconColor?: string;
}

const PREFERRED_KEYWORDS = [
  "official",
  "deepseek",
  "openrouter",
  "kimi",
  "glm",
  "zhipu",
  "minimax",
  "openai",
  "anthropic",
  "google",
];

function getQuickStartPresets(appId: AppId): QuickPresetCard[] {
  const mapList = (
    prefix: string,
    list: ReadonlyArray<{
      name: string;
      icon?: string;
      iconColor?: string;
      category?: string;
      isOfficial?: boolean;
      isPartner?: boolean;
      deprecated?: boolean;
    }>,
  ): QuickPresetCard[] => {
    const scored = list
      .map((preset, index) => {
        if (
          preset.deprecated ||
          preset.isPartner ||
          preset.category === "third_party"
        ) {
          return null;
        }
        const lower = preset.name.toLowerCase();
        const kwIdx = PREFERRED_KEYWORDS.findIndex((kw) => lower.includes(kw));
        const isOfficial =
          preset.category === "official" || preset.isOfficial === true;
        const score = isOfficial ? -1 : kwIdx >= 0 ? kwIdx : 999;
        return {
          score,
          index,
          card: {
            id: `${prefix}-${index}`,
            name: preset.name,
            icon: preset.icon,
            iconColor: preset.iconColor,
          },
        };
      })
      .filter((item): item is NonNullable<typeof item> => item !== null)
      .sort((a, b) => a.score - b.score || a.index - b.index);

    const seenNames = new Set<string>();
    const picked: QuickPresetCard[] = [];
    for (const entry of scored) {
      const key = entry.card.name.toLowerCase();
      if (seenNames.has(key)) continue;
      seenNames.add(key);
      picked.push(entry.card);
      if (picked.length >= 6) break;
    }
    return picked;
  };

  switch (appId) {
    case "claude":
      return mapList("claude", providerPresets);
    case "codex":
      return mapList("codex", codexProviderPresets);
    case "gemini":
    case "agy":
      return mapList("gemini", geminiProviderPresets);
    case "opencode":
      return mapList("opencode", opencodeProviderPresets);
    case "openclaw":
      return mapList("openclaw", openclawProviderPresets);
    case "hermes":
      return mapList("hermes", hermesProviderPresets);
    case "codebuddy":
      return mapList("codebuddy", codebuddyProviderPresets);
    default:
      return [];
  }
}

interface ProviderEmptyStateProps {
  appId: AppId;
  onCreate?: () => void;
  onCreateWithPreset?: (presetId: string) => void;
  onImport?: () => void;
}

/**
 * 供应商页空状态：居中引导 + 常用供应商快速入口卡片 + 导入/添加按钮。
 */
export function ProviderEmptyState({
  appId,
  onCreate,
  onCreateWithPreset,
  onImport,
}: ProviderEmptyStateProps) {
  const { t } = useTranslation();
  // Pi / MiniMax Code / Oh My Pi 的"当前供应商"可以是原生应用自管的内置账号（不在可管理的
  // live 节点里），没有可导入的内容，列表也不提供导入按钮，因此不能沿用
  // "请点击导入当前配置"的通用文案。
  const emptyCopyNs =
    appId === "pi" ||
    appId === "mcode" ||
    appId === "kimi" ||
    appId === "omp" ||
    appId === "workbuddy" ||
    appId === "codebuddy"
      ? appId
      : appId === "dsh"
        ? "dsh"
        : null;
  // Antigravity 没有切换，这句「切换只替换关键字段」对它不成立
  const showKeyFieldsHint = appHas(appId, "editorView");
  const quickPresets = useMemo(
    () => (onCreateWithPreset ? getQuickStartPresets(appId) : []),
    [appId, onCreateWithPreset],
  );

  return (
    <div className="flex flex-col items-center justify-center px-6 py-12 text-center">
      <div className="mb-4 flex h-14 w-14 items-center justify-center rounded-2xl border border-border bg-subtle text-fg-2">
        <Server className="h-6 w-6" strokeWidth={1.5} aria-hidden="true" />
      </div>
      <h2 className="text-section text-fg-1">
        {emptyCopyNs
          ? t(`${emptyCopyNs}.empty.title`)
          : t("provider.noProviders")}
      </h2>
      {emptyCopyNs && (
        <p className="mt-2 max-w-lg text-body text-fg-2">
          {t(`${emptyCopyNs}.empty.description`)}
        </p>
      )}
      {showKeyFieldsHint && (
        <p className="mt-2 max-w-lg text-body text-fg-2">
          {t("provider.noProvidersDescriptionKeyFields")}
        </p>
      )}
      {(onImport || onCreate) && (
        <div className="mt-5 flex flex-wrap items-center justify-center gap-2">
          {onCreate && (
            <Button variant="solid" size="regular" onClick={onCreate}>
              <Plus className="h-4 w-4" />
              {t("provider.addProvider")}
            </Button>
          )}
          {onImport && (
            <Button
              variant={onCreate ? "neutral" : "solid"}
              size="regular"
              onClick={onImport}
            >
              <Download className="h-4 w-4" />
              {appId === "claude-desktop"
                ? t("provider.importFromClaude")
                : t("provider.importCurrent")}
            </Button>
          )}
          {!emptyCopyNs && onImport && (
            <HelpTip title={t("provider.noProviders")}>
              {t("provider.noProvidersDescription")}
            </HelpTip>
          )}
        </div>
      )}

      {onCreateWithPreset && quickPresets.length > 0 && (
        <div className="mt-8 w-full max-w-2xl space-y-3 text-start">
          <div className="flex items-center justify-center gap-1.5 text-caption font-medium text-fg-2">
            <Sparkles className="h-3.5 w-3.5" />
            <span>{t("provider.quickStartTitle")}</span>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
            {quickPresets.map((preset) => (
              <button
                key={preset.id}
                type="button"
                onClick={() => onCreateWithPreset(preset.id)}
                className="flex items-center gap-2.5 rounded-panel border border-border bg-surface px-3 py-2.5 text-start transition-colors hover:border-border-strong hover:bg-subtle"
              >
                <ProviderIconBox
                  icon={preset.icon}
                  name={preset.name}
                  color={preset.iconColor}
                  className="bg-subtle"
                />
                <span className="min-w-0 flex-1 truncate text-body font-medium text-fg-1">
                  {preset.name}
                </span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
