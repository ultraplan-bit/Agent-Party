import { useTranslation } from "react-i18next";
import { ChevronRight, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { REQUIRED_LABEL } from "../BasicFormFields";
import { cn } from "@/lib/utils";
import { FetchedModelPicker } from "../FetchedModelPicker";
import {
  CONTEXT_WINDOW_PRESETS,
  FormSectionCard,
  MAX_OUTPUT_TOKEN_PRESETS,
  MODEL_DETAIL_PANEL_CLASS,
  ModelDropdown,
  TokenPresetChips,
  formatTokenCountShort,
  GptContextWindowHint,
} from "../shared";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import { OMP_API_FORMATS } from "@/config/ompProviderPresets";
import {
  PI_API_FORMATS,
  optionalText,
  supportsImageInput,
  withImageInput,
} from "./piFormData";
import type { PiProviderDraft } from "./usePiProviderDraft";
import type { PiModelActions } from "./usePiModelActions";
import { PiField as Field } from "./PiField";
import { PiThinkingLevelsEditor } from "./PiThinkingLevelsEditor";
export function PiModelList({
  isOmp,
  isEdit,
  models,
  baseUrl,
  fetchedModels,
  isFetchingModels,
  expandedModelKeys,
  expandedThinkingMapKeys,
  setExpandedThinkingMapKeys,
  editingThinkingLevel,
  setEditingThinkingLevel,
  handleApplyFetchedModels,
  handleFetchModels,
  addModel,
  removeModel,
  toggleModelDetails,
  changeModelId,
  selectFetchedModelId,
  updateModelOverride,
  updateThinkingLevelMap,
  updateThinkingLevelMode,
}: Pick<
  PiProviderDraft,
  | "isOmp"
  | "isEdit"
  | "models"
  | "baseUrl"
  | "fetchedModels"
  | "isFetchingModels"
  | "expandedModelKeys"
  | "expandedThinkingMapKeys"
  | "setExpandedThinkingMapKeys"
  | "editingThinkingLevel"
  | "setEditingThinkingLevel"
> &
  Pick<
    PiModelActions,
    | "handleApplyFetchedModels"
    | "handleFetchModels"
    | "addModel"
    | "removeModel"
    | "toggleModelDetails"
    | "changeModelId"
    | "selectFetchedModelId"
    | "updateModelOverride"
    | "updateThinkingLevelMap"
    | "updateThinkingLevelMode"
  >) {
  const { t } = useTranslation();
  const apiFormats = isOmp
    ? PI_API_FORMATS.filter((format) => OMP_API_FORMATS.includes(format.value))
    : PI_API_FORMATS;
  return (
    <FormSectionCard
      id="pi-models-section"
      tabIndex={-1}
      title={
        <FormLabel>
          {t("opencode.models", { defaultValue: "模型配置" })}
        </FormLabel>
      }
      actions={
        <>
          <FetchedModelPicker
            models={fetchedModels}
            configuredModelIds={models.map((model) => model.id)}
            onApply={handleApplyFetchedModels}
            onFetch={handleFetchModels}
            isFetching={isFetchingModels}
            metadataSource={{ baseUrl, presets: piPresetModelSources }}
          />
          <Button
            id="pi-add-model"
            type="button"
            variant="outline"
            size="sm"
            onClick={addModel}
            className="h-7 gap-1"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("pi.form.addModel")}
          </Button>
        </>
      }
      bodyClassName="space-y-3"
    >
      {models.length === 0 ? (
        <p role="status" className="py-2 text-sm text-fg-2">
          {t("pi.form.noModels", {
            defaultValue: "暂无模型配置",
          })}
        </p>
      ) : (
        <div className="space-y-2">
          <div className="flex items-center gap-2 px-1 text-xs text-fg-2">
            <span className="w-9" />
            <span className={cn("flex-1", REQUIRED_LABEL)}>
              {t("pi.form.modelId")}
            </span>
            <span className={cn("flex-1", REQUIRED_LABEL)}>
              {t("pi.form.modelName")}
            </span>
            <span className="w-9" />
          </div>
          {models.map((model) => {
            const isExpanded = expandedModelKeys.has(model.key);
            const ctxShort = formatTokenCountShort(model.contextWindow);
            const outShort = formatTokenCountShort(model.maxTokens);
            const collapsedTags = [
              ctxShort ? `${ctxShort} ctx` : null,
              outShort ? `${outShort} out` : null,
              model.reasoning === true ? t("pi.form.reasoning") : null,
              supportsImageInput(model.input) ? t("pi.form.imageInput") : null,
            ].filter(Boolean);
            return (
              <div key={model.key} className="space-y-2">
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => toggleModelDetails(model.key)}
                    aria-label={t("pi.form.toggleModelDetails", {
                      defaultValue: "展开或收起模型详情",
                    })}
                    className="h-9 w-9 shrink-0"
                  >
                    <ChevronRight
                      className={`h-4 w-4 transition-transform motion-reduce:transition-none ${
                        isExpanded ? "rotate-90" : ""
                      }`}
                    />
                  </Button>
                  <div className="flex min-w-0 flex-1 gap-1">
                    <Input
                      id={`pi-model-id-${model.key}`}
                      value={model.id}
                      onChange={(event) =>
                        changeModelId(model.key, event.target.value)
                      }
                      placeholder="model-id"
                      aria-label={t("pi.form.modelId")}
                      required
                      className="min-w-0 flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => selectFetchedModelId(model.key, id)}
                      />
                    )}
                  </div>
                  <Input
                    id={`pi-model-name-${model.key}`}
                    value={model.name}
                    onChange={(event) =>
                      updateModelOverride(model.key, {
                        name: event.target.value,
                        hasName: true,
                      })
                    }
                    placeholder={t("pi.form.modelNamePlaceholder")}
                    aria-label={t("pi.form.modelName")}
                    required={!isEdit || model.hasName}
                    className="min-w-0 flex-1"
                  />
                  <HoverTip content={t("pi.form.removeModel")}>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      onClick={() => removeModel(model.key)}
                      aria-label={t("pi.form.removeModel")}
                      className="h-9 w-9 shrink-0 text-fg-2 hover:text-destructive"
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

                {isExpanded && (
                  <div className={MODEL_DETAIL_PANEL_CLASS}>
                    <Field
                      label={t("pi.form.modelApi", {
                        defaultValue: "模型接口格式",
                      })}
                      htmlFor={`pi-model-api-${model.key}`}
                    >
                      <Select
                        value={
                          optionalText(model.passthrough.api) || "__inherit__"
                        }
                        onValueChange={(value) => {
                          const passthrough = { ...model.passthrough };
                          if (value === "__inherit__") delete passthrough.api;
                          else passthrough.api = value;
                          updateModelOverride(model.key, { passthrough });
                        }}
                      >
                        <SelectTrigger
                          id={`pi-model-api-${model.key}`}
                          className="w-full"
                        >
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectItem value="__inherit__">
                            {t("pi.form.inheritProviderApi", {
                              defaultValue: "沿用供应商接口格式",
                            })}
                          </SelectItem>
                          {apiFormats.map((format) => (
                            <SelectItem key={format.value} value={format.value}>
                              {format.label}
                            </SelectItem>
                          ))}
                          {optionalText(model.passthrough.api) &&
                            !apiFormats.some(
                              (format) =>
                                format.value === model.passthrough.api,
                            ) && (
                              <SelectItem value={String(model.passthrough.api)}>
                                {String(model.passthrough.api)}
                              </SelectItem>
                            )}
                        </SelectContent>
                      </Select>
                    </Field>
                    <Field
                      label={t("pi.form.modelBaseUrl", {
                        defaultValue: "模型 API 地址",
                      })}
                      htmlFor={`pi-model-base-url-${model.key}`}
                    >
                      <Input
                        id={`pi-model-base-url-${model.key}`}
                        value={optionalText(model.passthrough.baseUrl)}
                        onChange={(event) => {
                          const passthrough = { ...model.passthrough };
                          const value = event.target.value;
                          if (value.trim()) passthrough.baseUrl = value;
                          else delete passthrough.baseUrl;
                          updateModelOverride(model.key, { passthrough });
                        }}
                        placeholder={baseUrl || "https://api.example.com/v1"}
                        aria-label={t("pi.form.modelBaseUrl", {
                          defaultValue: "模型 API 地址",
                        })}
                      />
                    </Field>
                    <div className="flex min-h-9 flex-wrap items-center gap-x-8 gap-y-2 sm:col-span-2">
                      <div className="flex items-center gap-2.5">
                        <Label
                          htmlFor={`pi-model-reasoning-${model.key}`}
                          className="cursor-pointer"
                        >
                          {t("pi.form.reasoning")}
                        </Label>
                        <Switch
                          id={`pi-model-reasoning-${model.key}`}
                          checked={model.reasoning === true}
                          onCheckedChange={(checked) =>
                            updateModelOverride(model.key, {
                              reasoning: checked,
                              hasReasoning: true,
                            })
                          }
                        />
                      </div>
                      <div className="flex items-center gap-2.5">
                        <Label
                          htmlFor={`pi-model-image-input-${model.key}`}
                          className="cursor-pointer"
                        >
                          {t("pi.form.imageInput")}
                        </Label>
                        <Switch
                          id={`pi-model-image-input-${model.key}`}
                          checked={supportsImageInput(model.input)}
                          onCheckedChange={(checked) =>
                            updateModelOverride(model.key, {
                              input: withImageInput(model.input, checked),
                              hasInput: true,
                            })
                          }
                        />
                      </div>
                    </div>
                    <Field
                      label={t("pi.form.contextWindow")}
                      required
                      htmlFor={`pi-model-context-window-${model.key}`}
                    >
                      <Input
                        id={`pi-model-context-window-${model.key}`}
                        aria-label={t("pi.form.contextWindow")}
                        type="number"
                        step="any"
                        min="1"
                        inputMode="decimal"
                        required={!isEdit || model.hasContextWindow}
                        value={model.contextWindow}
                        onChange={(event) =>
                          updateModelOverride(model.key, {
                            contextWindow: event.target.value,
                            hasContextWindow: true,
                          })
                        }
                        placeholder="128000"
                      />
                      <TokenPresetChips
                        presets={CONTEXT_WINDOW_PRESETS}
                        value={model.contextWindow}
                        onSelect={(value) =>
                          updateModelOverride(model.key, {
                            contextWindow: String(value),
                            hasContextWindow: true,
                          })
                        }
                      />
                      <GptContextWindowHint
                        modelId={model.id}
                        contextWindow={model.contextWindow}
                      />
                    </Field>
                    <Field
                      label={t("pi.form.maxTokens")}
                      required
                      htmlFor={`pi-model-max-tokens-${model.key}`}
                    >
                      <Input
                        id={`pi-model-max-tokens-${model.key}`}
                        aria-label={t("pi.form.maxTokens")}
                        type="number"
                        step="any"
                        min="1"
                        inputMode="decimal"
                        required={!isEdit || model.hasMaxTokens}
                        value={model.maxTokens}
                        onChange={(event) =>
                          updateModelOverride(model.key, {
                            maxTokens: event.target.value,
                            hasMaxTokens: true,
                          })
                        }
                        placeholder="16384"
                      />
                      <TokenPresetChips
                        presets={MAX_OUTPUT_TOKEN_PRESETS}
                        value={model.maxTokens}
                        onSelect={(value) =>
                          updateModelOverride(model.key, {
                            maxTokens: String(value),
                            hasMaxTokens: true,
                          })
                        }
                      />
                    </Field>
                    {!isOmp && model.reasoning === true && (
                      <PiThinkingLevelsEditor
                        model={model}
                        expandedThinkingMapKeys={expandedThinkingMapKeys}
                        setExpandedThinkingMapKeys={setExpandedThinkingMapKeys}
                        editingThinkingLevel={editingThinkingLevel}
                        setEditingThinkingLevel={setEditingThinkingLevel}
                        updateThinkingLevelMap={updateThinkingLevelMap}
                        updateThinkingLevelMode={updateThinkingLevelMode}
                      />
                    )}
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
