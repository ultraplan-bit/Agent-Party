import { cn } from "@/lib/utils";

export interface TokenPresetOption {
  label: string;
  value: number;
  /** Additional numeric values that also represent this tier (e.g. 128000 / 131072). */
  matches?: readonly number[];
}

export const CONTEXT_WINDOW_PRESETS: readonly TokenPresetOption[] = [
  { label: "32K", value: 32768, matches: [32000, 32768] },
  { label: "64K", value: 65536, matches: [64000, 65536] },
  { label: "128K", value: 128000, matches: [128000, 131072] },
  { label: "200K", value: 200000, matches: [200000, 204800] },
  { label: "256K", value: 262144, matches: [256000, 262144] },
  { label: "1M", value: 1000000, matches: [1000000, 1048576] },
];

export const MAX_OUTPUT_TOKEN_PRESETS: readonly TokenPresetOption[] = [
  { label: "4K", value: 4096, matches: [4000, 4096] },
  { label: "8K", value: 8192, matches: [8000, 8192] },
  { label: "16K", value: 16384, matches: [16000, 16384] },
  { label: "32K", value: 32768, matches: [32000, 32768] },
  { label: "64K", value: 65536, matches: [64000, 65536] },
];

function parseNumericToken(value: unknown): number | undefined {
  if (typeof value === "number") {
    return Number.isFinite(value) && value > 0 ? value : undefined;
  }
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (!trimmed) return undefined;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) && parsed > 0 ? parsed : undefined;
  }
  return undefined;
}

/**
 * Format a positive token count concisely for collapsed model badges
 * (e.g. `128000` -> `128K`, `262144` -> `256K`, `1000000` -> `1M`, `16384` -> `16K`).
 */
export function formatTokenCountShort(value: unknown): string | null {
  const tokens = parseNumericToken(value);
  if (!tokens) return null;
  const base = tokens % 1024 === 0 ? 1024 : 1000;
  if (tokens >= base * base) {
    return `${Number((tokens / (base * base)).toPrecision(3))}M`;
  }
  if (tokens >= base) {
    return `${Number((tokens / base).toPrecision(3))}K`;
  }
  return String(Math.round(tokens));
}

interface TokenPresetChipsProps {
  presets: readonly TokenPresetOption[];
  value: unknown;
  onSelect: (value: number) => void;
  ariaLabel?: string;
  className?: string;
}

/**
 * Compact macOS-style quick-select preset chips for token limits
 * (context window / max output tokens). Clicking a chip fills the exact
 * numeric value into the paired input without restricting manual editing.
 */
export function TokenPresetChips({
  presets,
  value,
  onSelect,
  ariaLabel,
  className,
}: TokenPresetChipsProps) {
  const current = parseNumericToken(value);

  return (
    <div
      role="group"
      aria-label={ariaLabel}
      className={cn("flex flex-wrap items-center gap-1 pt-0.5", className)}
    >
      {presets.map((preset) => {
        const isActive =
          current !== undefined &&
          (current === preset.value ||
            Boolean(preset.matches?.includes(current)));
        return (
          <button
            key={preset.label}
            type="button"
            aria-pressed={isActive}
            onClick={() => onSelect(preset.value)}
            className={cn(
              "inline-flex h-6 items-center rounded-md border px-2 text-[11px] font-medium tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              isActive
                ? "border-primary/45 bg-primary/10 text-fg-1"
                : "border-border/80 bg-surface text-fg-2 hover:border-border hover:bg-subtle hover:text-fg-1",
            )}
          >
            {preset.label}
          </button>
        );
      })}
    </div>
  );
}
