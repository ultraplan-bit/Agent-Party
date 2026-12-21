import { useTranslation } from "react-i18next";
import { ChevronRight, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import { REQUIRED_LABEL } from "../BasicFormFields";
import {
  CONTEXT_WINDOW_PRESETS,
  FormSectionCard,
  MAX_OUTPUT_TOKEN_PRESETS,
  MODEL_DETAIL_PANEL_CLASS,
  ModelDropdown,
  TokenPresetChips,
  formatTokenCountShort,
} from "../shared";
import { FetchedModelPicker } from "../FetchedModelPicker";
import {
  NUMBER_FIELDS,
  NUMBER_FIELD_LABELS,
  MAX_TOKEN_LIMIT,
  validNumber,
} from "./copilotFormData";
import type { CopilotProviderDraft } from "./useCopilotProviderDraft";
export function CopilotModelList({
  draft,
}: {
  draft: Pick<
    CopilotProviderDraft,
    | "connectionRef"
    | "newRowKey"
    | "rowKeys"
    | "expanded"
    | "textId"
    | "fetchedModels"
    | "isFetchingModels"
    | "updateConnection"
    | "updateModel"
    | "models"
    | "baseUrl"
    | "modelIds"
    | "duplicateModelIds"
    | "handleFetchModels"
    | "fillModelMetadataFor"
    | "handleApplyFetchedModels"
    | "toggleExpanded"
  >;
}) {
  const { t } = useTranslation();
  const {
    connectionRef,
    newRowKey,
    rowKeys,
    expanded,
    textId,
    fetchedModels,
    isFetchingModels,
    updateConnection,
    updateModel,
    models,
    baseUrl,
    modelIds,
    duplicateModelIds,
    handleFetchModels,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    toggleExpanded,
  } = draft;
  return (
    <FormSectionCard
      title={
        <>
          <FormLabel className={REQUIRED_LABEL}>
            {t("opencode.models")}
          </FormLabel>
          <HelpTip title={t("opencode.models")}>
            {t("copilot.form.byokModelsHint", { id: textId })}
          </HelpTip>
        </>
      }
      actions={
        <>
          <FetchedModelPicker
            models={fetchedModels}
            configuredModelIds={modelIds.filter(Boolean)}
            onApply={handleApplyFetchedModels}
            onFetch={handleFetchModels}
            isFetching={isFetchingModels}
            metadataSource={{ baseUrl, presets: piPresetModelSources }}
          />
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1"
            onClick={() =>
              updateConnection(
                {
                  ...connectionRef.current,
                  models: [...connectionRef.current.models, { id: "" }],
                },
                [...rowKeys, newRowKey()],
              )
            }
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addModel")}
          </Button>
        </>
      }
      bodyClassName="space-y-3"
    >
      {models.length === 0 ? (
        <p className="py-2 text-sm text-fg-2">{t("opencode.noModels")}</p>
      ) : (
        <div className="space-y-2">
          <div className="mb-1 flex items-center gap-2 px-1 text-xs text-fg-2">
            <span className="w-9" />
            <span className={cn("flex-1", REQUIRED_LABEL)}>
              {t("opencode.modelId")}
            </span>
            <span className="flex-1">{t("opencode.modelName")}</span>
            <span className="w-9" />
          </div>
          {models.map((model, index) => {
            const key = rowKeys[index] ?? `row-fallback-${index}`;
            const isOpen = expanded.has(key);
            const ctxShort = formatTokenCountShort(
              model.maxContextWindowTokens ?? model.maxPromptTokens,
            );
            const collapsedTags = [
              ctxShort ? `${ctxShort} ctx` : null,
            ].filter(Boolean);
            return (
              <div key={key} className="space-y-2">
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => toggleExpanded(key)}
                    aria-label={t("opencode.toggleModelDetails")}
                    aria-expanded={isOpen}
                    className="h-9 w-9 shrink-0"
                  >
                    <ChevronRight
                      className={cn(
                        "h-4 w-4 transition-transform motion-reduce:transition-none",
                        isOpen && "rotate-90",
                      )}
                    />
                  </Button>
                  <div className="flex min-w-0 flex-1 gap-1">
                    <Input
                      id={`copilot-model-${key}`}
                      value={model.id}
                      onChange={(e) =>
                        updateModel(index, { id: e.target.value })
                      }
                      placeholder="model-id"
                      aria-label={t("opencode.modelId")}
                      aria-invalid={duplicateModelIds.has(model.id.trim())}
                      className="min-w-0 flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => {
                          updateModel(index, { id });
                          fillModelMetadataFor(id);
                        }}
                      />
                    )}
                  </div>
                  <Input
                    id={`copilot-model-name-${key}`}
                    value={typeof model.name === "string" ? model.name : ""}
                    onChange={(e) =>
                      updateModel(index, { name: e.target.value || undefined })
                    }
                    placeholder={t("opencode.modelName")}
                    aria-label={t("opencode.modelName")}
                    className="min-w-0 flex-1"
                  />
                  <HoverTip content={t("common.delete")}>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      aria-label={t("common.delete")}
                      className="h-9 w-9 shrink-0 text-fg-2 hover:text-destructive"
                      onClick={() =>
                        updateConnection(
                          {
                            ...connectionRef.current,
                            models: connectionRef.current.models.filter(
                              (_, i) => i !== index,
                            ),
                          },
                          rowKeys.filter((_, i) => i !== index),
                        )
                      }
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </HoverTip>
                </div>
                {!isOpen && collapsedTags.length > 0 && (
                  <div className="ml-11 flex flex-wrap items-center gap-1.5 text-[11px] text-fg-3">
                    {collapsedTags.map((tag) => (
                      <span
                        key={tag}
                        className="rounded bg-subtle px-1.5 py-0.5 tabular-nums"
                      >
                        {tag}
                      </span>
                    ))}
                  </div>
                )}
                {isOpen && (
                  <div className={MODEL_DETAIL_PANEL_CLASS}>
                    <div className="space-y-2 sm:col-span-2">
                      <div className="flex items-center gap-0.5">
                        <Label htmlFor={`copilot-wire-model-${key}`}>
                          {t("copilot.form.wireModel")}
                        </Label>
                        <HelpTip title={t("copilot.form.wireModel")}>
                          {t("copilot.form.wireModelHint")}
                        </HelpTip>
                      </div>
                      <Input
                        id={`copilot-wire-model-${key}`}
                        value={
                          typeof model.wireModel === "string"
                            ? model.wireModel
                            : ""
                        }
                        onChange={(e) =>
                          updateModel(index, {
                            wireModel: e.target.value || undefined,
                          })
                        }
                        placeholder={model.id || "model-id"}
                      />
                    </div>
                    {NUMBER_FIELDS.map((field) => (
                      <div key={field} className="space-y-2">
                        <Label htmlFor={`copilot-${field}-${key}`}>
                          {t(NUMBER_FIELD_LABELS[field])}
                        </Label>
                        <Input
                          id={`copilot-${field}-${key}`}
                          type="number"
                          min={0}
                          max={MAX_TOKEN_LIMIT}
                          step={1}
                          inputMode="numeric"
                          value={model[field] ?? ""}
                          aria-invalid={!validNumber(model[field])}
                          onChange={(e) =>
                            updateModel(index, {
                              [field]:
                                e.target.value === ""
                                  ? undefined
                                  : Number(e.target.value),
                            })
                          }
                        />
                        <TokenPresetChips
                          presets={
                            field.toLowerCase().includes("output")
                              ? MAX_OUTPUT_TOKEN_PRESETS
                              : CONTEXT_WINDOW_PRESETS
                          }
                          value={model[field]}
                          onSelect={(value) =>
                            updateModel(index, { [field]: value })
                          }
                        />
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
          {duplicateModelIds.size > 0 && (
            <p role="alert" className="text-xs text-destructive">
              {t("copilot.form.duplicateModelId", {
                model: [...duplicateModelIds].join(", "),
              })}
            </p>
          )}
        </div>
      )}
    </FormSectionCard>
  );
}
