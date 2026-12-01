import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import type { PresetEntry } from "./ProviderPresetSelector";
import {
  presetPlanLabel,
  presetRegionLabel,
  presetVersionLabel,
  presetVersionLayout,
  presetVersionShortLabel,
} from "./presetGroups";

/**
 * 用户在表单里手动改过东西没有：只认表单里的 input / change 事件。预设填充是程序改值，
 * 不发这些事件；Radix Select / Checkbox / Switch 跟着值同步的隐藏控件（aria-hidden）会发，
 * 要排除；预设选择器自己（搜索框、版本按钮）也不算。`resetKey` 变了（换了预设）就重新算。
 */
function useFormEditedSince(
  anchor: React.RefObject<HTMLElement | null>,
  resetKey: string,
) {
  const edited = useRef(false);
  useEffect(() => {
    edited.current = false;
  }, [resetKey]);
  useEffect(() => {
    const node = anchor.current;
    const root = node?.closest("form") ?? node?.ownerDocument.body;
    if (!root) return;
    const onEdit = (event: Event) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      if (target.closest("[data-preset-selector]")) return;
      if (target.closest('[aria-hidden="true"]')) return;
      edited.current = true;
    };
    root.addEventListener("input", onEdit);
    root.addEventListener("change", onEdit);
    return () => {
      root.removeEventListener("input", onEdit);
      root.removeEventListener("change", onEdit);
    };
  }, [anchor]);
  return edited;
}

/**
 * 选版本（换版本 = 选同一家的另一个预设，表单按它重填）。版本按「套餐 × 地区」两个维度摆：
 * 只有一维在变 → 一个分段控件；两维都变且成完整网格 → 套餐、地区各一个分段控件
 * （切一维时另一维保持不变）；不成网格 → 下拉。见 presetVersionLayout。
 * 用户已经手动改过表单时先确认（后果写在确认框里），没改过直接切。
 */
export function VersionSwitch({
  entry,
  versions,
  onVersionChange,
}: {
  entry: PresetEntry;
  versions: PresetEntry[];
  onVersionChange: (id: string) => void;
}) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  const edited = useFormEditedSince(ref, entry.id);
  const [pending, setPending] = useState<PresetEntry | null>(null);
  const layout = presetVersionLayout(versions);

  const request = (id: string) => {
    if (id === entry.id) return;
    const next = versions.find((version) => version.id === id);
    if (!next) return;
    if (edited.current) {
      setPending(next);
    } else {
      onVersionChange(id);
    }
  };

  // 网格里切一维：另一维保持当前值
  const requestCell = (
    plan = entry.preset.planKey,
    region = entry.preset.regionKey,
  ) => {
    const next = versions.find(
      (version) =>
        version.preset.planKey === plan && version.preset.regionKey === region,
    );
    if (next) request(next.id);
  };

  const segmentClass =
    "h-auto min-w-0 flex-wrap gap-0.5 border border-border-strong bg-transparent p-0.5";

  return (
    <div
      ref={ref}
      className="grid grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-2"
    >
      {layout.kind === "grid" ? (
        <>
          <DimensionLabel>{t("providerPreset.planLabel")}</DimensionLabel>
          <SegmentedControl
            aria-label={t("providerPreset.planLabel")}
            value={entry.preset.planKey ?? ""}
            onValueChange={(plan) =>
              requestCell(plan as typeof entry.preset.planKey)
            }
            items={layout.plans.map((plan) => ({
              value: plan,
              label: presetPlanLabel(plan, t),
              className: "h-[30px]",
            }))}
            className={cn(segmentClass, "justify-self-start")}
          />
          <DimensionLabel>{t("providerPreset.regionLabel")}</DimensionLabel>
          <SegmentedControl
            aria-label={t("providerPreset.regionLabel")}
            value={entry.preset.regionKey ?? ""}
            onValueChange={(region) =>
              requestCell(
                entry.preset.planKey,
                region as typeof entry.preset.regionKey,
              )
            }
            items={layout.regions.map((region) => ({
              value: region,
              label: presetRegionLabel(region, t),
              className: "h-[30px]",
            }))}
            className={cn(segmentClass, "justify-self-start")}
          />
        </>
      ) : layout.kind === "single" ? (
        <>
          <DimensionLabel>{t("providerPreset.versionLabel")}</DimensionLabel>
          <SegmentedControl
            aria-label={t("providerPreset.versionLabel")}
            value={entry.id}
            onValueChange={request}
            items={versions.map((version) => ({
              value: version.id,
              label: presetVersionShortLabel(version, layout.dimension, t),
              className: "h-[30px]",
            }))}
            className={cn(segmentClass, "justify-self-start")}
          />
        </>
      ) : (
        <>
          <DimensionLabel>{t("providerPreset.versionLabel")}</DimensionLabel>
          <Select value={entry.id} onValueChange={request}>
            <SelectTrigger
              aria-label={t("providerPreset.versionLabel")}
              className="h-9 w-auto min-w-[220px] max-w-full justify-self-start rounded-control text-body"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {versions.map((version) => (
                <SelectItem key={version.id} value={version.id}>
                  {presetVersionLabel(version, t)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </>
      )}
      <ConfirmDialog
        isOpen={pending !== null}
        title={t("providerPreset.switchVersionTitle", {
          version: pending ? presetVersionLabel(pending, t) : "",
        })}
        message={t("providerPreset.switchVersionMessage")}
        confirmText={t("providerPreset.switchVersionConfirm")}
        variant="info"
        onConfirm={() => {
          const next = pending;
          setPending(null);
          if (next) onVersionChange(next.id);
        }}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}

/** 版本区左侧的小标签（版本 / 套餐 / 地区），和控件第一行垂直居中 */
function DimensionLabel({ children }: { children: React.ReactNode }) {
  return (
    <span
      aria-hidden="true"
      className="min-w-8 whitespace-nowrap text-center text-caption leading-[36px] text-fg-2"
    >
      {children}
    </span>
  );
}
