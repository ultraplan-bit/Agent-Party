import type { AppId } from "@/lib/api";
import type {
  ModelConnectivityPreset,
  ModelConnectivityProtocol,
} from "@/lib/api/connectivity-check";
import type { Provider } from "@/types";
import {
  extractCodexWireApi,
  isCodexAnthropicWireApi,
  isCodexChatWireApi,
} from "@/utils/codexConfigUtils";

export const DEFAULT_MODEL_TEST_PROMPT = "Reply with OK.";

export interface ModelTestPresetOption {
  id: ModelConnectivityPreset;
  labelKey: string;
  descriptionKey: string;
}

const PRESET_STANDARD: ModelTestPresetOption = {
  id: "standard",
  labelKey: "modelTest.presets.standard.label",
  descriptionKey: "modelTest.presets.standard.description",
};

const PRESET_CLAUDE_CODE: ModelTestPresetOption = {
  id: "claude_code",
  labelKey: "modelTest.presets.claudeCode.label",
  descriptionKey: "modelTest.presets.claudeCode.description",
};

const PRESET_CODEX_CLI: ModelTestPresetOption = {
  id: "codex_cli",
  labelKey: "modelTest.presets.codexCli.label",
  descriptionKey: "modelTest.presets.codexCli.description",
};

const PRESET_GEMINI_CLI: ModelTestPresetOption = {
  id: "gemini_cli",
  labelKey: "modelTest.presets.geminiCli.label",
  descriptionKey: "modelTest.presets.geminiCli.description",
};

/**
 * 按协议返回最相关的请求头/请求体预设，不把无关客户端预设铺开。
 */
export function getModelTestPresets(
  protocol: ModelConnectivityProtocol,
): ModelTestPresetOption[] {
  switch (protocol) {
    case "anthropic":
      return [PRESET_STANDARD, PRESET_CLAUDE_CODE];
    case "openai_responses":
      return [PRESET_STANDARD, PRESET_CODEX_CLI, PRESET_CLAUDE_CODE];
    case "openai_chat":
      return [PRESET_STANDARD, PRESET_CLAUDE_CODE, PRESET_CODEX_CLI];
    case "gemini":
      return [PRESET_STANDARD, PRESET_GEMINI_CLI];
  }
}

export function normalizeModelTestProtocol(
  raw?: string | null,
): ModelConnectivityProtocol | null {
  switch ((raw ?? "").trim().toLowerCase()) {
    case "anthropic":
    case "anthropic_messages":
      return "anthropic";
    case "openai_chat":
    case "openai-chat":
    case "chat":
      return "openai_chat";
    case "openai_responses":
    case "openai-responses":
    case "responses":
      return "openai_responses";
    case "gemini":
    case "gemini_native":
    case "google-generative-ai":
      return "gemini";
    default:
      return null;
  }
}

function asRecord(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function nonEmpty(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function extractTomlModel(configText: string): string {
  const match = configText.match(/^\s*model\s*=\s*["']([^"']+)["']/m);
  return match?.[1]?.trim() ?? "";
}

function inferProtocolFromHint(hint: string): ModelConnectivityProtocol {
  const lower = hint.toLowerCase();
  if (lower.includes("anthropic")) return "anthropic";
  if (lower.includes("gemini") || lower.includes("google")) return "gemini";
  if (lower.includes("responses")) return "openai_responses";
  return "openai_chat";
}

export interface ProviderModelTestContext {
  protocol: ModelConnectivityProtocol;
  defaultModel: string;
  defaultPreset: ModelConnectivityPreset;
}

/**
 * 从已保存供应商配置推导模型测试对话框的默认协议、默认模型与推荐预设。
 */
export function extractProviderModelTestContext(
  appId: AppId,
  provider: Provider,
): ProviderModelTestContext {
  const settings = asRecord(provider.settingsConfig) ?? {};
  const meta = provider.meta;

  if (appId === "claude" || appId === "claude-desktop") {
    const protocol =
      normalizeModelTestProtocol(meta?.apiFormat) ??
      normalizeModelTestProtocol(nonEmpty(settings.api_format)) ??
      "anthropic";
    const env = asRecord(settings.env);
    const defaultModel =
      nonEmpty(env?.ANTHROPIC_MODEL) ||
      nonEmpty(env?.ANTHROPIC_DEFAULT_SONNET_MODEL) ||
      nonEmpty(env?.ANTHROPIC_DEFAULT_OPUS_MODEL) ||
      nonEmpty(env?.ANTHROPIC_DEFAULT_HAIKU_MODEL) ||
      nonEmpty(env?.ANTHROPIC_DEFAULT_FABLE_MODEL) ||
      nonEmpty(meta?.stackModels?.[0]?.model) ||
      "";
    return {
      protocol,
      defaultModel,
      defaultPreset: "standard",
    };
  }

  if (appId === "codex") {
    const configText = nonEmpty(settings.config);
    const wire = nonEmpty(meta?.apiFormat) || extractCodexWireApi(configText) || "";
    const protocol: ModelConnectivityProtocol = isCodexAnthropicWireApi(wire)
      ? "anthropic"
      : isCodexChatWireApi(wire)
        ? "openai_chat"
        : "openai_responses";
    return {
      protocol,
      defaultModel: extractTomlModel(configText),
      defaultPreset:
        protocol === "anthropic" && meta?.impersonateClaudeCode
          ? "claude_code"
          : "standard",
    };
  }

  if (appId === "gemini" || appId === "agy") {
    const env = asRecord(settings.env);
    const cfg = asRecord(settings.config);
    return {
      protocol: "gemini",
      defaultModel: nonEmpty(env?.GEMINI_MODEL) || nonEmpty(cfg?.model) || "",
      defaultPreset: "standard",
    };
  }

  if (appId === "opencode") {
    const pkg = nonEmpty(settings.package) || nonEmpty(settings.npm);
    const protocol = inferProtocolFromHint(pkg);
    const models = asRecord(settings.models);
    const firstKey = models ? Object.keys(models)[0] : "";
    const firstModelObj = firstKey ? asRecord(models?.[firstKey]) : undefined;
    const defaultModel = nonEmpty(firstModelObj?.modelID) || firstKey || "";
    return { protocol, defaultModel, defaultPreset: "standard" };
  }

  if (appId === "openclaw" || appId === "pi" || appId === "omp") {
    const protocol = inferProtocolFromHint(nonEmpty(settings.api));
    const models = Array.isArray(settings.models) ? settings.models : [];
    const firstModel = nonEmpty(asRecord(models[0])?.id);
    return { protocol, defaultModel: firstModel, defaultPreset: "standard" };
  }

  if (appId === "hermes") {
    const protocol = inferProtocolFromHint(nonEmpty(settings.api_mode));
    return {
      protocol,
      defaultModel: nonEmpty(settings.model),
      defaultPreset: "standard",
    };
  }

  const providerNode = asRecord(settings.provider);
  const models = Array.isArray(settings.models) ? settings.models : [];
  const defaultModel =
    nonEmpty(asRecord(models[0])?.id) || nonEmpty(settings.model);
  return {
    protocol: inferProtocolFromHint(
      nonEmpty(providerNode?.type) || nonEmpty(settings.api),
    ),
    defaultModel,
    defaultPreset: "standard",
  };
}
