import { Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type {
  GrokBuildReasoningEffort,
  GrokBuildReasoningEffortOption,
} from "@/utils/grokBuildConfig";

const EFFORT_VALUES: GrokBuildReasoningEffort[] = [
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
];

interface GrokReasoningEffortsEditorProps {
  options: GrokBuildReasoningEffortOption[];
  onChange: (options: GrokBuildReasoningEffortOption[]) => void;
}

export function GrokReasoningEffortsEditor({
  options,
  onChange,
}: GrokReasoningEffortsEditorProps) {
  const { t } = useTranslation();
  const addOption = () => {
    let suffix = options.length + 1;
    let id = `effort-${suffix}`;
    while (options.some((option) => option.id === id)) {
      suffix += 1;
      id = `effort-${suffix}`;
    }
    onChange([
      ...options,
      { id, value: "high", label: "High", default: false },
    ]);
  };

  const update = (
    index: number,
    patch: Partial<GrokBuildReasoningEffortOption>,
  ) => {
    const next = options.map((option, current) =>
      current === index ? { ...option, ...patch } : option,
    );
    if (patch.default === true) {
      next.forEach((option, current) => {
        if (current !== index) option.default = false;
      });
    }
    onChange(next);
  };

  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="space-y-1">
          <Label>
            {t("grokBuild.reasoningEfforts", {
              defaultValue: "Reasoning effort options",
            })}
          </Label>
          <p className="text-xs text-fg-2">
            {t("grokBuild.reasoningEffortsHint", {
              defaultValue:
                "Optional model-level reasoning menu. Leave empty when the endpoint provides its own menu.",
            })}
          </p>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={addOption}
          className="h-7 shrink-0 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {t("grokBuild.addReasoningEffort", { defaultValue: "Add option" })}
        </Button>
      </div>

      {options.length === 0 ? (
        <p className="py-1 text-sm text-fg-2">
          {t("grokBuild.noReasoningEfforts", {
            defaultValue: "No model-level reasoning options configured",
          })}
        </p>
      ) : (
        <div className="space-y-2">
          {options.map((option, index) => (
            <div
              key={`${option.id}-${index}`}
              className="grid gap-2 rounded-md bg-subtle/50 p-2 sm:grid-cols-2"
            >
              <div className="space-y-1">
                <Label htmlFor={`grok-reasoning-id-${index}`}>
                  {t("grokBuild.reasoningOptionId", { defaultValue: "ID" })}
                </Label>
                <Input
                  id={`grok-reasoning-id-${index}`}
                  value={option.id}
                  onChange={(event) =>
                    update(index, { id: event.target.value })
                  }
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor={`grok-reasoning-value-${index}`}>
                  {t("grokBuild.reasoningOptionValue", {
                    defaultValue: "Effort",
                  })}
                </Label>
                <Select
                  value={option.value}
                  onValueChange={(value) =>
                    update(index, {
                      value: value as GrokBuildReasoningEffort,
                    })
                  }
                >
                  <SelectTrigger id={`grok-reasoning-value-${index}`}>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {EFFORT_VALUES.map((effort) => (
                      <SelectItem key={effort} value={effort}>
                        {effort}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div className="space-y-1">
                <Label htmlFor={`grok-reasoning-label-${index}`}>
                  {t("grokBuild.reasoningOptionLabel", {
                    defaultValue: "Label",
                  })}
                </Label>
                <Input
                  id={`grok-reasoning-label-${index}`}
                  value={option.label}
                  onChange={(event) =>
                    update(index, { label: event.target.value })
                  }
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor={`grok-reasoning-description-${index}`}>
                  {t("grokBuild.reasoningOptionDescription", {
                    defaultValue: "Description",
                  })}
                </Label>
                <Input
                  id={`grok-reasoning-description-${index}`}
                  value={option.description ?? ""}
                  onChange={(event) =>
                    update(index, {
                      description: event.target.value || undefined,
                    })
                  }
                />
              </div>
              <div className="flex items-center justify-between gap-3 sm:col-span-2">
                <Label
                  htmlFor={`grok-reasoning-default-${index}`}
                  className="flex items-center gap-2"
                >
                  <Checkbox
                    id={`grok-reasoning-default-${index}`}
                    checked={option.default === true}
                    onCheckedChange={(checked) =>
                      update(index, { default: checked })
                    }
                  />
                  {t("grokBuild.reasoningOptionDefault", {
                    defaultValue: "Default effort",
                  })}
                </Label>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() =>
                    onChange(options.filter((_, current) => current !== index))
                  }
                  aria-label={t("grokBuild.removeReasoningEffort", {
                    defaultValue: "Remove effort",
                  })}
                  className="h-8 w-8 text-fg-2 hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
