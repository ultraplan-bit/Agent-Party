import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Plus, Trash2 } from "lucide-react";
import type { OpenCodeFormFieldsProps } from "./openCodeFieldTypes";
import type { OpenCodeModels } from "./useOpenCodeModels";
import { ExtraOptionKeyInput } from "./OpenCodeDraftInputs";
export function OpenCodeExtraOptions({
  fields,
  editor,
}: {
  fields: Pick<OpenCodeFormFieldsProps, "extraOptions">;
  editor: Pick<
    OpenCodeModels,
    | "handleAddExtraOption"
    | "handleRemoveExtraOption"
    | "handleExtraOptionKeyChange"
    | "handleExtraOptionValueChange"
  >;
}) {
  const { t } = useTranslation();
  const { extraOptions } = fields;
  const {
    handleAddExtraOption,
    handleRemoveExtraOption,
    handleExtraOptionKeyChange,
    handleExtraOptionValueChange,
  } = editor;
  return (
    <div className="space-y-2 border-l border-border pl-3">
      <div className="flex items-start justify-between gap-3">
        <div className="space-y-1">
          <FormLabel>
            {t("opencode.extraOptions", {
              defaultValue: "Extra SDK Options",
            })}
          </FormLabel>
          <p className="text-xs text-fg-2">
            {t("opencode.extraOptionsHint", {
              defaultValue:
                "Advanced SDK options not exposed by the structured fields.",
            })}
          </p>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={handleAddExtraOption}
          className="h-7 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {t("opencode.addExtraOption", { defaultValue: "Add" })}
        </Button>
      </div>

      <div>
        {Object.keys(extraOptions).length === 0 ? (
          <p className="text-sm text-fg-2 py-1">
            {t("opencode.noExtraOptions", {
              defaultValue: "No extra SDK options configured",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            <div className="flex items-center gap-2 text-xs text-fg-2 px-1 mb-1">
              <span className="flex-1">
                {t("opencode.extraOptionKey", { defaultValue: "Key" })}
              </span>
              <span className="flex-1">
                {t("opencode.extraOptionValue", { defaultValue: "Value" })}
              </span>
              <span className="w-9" />
            </div>
            {Object.entries(extraOptions).map(([key, value]) => (
              <div key={key} className="flex items-center gap-2">
                <ExtraOptionKeyInput
                  optionKey={key}
                  onChange={(newKey) => handleExtraOptionKeyChange(key, newKey)}
                  placeholder={t("opencode.extraOptionKeyPlaceholder", {
                    defaultValue: "timeout",
                  })}
                />
                <ImeSafeInput
                  value={value}
                  onValueChange={(nextValue) =>
                    handleExtraOptionValueChange(key, nextValue)
                  }
                  placeholder={t("opencode.extraOptionValuePlaceholder", {
                    defaultValue: "600000",
                  })}
                  className="flex-1"
                />
                <HoverTip content={t("common.delete")}>
                  <Button
                    aria-label={t("common.delete")}
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => handleRemoveExtraOption(key)}
                    className="h-9 w-9 text-fg-2 hover:text-destructive"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </HoverTip>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
