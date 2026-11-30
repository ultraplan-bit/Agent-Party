import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { HelpTip } from "@/components/ui/help-tip";
import { Textarea } from "@/components/ui/textarea";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import { Trash2, Settings } from "lucide-react";
import { cn } from "@/lib/utils";
import { toast } from "@/lib/toast";
import { type OmoAgentDef, type OmoCategoryDef } from "@/types/omo";
import {
  ADVANCED_PLACEHOLDER,
  OmoFormFieldsProps,
  CustomModelItem,
  BuiltinModelDef,
  EMPTY_VARIANT_VALUE,
  getAdvancedStr,
  AdvancedScope,
} from "./omoFieldState";
import type { TFunction } from "i18next";
import type { OmoFields } from "./useOmoFields";
import { DeferredKeyInput, ModelCombobox } from "./OmoModelInputs";
export function createOmoModelRows(
  fields: Pick<
    OmoFormFieldsProps,
    | "modelVariantsMap"
    | "agents"
    | "onAgentsChange"
    | "categories"
    | "onCategoriesChange"
  > & {
    categories: Record<string, Record<string, unknown>>;
    modelVariantsMap: Record<string, string[]>;
  },
  draft: Pick<
    OmoFields,
    | "expandedAgents"
    | "expandedCategories"
    | "agentAdvancedDrafts"
    | "categoryAdvancedDrafts"
    | "customAgents"
    | "setCustomAgents"
    | "customCategories"
    | "setCustomCategories"
    | "syncCustomAgents"
    | "syncCustomCategories"
    | "buildEffectiveModelOptions"
    | "buildEffectiveVariantOptions"
    | "handleModelChange"
    | "handleVariantChange"
    | "handleAdvancedChange"
    | "setAdvancedDraft"
    | "removeAdvancedDraft"
    | "toggleAdvancedEditor"
  >,
  t: TFunction,
) {
  const {
    modelVariantsMap,
    agents,
    onAgentsChange,
    categories,
    onCategoriesChange,
  } = fields;
  const {
    expandedAgents,
    expandedCategories,
    agentAdvancedDrafts,
    categoryAdvancedDrafts,
    customAgents,
    setCustomAgents,
    customCategories,
    setCustomCategories,
    syncCustomAgents,
    syncCustomCategories,
    buildEffectiveModelOptions,
    buildEffectiveVariantOptions,
    handleModelChange,
    handleVariantChange,
    handleAdvancedChange,
    setAdvancedDraft,
    removeAdvancedDraft,
    toggleAdvancedEditor,
  } = draft;
  const renderModelSelect = (
    currentModel: string,
    onChange: (value: string) => void,
    recommended?: string,
  ) => {
    const options = buildEffectiveModelOptions(currentModel);
    return (
      <ModelCombobox
        value={currentModel}
        options={options}
        recommended={recommended}
        onChange={onChange}
      />
    );
  };

  const renderVariantSelect = (
    currentModel: string,
    currentVariant: string,
    onChange: (value: string) => void,
  ) => {
    const hasModel = Boolean(currentModel);
    const modelVariantKeys = hasModel
      ? modelVariantsMap[currentModel] || []
      : [];
    const hasVariants = modelVariantKeys.length > 0;
    const shouldShow = hasModel && (hasVariants || Boolean(currentVariant));

    if (!shouldShow) {
      return null;
    }

    const variantOptions = buildEffectiveVariantOptions(
      currentModel,
      currentVariant,
    );
    const firstIsUnavailable =
      Boolean(currentVariant) &&
      !(modelVariantsMap[currentModel] || []).includes(currentVariant);
    const defaultVariantLabel = t("omo.defaultWrapped", {
      defaultValue: "(Default)",
    });
    const getVariantLabel = (variant: string, index: number) =>
      firstIsUnavailable && index === 0
        ? t("omo.currentValueUnavailable", {
            value: variant,
            defaultValue: "{{value}} (current value, unavailable)",
          })
        : variant;
    const selectedVariantLabel = currentVariant
      ? getVariantLabel(currentVariant, 0)
      : defaultVariantLabel;

    return (
      <Select
        value={currentVariant || EMPTY_VARIANT_VALUE}
        onValueChange={(value) =>
          onChange(value === EMPTY_VARIANT_VALUE ? "" : value)
        }
      >
        <SelectTrigger
          className="w-28 min-w-0 h-8 overflow-hidden text-xs shrink-0"
          title={selectedVariantLabel}
        >
          <span className="min-w-0 flex-1 truncate text-left">
            {selectedVariantLabel}
          </span>
        </SelectTrigger>
        <SelectContent className="max-h-72">
          <SelectItem value={EMPTY_VARIANT_VALUE}>
            {defaultVariantLabel}
          </SelectItem>
          {variantOptions.map((variant, index) => (
            <SelectItem key={`${variant}-${index}`} value={variant}>
              {getVariantLabel(variant, index)}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    );
  };

  const renderAdvancedEditor = ({
    scope,
    draftKey,
    configKey,
    draftValue,
    store,
    setter,
    showHint,
  }: {
    scope: AdvancedScope;
    draftKey: string;
    configKey: string;
    draftValue: string;
    store: Record<string, Record<string, unknown>>;
    setter: (value: Record<string, Record<string, unknown>>) => void;
    showHint?: boolean;
  }) => (
    <div className="pb-2 pl-2 pr-2">
      <Textarea
        value={draftValue}
        onChange={(e) => setAdvancedDraft(scope, draftKey, e.target.value)}
        onBlur={(e) => {
          if (!handleAdvancedChange(configKey, e.target.value, store, setter)) {
            toast.error(
              t("omo.advancedJsonInvalid", {
                defaultValue: "Advanced JSON is invalid",
              }),
            );
          }
        }}
        placeholder={ADVANCED_PLACEHOLDER}
        className="font-mono text-xs min-h-[130px] py-3"
      />
      {showHint && (
        <p className="text-badge text-fg-2 mt-1">
          {t("omo.advancedJsonHint", {
            defaultValue:
              "temperature, top_p, budgetTokens, prompt_append, permission, etc. Leave empty for defaults",
          })}
        </p>
      )}
    </div>
  );

  const renderBuiltinModelRow = (
    scope: AdvancedScope,
    def: BuiltinModelDef,
  ) => {
    const isAgent = scope === "agent";
    const store = isAgent ? agents : categories;
    const setter = isAgent ? onAgentsChange : onCategoriesChange!;
    const drafts = isAgent ? agentAdvancedDrafts : categoryAdvancedDrafts;
    const expanded = isAgent ? expandedAgents : expandedCategories;

    const key = def.key;
    const currentModel = (store[key]?.model as string) || "";
    const currentVariant = (store[key]?.variant as string) || "";
    const advStr = getAdvancedStr(store[key]);
    const draftValue = drafts[key] ?? advStr;
    const isExpanded = expanded[key] ?? false;

    return (
      <div key={key} className="border-b border-border/30 last:border-b-0">
        <div className="flex items-center gap-2 py-1.5">
          <div className="w-32 shrink-0">
            <div className="flex items-center gap-1 text-sm font-medium">
              {def.display}
              <HelpTip title={def.display}>{t(def.tooltipKey)}</HelpTip>
            </div>
            <div className="text-xs text-fg-2 truncate">{t(def.descKey)}</div>
          </div>
          {renderModelSelect(
            currentModel,
            (value) => handleModelChange(key, value, store, setter),
            def.recommended,
          )}
          {renderVariantSelect(currentModel, currentVariant, (value) =>
            handleVariantChange(key, value, store, setter),
          )}
          <HoverTip
            content={t("omo.advancedLabel", { defaultValue: "Advanced" })}
          >
            <Button
              aria-label={t("omo.advancedLabel", { defaultValue: "Advanced" })}
              type="button"
              variant={isExpanded ? "secondary" : "ghost"}
              size="icon"
              className={cn("h-7 w-7 shrink-0", advStr && "text-primary")}
              onClick={() =>
                toggleAdvancedEditor(scope, key, advStr, isExpanded)
              }
            >
              <Settings className="h-3.5 w-3.5" />
            </Button>
          </HoverTip>
        </div>
        {isExpanded &&
          renderAdvancedEditor({
            scope,
            draftKey: key,
            configKey: key,
            draftValue,
            store,
            setter,
            showHint: true,
          })}
      </div>
    );
  };

  const renderAgentRow = (agentDef: OmoAgentDef) =>
    renderBuiltinModelRow("agent", agentDef);

  const renderCategoryRow = (catDef: OmoCategoryDef) =>
    renderBuiltinModelRow("category", catDef);

  const renderCustomModelRow = (
    scope: AdvancedScope,
    item: CustomModelItem,
    index: number,
  ) => {
    const isAgent = scope === "agent";
    const store = isAgent ? agents : categories;
    const setter = isAgent ? onAgentsChange : onCategoriesChange!;
    const drafts = isAgent ? agentAdvancedDrafts : categoryAdvancedDrafts;
    const expanded = isAgent ? expandedAgents : expandedCategories;
    const customs = isAgent ? customAgents : customCategories;
    const setCustoms = isAgent ? setCustomAgents : setCustomCategories;
    const syncCustoms = isAgent ? syncCustomAgents : syncCustomCategories;

    const rowPrefix = isAgent ? "custom-agent" : "custom-cat";
    const emptyKeyPrefix = isAgent ? "__custom_agent_" : "__custom_cat_";
    const keyPlaceholder = isAgent
      ? t("omo.agentKeyPlaceholder", { defaultValue: "agent key" })
      : t("omo.categoryKeyPlaceholder", { defaultValue: "category key" });

    const key = item.key || `${emptyKeyPrefix}${index}`;
    const currentVariant =
      item.key && typeof store[item.key]?.variant === "string"
        ? (store[item.key]?.variant as string) || ""
        : "";
    const advStr = item.key ? getAdvancedStr(store[item.key]) : "";
    const draftValue = drafts[key] ?? advStr;
    const isExpanded = expanded[key] ?? false;

    const updateCustom = (patch: Partial<CustomModelItem>) => {
      const next = [...customs];
      next[index] = { ...next[index], ...patch };
      setCustoms(next);
      syncCustoms(next);
    };

    return (
      <div
        key={`${rowPrefix}-${index}`}
        className="border-b border-border/30 last:border-b-0"
      >
        <div className="flex items-center gap-2 py-1.5">
          <DeferredKeyInput
            value={item.key}
            onCommit={(value) => updateCustom({ key: value })}
            placeholder={keyPlaceholder}
            className="w-32 shrink-0 h-8 text-sm text-primary"
          />
          {renderModelSelect(item.model, (value) =>
            updateCustom({ model: value }),
          )}
          {renderVariantSelect(item.model, currentVariant, (value) => {
            if (!item.key) return;
            handleVariantChange(item.key, value, store, setter);
          })}
          <HoverTip
            content={t("omo.advancedLabel", { defaultValue: "Advanced" })}
          >
            <Button
              aria-label={t("omo.advancedLabel", { defaultValue: "Advanced" })}
              type="button"
              variant={isExpanded ? "secondary" : "ghost"}
              size="icon"
              className={cn("h-7 w-7 shrink-0", advStr && "text-primary")}
              onClick={() =>
                toggleAdvancedEditor(scope, key, advStr, isExpanded)
              }
            >
              <Settings className="h-3.5 w-3.5" />
            </Button>
          </HoverTip>
          <HoverTip content={t("common.delete")}>
            <Button
              aria-label={t("common.delete")}
              type="button"
              variant="ghost"
              size="icon"
              className="h-7 w-7 shrink-0 text-destructive"
              onClick={() => {
                const next = customs.filter((_, idx) => idx !== index);
                setCustoms(next);
                syncCustoms(next);
                removeAdvancedDraft(scope, key);
              }}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          </HoverTip>
        </div>
        {isExpanded &&
          item.key &&
          renderAdvancedEditor({
            scope,
            draftKey: key,
            configKey: item.key,
            draftValue,
            store,
            setter,
          })}
      </div>
    );
  };

  return { renderAgentRow, renderCategoryRow, renderCustomModelRow };
}
