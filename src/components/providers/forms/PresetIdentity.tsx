import { useTranslation } from "react-i18next";
import { SlidersHorizontal, Zap } from "lucide-react";
import { ClaudeIcon, CodexIcon, GeminiIcon } from "@/components/BrandIcons";
import { ProviderIconBox } from "@/components/ProviderIconBox";
import type { AnyPreset } from "./ProviderPresetSelector";
import { presetDisplayName } from "./presetGroups";

export function PresetIconBox({ preset }: { preset?: AnyPreset }) {
  const { t } = useTranslation();
  if (preset?.icon) {
    return (
      <ProviderIconBox
        icon={preset.icon}
        name={preset.name}
        color={preset.iconColor}
        className="bg-surface"
        iconClassName="shrink-0 text-fg-1"
      />
    );
  }
  let inner: React.ReactNode;
  if (!preset) {
    inner = (
      <SlidersHorizontal className="h-4 w-4 text-fg-2" strokeWidth={1.5} />
    );
  } else if (preset.theme?.icon === "claude") {
    inner = <ClaudeIcon size={16} />;
  } else if (preset.theme?.icon === "codex") {
    inner = <CodexIcon size={16} />;
  } else if (preset.theme?.icon === "gemini") {
    inner = <GeminiIcon size={16} />;
  } else if (preset.theme?.icon === "generic") {
    inner = <Zap className="h-4 w-4 text-fg-2" strokeWidth={1.5} />;
  } else {
    inner = (
      <span className="text-caption font-semibold text-fg-2">
        {presetDisplayName(preset, t).slice(0, 1).toUpperCase()}
      </span>
    );
  }
  return (
    <span
      aria-hidden="true"
      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] border border-border bg-surface"
    >
      {inner}
    </span>
  );
}

export function NeedsRouteBadge() {
  const { t } = useTranslation();
  return (
    <span className="inline-flex h-[18px] shrink-0 items-center whitespace-nowrap rounded-full border border-border-strong px-1.5 text-badge text-fg-2">
      {t("providerCard.chip.needsRoute")}
    </span>
  );
}
