import { useTranslation } from "react-i18next";
import { ChevronRight, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import {
  KIMI_CAPABILITIES,
  kimiModelOverridesSchema,
} from "@/config/kimiProviderPresets";
import { kimiPresetModelSources } from "@/config/presetModelMetadata";
import { REQUIRED_LABEL } from "../BasicFormFields";
import {
  CONTEXT_WINDOW_PRESETS,
  FormSectionCard,
  GptContextWindowHint,
  MODEL_DETAIL_PANEL_CLASS,
  ModelDropdown,
  TokenPresetChips,
  formatTokenCountShort,
} from "../shared";
import { FetchedModelPicker } from "../FetchedModelPicker";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { KimiJsonObjectField } from "./KimiJsonObjectField";
import {
  PLACEHOLDER_CONTEXT_SIZE,
  CAPABILITIES_WITH_HELP,
} from "./kimiFormData";
import type { KimiProviderDraft } from "./useKimiProviderDraft";
export function KimiModelList({
  draft,
}: {
  draft: Pick<
    KimiProviderDraft,
    | "config"
    | "update"
    | "placeholderContextKeys"
    | "expandedModels"
    | "setExpandedModels"
    | "toggleModelExpand"
    | "modelKeyPrefix"
    | "fetchedModels"
    | "isFetchingModels"
    | "baseUrl"
    | "handleFetchModels"
    | "fillModelMetadataFor"
    | "handleApplyFetchedModels"
    | "updateModel"
    | "setFieldError"
  >;
}) {
  const { t } = useTranslation();
  const {
    config,
    update,
    placeholderContextKeys,
    expandedModels,
    setExpandedModels,
    toggleModelExpand,
    modelKeyPrefix,
    fetchedModels,
    isFetchingModels,
    baseUrl,
    handleFetchModels,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    updateModel,
    setFieldError,
  } = draft;
  return (
    <FormSectionCard
      title={
        <>
          <FormLabel>{t("opencode.models")}</FormLabel>
          <HelpTip title={t("opencode.models")}>
            {t("kimi.modelSelectionHint")}
          </HelpTip>
        </>
      }
      actions={
        <>
          {config.provider.api_key_env ? (
            <p className="max-w-56 text-right text-xs text-fg-2">
              {t("kimi.fetchModelsUnavailableWithEnvKey")}
            </p>
          ) : (
            <FetchedModelPicker
              models={fetchedModels}
              configuredModelIds={Object.values(config.models).map(
                (model) => model.model,
              )}
              onApply={handleApplyFetchedModels}
              onFetch={handleFetchModels}
              isFetching={isFetchingModels}
              metadataSource={{ baseUrl, presets: kimiPresetModelSources }}
            />
          )}
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1"
            onClick={() => {
              let index = Object.keys(config.models).length + 1;
              let key = `${modelKeyPrefix}/model-${index}`;
              while (Object.prototype.hasOwnProperty.call(config.models, key))
                key = `${modelKeyPrefix}/model-${++index}`;
              placeholderContextKeys.current.add(key);
              update({
                ...config,
                models: {
                  ...config.models,
                  [key]: {
                    model: "",
                    max_context_size: PLACEHOLDER_CONTEXT_SIZE,
                  },
                },
              });
            }}
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addModel")}
          </Button>
        </>
      }
      bodyClassName="space-y-3"
    >
      {Object.keys(config.models).length === 0 ? (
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
          {Object.entries(config.models).map(([key, model]) => {
            const isExpanded = expandedModels.has(key);
            const ctxShort = formatTokenCountShort(model.max_context_size);
            const collapsedTags = [
              ctxShort ? `${ctxShort} ctx` : null,
              ...(model.capabilities ?? []).map((cap) =>
                t(`kimi.capabilities.${cap}`),
              ),
            ].filter(Boolean);
            return (
              <div key={key} className="space-y-2">
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => toggleModelExpand(key)}
                    aria-label={t("opencode.toggleModelDetails")}
                    aria-expanded={isExpanded}
                    className="h-9 w-9 shrink-0"
                  >
                    <ChevronRight
                      className={cn(
                        "h-4 w-4 transition-transform motion-reduce:transition-none",
                        isExpanded && "rotate-90",
                      )}
                    />
                  </Button>
                  <div className="flex min-w-0 flex-1 gap-1">
                    <Input
                      id={`kimi-model-${key}`}
                      value={model.model}
                      onChange={(e) =>
                        updateModel(key, { model: e.target.value })
                      }
                      placeholder="model-id"
                      aria-label={t("opencode.modelId")}
                      className="min-w-0 flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => {
                          updateModel(key, { model: id });
                          fillModelMetadataFor(key, id);
                        }}
                      />
                    )}
                  </div>
                  <Input
                    id={`kimi-model-name-${key}`}
                    value={model.display_name ?? ""}
                    onChange={(e) =>
                      updateModel(key, {
                        display_name: e.target.value || undefined,
                      })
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
                      onClick={() => {
                        const models = { ...config.models };
                        delete models[key];
                        placeholderContextKeys.current.delete(key);
                        setFieldError(`${key}.overrides`, false);
                        setExpandedModels((current) => {
                          const next = new Set(current);
                          next.delete(key);
                          return next;
                        });
                        update({ ...config, models });
                      }}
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
                    <div className="flex min-h-9 flex-wrap items-center gap-x-8 gap-y-2 sm:col-span-2">
                      {KIMI_CAPABILITIES.map((capability) => (
                        <div
                          key={capability}
                          className="flex items-center gap-2.5"
                        >
                          <div className="flex items-center gap-0.5">
                            <Label
                              htmlFor={`kimi-model-${capability}-${key}`}
                              className="cursor-pointer"
                            >
                              {t(`kimi.capabilities.${capability}`)}
                            </Label>
                            {CAPABILITIES_WITH_HELP.has(capability) && (
                              <HelpTip
                                title={t(`kimi.capabilities.${capability}`)}
                              >
                                {t(`kimi.capabilityHints.${capability}`)}
                              </HelpTip>
                            )}
                          </div>
                          <Switch
                            id={`kimi-model-${capability}-${key}`}
                            checked={
                              model.capabilities?.includes(capability) ?? false
                            }
                            onCheckedChange={(checked) =>
                              updateModel(key, {
                                capabilities: checked
                                  ? [
                                      ...new Set([
                                        ...(model.capabilities ?? []),
                                        capability,
                                      ]),
                                    ]
                                  : (model.capabilities ?? []).filter(
                                      (item) => item !== capability,
                                    ),
                              })
                            }
                          />
                        </div>
                      ))}
                    </div>
                    <div className="space-y-2 sm:col-span-2">
                      <Label
                        htmlFor={`kimi-context-${key}`}
                        className={REQUIRED_LABEL}
                      >
                        {t("kimi.contextSize")}
                      </Label>
                      <Input
                        id={`kimi-context-${key}`}
                        type="number"
                        min={1}
                        step={1}
                        value={model.max_context_size}
                        onChange={(e) => {
                          placeholderContextKeys.current.delete(key);
                          updateModel(key, {
                            max_context_size: Number(e.target.value),
                          });
                        }}
                        placeholder="262144"
                      />
                      <TokenPresetChips
                        presets={CONTEXT_WINDOW_PRESETS}
                        value={model.max_context_size}
                        onSelect={(value) => {
                          placeholderContextKeys.current.delete(key);
                          updateModel(key, { max_context_size: value });
                        }}
                      />
                      <GptContextWindowHint
                        modelId={model.model}
                        contextWindow={model.max_context_size}
                      />
                    </div>
                    {(config.provider.type === "anthropic"
                      ? (["max_input_size", "max_output_size"] as const)
                      : (["max_input_size"] as const)
                    ).map((field) => (
                      <div key={field} className="space-y-2">
                        <Label htmlFor={`kimi-${field}-${key}`}>
                          {t(`kimi.${field}`)}
                        </Label>
                        <Input
                          id={`kimi-${field}-${key}`}
                          type="number"
                          min={1}
                          step={1}
                          value={model[field] ?? ""}
                          onChange={(event) =>
                            updateModel(key, {
                              [field]:
                                event.target.value === ""
                                  ? undefined
                                  : Number(event.target.value),
                            })
                          }
                        />
                      </div>
                    ))}
                    <div className="space-y-2 sm:col-span-2">
                      <Label htmlFor={`kimi-support-efforts-${key}`}>
                        {t("kimi.supportEfforts")}
                      </Label>
                      <Input
                        id={`kimi-support-efforts-${key}`}
                        value={model.support_efforts?.join(", ") ?? ""}
                        placeholder="low, medium, high"
                        onChange={(event) => {
                          const values = event.target.value
                            .split(",")
                            .map((effort) => effort.trim())
                            .filter(Boolean);
                          updateModel(key, {
                            support_efforts: values.length ? values : undefined,
                          });
                        }}
                      />
                      <p className="text-xs text-fg-2">
                        {t("kimi.supportEffortsHint")}
                      </p>
                    </div>
                    <div className="space-y-2">
                      <Label htmlFor={`kimi-default-effort-${key}`}>
                        {t("kimi.defaultEffort")}
                      </Label>
                      <Input
                        id={`kimi-default-effort-${key}`}
                        value={model.default_effort ?? ""}
                        onChange={(event) =>
                          updateModel(key, {
                            default_effort: event.target.value || undefined,
                          })
                        }
                      />
                    </div>
                    <div className="space-y-2">
                      <Label htmlFor={`kimi-off-effort-${key}`}>
                        {t("kimi.offEffort")}
                      </Label>
                      <Input
                        id={`kimi-off-effort-${key}`}
                        value={model.off_effort ?? ""}
                        onChange={(event) =>
                          updateModel(key, {
                            off_effort: event.target.value || undefined,
                          })
                        }
                      />
                    </div>
                    {config.provider.type === "openai" && (
                      <div className="space-y-2 sm:col-span-2">
                        <Label htmlFor={`kimi-reasoning-key-${key}`}>
                          {t("kimi.reasoningKey")}
                        </Label>
                        <Input
                          id={`kimi-reasoning-key-${key}`}
                          value={model.reasoning_key ?? ""}
                          onChange={(event) =>
                            updateModel(key, {
                              reasoning_key: event.target.value || undefined,
                            })
                          }
                          placeholder="reasoning_content"
                        />
                      </div>
                    )}
                    {config.provider.type === "anthropic" && (
                      <div className="space-y-2 sm:col-span-2">
                        <Label htmlFor={`kimi-adaptive-thinking-${key}`}>
                          {t("kimi.adaptiveThinking")}
                        </Label>
                        <Select
                          value={
                            model.adaptive_thinking === undefined
                              ? "auto"
                              : String(model.adaptive_thinking)
                          }
                          onValueChange={(value) =>
                            updateModel(key, {
                              adaptive_thinking:
                                value === "auto" ? undefined : value === "true",
                            })
                          }
                        >
                          <SelectTrigger
                            id={`kimi-adaptive-thinking-${key}`}
                            className="w-full"
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="auto">
                              {t("kimi.adaptiveThinkingAuto")}
                            </SelectItem>
                            <SelectItem value="true">
                              {t("common.enabled")}
                            </SelectItem>
                            <SelectItem value="false">
                              {t("common.disabled")}
                            </SelectItem>
                          </SelectContent>
                        </Select>
                      </div>
                    )}
                    <KimiJsonObjectField
                      id={`kimi-model-overrides-${key}`}
                      label={t("kimi.modelOverrides")}
                      hint={t("kimi.modelOverridesHint")}
                      value={model.overrides}
                      onChange={(overrides) => updateModel(key, { overrides })}
                      onValidationChange={(invalid) =>
                        setFieldError(`${key}.overrides`, invalid)
                      }
                      validate={(value) =>
                        kimiModelOverridesSchema.safeParse(value).success
                      }
                    />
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
