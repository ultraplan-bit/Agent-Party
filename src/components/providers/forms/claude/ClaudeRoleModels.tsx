import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { useState } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Download, Loader2, RefreshCw } from "lucide-react";
import { ModelFetchHint } from "../ModelFetchHint";
import { ModelDropdown, ModelInputWithFetch } from "../shared";
import {
  CLAUDE_MODEL_ROLE_FIELDS,
  CLAUDE_SUBAGENT_MODEL_FIELD,
} from "../modelSettings";
import {
  copilotOneMAvailable,
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
  type ClaudeModelEnvField,
} from "../hooks/useModelState";
import type { ClaudeFieldValues } from "./claudeFieldValues";
import type { ClaudeModelFetch } from "./useClaudeModelFetch";
export function ClaudeRoleModels({
  fields,
  modelFetch,
}: {
  fields: Pick<
    ClaudeFieldValues,
    | "category"
    | "isCopilotPreset"
    | "isCodexOauthPreset"
    | "isXaiOauthPreset"
    | "claudeModel"
    | "defaultHaikuModel"
    | "defaultHaikuModelName"
    | "defaultSonnetModel"
    | "defaultSonnetModelName"
    | "defaultOpusModel"
    | "defaultOpusModelName"
    | "defaultFableModel"
    | "defaultFableModelName"
    | "subagentModel"
    | "onModelChange"
    | "variant"
    | "modelSuggestions"
    | "directModeFormatNotice"
  >;
  modelFetch: Pick<
    ClaudeModelFetch,
    | "copilotModels"
    | "modelsLoading"
    | "codexOauthModels"
    | "codexOauthModelsLoading"
    | "xaiOauthModels"
    | "xaiOauthModelsLoading"
    | "fetchedModels"
    | "isFetchingModels"
    | "withSuggestions"
    | "modelFetchLoading"
    | "fetchUnavailable"
    | "handleModelFetchClick"
  >;
}) {
  const { t } = useTranslation();
  const {
    category,
    isCopilotPreset,
    isCodexOauthPreset,
    isXaiOauthPreset,
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    onModelChange,
    variant,
    modelSuggestions,
    directModeFormatNotice,
  } = fields;
  const {
    copilotModels,
    modelsLoading,
    codexOauthModels,
    codexOauthModelsLoading,
    xaiOauthModels,
    xaiOauthModelsLoading,
    fetchedModels,
    isFetchingModels,
    withSuggestions,
    modelFetchLoading,
    fetchUnavailable,
    handleModelFetchClick,
  } = modelFetch;
  const fallbackUsesOneM = hasClaudeOneMMarker(claudeModel);
  const renderModelInput = (
    id: string,
    value: string,
    field: ClaudeModelEnvField,
    placeholder?: string,
    onValueChange?: (value: string) => void,
  ) => {
    const updateValue =
      onValueChange ?? ((next: string) => onModelChange(field, next));

    if (isCodexOauthPreset) {
      return (
        <ModelInputWithFetch
          id={id}
          value={value}
          onChange={updateValue}
          placeholder={placeholder}
          fetchedModels={withSuggestions(codexOauthModels)}
          isLoading={codexOauthModelsLoading}
        />
      );
    }

    if (isXaiOauthPreset) {
      return (
        <ModelInputWithFetch
          id={id}
          value={value}
          onChange={updateValue}
          placeholder={placeholder}
          fetchedModels={withSuggestions(xaiOauthModels)}
          isLoading={xaiOauthModelsLoading}
        />
      );
    }

    if (isCopilotPreset && copilotModels.length > 0) {
      return (
        <div className="flex gap-1">
          <Input
            id={id}
            type="text"
            value={value}
            onChange={(e) => updateValue(e.target.value)}
            placeholder={placeholder}
            autoComplete="off"
            className="flex-1"
          />
          <ModelDropdown
            models={withSuggestions(copilotModels)}
            onSelect={updateValue}
          />
        </div>
      );
    }

    if (isCopilotPreset && modelsLoading) {
      return (
        <div className="flex gap-1">
          <Input
            id={id}
            type="text"
            value={value}
            onChange={(e) => updateValue(e.target.value)}
            placeholder={placeholder}
            autoComplete="off"
            className="flex-1"
          />
          <Button variant="outline" size="icon" className="shrink-0" disabled>
            <Loader2 className="h-4 w-4 animate-spin" />
          </Button>
        </div>
      );
    }

    if (isCopilotPreset) {
      return (
        <ModelInputWithFetch
          id={id}
          value={value}
          onChange={updateValue}
          placeholder={placeholder}
          fetchedModels={modelSuggestions}
          isLoading={modelsLoading}
        />
      );
    }

    // 普通供应商: 使用 ModelInputWithFetch（获取按钮在 section 标题旁）
    return (
      <ModelInputWithFetch
        id={id}
        value={value}
        onChange={updateValue}
        placeholder={placeholder}
        fetchedModels={withSuggestions(fetchedModels)}
        isLoading={isFetchingModels}
      />
    );
  };

  type ModelRoleRow = {
    role: (typeof CLAUDE_MODEL_ROLE_FIELDS)[number]["role"] | "subagent";
    label: string;
    model: string;
    displayName?: string;
    modelField: ClaudeModelEnvField;
    displayNameField?: ClaudeModelEnvField;
    inputId: string;
  };

  const modelValues: Record<
    (typeof CLAUDE_MODEL_ROLE_FIELDS)[number]["modelField"],
    string
  > = {
    ANTHROPIC_DEFAULT_SONNET_MODEL: defaultSonnetModel,
    ANTHROPIC_DEFAULT_OPUS_MODEL: defaultOpusModel,
    ANTHROPIC_DEFAULT_FABLE_MODEL: defaultFableModel,
    ANTHROPIC_DEFAULT_HAIKU_MODEL: defaultHaikuModel,
  };
  const displayNameValues: Record<
    (typeof CLAUDE_MODEL_ROLE_FIELDS)[number]["modelField"],
    string
  > = {
    ANTHROPIC_DEFAULT_SONNET_MODEL: defaultSonnetModelName,
    ANTHROPIC_DEFAULT_OPUS_MODEL: defaultOpusModelName,
    ANTHROPIC_DEFAULT_FABLE_MODEL: defaultFableModelName,
    ANTHROPIC_DEFAULT_HAIKU_MODEL: defaultHaikuModelName,
  };
  const modelRoleRows: ModelRoleRow[] = [
    ...CLAUDE_MODEL_ROLE_FIELDS.map((field) => ({
      ...field,
      label: t(field.labelKey, {
        defaultValue: field.role.charAt(0).toUpperCase() + field.role.slice(1),
      }),
      model: modelValues[field.modelField],
      displayName: displayNameValues[field.modelField],
    })),
    {
      role: "subagent",
      label: t("providerForm.modelRoleSubagent", {
        defaultValue: "Subagent",
      }),
      model: subagentModel,
      modelField: CLAUDE_SUBAGENT_MODEL_FIELD,
      inputId: "claudeCodeSubagentModel",
    },
  ];

  const useNativeDisplayNames = CLAUDE_MODEL_ROLE_FIELDS.every(
    (field) =>
      displayNameValues[field.modelField].trim() === field.nativeDisplayName,
  );

  const handleNativeDisplayNamesChange = (enabled: boolean) => {
    for (const field of CLAUDE_MODEL_ROLE_FIELDS) {
      onModelChange(
        field.displayNameField,
        enabled
          ? field.nativeDisplayName
          : stripClaudeOneMMarker(modelValues[field.modelField]).trim(),
      );
    }
  };

  const handleRoleModelChange = (row: ModelRoleRow, value: string) => {
    const oldModelBase = stripClaudeOneMMarker(row.model).trim();
    const nextModelBase = stripClaudeOneMMarker(value).trim();
    const displayName = row.displayName?.trim() ?? "";
    const shouldSyncDisplayName =
      !useNativeDisplayNames && (!displayName || displayName === oldModelBase);
    onModelChange(row.modelField, value);
    if (row.displayNameField && shouldSyncDisplayName) {
      onModelChange(row.displayNameField, nextModelBase);
    }
  };

  const handleRoleOneMChange = (row: ModelRoleRow, enabled: boolean) => {
    handleRoleModelChange(row, setClaudeOneMMarker(row.model, enabled));
  };

  // Copilot 取到模型列表后才知道哪些模型有 1M 版本；没有的不让勾，已勾的提示取消。
  const copilotLacksOneM = (model: string) =>
    isCopilotPreset && copilotOneMAvailable(model, copilotModels) === false;
  // 兜底模型常和某一档相同，去重后再列。
  const copilotOneMMismatches = [
    ...new Set(
      [...modelRoleRows.map((row) => row.model), claudeModel]
        .filter(
          (model) => hasClaudeOneMMarker(model) && copilotLacksOneM(model),
        )
        .map((model) => stripClaudeOneMMarker(model).trim()),
    ),
  ];
  const fallbackOneMBlocked =
    !fallbackUsesOneM && copilotLacksOneM(claudeModel);
  const copilotOneMUnavailableTip = t("providerForm.copilotOneMUnavailable", {
    defaultValue: "Copilot 没有这个模型的 1M 版本",
  });
  const fallbackModelLabel =
    variant === "models"
      ? t("profiles.editor.model")
      : t("providerForm.fallbackModelLabel", { defaultValue: "默认兜底模型" });
  // 只有第三方端点才认不出原始 Claude 模型名：直连看后台任务用的 Haiku 档，路由看兜底模型本身。
  const usesThirdPartyEndpoint =
    category !== "official" && category !== "cloud_provider";
  const fallbackModelMissing =
    usesThirdPartyEndpoint &&
    !(directModeFormatNotice ? defaultHaikuModel : claudeModel).trim();
  const [preferUnified, setPreferUnified] = useState(() =>
    modelRoleRows.every((row) => row.model === claudeModel),
  );
  const [confirming, setConfirming] = useState(false);
  const unified =
    preferUnified && modelRoleRows.every((row) => row.model === claudeModel);
  // 主模型留空时，统一模型仍按原优先级选取，不随角色显示顺序变化。
  const chosen =
    claudeModel ||
    [
      defaultSonnetModel,
      defaultOpusModel,
      defaultFableModel,
      defaultHaikuModel,
      subagentModel,
    ].find((model) => model.trim()) ||
    "";
  const affected = modelRoleRows.filter(
    (row) => row.model && row.model !== chosen,
  );
  const updateAll = (value: string) => {
    onModelChange("ANTHROPIC_MODEL", value);
    modelRoleRows.forEach((row) => handleRoleModelChange(row, value));
  };
  const updatePrimary = (value: string) =>
    unified ? updateAll(value) : onModelChange("ANTHROPIC_MODEL", value);
  const makeUnified = () => {
    if (chosen) updateAll(chosen);
    setConfirming(false);
    setPreferUnified(true);
  };
  return (
    <>
      {/* 模型映射 */}
      <div className="space-y-1 border-t border-border pt-2">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-0.5">
            <FormLabel>
              {t(
                variant === "models"
                  ? "providerForm.modelRoleLabel"
                  : "providerForm.modelMappingLabel",
              )}
            </FormLabel>
            <HelpTip title={t("providerForm.modelMappingLabel")}>
              {t("providerForm.modelMappingHint")}
            </HelpTip>
          </div>
          <div className="flex gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={handleModelFetchClick}
              disabled={modelFetchLoading}
              className="h-7 gap-1"
            >
              {modelFetchLoading ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : fetchUnavailable ? (
                <RefreshCw className="h-3.5 w-3.5" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {fetchUnavailable
                ? t("common.retry")
                : t("providerForm.fetchModels")}
            </Button>
          </div>
        </div>
        {fetchUnavailable && <ModelFetchHint />}
      </div>

      <div className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="inline-flex flex-wrap gap-1 rounded-control bg-subtle p-1">
            <Button
              type="button"
              size="sm"
              variant={unified ? "outline" : "ghost"}
              aria-pressed={unified}
              onClick={() => {
                if (!unified)
                  affected.length ? setConfirming(true) : makeUnified();
              }}
            >
              {t("guidedModels.unified", {
                defaultValue: "所有角色使用同一个模型",
              })}
            </Button>
            <Button
              type="button"
              size="sm"
              variant={!unified ? "outline" : "ghost"}
              aria-pressed={!unified}
              onClick={() => {
                setConfirming(false);
                setPreferUnified(false);
              }}
            >
              {t("guidedModels.separate")}
            </Button>
          </div>
          <div className="flex items-center gap-1">
            <label className="flex cursor-pointer items-center gap-2 text-xs text-fg-2">
              <Checkbox
                checked={useNativeDisplayNames}
                onCheckedChange={(checked) =>
                  handleNativeDisplayNamesChange(checked === true)
                }
              />
              <span>
                {t("providerForm.useNativeDisplayNames", {
                  defaultValue: "显示名称固定为 Agent 原生模型名",
                })}
              </span>
            </label>
            <HelpTip
              title={t("providerForm.useNativeDisplayNames", {
                defaultValue: "显示名称固定为 Agent 原生模型名",
              })}
            >
              {t("providerForm.useNativeDisplayNamesHint", {
                defaultValue:
                  "勾选后，各角色显示名称固定为 Claude Fable / Claude Opus / Claude Sonnet / Claude Haiku，与实际请求模型无关。",
              })}
            </HelpTip>
          </div>
        </div>
        {unified && (
          <p className="text-xs text-fg-2">{t("guidedModels.sharedHint")}</p>
        )}
        {confirming && !unified && (
          <div
            className="space-y-2 rounded-control border border-border bg-subtle p-3 text-sm"
            role="alert"
          >
            <p className="break-words">
              {t("guidedModels.replace", {
                model: chosen,
                roles: affected.map((row) => row.label).join(", "),
              })}
            </p>
            <div className="flex gap-2">
              <Button type="button" size="sm" onClick={makeUnified}>
                {t("guidedModels.confirm")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => setConfirming(false)}
              >
                {t("common.cancel")}
              </Button>
            </div>
          </div>
        )}
      </div>
      {!unified && (
        <>
          <div className="space-y-3">
            <div className="hidden grid-cols-[120px_1fr_minmax(0,1fr)_104px] gap-2 px-1 text-xs font-medium text-fg-2 md:grid">
              <span>
                {t("providerForm.modelRoleLabel", {
                  defaultValue: "模型角色",
                })}
              </span>
              <span className="flex items-center gap-1">
                {t("providerForm.modelDisplayNameLabel", {
                  defaultValue: "显示名称",
                })}
                <HelpTip
                  title={t("providerForm.modelDisplayNameLabel", {
                    defaultValue: "显示名称",
                  })}
                >
                  {t("providerForm.modelDisplayNameHint")}
                </HelpTip>
              </span>
              <span className="flex items-center gap-1">
                {t("providerForm.requestModelLabel", {
                  defaultValue: "实际请求模型",
                })}
                <HelpTip
                  title={t("providerForm.requestModelLabel", {
                    defaultValue: "实际请求模型",
                  })}
                >
                  {t("providerForm.requestModelHint")}
                </HelpTip>
              </span>
              <span className="flex items-center gap-1">
                {t("providerForm.modelOneMHeader", {
                  defaultValue: "声明支持 1M",
                })}
                <HelpTip
                  title={t("providerForm.modelOneMHeader", {
                    defaultValue: "声明支持 1M",
                  })}
                >
                  {t("providerForm.modelOneMHint")}
                </HelpTip>
              </span>
            </div>

            {modelRoleRows.map((row) => {
              const modelBase = stripClaudeOneMMarker(row.model);
              const usesOneM = hasClaudeOneMMarker(row.model);
              const oneMBlocked = !usesOneM && copilotLacksOneM(row.model);

              return (
                <div
                  key={row.role}
                  className="grid grid-cols-1 gap-2 md:grid-cols-[120px_1fr_minmax(0,1fr)_104px]"
                >
                  <label
                    htmlFor={row.inputId}
                    className="flex h-9 items-center rounded-md border border-input bg-subtle px-3 text-sm font-medium text-fg-2"
                  >
                    {row.label}
                  </label>
                  {row.displayNameField ? (
                    <Input
                      aria-label={`${row.label} ${t("providerForm.modelDisplayNameLabel")}`}
                      value={row.displayName ?? ""}
                      disabled={useNativeDisplayNames}
                      onChange={(event) =>
                        onModelChange(row.displayNameField!, event.target.value)
                      }
                      placeholder={
                        modelBase ||
                        t("providerForm.modelDisplayNamePlaceholder", {
                          defaultValue: "例如 DeepSeek V4 Pro",
                        })
                      }
                      autoComplete="off"
                    />
                  ) : (
                    <div className="flex h-9 items-center rounded-md border border-input bg-subtle px-3 text-sm text-fg-2">
                      {t("providerForm.modelNoDisplayName", {
                        defaultValue: "不显示在 /model 菜单",
                      })}
                    </div>
                  )}
                  {renderModelInput(
                    row.inputId,
                    modelBase,
                    row.modelField,
                    t("providerForm.modelPlaceholder", { defaultValue: "" }),
                    (value) =>
                      handleRoleModelChange(
                        row,
                        setClaudeOneMMarker(value, usesOneM),
                      ),
                  )}
                  <label
                    className={`flex h-9 items-center gap-2 text-sm text-fg-2${oneMBlocked ? " opacity-50" : ""}`}
                    title={oneMBlocked ? copilotOneMUnavailableTip : undefined}
                  >
                    <Checkbox
                      aria-label={`${row.label} ${t("providerForm.modelOneMLabel")}`}
                      checked={usesOneM}
                      disabled={oneMBlocked}
                      onCheckedChange={(checked) =>
                        handleRoleOneMChange(row, checked === true)
                      }
                    />
                    {t("providerForm.modelOneMLabel", {
                      defaultValue: "1M",
                    })}
                  </label>
                </div>
              );
            })}
          </div>
        </>
      )}
      {copilotOneMMismatches.length > 0 && (
        <p className="text-xs leading-relaxed text-warning-text">
          {t("providerForm.copilotOneMMismatch", {
            models: copilotOneMMismatches.join(", "),
            defaultValue:
              "Copilot 没有 {{models}} 的 1M 版本：请求会退回普通版本，但 Claude Code 仍按 1M 规划上下文，长会话可能超出上限。建议取消勾选 1M。",
          })}
        </p>
      )}

      <div className="space-y-2 border-t border-border pt-4">
        <div className="flex items-center gap-0.5">
          <FormLabel htmlFor="claudeModel">{fallbackModelLabel}</FormLabel>
          {/* 直连时它是 Claude Code 的主模型；经过路由时才是各档留空、没匹配到档位的回落。 */}
          <HelpTip title={fallbackModelLabel}>
            {variant === "models" || directModeFormatNotice
              ? t("providerForm.fallbackModelHelpDirect", {
                  defaultValue:
                    "写进 ANTHROPIC_MODEL，是 Claude Code 启动时用的主模型。后台任务另用 Haiku 那一档。",
                })
              : t("providerForm.fallbackModelHelp", {
                  defaultValue:
                    "没落到 Sonnet、Opus、Fable、Haiku 任一档的请求，改用这个模型发给上游。",
                })}
          </HelpTip>
        </div>
        <div className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_minmax(0,104px)]">
          {renderModelInput(
            "claudeModel",
            stripClaudeOneMMarker(claudeModel),
            "ANTHROPIC_MODEL",
            t("providerForm.modelPlaceholder", { defaultValue: "" }),
            (value) =>
              updatePrimary(setClaudeOneMMarker(value, fallbackUsesOneM)),
          )}
          <label
            className={`flex h-9 items-center gap-2 text-sm text-fg-2${fallbackOneMBlocked ? " opacity-50" : ""}`}
            title={fallbackOneMBlocked ? copilotOneMUnavailableTip : undefined}
          >
            <Checkbox
              checked={fallbackUsesOneM}
              disabled={fallbackOneMBlocked}
              onCheckedChange={(checked) => {
                const base = stripClaudeOneMMarker(claudeModel).trim();
                if (!base) return;
                updatePrimary(setClaudeOneMMarker(base, checked === true));
              }}
            />
            {t("providerForm.modelOneMLabel", {
              defaultValue: "1M",
            })}
          </label>
        </div>
        {fallbackModelMissing && (
          <p className="text-xs leading-relaxed text-warning-text">
            {directModeFormatNotice
              ? t("providerForm.fallbackModelHaikuMissing", {
                  defaultValue:
                    "Haiku 一档没填：后台任务会用原始 Claude 模型名请求上游，第三方端点可能报错。",
                })
              : t("providerForm.fallbackModelMissing", {
                  defaultValue:
                    "没填：没落到任何一档的请求会用原始 Claude 模型名发给上游，可能报错。",
                })}
          </p>
        )}
      </div>
    </>
  );
}
