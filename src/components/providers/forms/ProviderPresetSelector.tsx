import { useEffect, useMemo, useRef } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import type { ClaudeDesktopProviderPreset } from "@/config/claudeDesktopProviderPresets";
import type { OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import type { OpenClawProviderPreset } from "@/config/openclawProviderPresets";
import type { HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { McodeProviderPreset } from "@/config/mcodeProviderPresets";
import type { KimiProviderPreset } from "@/config/kimiProviderPresets";
import type { CopilotProviderPreset } from "@/config/copilotProviderPresets";
import type { WorkBuddyProviderPreset } from "@/config/workbuddyProviderPresets";
import type { PiProviderPreset } from "@/config/piProviderPresets";
import type { OmpProviderPreset } from "@/config/ompProviderPresets";
import type { ProviderCategory } from "@/types";
import type { AppId } from "@/lib/api";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { usePresetStep, type SmartFillPayload } from "./presetStep";
import {
  familyDisplayName,
  isSelectablePreset,
  presetDisplayName,
  presetDomain,
  presetNeedsRouting,
  presetVersions,
  type PresetRowItem,
} from "./presetGroups";
import { PresetPicker } from "./PresetPicker";
import { PresetIconBox, NeedsRouteBadge } from "./PresetIdentity";
import { VersionSwitch } from "./PresetVersionSwitch";

export {
  getPresetDisplayName,
  filterPresetEntries,
  getVisiblePresetEntries,
  getVisiblePresetRows,
} from "./PresetPicker";

export type AnyPreset =
  | ProviderPreset
  | CodexProviderPreset
  | GeminiProviderPreset
  | ClaudeDesktopProviderPreset
  | OpenCodeProviderPreset
  | OpenClawProviderPreset
  | HermesProviderPreset
  | PiProviderPreset
  | McodeProviderPreset
  | KimiProviderPreset
  | OmpProviderPreset
  | CopilotProviderPreset
  | WorkBuddyProviderPreset;

export type PresetEntry = {
  id: string;
  preset: AnyPreset;
};

/** 第 1 步的一行和搜索命中的版本下标（空 = 整家命中） */
export interface VisiblePresetRow {
  row: PresetRowItem;
  hits: number[];
}

interface ProviderPresetSelectorProps {
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  /** 旧的分类名表，保留给调用方；v7 的分类由预设字段推算 */
  presetCategoryLabels?: Record<string, string>;
  onPresetChange: (value: string) => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  category?: ProviderCategory;
  barAction?: React.ReactNode;
  onSmartFill?: (payload: SmartFillPayload) => void;
}

/**
 * 添加供应商的预设（v7 两步）：第 1 步在添加页的内容区里选（常驻搜索 + 左侧分类 + 两列列表），
 * 第 2 步在表单最上面只剩一条「预设条」，点「更换」回到第 1 步。
 */
export function ProviderPresetSelector({
  selectedPresetId,
  presetEntries,
  onPresetChange,
  onUniversalPresetSelect,
  onManageUniversalProviders,
  barAction,
  onSmartFill,
}: Readonly<ProviderPresetSelectorProps>) {
  const availablePresets = useMemo(
    () => presetEntries.filter((entry) => isSelectablePreset(entry.preset)),
    [presetEntries],
  );
  const step = usePresetStep();
  const registerSelector = step?.registerSelector;
  useEffect(() => registerSelector?.(), [registerSelector]);

  const appliedInitialPresetRef = useRef<string | null>(null);
  useEffect(() => {
    const target = step?.initialPresetId;
    if (!target) {
      appliedInitialPresetRef.current = null;
      return;
    }
    if (appliedInitialPresetRef.current === target) return;
    if (
      target === "custom" ||
      availablePresets.some((entry) => entry.id === target)
    ) {
      appliedInitialPresetRef.current = target;
      onPresetChange(target);
      step?.setStep("form");
    }
  }, [step, availablePresets, onPresetChange]);

  const pick = (id: string) => {
    onPresetChange(id);
    step?.setStep("form");
  };

  const handleSmartFill = onSmartFill
    ? (payload: SmartFillPayload) => {
        onSmartFill(payload);
        step?.setStep("form");
      }
    : undefined;

  if (step?.step === "pick" && step.host) {
    return createPortal(
      <PresetPicker
        appId={step.appId}
        entries={availablePresets}
        onPick={pick}
        onUniversalPresetSelect={onUniversalPresetSelect}
        onManageUniversalProviders={onManageUniversalProviders}
        reusableProviders={step.reusableProviders}
        onSmartFill={handleSmartFill}
      />,
      step.host,
    );
  }

  const entry =
    selectedPresetId && selectedPresetId !== "custom"
      ? availablePresets.find((item) => item.id === selectedPresetId)
      : undefined;

  if (!step) {
    // 没有两步外壳（单独渲染的表单）：就地显示选择列表，选中多版本的那一家时下面跟版本切换
    const versions = entry ? presetVersions(availablePresets, entry) : [];
    return (
      <div className="space-y-3" data-preset-selector="">
        <div className="h-[420px] overflow-hidden rounded-panel border border-border">
          <PresetPicker
            entries={availablePresets}
            onPick={onPresetChange}
            selectedPresetId={selectedPresetId}
            onUniversalPresetSelect={onUniversalPresetSelect}
            onManageUniversalProviders={onManageUniversalProviders}
          />
        </div>
        {entry && versions.length > 1 && (
          <VersionSwitch
            entry={entry}
            versions={versions}
            onVersionChange={onPresetChange}
          />
        )}
      </div>
    );
  }

  return (
    <PresetBar
      action={barAction}
      appId={step.appId}
      entry={entry}
      versions={entry ? presetVersions(availablePresets, entry) : []}
      onChange={() => step.setStep("pick")}
      // 换版本 = 选了同一家的另一个预设，表单按它重填
      onVersionChange={onPresetChange}
    />
  );
}

// ─── 第 2 步：预设条 ────────────────────────────────────────────────────────

function PresetBar({
  appId,
  entry,
  versions,
  onChange,
  onVersionChange,
  action,
}: {
  appId: AppId;
  entry?: PresetEntry;
  /** 同一家的所有版本（含选中的这个）；只有一个时不显示「版本」 */
  versions: PresetEntry[];
  onChange: () => void;
  onVersionChange: (id: string) => void;
  action?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const family = versions.length > 1 ? entry?.preset.family : undefined;
  const name = entry
    ? family
      ? familyDisplayName(family, t)
      : presetDisplayName(entry.preset, t)
    : "";
  const domain = entry ? presetDomain(entry.preset) : "";
  return (
    <div
      data-preset-selector=""
      className="flex flex-col gap-3 rounded-panel bg-subtle px-3.5 py-3"
    >
      <div className="flex items-center gap-3">
        <PresetIconBox preset={entry?.preset} />
        <div className="min-w-0 flex-1">
          {entry ? (
            <>
              <div className="flex min-w-0 items-center gap-1.5">
                <span className="truncate text-strong text-fg-1" title={name}>
                  {name}
                </span>
                {presetNeedsRouting(appId, entry) && <NeedsRouteBadge />}
              </div>
              {domain && (
                <div className="truncate text-caption text-fg-2">{domain}</div>
              )}
            </>
          ) : (
            <div className="truncate text-strong text-fg-1">
              {t("providerPreset.customBar")}
            </div>
          )}
        </div>
        {action ?? (
          <Button
            type="button"
            variant="quiet"
            size="compact"
            onClick={onChange}
          >
            {t("providerPreset.change")}
          </Button>
        )}
      </div>
      {entry && family && (
        <VersionSwitch
          entry={entry}
          versions={versions}
          onVersionChange={onVersionChange}
        />
      )}
    </div>
  );
}
