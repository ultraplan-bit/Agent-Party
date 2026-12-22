import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { PositiveIntegerInput } from "@/components/providers/forms/shared/PositiveIntegerInput";
import { CODEX_REASONING_LEVELS } from "@/components/providers/forms/codex/catalogRows";
import { NumberShortcuts } from "@/components/providers/forms/shared/NumberShortcuts";
import type { CodexCatalogModel } from "@/types";

const PRESETS = [
  { id: "quick", main: "low", plan: "medium" },
  { id: "balanced", main: "medium", plan: "high" },
  { id: "deep", main: "high", plan: "high" },
];

function positive(value: unknown) {
  const n = Number(value);
  return Number.isSafeInteger(n) && n > 0 ? n : undefined;
}

export function CodexRuntimeSettings({
  model,
  settings,
  onChange,
}: {
  model?: CodexCatalogModel;
  settings: Record<string, string>;
  onChange: (patch: Record<string, string>) => void;
}) {
  const { t } = useTranslation();
  const levels: readonly string[] = model?.reasoningLevels?.length
    ? model.reasoningLevels
    : CODEX_REASONING_LEVELS;
  const presets = PRESETS.filter(
    ({ main, plan }) => levels.includes(main) && levels.includes(plan),
  );
  const selected = presets.find(
    ({ main, plan }) =>
      main === settings.model_reasoning_effort &&
      plan === settings.plan_mode_reasoning_effort,
  );
  const capacity = positive(model?.contextWindow);
  const windowValue = settings.model_context_window ?? "";
  const compactValue = settings.model_auto_compact_token_limit ?? "";
  const effectiveWindow = windowValue ? positive(windowValue) : capacity;
  const windows = capacity
    ? [
        ...new Set(
          [128000, 200000, 256000, capacity].filter((n) => n <= capacity),
        ),
      ]
    : [];
  const limitOptions = effectiveWindow
    ? [70, 80, 90]
        .map((n) => ({
          value: Math.floor((effectiveWindow * n) / 100),
          label: n + "%",
        }))
        .filter((item) => item.value > 0)
    : [];
  return (
    <details className={cn("p-5", SURFACE_CARD_CLASS)} open>
      <summary className="cursor-pointer text-sm font-medium">
        {t("profiles.editor.runtimeSettings")}
      </summary>
      <div className="mt-4 space-y-4">
        {presets.length > 0 && (
          <section className="space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-sm font-medium">
                {t("guidedModels.strategy")}
              </h3>
              <span className="text-xs text-fg-2">
                {t("guidedModels.strategyHint")}
              </span>
            </div>
            <div className="grid gap-2 sm:grid-cols-3">
              {presets.map(({ id, main, plan }) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={selected?.id === id}
                  className={cn(
                    "rounded-control border px-3 py-2.5 text-start text-sm transition-colors",
                    selected?.id === id
                      ? "border-primary/50 bg-primary/10"
                      : "border-border hover:bg-subtle",
                  )}
                  onClick={() =>
                    onChange({
                      model_reasoning_effort: main,
                      plan_mode_reasoning_effort: plan,
                    })
                  }
                >
                  <span className="flex items-center justify-between gap-1 font-medium">
                    {t("guidedModels." + id)}
                    {selected?.id === id && (
                      <Check aria-hidden className="size-4 text-primary" />
                    )}
                  </span>
                  <span className="mt-1 block text-xs leading-relaxed text-fg-2">
                    {t("guidedModels." + id + "Hint")}
                  </span>
                </button>
              ))}
            </div>
            {!selected &&
              (settings.model_reasoning_effort ||
                settings.plan_mode_reasoning_effort) && (
                <p className="text-xs text-fg-2">
                  {t("guidedModels.customStrategy")}
                </p>
              )}
          </section>
        )}
        <div className="grid gap-4 sm:grid-cols-2">
          {(
            [
              ["model_reasoning_effort", "profiles.editor.mainReasoningEffort"],
              [
                "plan_mode_reasoning_effort",
                "profiles.editor.planReasoningEffort",
              ],
            ] as const
          ).map(([key, label]) => (
            <div key={key} className="min-w-0 space-y-2 text-body">
              <span className="block font-medium text-fg-1">{t(label)}</span>
              <Select
                value={settings[key] || "__default__"}
                onValueChange={(value) =>
                  onChange({ [key]: value === "__default__" ? "" : value })
                }
              >
                <SelectTrigger aria-label={t(label)}>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="__default__">
                    {t("codexConfig.subagentReasoningEffortDefault")}
                  </SelectItem>
                  {[
                    ...new Set([
                      ...(settings[key] ? [settings[key]] : []),
                      ...levels,
                    ]),
                  ].map((level) => (
                    <SelectItem key={level} value={level}>
                      {(CODEX_REASONING_LEVELS as readonly string[]).includes(
                        level,
                      )
                        ? t("guidedModels.effort." + level) + " · " + level
                        : level}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          ))}
        </div>
        <div className="grid gap-4 border-t border-border pt-4 sm:grid-cols-2">
          <div className="space-y-2 text-sm">
            <label htmlFor="profileContextWindow">
              {t("codexConfig.catalogColumnContext")}
            </label>
            <NumberShortcuts
              label={t("codexConfig.catalogColumnContext")}
              value={windowValue}
              options={windows.map((value) => ({
                value,
                label:
                  value === 1000000
                    ? "1M"
                    : value % 1000 === 0
                      ? value / 1000 + "K"
                      : value.toLocaleString(),
              }))}
              onChange={(value) => onChange({ model_context_window: value })}
            />
            <PositiveIntegerInput
              keepDraft
              id="profileContextWindow"
              type="number"
              min={1}
              inputMode="numeric"
              value={windowValue}
              placeholder={t("guidedModels.custom")}
              onChange={(event) =>
                onChange({ model_context_window: event.target.value })
              }
            />
            {capacity ? (
              <p
                className={cn(
                  "text-xs",
                  Number(windowValue) > capacity
                    ? "text-warning-text"
                    : "text-fg-2",
                )}
              >
                {t("guidedModels.capacity", {
                  tokens: capacity.toLocaleString(),
                })}
              </p>
            ) : (
              <label className="flex items-center gap-2 text-xs text-fg-2">
                <input
                  className="ui-checkbox"
                  type="checkbox"
                  checked={windowValue === "1000000"}
                  onChange={(event) => {
                    const enable = event.target.checked;
                    onChange({
                      model_context_window: enable ? "1000000" : "",
                      model_auto_compact_token_limit: enable
                        ? compactValue || "900000"
                        : compactValue === "900000"
                          ? ""
                          : compactValue,
                    });
                  }}
                />
                {t("codexConfig.contextWindow1M")}
              </label>
            )}
            {!capacity && (
              <p className="text-xs text-fg-2">
                {t("guidedModels.unknownCapacity")}
              </p>
            )}
          </div>
          <div className="space-y-2 text-sm">
            <label htmlFor="profileCompactLimit">
              {t("codexConfig.autoCompactLimit")}
            </label>
            <NumberShortcuts
              label={t("codexConfig.autoCompactLimit")}
              value={compactValue}
              options={limitOptions}
              onChange={(value) =>
                onChange({ model_auto_compact_token_limit: value })
              }
            />
            <PositiveIntegerInput
              keepDraft
              id="profileCompactLimit"
              type="number"
              min={1}
              inputMode="numeric"
              value={compactValue}
              placeholder={t("guidedModels.custom")}
              onChange={(event) =>
                onChange({ model_auto_compact_token_limit: event.target.value })
              }
            />
            {effectiveWindow && Number(compactValue) >= effectiveWindow ? (
              <p role="status" className="text-xs text-warning-text">
                {t("guidedModels.limitTooHigh")}
              </p>
            ) : (
              <p className="text-xs leading-relaxed text-fg-2">
                {t(
                  effectiveWindow
                    ? "guidedModels.compactHint"
                    : "guidedModels.needWindow",
                )}
              </p>
            )}
          </div>
        </div>
      </div>
    </details>
  );
}
