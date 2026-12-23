import { useTranslation } from "react-i18next";
import { Download, Loader2, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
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
import { ModelDropdown } from "../shared/ModelDropdown";
import type { ClaudeApiFormat } from "@/types";
import { ClaudeReasoningEffortField } from "../ClaudeReasoningEffortField";
import { routeRoleFromId, createRouteRow } from "./desktopFormState";
import type { DesktopProviderDraft } from "./useDesktopProviderDraft";
import type { DesktopProviderActions } from "./useDesktopProviderActions";
export function DesktopModelRoutes({
  draft,
  actions,
}: {
  draft: Pick<
    DesktopProviderDraft,
    | "apiFormat"
    | "setApiFormat"
    | "reasoningEffort"
    | "setReasoningEffort"
    | "fetchedModels"
    | "isFetchingModels"
    | "usesAutomaticCopilotFormat"
    | "usesManagedOAuth"
    | "effectiveMode"
    | "needsModelMapping"
    | "useNativeDisplayNames"
    | "routes"
    | "setRoutes"
    | "updateRoute"
    | "updateRouteModel"
    | "handleNativeDisplayNamesChange"
    | "handleModelMappingChange"
  >;
  actions: Pick<DesktopProviderActions, "handleFetchModels">;
}) {
  const { t } = useTranslation();
  const {
    apiFormat,
    setApiFormat,
    reasoningEffort,
    setReasoningEffort,
    fetchedModels,
    isFetchingModels,
    usesAutomaticCopilotFormat,
    usesManagedOAuth,
    effectiveMode,
    needsModelMapping,
    useNativeDisplayNames,
    routes,
    setRoutes,
    updateRoute,
    updateRouteModel,
    handleNativeDisplayNamesChange,
    handleModelMappingChange,
  } = draft;
  const { handleFetchModels } = actions;
  const renderActionButtons = (onAdd: () => void, addLabel: string) => (
    <div className="flex gap-1">
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={handleFetchModels}
        disabled={isFetchingModels}
        className="h-7 gap-1"
      >
        {isFetchingModels ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <Download className="h-3.5 w-3.5" />
        )}
        {t("providerForm.fetchModels", { defaultValue: "获取模型" })}
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={onAdd}
        className="h-7 gap-1"
      >
        <Plus className="h-3.5 w-3.5" />
        {addLabel}
      </Button>
    </div>
  );
  return (
    <div className="space-y-4 border-l border-border pl-3">
      <div className="flex items-stretch justify-between gap-4">
        <div className="min-w-0 flex-1 space-y-1 pr-3">
          <Label>
            {t("claudeDesktop.modelConfigTitle", {
              defaultValue: "模型配置",
            })}
          </Label>
          <p className="text-xs leading-relaxed text-fg-2">
            {t("claudeDesktop.modelModeHint", {
              defaultValue:
                "如果你的供应商提供原生 Claude 系列模型，可以使用直连；如果是 DeepSeek、Kimi 等第三方模型，请使用模型映射。",
            })}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2 border-l border-border pl-4">
          <Label
            htmlFor="claude-desktop-model-mode"
            className="text-sm font-normal text-fg-2"
          >
            {t("claudeDesktop.modelModeLabel", {
              defaultValue: "接入方式",
            })}
          </Label>
          <Select
            value={effectiveMode}
            onValueChange={(value) =>
              handleModelMappingChange(value === "proxy")
            }
            disabled={usesManagedOAuth}
          >
            <SelectTrigger
              id="claude-desktop-model-mode"
              className="w-[156px]"
              aria-label={t("claudeDesktop.modelModeLabel", {
                defaultValue: "接入方式",
              })}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="direct">
                {t("claudeDesktop.modelModeDirect", {
                  defaultValue: "直连",
                })}
              </SelectItem>
              <SelectItem value="proxy">
                {t("claudeDesktop.modelModeProxy", {
                  defaultValue: "模型映射",
                })}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>

      {needsModelMapping && (
        <div className="space-y-4 border-t border-border pt-4">
          <div className="space-y-2">
            <Label>
              {t("providerForm.apiFormat", {
                defaultValue: "上游格式",
              })}
            </Label>
            <Select
              value={apiFormat}
              disabled={usesAutomaticCopilotFormat}
              onValueChange={(value) => setApiFormat(value as ClaudeApiFormat)}
            >
              <SelectTrigger className="w-full">
                <SelectValue
                  key={usesAutomaticCopilotFormat ? "automatic" : "manual"}
                >
                  {usesAutomaticCopilotFormat
                    ? t("copilot.automaticFormat")
                    : undefined}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="anthropic">
                  {t("providerForm.apiFormatAnthropic", {
                    defaultValue: "Anthropic Messages (原生)",
                  })}
                </SelectItem>
                <SelectItem value="openai_chat">
                  {t("providerForm.apiFormatOpenAIChat", {
                    defaultValue: "OpenAI Chat Completions (需开启路由)",
                  })}
                </SelectItem>
                <SelectItem value="openai_responses">
                  {t("providerForm.apiFormatOpenAIResponses", {
                    defaultValue: "OpenAI Responses API (需开启路由)",
                  })}
                </SelectItem>
                <SelectItem value="gemini_native">
                  {t("providerForm.apiFormatGeminiNative", {
                    defaultValue: "Gemini Native generateContent (需开启路由)",
                  })}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>

          {(apiFormat === "openai_chat" ||
            apiFormat === "openai_responses") && (
            <ClaudeReasoningEffortField
              id="claudeDesktopReasoningEffort"
              value={reasoningEffort}
              onChange={setReasoningEffort}
            />
          )}

          <div className="space-y-3">
            <div className="space-y-1 border-t border-border pt-4">
              <div className="flex items-center justify-between">
                <Label>
                  {t("claudeDesktop.routeMapTitle", {
                    defaultValue: "模型映射",
                  })}
                </Label>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={handleFetchModels}
                  disabled={isFetchingModels}
                  className="h-7 gap-1"
                >
                  {isFetchingModels ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  {t("providerForm.fetchModels", {
                    defaultValue: "获取模型",
                  })}
                </Button>
              </div>
              <p className="text-xs leading-relaxed text-fg-2">
                {t("claudeDesktop.routeMapHint", {
                  defaultValue:
                    "为 Sonnet、Opus、Haiku 三档分别填写实际请求模型；菜单显示名可写 DeepSeek、Kimi 等品牌名。留空的档会自动沿用 Sonnet（或第一个已填档）的模型，确保子 agent 调用的 Haiku 始终可用。",
                })}
              </p>
              <div className="flex items-center gap-1 pt-1">
                <label className="flex cursor-pointer items-center gap-2 text-xs text-fg-2">
                  <Checkbox
                    checked={useNativeDisplayNames}
                    disabled={routes.length === 0}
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

            <div className="hidden grid-cols-[140px_1fr_1fr_116px] gap-2 px-1 text-xs font-medium text-fg-2 md:grid">
              <span>
                {t("claudeDesktop.routeModelLabel", {
                  defaultValue: "模型角色",
                })}
              </span>
              <span>
                {t("claudeDesktop.labelOverrideLabel", {
                  defaultValue: "菜单显示名",
                })}
              </span>
              <span>
                {t("claudeDesktop.upstreamModelLabel", {
                  defaultValue: "实际请求模型",
                })}
              </span>
              <span>
                {t("claudeDesktop.supports1mLabel", {
                  defaultValue: "声明支持 1M",
                })}
              </span>
            </div>
            {routes.map((route, index) => {
              const role = routeRoleFromId(route.route);
              const roleLabel =
                role === "opus"
                  ? t("claudeDesktop.routeRoleOpus", {
                      defaultValue: "Opus",
                    })
                  : role === "haiku"
                    ? t("claudeDesktop.routeRoleHaiku", {
                        defaultValue: "Haiku",
                      })
                    : role === "fable"
                      ? t("claudeDesktop.routeRoleFable", {
                          defaultValue: "Fable",
                        })
                      : t("claudeDesktop.routeRoleSonnet", {
                          defaultValue: "Sonnet",
                        });
              // Haiku 档示范映射到轻量模型（flash），其余档映射到 pro；
              // 两列占位联动，保持每行「菜单显示名 ↔ 实际请求模型」品牌一致。
              const isHaikuRole = role === "haiku";
              const labelPlaceholder = isHaikuRole
                ? "DeepSeek V4 Flash"
                : "DeepSeek V4 Pro";
              const modelPlaceholder = isHaikuRole
                ? "deepseek-v4-flash"
                : "deepseek-v4-pro";
              return (
                <div
                  key={route.rowId}
                  className="grid grid-cols-1 gap-2 md:grid-cols-[140px_1fr_1fr_116px]"
                >
                  <div className="flex h-9 items-center rounded-md border border-input bg-subtle px-3 text-sm font-medium text-fg-2">
                    {roleLabel}
                  </div>
                  <Input
                    value={route.labelOverride}
                    disabled={useNativeDisplayNames}
                    onChange={(event) =>
                      updateRoute(index, {
                        labelOverride: event.target.value,
                      })
                    }
                    placeholder={labelPlaceholder}
                  />
                  <div className="flex gap-1">
                    <Input
                      value={route.model}
                      onChange={(event) =>
                        updateRouteModel(index, event.target.value)
                      }
                      placeholder={modelPlaceholder}
                      className="flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => updateRouteModel(index, id, true)}
                      />
                    )}
                  </div>
                  <label className="flex h-9 items-center gap-2 text-sm text-fg-2">
                    <Checkbox
                      checked={route.supports1m}
                      onCheckedChange={(checked) =>
                        updateRoute(index, {
                          supports1m: checked === true,
                        })
                      }
                    />
                    {t("claudeDesktop.supports1mShort", {
                      defaultValue: "1M",
                    })}
                  </label>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {!needsModelMapping && (
        <div className="space-y-3 border-t border-border pt-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <Label>
              {t("claudeDesktop.directModelListTitle", {
                defaultValue: "模型列表",
              })}
            </Label>
            {renderActionButtons(
              () =>
                setRoutes((current) => [
                  ...current,
                  createRouteRow({
                    route: "",
                    model: "",
                    labelOverride: "",
                    supports1m: false,
                  }),
                ]),
              t("claudeDesktop.addModel", {
                defaultValue: "添加模型",
              }),
            )}
          </div>

          <p className="text-xs leading-relaxed text-fg-2">
            {t("claudeDesktop.directModelListHint", {
              defaultValue:
                "配置 Claude Desktop 可用的 Sonnet、Opus、Haiku 模型。直连时留空，Claude Desktop 会自动读取 /v1/models；路由模式下留空只提供默认的 Claude 模型名，要用供应商的模型请在这里填写。勾选 1M 会声明支持 1M 上下文。",
            })}
          </p>

          {routes.length > 0 ? (
            <div className="space-y-2">
              {routes.map((route, index) => (
                <div
                  key={route.rowId}
                  className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_116px_36px]"
                >
                  <div className="flex gap-1">
                    <Input
                      value={route.route}
                      onChange={(event) =>
                        updateRoute(index, {
                          route: event.target.value,
                        })
                      }
                      placeholder="claude-sonnet-4-6"
                      className="flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => updateRoute(index, { route: id })}
                      />
                    )}
                  </div>
                  <label className="flex h-9 items-center gap-2 text-sm text-fg-2">
                    <Checkbox
                      checked={route.supports1m}
                      onCheckedChange={(checked) =>
                        updateRoute(index, {
                          supports1m: checked === true,
                        })
                      }
                    />
                    {t("claudeDesktop.supports1mShort", {
                      defaultValue: "1M",
                    })}
                  </label>
                  <HoverTip content={t("common.delete")}>
                    <Button
                      aria-label={t("common.delete")}
                      type="button"
                      variant="ghost"
                      size="icon"
                      onClick={() =>
                        setRoutes((current) =>
                          current.filter((_, i) => i !== index),
                        )
                      }
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </HoverTip>
                </div>
              ))}
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}
