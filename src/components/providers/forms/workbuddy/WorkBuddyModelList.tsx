import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import {
  WORKBUDDY_EFFORTS,
  setWorkBuddyCanDisableThinking,
  setWorkBuddyEffort,
} from "@/config/workbuddyProviderPresets";
import { REQUIRED_LABEL } from "../BasicFormFields";
import { FetchedModelPicker } from "../FetchedModelPicker";
import {
  CONTEXT_WINDOW_PRESETS,
  FormSectionCard,
  MAX_OUTPUT_TOKEN_PRESETS,
  MODEL_DETAIL_PANEL_CLASS,
  ModelDropdown,
  TokenPresetChips,
  formatTokenCountShort,
} from "../shared";
import { CAPABILITIES, parseTokens } from "./workbuddyFormData";
import type { WorkBuddyProviderDraft } from "./useWorkBuddyProviderDraft";

function CodeBuddyTemperatureField({
  id,
  ariaLabel,
  value,
  onCommit,
}: {
  id: string;
  ariaLabel: string;
  value?: number;
  onCommit: (value: number | undefined) => void;
}) {
  const [draft, setDraft] = useState(value === undefined ? "" : String(value));
  useEffect(() => {
    setDraft(value === undefined ? "" : String(value));
  }, [value]);
  return (
    <Input
      id={id}
      type="number"
      aria-label={ariaLabel}
      min={0}
      max={2}
      step="any"
      inputMode="decimal"
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
      onBlur={() => {
        const raw = draft.trim();
        if (!raw) {
          if (value !== undefined) onCommit(undefined);
          return;
        }
        const next = Number(raw);
        if (Number.isFinite(next) && next >= 0 && next <= 2) {
          if (next !== value) onCommit(next);
        } else {
          setDraft(value === undefined ? "" : String(value));
        }
      }}
    />
  );
}
export function WorkBuddyModelList({
  draft,
}: {
  draft: Pick<
    WorkBuddyProviderDraft,
    | "config"
    | "appId"
    | "models"
    | "modelIds"
    | "ownerLabel"
    | "takenBy"
    | "skippedModels"
    | "configRef"
    | "commitModels"
    | "replaceModel"
    | "updateModel"
    | "expandedModels"
    | "toggleModelExpand"
    | "removeModel"
    | "baseUrl"
    | "fetchedModels"
    | "isFetchingModels"
    | "handleFetchModels"
    | "fillModelMetadataFor"
    | "applyFetchedModels"
  >;
}) {
  const { t } = useTranslation();
  const {
    appId,
    config,
    models,
    modelIds,
    ownerLabel,
    takenBy,
    skippedModels,
    configRef,
    commitModels,
    replaceModel,
    updateModel,
    expandedModels,
    toggleModelExpand,
    removeModel,
    baseUrl,
    fetchedModels,
    isFetchingModels,
    handleFetchModels,
    fillModelMetadataFor,
    applyFetchedModels,
  } = draft;
  const formKey = `${appId}.form`;
  return (
    <FormSectionCard
      title={
        <>
          <FormLabel>{t("opencode.models")}</FormLabel>
          <HelpTip title={t("opencode.models")}>
            {t(`${formKey}.modelsHint`)}
          </HelpTip>
        </>
      }
      actions={
        <>
          <FetchedModelPicker
            models={fetchedModels}
            configuredModelIds={modelIds}
            onApply={applyFetchedModels}
            onFetch={handleFetchModels}
            isFetching={isFetchingModels}
            metadataSource={{
              baseUrl,
              presets: piPresetModelSources,
            }}
          />
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1"
            onClick={() =>
              commitModels([
                ...configRef.current.models,
                {
                  id: "",
                  supportsToolCall: true,
                  supportsImages: false,
                },
              ])
            }
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addModel")}
          </Button>
        </>
      }
      bodyClassName="space-y-3"
    >
      {skippedModels.length > 0 && (
        <p role="status" className="text-xs text-fg-2">
          {t(`${formKey}.presetModelsSkipped`, {
            models: skippedModels.join(", "),
          })}
        </p>
      )}
      {models.length === 0 ? (
        <p role="status" className="py-2 text-sm text-fg-2">
          {t("opencode.noModels")}
        </p>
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
            const taken = takenBy(model.id.trim());
            const isExpanded = expandedModels.has(index);
            const ctxShort = formatTokenCountShort(model.maxInputTokens);
            const outShort = formatTokenCountShort(model.maxOutputTokens);
            const collapsedTags = [
              ctxShort ? `${ctxShort} ctx` : null,
              outShort ? `${outShort} out` : null,
              model.supportsReasoning ? t("pi.form.reasoning") : null,
              model.supportsImages ? t("pi.form.imageInput") : null,
            ].filter(Boolean);
            return (
              <div key={index} className="space-y-2">
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => toggleModelExpand(index)}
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
                      id={`${appId}-model-id-${index}`}
                      value={model.id}
                      onChange={(event) =>
                        updateModel(index, { id: event.target.value })
                      }
                      placeholder="model-id"
                      aria-label={t("opencode.modelId")}
                      aria-required
                      aria-invalid={taken ? true : undefined}
                      aria-describedby={
                        taken ? `${appId}-model-taken-${index}` : undefined
                      }
                      autoComplete="off"
                      className={cn(
                        "min-w-0 flex-1",
                        taken && "border-destructive",
                      )}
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
                    id={`${appId}-model-name-${index}`}
                    value={model.name ?? ""}
                    onChange={(event) =>
                      updateModel(index, {
                        name: event.target.value || undefined,
                      })
                    }
                    // 留空时写入用厂商标签，WorkBuddy 菜单显示「厂商:模型 ID」
                    placeholder={
                      config.vendor?.trim() || t("opencode.modelName")
                    }
                    aria-label={t("opencode.modelName")}
                    autoComplete="off"
                    className="min-w-0 flex-1"
                  />
                  <HoverTip content={t("common.delete")}>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      aria-label={t("common.delete")}
                      className="h-9 w-9 shrink-0 text-fg-2 hover:text-destructive"
                      onClick={() => removeModel(index)}
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </HoverTip>
                </div>
                {taken && (
                  <p
                    id={`${appId}-model-taken-${index}`}
                    className="ml-11 text-xs text-destructive"
                  >
                    {t(`${formKey}.modelIdTaken`, {
                      owner: ownerLabel(taken.owner),
                    })}
                  </p>
                )}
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
                      {CAPABILITIES.map(([capability, label]) => (
                        <div
                          key={capability}
                          className="flex items-center gap-2.5"
                        >
                          <Label
                            htmlFor={`${appId}-model-${capability}-${index}`}
                            className="cursor-pointer"
                          >
                            {t(label)}
                          </Label>
                          <Switch
                            id={`${appId}-model-${capability}-${index}`}
                            checked={model[capability] === true}
                            onCheckedChange={(checked) =>
                              updateModel(index, {
                                [capability]: checked,
                              })
                            }
                          />
                        </div>
                      ))}
                    </div>
                    {appId === "codebuddy" && (
                      <div className="space-y-4 border-t border-border/70 pt-3 sm:col-span-2">
                        <div className="text-xs font-medium text-fg-2">
                          {t("codebuddy.form.modelRequestSettings")}
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                          <div className="space-y-2">
                            <Label
                              htmlFor={`codebuddy-model-temperature-${index}`}
                            >
                              {t("codebuddy.form.temperature")}
                            </Label>
                            <CodeBuddyTemperatureField
                              id={`codebuddy-model-temperature-${index}`}
                              ariaLabel={t("codebuddy.form.temperature")}
                              value={model.temperature}
                              onCommit={(temperature) =>
                                updateModel(index, { temperature })
                              }
                            />
                            <p className="text-xs text-fg-2">
                              {t("codebuddy.form.temperatureHint")}
                            </p>
                          </div>
                          {(["lite", "reasoning"] as const).map((relation) => {
                            const relatedModels =
                              model.relatedModels &&
                              typeof model.relatedModels === "object" &&
                              !Array.isArray(model.relatedModels)
                                ? model.relatedModels
                                : {};
                            const current = relatedModels[relation];
                            return (
                              <div key={relation} className="space-y-2">
                                <Label
                                  htmlFor={`codebuddy-model-related-${relation}-${index}`}
                                >
                                  {t(`codebuddy.form.relatedModel.${relation}`)}
                                </Label>
                                <Input
                                  id={`codebuddy-model-related-${relation}-${index}`}
                                  value={
                                    typeof current === "string" ? current : ""
                                  }
                                  placeholder={t(
                                    "codebuddy.form.relatedModelPlaceholder",
                                  )}
                                  onChange={(event) => {
                                    const value = event.target.value;
                                    const next = { ...relatedModels };
                                    if (value.trim()) next[relation] = value;
                                    else delete next[relation];
                                    updateModel(index, {
                                      relatedModels:
                                        Object.keys(next).length > 0
                                          ? next
                                          : undefined,
                                    });
                                  }}
                                />
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    )}
                    {model.supportsReasoning === true && (
                      <div className="space-y-2 sm:col-span-2">
                        <div className="flex items-center gap-1">
                          <Label id={`${appId}-model-efforts-${index}`}>
                            {t(`${formKey}.thinkingEfforts`)}
                          </Label>
                          <HelpTip title={t(`${formKey}.thinkingEfforts`)}>
                            {t(`${formKey}.thinkingEffortsHint`)}
                          </HelpTip>
                        </div>
                        <div
                          role="group"
                          aria-labelledby={`${appId}-model-efforts-${index}`}
                          className="flex flex-wrap items-center gap-1.5"
                        >
                          {WORKBUDDY_EFFORTS.map((effort) => {
                            const selected =
                              Array.isArray(
                                model.reasoning?.supportedEfforts,
                              ) &&
                              model.reasoning.supportedEfforts.includes(effort);
                            return (
                              <Button
                                key={effort}
                                type="button"
                                size="sm"
                                variant={selected ? "secondary" : "outline"}
                                aria-pressed={selected}
                                className="h-7"
                                onClick={() =>
                                  replaceModel(index, (current) =>
                                    setWorkBuddyEffort(
                                      current,
                                      effort,
                                      !selected,
                                    ),
                                  )
                                }
                              >
                                {t(`pi.form.thinkingLevels.${effort}`)}
                              </Button>
                            );
                          })}
                        </div>
                        {model.reasoning && (
                          <div className="flex items-center gap-2.5">
                            <Label
                              htmlFor={`${appId}-model-can-disable-${index}`}
                              className="cursor-pointer"
                            >
                              {t(`${formKey}.canDisableThinking`)}
                            </Label>
                            <Switch
                              id={`${appId}-model-can-disable-${index}`}
                              checked={
                                model.reasoning.canDisableThinking === true
                              }
                              onCheckedChange={(checked) =>
                                replaceModel(index, (current) =>
                                  setWorkBuddyCanDisableThinking(
                                    current,
                                    checked,
                                  ),
                                )
                              }
                            />
                          </div>
                        )}
                      </div>
                    )}
                    <div className="space-y-2">
                      <Label htmlFor={`${appId}-model-input-${index}`}>
                        {t(`${formKey}.maxInputTokens`)}
                      </Label>
                      <Input
                        id={`${appId}-model-input-${index}`}
                        type="number"
                        min={1}
                        step={1}
                        value={model.maxInputTokens ?? ""}
                        onChange={(event) =>
                          updateModel(index, {
                            maxInputTokens: parseTokens(event.target.value),
                          })
                        }
                        placeholder="128000"
                      />
                      <TokenPresetChips
                        presets={CONTEXT_WINDOW_PRESETS}
                        value={model.maxInputTokens}
                        onSelect={(value) =>
                          updateModel(index, { maxInputTokens: value })
                        }
                      />
                    </div>
                    <div className="space-y-2">
                      <Label htmlFor={`${appId}-model-output-${index}`}>
                        {t(`${formKey}.maxOutputTokens`)}
                      </Label>
                      <Input
                        id={`${appId}-model-output-${index}`}
                        type="number"
                        min={1}
                        step={1}
                        value={model.maxOutputTokens ?? ""}
                        onChange={(event) =>
                          updateModel(index, {
                            maxOutputTokens: parseTokens(event.target.value),
                          })
                        }
                        placeholder="16384"
                      />
                      <TokenPresetChips
                        presets={MAX_OUTPUT_TOKEN_PRESETS}
                        value={model.maxOutputTokens}
                        onSelect={(value) =>
                          updateModel(index, { maxOutputTokens: value })
                        }
                      />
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
