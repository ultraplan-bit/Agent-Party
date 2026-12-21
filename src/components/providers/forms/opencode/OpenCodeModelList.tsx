import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Plus, Trash2, ChevronRight } from "lucide-react";
import {
  CONTEXT_WINDOW_PRESETS,
  FormSectionCard,
  GptContextWindowHint,
  MAX_OUTPUT_TOKEN_PRESETS,
  MODEL_DETAIL_PANEL_CLASS,
  ModelDropdown,
  TokenPresetChips,
  formatTokenCountShort,
} from "../shared";
import { cn } from "@/lib/utils";
import { isPlainObject } from "@/lib/requestOverrides";
import {
  getModelExtraFields,
  isReasoningEffortMap,
  modelSupportsImageInput,
  modelSupportsReasoning,
  withModelImageInput,
  withModelReasoning,
} from "../helpers/opencodeFormUtils";
import { StructuredOptionsEditor } from "../StructuredOptionsEditor";
import { FetchedModelPicker } from "../FetchedModelPicker";
import type { OpenCodeModel } from "@/types";
import type { OpenCodeFormFieldsProps } from "./openCodeFieldTypes";
import type { OpenCodeModels } from "./useOpenCodeModels";
import { ModelIdInput, ModelOptionKeyInput } from "./OpenCodeDraftInputs";
import { ReasoningEffortsField } from "./ReasoningEffortsField";
export function OpenCodeModelList({
  fields,
  editor,
}: {
  fields: Pick<
    OpenCodeFormFieldsProps,
    "modelDialect" | "presetModelSources" | "baseUrl" | "models"
  > & { modelDialect: NonNullable<OpenCodeFormFieldsProps["modelDialect"]> };
  editor: Pick<
    OpenCodeModels,
    | "fetchedModels"
    | "isFetchingModels"
    | "handleFetchModels"
    | "expandedModels"
    | "toggleModelExpand"
    | "handleAddModel"
    | "fillModelMetadataFor"
    | "handleApplyFetchedModels"
    | "handleRemoveModel"
    | "handleModelIdChange"
    | "handleModelNameChange"
    | "updateModel"
    | "handleModelLimitChange"
    | "handleAddModelOption"
    | "handleRemoveModelOption"
    | "handleModelOptionKeyChange"
    | "handleModelOptionValueChange"
    | "handleAddModelExtraField"
    | "handleRemoveModelExtraField"
    | "handleModelExtraFieldKeyChange"
    | "handleModelExtraFieldValueChange"
  >;
}) {
  const { t } = useTranslation();
  const { modelDialect, presetModelSources, baseUrl, models } = fields;
  const {
    fetchedModels,
    isFetchingModels,
    handleFetchModels,
    expandedModels,
    toggleModelExpand,
    handleAddModel,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    handleRemoveModel,
    handleModelIdChange,
    handleModelNameChange,
    updateModel,
    handleModelLimitChange,
    handleAddModelOption,
    handleRemoveModelOption,
    handleModelOptionKeyChange,
    handleModelOptionValueChange,
    handleAddModelExtraField,
    handleRemoveModelExtraField,
    handleModelExtraFieldKeyChange,
    handleModelExtraFieldValueChange,
  } = editor;
  return (
    <FormSectionCard
      title={
        <FormLabel>
          {t("opencode.models", { defaultValue: "Models" })}
        </FormLabel>
      }
      actions={
        <>
          <FetchedModelPicker
            models={fetchedModels}
            configuredModelIds={Object.keys(models)}
            onApply={handleApplyFetchedModels}
            onFetch={handleFetchModels}
            isFetching={isFetchingModels}
            metadataSource={{ baseUrl, presets: presetModelSources }}
          />
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleAddModel}
            className="h-7 gap-1"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addModel", { defaultValue: "Add manually" })}
          </Button>
        </>
      }
      bodyClassName="space-y-3"
    >
      {Object.keys(models).length === 0 ? (
        <p className="text-sm text-fg-2 py-2">
          {t("opencode.noModels", {
            defaultValue: "No models configured. Click Add to add a model.",
          })}
        </p>
      ) : (
        <div className="space-y-2">
          <div className="flex items-center gap-2 text-xs text-fg-2 px-1 mb-1">
            <span className="w-9" />
            <span className="flex-1">
              {t("opencode.modelId", { defaultValue: "模型 ID" })}
            </span>
            <span className="flex-1">
              {t("opencode.modelName", { defaultValue: "显示名称" })}
            </span>
            <span className="w-9" />
          </div>
          {Object.entries(models).map(([key, model]) => {
            const isExpanded = expandedModels.has(key);
            const ctxShort = formatTokenCountShort(model.limit?.context);
            const outShort = formatTokenCountShort(model.limit?.output);
            const collapsedTags = [
              ctxShort ? `${ctxShort} ctx` : null,
              outShort ? `${outShort} out` : null,
              modelSupportsReasoning(model, modelDialect)
                ? t("pi.form.reasoning")
                : null,
              modelSupportsImageInput(model) ? t("pi.form.imageInput") : null,
            ].filter(Boolean);
            return (
            <div key={key} className="space-y-2">
              {/* Model row */}
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => toggleModelExpand(key)}
                  aria-label={t("opencode.toggleModelDetails", {
                    defaultValue: "Toggle model details",
                  })}
                  className="h-9 w-9 shrink-0"
                >
                  <ChevronRight
                    className={cn(
                      "h-4 w-4 transition-transform",
                      isExpanded && "rotate-90",
                    )}
                  />
                </Button>
                <div className="flex gap-1 flex-1">
                  <ModelIdInput
                    modelId={key}
                    onChange={(newId) => handleModelIdChange(key, newId)}
                    placeholder={t("opencode.modelId", {
                      defaultValue: "Model ID",
                    })}
                  />
                  {fetchedModels.length > 0 && (
                    <ModelDropdown
                      models={fetchedModels}
                      onSelect={(id) => {
                        handleModelIdChange(key, id);
                        fillModelMetadataFor(id);
                      }}
                    />
                  )}
                </div>
                <ImeSafeInput
                  value={model.name}
                  onValueChange={(value) => handleModelNameChange(key, value)}
                  placeholder={t("opencode.modelName", {
                    defaultValue: "Display Name",
                  })}
                  className="flex-1"
                />
                <HoverTip content={t("common.delete")}>
                  <Button
                    aria-label={t("common.delete")}
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => handleRemoveModel(key)}
                    className="h-9 w-9 text-fg-2 hover:text-destructive"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </HoverTip>
              </div>

              {!isExpanded && collapsedTags.length > 0 && (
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

              {/* Expanded model details */}
              {isExpanded && (
                <div className={MODEL_DETAIL_PANEL_CLASS}>
                  <div className="flex min-h-9 flex-wrap items-center gap-x-8 gap-y-2 sm:col-span-2">
                    <div className="flex items-center gap-2.5">
                      <Label
                        htmlFor={`opencode-${key}-reasoning`}
                        className="cursor-pointer"
                      >
                        {t("pi.form.reasoning")}
                      </Label>
                      <Switch
                        id={`opencode-${key}-reasoning`}
                        checked={modelSupportsReasoning(model, modelDialect)}
                        onCheckedChange={(checked) =>
                          updateModel(
                            key,
                            withModelReasoning(model, checked, modelDialect),
                          )
                        }
                      />
                    </div>
                    <div className="flex items-center gap-2.5">
                      <Label
                        htmlFor={`opencode-${key}-image-input`}
                        className="cursor-pointer"
                      >
                        {t("pi.form.imageInput")}
                      </Label>
                      <Switch
                        id={`opencode-${key}-image-input`}
                        checked={modelSupportsImageInput(model)}
                        onCheckedChange={(checked) =>
                          updateModel(key, withModelImageInput(model, checked))
                        }
                      />
                    </div>
                  </div>
                  <div className="space-y-2">
                    <Label htmlFor={`opencode-${key}-limit-context`}>
                      {t("pi.form.contextWindow")}
                    </Label>
                    <Input
                      id={`opencode-${key}-limit-context`}
                      type="number"
                      min={0}
                      step={1}
                      value={model.limit?.context ?? ""}
                      onChange={(e) =>
                        handleModelLimitChange(key, "context", e.target.value)
                      }
                      placeholder="1048576"
                    />
                    <TokenPresetChips
                      presets={CONTEXT_WINDOW_PRESETS}
                      value={model.limit?.context}
                      onSelect={(value) =>
                        handleModelLimitChange(key, "context", String(value))
                      }
                    />
                    <GptContextWindowHint
                      modelId={key}
                      contextWindow={model.limit?.context}
                    />
                  </div>
                  <div className="space-y-2">
                    <Label htmlFor={`opencode-${key}-limit-output`}>
                      {t("pi.form.maxTokens")}
                    </Label>
                    <Input
                      id={`opencode-${key}-limit-output`}
                      type="number"
                      min={0}
                      step={1}
                      value={model.limit?.output ?? ""}
                      onChange={(e) =>
                        handleModelLimitChange(key, "output", e.target.value)
                      }
                      placeholder="131072"
                    />
                    <TokenPresetChips
                      presets={MAX_OUTPUT_TOKEN_PRESETS}
                      value={model.limit?.output}
                      onSelect={(value) =>
                        handleModelLimitChange(key, "output", String(value))
                      }
                    />
                  </div>

                  {modelDialect === "dsh" &&
                    isReasoningEffortMap(model.reasoningEfforts) && (
                      <ReasoningEffortsField
                        modelKey={key}
                        efforts={model.reasoningEfforts}
                        onChange={(reasoningEfforts) =>
                          updateModel(key, { ...model, reasoningEfforts })
                        }
                      />
                    )}

                  {modelDialect === "dsh" &&
                    (model.compat === undefined ||
                      isPlainObject(model.compat)) && (
                      <StructuredOptionsEditor
                        id={`opencode-${key}-compat`}
                        title={t("pi.form.compatibility")}
                        hint={t("pi.form.compatibilityHint")}
                        addLabel={t("pi.form.addCompatibilityOption")}
                        emptyLabel={t("pi.form.noCompatibilityOptions")}
                        keyLabel={t("pi.form.optionKey")}
                        valueLabel={t("pi.form.optionValue")}
                        keyPlaceholder="supportsDeveloperRole"
                        valuePlaceholder="false"
                        removeLabel={t("pi.form.removeCompatibilityOption")}
                        options={model.compat ?? {}}
                        onOptionsChange={(compat) => {
                          const { compat: _previous, ...rest } = model;
                          updateModel(
                            key,
                            Object.keys(compat).length > 0
                              ? { ...rest, compat }
                              : (rest as OpenCodeModel),
                          );
                        }}
                        className="sm:col-span-2"
                      />
                    )}

                  {/* Model Properties (extra fields like variants, cost) */}
                  <div className="space-y-2 sm:col-span-2">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-medium text-fg-2">
                        {t("opencode.modelExtraFields", {
                          defaultValue: "模型属性",
                        })}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => handleAddModelExtraField(key)}
                        className="h-6 px-2 gap-1"
                      >
                        <Plus className="h-3 w-3" />
                      </Button>
                    </div>
                    {Object.keys(getModelExtraFields(model, modelDialect))
                      .length === 0 ? (
                      <p className="text-xs text-fg-2 py-1">
                        {t("opencode.noModelExtraFields", {
                          defaultValue:
                            "模型属性 (variants, cost 等)，点击 + 添加",
                        })}
                      </p>
                    ) : (
                      Object.entries(
                        getModelExtraFields(model, modelDialect),
                      ).map(([fKey, fValue]) => (
                        <div key={fKey} className="flex items-center gap-2">
                          <ModelOptionKeyInput
                            optionKey={fKey}
                            onChange={(newKey) =>
                              handleModelExtraFieldKeyChange(key, fKey, newKey)
                            }
                            placeholder={t(
                              "opencode.modelExtraFieldKeyPlaceholder",
                              {
                                defaultValue: "variants",
                              },
                            )}
                          />
                          <ImeSafeInput
                            value={fValue}
                            onValueChange={(value) =>
                              handleModelExtraFieldValueChange(key, fKey, value)
                            }
                            placeholder={t(
                              "opencode.modelOptionValuePlaceholder",
                              {
                                defaultValue: '{"order": ["baseten"]}',
                              },
                            )}
                            className="flex-1"
                          />
                          <HoverTip content={t("common.delete")}>
                            <Button
                              aria-label={t("common.delete")}
                              type="button"
                              variant="ghost"
                              size="icon"
                              onClick={() =>
                                handleRemoveModelExtraField(key, fKey)
                              }
                              className="h-9 w-9 text-fg-2 hover:text-destructive"
                            >
                              <Trash2 className="h-4 w-4" />
                            </Button>
                          </HoverTip>
                        </div>
                      ))
                    )}
                  </div>

                  {/* SDK Options (model.options) */}
                  <div className="space-y-2 sm:col-span-2">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-medium text-fg-2">
                        {t("opencode.sdkOptions", {
                          defaultValue: "SDK 选项",
                        })}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => handleAddModelOption(key)}
                        className="h-6 px-2 gap-1"
                      >
                        <Plus className="h-3 w-3" />
                      </Button>
                    </div>
                    {Object.keys(model.options || {}).length === 0 ? (
                      <p className="text-xs text-fg-2 py-1">
                        {t("opencode.noModelOptions", {
                          defaultValue: "模型选项，点击 + 添加",
                        })}
                      </p>
                    ) : (
                      Object.entries(model.options || {}).map(
                        ([optKey, optValue]) => (
                          <div key={optKey} className="flex items-center gap-2">
                            <ModelOptionKeyInput
                              optionKey={optKey}
                              onChange={(newKey) =>
                                handleModelOptionKeyChange(key, optKey, newKey)
                              }
                              placeholder={t(
                                "opencode.modelOptionKeyPlaceholder",
                                {
                                  defaultValue: "provider",
                                },
                              )}
                            />
                            <ImeSafeInput
                              value={
                                typeof optValue === "string"
                                  ? optValue
                                  : JSON.stringify(optValue)
                              }
                              onValueChange={(value) =>
                                handleModelOptionValueChange(key, optKey, value)
                              }
                              placeholder={t(
                                "opencode.modelOptionValuePlaceholder",
                                {
                                  defaultValue: '{"order": ["baseten"]}',
                                },
                              )}
                              className="flex-1"
                            />
                            <HoverTip content={t("common.delete")}>
                              <Button
                                aria-label={t("common.delete")}
                                type="button"
                                variant="ghost"
                                size="icon"
                                onClick={() =>
                                  handleRemoveModelOption(key, optKey)
                                }
                                className="h-9 w-9 text-fg-2 hover:text-destructive"
                              >
                                <Trash2 className="h-4 w-4" />
                              </Button>
                            </HoverTip>
                          </div>
                        ),
                      )
                    )}
                  </div>
                </div>
              )}
            </div>
            );
          })}
        </div>
      )}
    </FormSectionCard>
  );
}
