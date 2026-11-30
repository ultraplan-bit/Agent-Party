import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  isPiThinkingLevelMap,
  PI_THINKING_LEVELS,
} from "@/config/piThinkingProfiles";
import { PiModelDraft, thinkingLevelMode } from "./piFormData";
import type { PiProviderDraft } from "./usePiProviderDraft";
import type { PiModelActions } from "./usePiModelActions";
export function PiThinkingLevelsEditor({
  model,
  expandedThinkingMapKeys,
  setExpandedThinkingMapKeys,
  editingThinkingLevel,
  setEditingThinkingLevel,
  updateThinkingLevelMap,
  updateThinkingLevelMode,
}: {
  model: PiModelDraft;
} & Pick<
  PiProviderDraft,
  | "expandedThinkingMapKeys"
  | "setExpandedThinkingMapKeys"
  | "editingThinkingLevel"
  | "setEditingThinkingLevel"
> &
  Pick<PiModelActions, "updateThinkingLevelMap" | "updateThinkingLevelMode">) {
  const { t } = useTranslation();
  const validThinkingLevelMap = isPiThinkingLevelMap(model.thinkingLevelMap)
    ? model.thinkingLevelMap
    : undefined;
  const editableThinkingLevelMap =
    validThinkingLevelMap ?? (!model.hasThinkingLevelMap ? {} : undefined);
  const thinkingMapIsExpanded = expandedThinkingMapKeys.has(model.key);
  return (
    <div
      id={`pi-model-thinking-levels-${model.key}`}
      tabIndex={-1}
      className="w-full space-y-2 sm:col-span-2"
    >
      <div className="flex min-h-9 items-center">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() =>
            setExpandedThinkingMapKeys((current) => {
              const next = new Set(current);
              if (next.has(model.key)) {
                next.delete(model.key);
                setEditingThinkingLevel((editing) =>
                  editing?.modelKey === model.key ? null : editing,
                );
              } else {
                next.add(model.key);
              }
              return next;
            })
          }
          aria-label={
            thinkingMapIsExpanded
              ? t("common.collapse")
              : t("pi.form.customizeThinkingLevels")
          }
          aria-expanded={thinkingMapIsExpanded}
          className="-ml-2 h-8 gap-1.5 px-2 text-fg-1"
        >
          <span>{t("pi.form.thinkingLevelsLabel")}</span>
          <ChevronDown
            className={`h-4 w-4 transition-transform motion-reduce:transition-none ${
              thinkingMapIsExpanded ? "rotate-180" : ""
            }`}
          />
        </Button>
      </div>

      {thinkingMapIsExpanded && editableThinkingLevelMap && (
        <div className="overflow-hidden rounded-lg border border-border/70 bg-surface">
          {PI_THINKING_LEVELS.map((level) => {
            const mode = thinkingLevelMode(editableThinkingLevelMap, level);
            const mappedValue = editableThinkingLevelMap[level];
            const popoverOpen =
              editingThinkingLevel?.modelKey === model.key &&
              editingThinkingLevel.level === level;
            return (
              <Popover
                key={level}
                open={popoverOpen}
                onOpenChange={(open) =>
                  setEditingThinkingLevel(
                    open
                      ? {
                          modelKey: model.key,
                          level,
                        }
                      : null,
                  )
                }
              >
                <PopoverTrigger asChild>
                  <button
                    type="button"
                    aria-label={t("pi.form.editThinkingLevel", {
                      level: t(`pi.form.thinkingLevels.${level}`),
                    })}
                    className="group flex h-[42px] w-full items-center gap-3 border-b border-border/40 px-4 text-left text-sm transition-colors last:border-b-0 hover:bg-subtle"
                  >
                    <span className="flex-1">
                      {t(`pi.form.thinkingLevels.${level}`)}
                    </span>
                    <span
                      className={
                        mode === "value"
                          ? "max-w-[18rem] truncate text-right font-mono text-xs text-fg-1"
                          : "text-xs text-fg-2"
                      }
                    >
                      {mode === "default"
                        ? t("pi.form.thinkingLevelDefault")
                        : mode === "unsupported"
                          ? t("pi.form.thinkingLevelUnsupported")
                          : mappedValue}
                    </span>
                    <PopoverAnchor asChild>
                      <span
                        className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition-[color,background-color,transform] duration-200 ${
                          popoverOpen
                            ? "translate-x-0.5 bg-primary/10 text-primary"
                            : "text-fg-3 group-hover:translate-x-0.5 group-hover:text-fg-2"
                        }`}
                      >
                        <ChevronRight className="h-3.5 w-3.5" />
                      </span>
                    </PopoverAnchor>
                  </button>
                </PopoverTrigger>
                <PopoverContent
                  side="left"
                  align="center"
                  sideOffset={10}
                  collisionPadding={24}
                  sticky="always"
                  className="pi-thinking-popover z-[1000] w-72 space-y-3 p-4 shadow-xl"
                >
                  <p className="text-sm font-medium">
                    {t(`pi.form.thinkingLevels.${level}`)}
                  </p>
                  <label className="flex cursor-pointer items-center gap-2.5 text-sm">
                    <input
                      type="radio"
                      name={`pi-thinking-level-mode-${model.key}-${level}`}
                      checked={mode === "default"}
                      onChange={() =>
                        updateThinkingLevelMode(model.key, level, "default")
                      }
                      className="ui-radio"
                    />
                    {t("pi.form.thinkingLevelFollowDefault")}
                  </label>
                  <div className="flex items-center gap-2.5 text-sm">
                    <input
                      id={`pi-thinking-level-value-${model.key}-${level}`}
                      type="radio"
                      name={`pi-thinking-level-mode-${model.key}-${level}`}
                      checked={mode === "value"}
                      aria-label={t("pi.form.thinkingLevelMapTo")}
                      onChange={() =>
                        updateThinkingLevelMode(model.key, level, "value")
                      }
                      className="ui-radio"
                    />
                    <label
                      htmlFor={`pi-thinking-level-value-${model.key}-${level}`}
                      className="shrink-0 cursor-pointer"
                    >
                      {t("pi.form.thinkingLevelMapTo")}
                    </label>
                    <Input
                      value={
                        typeof mappedValue === "string" ? mappedValue : level
                      }
                      onChange={(event) =>
                        updateThinkingLevelMap(model.key, (map) => ({
                          ...map,
                          [level]: event.target.value,
                        }))
                      }
                      onFocus={() =>
                        mode !== "value" &&
                        updateThinkingLevelMode(model.key, level, "value")
                      }
                      aria-label={t("pi.form.thinkingLevelValue", {
                        level: t(`pi.form.thinkingLevels.${level}`),
                      })}
                      className="h-8 min-w-0 flex-1 font-mono text-xs"
                    />
                  </div>
                  <label className="flex cursor-pointer items-center gap-2.5 text-sm">
                    <input
                      type="radio"
                      name={`pi-thinking-level-mode-${model.key}-${level}`}
                      checked={mode === "unsupported"}
                      onChange={() =>
                        updateThinkingLevelMode(model.key, level, "unsupported")
                      }
                      className="ui-radio"
                    />
                    {t("pi.form.thinkingLevelMarkUnavailable")}
                  </label>
                </PopoverContent>
              </Popover>
            );
          })}
        </div>
      )}
    </div>
  );
}
