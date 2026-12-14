import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export function NumberShortcuts({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: number; label: string }[];
  onChange: (next: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <div
      role="group"
      aria-label={label}
      className="flex flex-wrap items-center gap-1.5"
    >
      {[{ label: t("guidedModels.default"), value: "" }, ...options].map(
        (item) => {
          const selected = value === String(item.value);
          return (
            <button
              key={item.label}
              type="button"
              aria-pressed={selected}
              className={cn(
                "min-h-7 min-w-9 rounded-control border px-2.5 text-xs font-medium transition-colors",
                selected
                  ? "border-primary/40 bg-primary/10 text-primary"
                  : "border-border bg-surface text-fg-2 hover:bg-subtle",
              )}
              onClick={() => onChange(String(item.value))}
            >
              {item.label}
            </button>
          );
        },
      )}
    </div>
  );
}
