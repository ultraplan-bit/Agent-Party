import { useTranslation } from "react-i18next";
import { PositiveIntegerInput } from "../shared/PositiveIntegerInput";
import { NumberShortcuts } from "../shared/NumberShortcuts";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { DirectModeFormatWarning } from "../shared";
import type { ClaudeApiKeyField } from "@/types";
import type { CodexFieldValues } from "./codexFieldValues";
import { labelWithHelp } from "./CodexFieldLabel";
export function CodexUpstreamFormat({
  isCopilotPreset,
  apiFormat,
  onApiFormatChange,
  copilotApiFormat,
  onCopilotApiFormatChange,
  directModeFormatNotice,
}: Pick<
  CodexFieldValues,
  | "isCopilotPreset"
  | "apiFormat"
  | "onApiFormatChange"
  | "copilotApiFormat"
  | "onCopilotApiFormatChange"
  | "directModeFormatNotice"
>) {
  const { t } = useTranslation();
  const effectiveApiFormat = isCopilotPreset
    ? copilotApiFormat === "auto"
      ? "openai_chat"
      : copilotApiFormat
    : apiFormat;
  const isChatFormat = effectiveApiFormat === "openai_chat";
  const isAnthropicFormat = effectiveApiFormat === "anthropic";
  return (
    <div className="space-y-1.5">
      {labelWithHelp(
        t("codexConfig.upstreamFormatLabel", { defaultValue: "上游格式" }),
        isCopilotPreset
          ? t("codexConfig.upstreamFormatCopilotHint")
          : t("codexConfig.upstreamFormatHint", {
              defaultValue:
                "看供应商原生支持哪种协议：Responses 原样转发、不转换格式；Chat 或 Anthropic 由路由转成 Responses。",
            }),
        "codex-upstream-format",
      )}
      <Select
        value={isCopilotPreset ? copilotApiFormat : apiFormat}
        onValueChange={(value) => {
          if (isCopilotPreset) {
            if (
              value === "auto" ||
              value === "openai_chat" ||
              value === "openai_responses"
            ) {
              onCopilotApiFormatChange?.(value);
            }
          } else if (
            value === "openai_chat" ||
            value === "openai_responses" ||
            value === "anthropic"
          ) {
            onApiFormatChange(value);
          }
        }}
      >
        <SelectTrigger id="codex-upstream-format" className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {isCopilotPreset && (
            <SelectItem value="auto">
              {t("codexConfig.upstreamFormatAuto")}
            </SelectItem>
          )}
          <SelectItem value="openai_chat">
            {t("codexConfig.upstreamFormatChat", {
              defaultValue: "Chat Completions（需转换）",
            })}
          </SelectItem>
          <SelectItem value="openai_responses">
            {isCopilotPreset
              ? t("codexConfig.upstreamFormatCopilotResponses")
              : t("codexConfig.upstreamFormatResponses", {
                  defaultValue: "Responses（原生）",
                })}
          </SelectItem>
          {!isCopilotPreset && (
            <SelectItem value="anthropic">
              {t("codexConfig.upstreamFormatAnthropic", {
                defaultValue: "Anthropic Messages（需转换）",
              })}
            </SelectItem>
          )}
        </SelectContent>
      </Select>
      {/* 直连下 Chat / Anthropic 发不出请求，按实际模式提示后果；Copilot 恒需路由，单独提示。 */}
      {directModeFormatNotice &&
        !isCopilotPreset &&
        (isChatFormat || isAnthropicFormat) && (
          <DirectModeFormatWarning notice={directModeFormatNotice} />
        )}
      {isCopilotPreset && (
        <p className="text-xs leading-relaxed text-fg-2">
          {t("codexConfig.upstreamFormatCopilotRouteHint")}
        </p>
      )}
    </div>
  );
}
export function CodexAnthropicAuthField({
  anthropicAuthField,
  onAnthropicAuthFieldChange,
}: Pick<
  CodexFieldValues,
  "anthropicAuthField" | "onAnthropicAuthFieldChange"
>) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1.5">
      {labelWithHelp(
        t("codexConfig.anthropicAuthFieldLabel", { defaultValue: "认证字段" }),
        t("codexConfig.anthropicAuthFieldHint", {
          defaultValue: "按网关读取 API Key 的请求头选择，两者只发其一。",
        }),
        "codex-anthropic-auth-field",
      )}
      <Select
        value={anthropicAuthField}
        onValueChange={(value) =>
          onAnthropicAuthFieldChange(value as ClaudeApiKeyField)
        }
      >
        <SelectTrigger id="codex-anthropic-auth-field" className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="ANTHROPIC_AUTH_TOKEN">
            {t("codexConfig.anthropicAuthFieldAuthToken", {
              defaultValue: "ANTHROPIC_AUTH_TOKEN（Authorization）",
            })}
          </SelectItem>
          <SelectItem value="ANTHROPIC_API_KEY">
            {t("codexConfig.anthropicAuthFieldApiKey", {
              defaultValue: "ANTHROPIC_API_KEY（x-api-key）",
            })}
          </SelectItem>
        </SelectContent>
      </Select>
    </div>
  );
}
export function CodexImpersonationField({
  impersonateClaudeCode,
  onImpersonateClaudeCodeChange,
}: Pick<
  CodexFieldValues,
  "impersonateClaudeCode" | "onImpersonateClaudeCodeChange"
>) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center justify-between gap-4 border-t border-border pt-3">
      {labelWithHelp(
        t("codexConfig.impersonateClaudeCodeLabel", {
          defaultValue: "模拟 Claude Code 客户端",
        }),
        t("codexConfig.impersonateClaudeCodeHint", {
          defaultValue:
            "网关只允许 Claude Code 使用时打开：伪装 Claude Code 的请求头，并在系统提示首行注入它的身份。",
        }),
      )}
      <Switch
        checked={impersonateClaudeCode}
        onCheckedChange={onImpersonateClaudeCodeChange}
        aria-label={t("codexConfig.impersonateClaudeCodeLabel", {
          defaultValue: "模拟 Claude Code 客户端",
        })}
      />
    </div>
  );
}
export function CodexOutputTokensField({
  appId,
  maxOutputTokens,
  onMaxOutputTokensChange,
}: Pick<
  CodexFieldValues,
  "appId" | "maxOutputTokens" | "onMaxOutputTokensChange"
>) {
  const { t } = useTranslation();
  const isGrokBuild = appId === "grokbuild";
  return (
    <div className="space-y-1.5 border-t border-border pt-3">
      {labelWithHelp(
        t("codexConfig.maxOutputTokensLabel", {
          defaultValue: "最大输出 tokens",
        }),
        isGrokBuild
          ? t("grokBuild.maxOutputTokensHint", {
              defaultValue:
                "默认上限 32000，思考也算在内。网关的输出上限更低时会报 400，在这里填它支持的值。这里的值会作为 Anthropic 的 max_tokens 发出。",
            })
          : t("codexConfig.maxOutputTokensHint", {
              defaultValue:
                "Codex 不带输出上限，默认按 32000 发出，思考也算在内。网关的输出上限更低时会报 400，在这里填它支持的值。这里的值会作为 Anthropic 的 max_tokens 发出。",
            }),
        "codex-anthropic-max-output-tokens",
      )}
      <NumberShortcuts
        label={t("codexConfig.maxOutputTokensLabel")}
        value={maxOutputTokens}
        options={[4, 8, 16, 32].map((k) => ({
          label: k + "K",
          value: k * 1000,
        }))}
        onChange={onMaxOutputTokensChange}
      />
      <PositiveIntegerInput
        id="codex-anthropic-max-output-tokens"
        type="number"
        min={1}
        inputMode="numeric"
        value={maxOutputTokens}
        onChange={(event) => onMaxOutputTokensChange(event.target.value)}
        placeholder={t("codexConfig.maxOutputTokensPlaceholder", {
          defaultValue: "留空则使用默认 32000",
        })}
      />
      <p className="text-xs leading-relaxed text-fg-2">
        {t("codexConfig.maxOutputTokensWarning", {
          defaultValue: "不要超过模型或网关的真实输出上限，否则会返回 400。",
        })}
      </p>
    </div>
  );
}
