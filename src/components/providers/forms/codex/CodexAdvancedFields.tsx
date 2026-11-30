import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { CustomUserAgentField } from "../CustomUserAgentField";
import { LocalProxyRequestOverridesField } from "../LocalProxyRequestOverridesField";
import { BillingMultiplierField } from "../BillingMultiplierField";
import { normalizeEnabledCodexChatEffortParam } from "../helpers/codexChatReasoning";
import type { PromptCacheRoutingMode } from "@/types";
import type { CodexFieldValues } from "./codexFieldValues";
import { labelWithHelp } from "./CodexFieldLabel";
export function CodexReasoningFields({
  appId,
  codexChatReasoning,
  onCodexChatReasoningChange,
  promptCacheRouting,
  onPromptCacheRoutingChange,
}: Pick<
  CodexFieldValues,
  | "appId"
  | "codexChatReasoning"
  | "onCodexChatReasoningChange"
  | "promptCacheRouting"
  | "onPromptCacheRoutingChange"
>) {
  const { t } = useTranslation();
  const isGrokBuild = appId === "grokbuild";
  const supportsThinking =
    codexChatReasoning.supportsThinking === true ||
    codexChatReasoning.supportsEffort === true;
  const supportsEffort = codexChatReasoning.supportsEffort === true;
  const handleReasoningThinkingChange = useCallback(
    (checked: boolean) => {
      if (!onCodexChatReasoningChange) return;
      onCodexChatReasoningChange({
        ...codexChatReasoning,
        supportsThinking: checked,
        supportsEffort: checked ? codexChatReasoning.supportsEffort : false,
      });
    },
    [codexChatReasoning, onCodexChatReasoningChange],
  );

  const handleReasoningEffortChange = useCallback(
    (checked: boolean) => {
      if (!onCodexChatReasoningChange) return;
      onCodexChatReasoningChange({
        ...codexChatReasoning,
        supportsThinking: checked ? true : codexChatReasoning.supportsThinking,
        supportsEffort: checked,
        effortParam: checked
          ? normalizeEnabledCodexChatEffortParam(codexChatReasoning.effortParam)
          : "none",
      });
    },
    [codexChatReasoning, onCodexChatReasoningChange],
  );
  return (
    <>
      <div className="space-y-2">
        {labelWithHelp(
          t("codexConfig.promptCacheRoutingLabel", {
            defaultValue: "提示词缓存路由",
          }),
          t("codexConfig.promptCacheRoutingHint", {
            defaultValue:
              "自动：只对确认兼容的上游发送 prompt_cache_key。开启：用于其他兼容网关。关闭：避免严格网关因未知字段返回 400。",
          }),
        )}
        <Select
          value={promptCacheRouting}
          onValueChange={(value) =>
            onPromptCacheRoutingChange(value as PromptCacheRoutingMode)
          }
        >
          <SelectTrigger>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">
              {t("codexConfig.promptCacheRoutingAuto", {
                defaultValue: "自动（推荐）",
              })}
            </SelectItem>
            <SelectItem value="enabled">
              {t("codexConfig.promptCacheRoutingEnabled", {
                defaultValue: "开启",
              })}
            </SelectItem>
            <SelectItem value="disabled">
              {t("codexConfig.promptCacheRoutingDisabled", {
                defaultValue: "关闭",
              })}
            </SelectItem>
          </SelectContent>
        </Select>
      </div>

      <FormLabel>
        {t("codexConfig.reasoningGroupTitle", {
          defaultValue: "思考能力",
        })}
      </FormLabel>

      <div className="flex items-center justify-between gap-4">
        {labelWithHelp(
          t("codexConfig.reasoningModeToggle", {
            defaultValue: "支持思考模式",
          }),
          t("codexConfig.reasoningModeHint", {
            defaultValue:
              "上游 Chat 接口能开关 thinking 时打开，Kimi、GLM、Qwen 等通常属于这一类。",
          }),
        )}
        <Switch
          checked={supportsThinking}
          onCheckedChange={handleReasoningThinkingChange}
          aria-label={t("codexConfig.reasoningModeToggle", {
            defaultValue: "支持思考模式",
          })}
        />
      </div>

      <div className="flex items-center justify-between gap-4 border-t border-border pt-3">
        {labelWithHelp(
          t("codexConfig.reasoningEffortToggle", {
            defaultValue: "支持思考等级",
          }),
          isGrokBuild
            ? t("grokBuild.reasoningEffortHint", {
                defaultValue:
                  "上游支持 low/high/max 等思考深度时打开。会同时打开思考模式，并把请求中的 reasoning effort 转成上游 Chat 参数。",
              })
            : t("codexConfig.reasoningEffortHint", {
                defaultValue:
                  "上游支持 low/high/max 等思考深度时打开。会同时打开思考模式，并把 Codex 的 reasoning.effort 转成上游 Chat 参数。",
              }),
        )}
        <Switch
          checked={supportsEffort}
          onCheckedChange={handleReasoningEffortChange}
          aria-label={t("codexConfig.reasoningEffortToggle", {
            defaultValue: "支持思考等级",
          })}
        />
      </div>
    </>
  );
}
export function CodexRequestOverrides({
  appId,
  isCopilotPreset,
  customUserAgent,
  onCustomUserAgentChange,
  billingMultiplier,
  onBillingMultiplierChange,
  localProxyHeadersOverride,
  onLocalProxyHeadersOverrideChange,
  localProxyBodyOverride,
  onLocalProxyBodyOverrideChange,
}: Pick<
  CodexFieldValues,
  | "appId"
  | "isCopilotPreset"
  | "customUserAgent"
  | "onCustomUserAgentChange"
  | "billingMultiplier"
  | "onBillingMultiplierChange"
  | "localProxyHeadersOverride"
  | "onLocalProxyHeadersOverrideChange"
  | "localProxyBodyOverride"
  | "onLocalProxyBodyOverrideChange"
>) {
  const { t } = useTranslation();
  const isGrokBuild = appId === "grokbuild";
  return isCopilotPreset ? null : (
    <>
      <p className="text-xs leading-relaxed text-fg-2">
        {isGrokBuild
          ? t("grokBuild.routeOnlySettingsHint", {
              defaultValue: "以下设置只在路由模式下生效。",
            })
          : t("codexConfig.routeOnlySettingsHint", {
              defaultValue: "以下设置只在路由、聚合模式下生效。",
            })}
      </p>
      {onBillingMultiplierChange && (
        <BillingMultiplierField
          id="codex-billing-multiplier"
          value={billingMultiplier}
          onChange={onBillingMultiplierChange}
        />
      )}
      <CustomUserAgentField
        id="codex-custom-user-agent"
        value={customUserAgent}
        onChange={onCustomUserAgentChange}
        help={t("providerForm.customUserAgentHelp", {
          defaultValue: "替换转发到供应商的请求里的 User-Agent。",
        })}
      />
      <div className="border-t border-border pt-3">
        <LocalProxyRequestOverridesField
          headersJson={localProxyHeadersOverride}
          bodyJson={localProxyBodyOverride}
          onHeadersJsonChange={onLocalProxyHeadersOverrideChange}
          onBodyJsonChange={onLocalProxyBodyOverrideChange}
          help={t("providerForm.localProxyRequestOverridesHelp", {
            defaultValue: "作用于格式转换后发给上游的请求。",
          })}
        />
      </div>
    </>
  );
}
export function CodexOfficialSpeedTiers({
  isCopilotPreset,
  apiFormat,
  copilotApiFormat,
  officialSpeedTiers,
  onOfficialSpeedTiersChange,
}: Pick<
  CodexFieldValues,
  | "isCopilotPreset"
  | "apiFormat"
  | "copilotApiFormat"
  | "officialSpeedTiers"
  | "onOfficialSpeedTiersChange"
>) {
  const { t } = useTranslation();
  const effectiveApiFormat = isCopilotPreset
    ? copilotApiFormat === "auto"
      ? "openai_chat"
      : copilotApiFormat
    : apiFormat;
  return (
    onOfficialSpeedTiersChange &&
    !isCopilotPreset &&
    effectiveApiFormat === "openai_responses" && (
      <div className="flex items-center justify-between gap-4">
        {labelWithHelp(
          t("codexConfig.officialSpeedTiersLabel", {
            defaultValue: "保留官方 Fast 档",
          }),
          t("codexConfig.officialSpeedTiersHint", {
            defaultValue:
              "让模型列表里的 GPT 模型保留官方的 Fast 速度档，Codex 选了 Fast 后请求会带 service_tier=priority。只有转发官方 ChatGPT 账号的中转（如 CPA）才认，会更快消耗额度；其他上游可能报错或按更高价计费。打开后，之前在官方卡下选过的 Fast 会立刻在这家生效。聚合模式下不生效。改完需要重启 Codex。",
          }),
          "codexOfficialSpeedTiers",
        )}
        <Switch
          id="codexOfficialSpeedTiers"
          checked={officialSpeedTiers}
          onCheckedChange={onOfficialSpeedTiersChange}
          aria-label={t("codexConfig.officialSpeedTiersLabel", {
            defaultValue: "保留官方 Fast 档",
          })}
        />
      </div>
    )
  );
}
