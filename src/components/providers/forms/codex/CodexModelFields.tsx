import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Download, Loader2, RefreshCw } from "lucide-react";
import { ModelFetchHint } from "../ModelFetchHint";
import { ModelDropdown } from "../shared";
import type { CodexFieldValues } from "./codexFieldValues";
import { AUTO_REVIEW_DEFAULT, type CodexCatalog } from "./useCodexCatalog";
import { CODEX_REASONING_LEVELS } from "./catalogRows";
import { NumberShortcuts } from "../shared/NumberShortcuts";
import { PositiveIntegerInput } from "../shared/PositiveIntegerInput";
import type { CodexModelFetch } from "./useCodexModelFetch";
import { labelWithHelp } from "./CodexFieldLabel";
const EFFORT_INHERIT = "__inherit__";
interface DefaultModelProps
  extends Pick<
    CodexFieldValues,
    "appId" | "category" | "variant" | "codexModel" | "onModelChange"
  > {
  canEditCatalog: boolean;
  firstRowIsDefault: boolean;
  catalogRows: CodexCatalog["catalogRows"];
  defaultModelSuggestions: CodexCatalog["defaultModelSuggestions"];
  handleFetchModels: CodexModelFetch["handleFetchModels"];
  isFetchingModels: boolean;
  fetchUnavailable: boolean;
}
export function CodexDefaultModelField({
  appId,
  category,
  variant,
  codexModel,
  onModelChange,
  canEditCatalog,
  firstRowIsDefault,
  catalogRows,
  defaultModelSuggestions,
  handleFetchModels,
  isFetchingModels,
  fetchUnavailable,
}: DefaultModelProps) {
  const { t } = useTranslation();
  const fetchLabel = fetchUnavailable
    ? t("common.retry")
    : t("providerForm.fetchModels");
  const isGrokBuild = appId === "grokbuild";
  return (
    (category !== "official" || variant === "models" || canEditCatalog) &&
    onModelChange &&
    (!firstRowIsDefault || catalogRows.length === 0) && (
      <div className="space-y-1.5">
        {labelWithHelp(
          variant === "models"
            ? t("profiles.editor.model")
            : t("codexConfig.defaultModelLabel", { defaultValue: "默认模型" }),
          isGrokBuild
            ? t("grokBuild.defaultModelHint", {
                defaultValue: "Grok Build 默认请求的模型，随时可改。",
              })
            : t("codexConfig.defaultModelHint", {
                defaultValue:
                  "Codex 默认请求的模型。添加模型列表后，列表第一行就是默认模型。",
              }),
          "codexDefaultModel",
        )}
        <div className="flex gap-1">
          <Input
            id="codexDefaultModel"
            value={codexModel}
            onChange={(event) => onModelChange(event.target.value)}
            placeholder={
              isGrokBuild
                ? t("grokBuild.defaultModelPlaceholder", {
                    defaultValue: "例如: grok-4.7",
                  })
                : t("codexConfig.defaultModelPlaceholder", {
                    defaultValue: "例如: gpt-5.6",
                  })
            }
            className="flex-1"
          />
          {/* 有模型列表时用列表上的「获取模型列表」，这里不再放一个。 */}
          {!canEditCatalog && (
            <HoverTip content={fetchLabel}>
              <Button
                aria-label={fetchLabel}
                type="button"
                variant="outline"
                size="icon"
                onClick={handleFetchModels}
                disabled={isFetchingModels}
                className="shrink-0"
              >
                {isFetchingModels ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : fetchUnavailable ? (
                  <RefreshCw className="h-4 w-4" />
                ) : (
                  <Download className="h-4 w-4" />
                )}
              </Button>
            </HoverTip>
          )}
          {defaultModelSuggestions.length > 0 && (
            <ModelDropdown
              models={defaultModelSuggestions}
              onSelect={(id) => onModelChange(id)}
            />
          )}
        </div>
        {!canEditCatalog && fetchUnavailable && <ModelFetchHint />}
      </div>
    )
  );
}

interface SecondaryModelProps
  extends Pick<
    CodexFieldValues,
    | "category"
    | "variant"
    | "subagentModel"
    | "onSubagentModelChange"
    | "subagentReasoningEffort"
    | "onSubagentReasoningEffortChange"
    | "codexModel"
    | "onCatalogModelsChange"
    | "agentMaxThreads"
    | "multiAgentV2Total"
    | "onAgentMaxThreadsChange"
    | "onAutoReviewModelChange"
  > {
  catalog: Pick<
    CodexCatalog,
    | "catalogRows"
    | "defaultModelSuggestions"
    | "isSubagentModelOutsideCatalog"
    | "handleAddSubagentModelToCatalog"
    | "autoReviewChoices"
    | "autoReviewSelectValue"
    | "autoReviewDefaultIsCodex"
  >;
}
export function CodexSecondaryModelFields({
  category,
  variant,
  subagentModel,
  onSubagentModelChange,
  subagentReasoningEffort,
  onSubagentReasoningEffortChange,
  codexModel,
  onCatalogModelsChange,
  agentMaxThreads,
  multiAgentV2Total,
  onAgentMaxThreadsChange,
  onAutoReviewModelChange,
  catalog,
}: SecondaryModelProps) {
  const { t } = useTranslation();
  const {
    catalogRows,
    defaultModelSuggestions,
    isSubagentModelOutsideCatalog,
    handleAddSubagentModelToCatalog,
    autoReviewChoices,
    autoReviewSelectValue,
    autoReviewDefaultIsCodex,
  } = catalog;
  // 子代理推理强度下拉：第一项是不写这个键；值不在已知档位里时原样列出，
  // 免得手写的值被下拉吞掉。
  const renderEffortSelect = (
    value: string,
    onChange: (effort: string) => void,
    ariaLabel: string,
    inheritLabel: string,
    className: string,
    levels: readonly string[] = CODEX_REASONING_LEVELS,
  ) => (
    <Select
      value={value || EFFORT_INHERIT}
      onValueChange={(next) => onChange(next === EFFORT_INHERIT ? "" : next)}
    >
      <SelectTrigger aria-label={ariaLabel} className={className}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={EFFORT_INHERIT}>{inheritLabel}</SelectItem>
        {value && !levels.includes(value) && (
          <SelectItem value={value}>{value}</SelectItem>
        )}
        {levels.map((level) => (
          <SelectItem key={level} value={level}>
            {level}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
  return (
    <>
      {/* 子代理 —— config.toml 的 [agents] default_subagent_model / default_subagent_reasoning_effort。
          留空删键，子代理跟随主模型；聚合模式下不写进 live（改用聚合设置）。 */}
      {(category !== "official" || variant === "models") &&
        onSubagentModelChange && (
          <div className="space-y-1.5">
            {labelWithHelp(
              t("codexConfig.subagentModelLabel", {
                defaultValue: "子代理模型",
              }),
              t("codexConfig.subagentModelHint", {
                defaultValue:
                  "Codex 派出的子代理默认用的模型和推理强度。留空时沿用主代理的；只填模型时用该模型自己的默认强度。聚合模式下不生效，改用聚合页签「聚合设置」里的子代理模型。",
              }),
              "codexSubagentModel",
            )}
            <div className="flex gap-1">
              <Input
                id="codexSubagentModel"
                value={subagentModel}
                onChange={(event) => onSubagentModelChange(event.target.value)}
                placeholder={t("codexConfig.subagentModelPlaceholder", {
                  defaultValue: "留空则跟随主模型",
                })}
                className="flex-1"
              />
              {defaultModelSuggestions.length > 0 && (
                <ModelDropdown
                  models={defaultModelSuggestions}
                  onSelect={(id) => onSubagentModelChange(id)}
                />
              )}
              {onSubagentReasoningEffortChange &&
                renderEffortSelect(
                  subagentReasoningEffort,
                  onSubagentReasoningEffortChange,
                  t("codexConfig.subagentReasoningEffortLabel", {
                    defaultValue: "子代理推理强度",
                  }),
                  t("codexConfig.subagentReasoningEffortDefault", {
                    defaultValue: "默认强度",
                  }),
                  "w-36 shrink-0",
                  variant === "models"
                    ? catalogRows.find(
                        (row) =>
                          row.model ===
                          (subagentModel.trim() || codexModel.trim()),
                      )?.reasoningLevels
                    : undefined,
                )}
            </div>
            {isSubagentModelOutsideCatalog && (
              <p className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-fg-2">
                {t("codexConfig.subagentModelNotInCatalog", {
                  defaultValue:
                    "该模型不在模型列表中：Codex 拿不到它的上下文窗口；经路由转成 Chat / Anthropic 协议时会被换成默认模型。",
                })}
                {onCatalogModelsChange && (
                  <Button
                    type="button"
                    variant="link"
                    size="sm"
                    className="h-auto p-0 text-xs"
                    onClick={handleAddSubagentModelToCatalog}
                  >
                    {t("codexConfig.addToModelList", {
                      defaultValue: "加入列表",
                    })}
                  </Button>
                )}
              </p>
            )}
          </div>
        )}

      {/* 子代理并发上限 —— config.toml 的 [agents] max_threads，Codex 的全局设置（官方供应商也显示），
          保存时写进 live。留空删键，回到 Codex 默认值。 */}
      {onAgentMaxThreadsChange && (
        <div className="space-y-1.5">
          {labelWithHelp(
            t("codexConfig.agentMaxThreadsLabel", {
              defaultValue: "子代理并发上限",
            }),
            t("codexConfig.agentMaxThreadsHint", {
              defaultValue:
                "一个 Codex 会话里最多同时开多少个子代理（不含主代理），切换供应商时保持不变。留空用 Codex 默认值（经典子 agent 工具 6 个，新版工具 3 个），最小为 1，不支持不限。新对话生效。",
            }),
            "codexAgentMaxThreads",
          )}
          <div className="flex flex-wrap items-center gap-2">
            <NumberShortcuts
              label={t("codexConfig.agentMaxThreadsLabel")}
              value={agentMaxThreads ?? ""}
              options={[1, 3, 6].map((value) => ({
                value,
                label: String(value),
              }))}
              onChange={onAgentMaxThreadsChange}
            />
            <PositiveIntegerInput
              className="min-w-36 flex-1"
              id="codexAgentMaxThreads"
              keepDraft={variant === "models"}
              value={agentMaxThreads}
              inputMode="numeric"
              onChange={(event) => onAgentMaxThreadsChange(event.target.value)}
              placeholder={t("codexConfig.agentMaxThreadsPlaceholder", {
                defaultValue: "留空则用 Codex 默认值",
              })}
            />
          </div>
          <p className="text-xs text-fg-2">{t("guidedModels.parallelHint")}</p>
          {multiAgentV2Total !== undefined && (
            <p className="text-xs leading-relaxed text-fg-2">
              {t("codexConfig.agentMaxThreadsV2Override", {
                total: multiAgentV2Total,
                defaultValue:
                  "config.toml 的 [features.multi_agent_v2] 写了总数 {{total}}（含主代理），使用新版子 agent 工具时以它为准。",
              })}
            </p>
          )}
        </div>
      )}

      {/* 自动审批 —— 写进模型目录每一行的 auto_review_model_override，Codex 按主模型那一行
          选审批模型。只能选列表里的模型；聚合模式下不生效，改用聚合设置。 */}
      {(category !== "official" || variant === "models") &&
        onAutoReviewModelChange && (
          <div className="space-y-1.5">
            {labelWithHelp(
              t("codexConfig.autoReviewModelLabel", {
                defaultValue: "自动审批模型",
              }),
              t("codexConfig.autoReviewModelHint", {
                defaultValue:
                  "Codex 开了自动审批（Approve for me）时，判断操作能不能放行用的模型。审批请求和主对话发给同一家，所以只能选这张卡模型列表里的。聚合模式下不生效，改用聚合页签「聚合设置」里的自动审批模型。改完需要重启 Codex。",
              }),
              "codexAutoReviewModel",
            )}
            <Select
              value={autoReviewSelectValue}
              onValueChange={(next) => {
                // 表单里的 Radix Select 带一个隐藏的原生 select：编辑页加载时列表和已存的值同时
                // 到达，值先于选项注册，它会回报一次空串。选项都不是空值，空串只能是这个，忽略。
                if (!next) return;
                onAutoReviewModelChange(
                  next === AUTO_REVIEW_DEFAULT ? "" : next,
                );
              }}
              disabled={autoReviewChoices.length === 0}
            >
              <SelectTrigger
                id="codexAutoReviewModel"
                aria-label={t("codexConfig.autoReviewModelLabel", {
                  defaultValue: "自动审批模型",
                })}
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={AUTO_REVIEW_DEFAULT}>
                  {autoReviewDefaultIsCodex
                    ? t("codexConfig.autoReviewModelCodexDefault", {
                        defaultValue: "Codex 默认（codex-auto-review）",
                      })
                    : t("codexConfig.autoReviewModelMainDefault", {
                        defaultValue: "主模型自己审批（默认）",
                      })}
                </SelectItem>
                {autoReviewChoices.map((choice) => (
                  <SelectItem key={choice.model} value={choice.model}>
                    {choice.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {autoReviewChoices.length === 0 && (
              <p className="text-xs leading-relaxed text-fg-2">
                {t("codexConfig.autoReviewModelNoList", {
                  defaultValue:
                    "这张卡没有模型列表：Codex 会用官方的 codex-auto-review 审批，只有部分转发 ChatGPT 账号的中转认它，不认就会报 404。在上面的模型列表里加上模型后就能选。",
                })}
              </p>
            )}
          </div>
        )}
    </>
  );
}
