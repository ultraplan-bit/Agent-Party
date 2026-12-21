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
    case "anthropic-messages":
      return "anthropic";
    case "openai_chat":
    case "openai-chat":
    case "openai_completions":
    case "openai-completions":
    case "chat_completions":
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

function uniqueModels(items: Array<string | undefined | null>): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of items) {
    const trimmed = typeof item === "string" ? item.trim() : "";
    if (trimmed && !seen.has(trimmed)) {
      seen.add(trimmed);
      out.push(trimmed);
    }
  }
  return out;
}

function extractTomlModel(configText: string): string {
  const match = configText.match(/^\s*model\s*=\s*["']([^"']+)["']/m);
  return match?.[1]?.trim() ?? "";
}

function extractTomlApiBackend(configText: string): string {
  const match = configText.match(/^\s*api_backend\s*=\s*["']([^"']+)["']/m);
  return match?.[1]?.trim() ?? "";
}

export function inferModelTestProtocolFromHint(
  hint: string,
): ModelConnectivityProtocol {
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
  availableModels: string[];
}

/**
 * 从已保存供应商配置推导模型测试对话框的默认协议、默认模型、可选模型列表与推荐预设。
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
    const availableModels = uniqueModels([
      nonEmpty(env?.ANTHROPIC_MODEL),
      nonEmpty(env?.ANTHROPIC_DEFAULT_SONNET_MODEL),
      nonEmpty(env?.ANTHROPIC_DEFAULT_OPUS_MODEL),
      nonEmpty(env?.ANTHROPIC_DEFAULT_HAIKU_MODEL),
      nonEmpty(env?.ANTHROPIC_DEFAULT_FABLE_MODEL),
      ...(meta?.stackModels ?? []).map((row) => row.model),
    ]);
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "codex") {
    const configText = nonEmpty(settings.config);
    const wire =
      nonEmpty(meta?.apiFormat) || extractCodexWireApi(configText) || "";
    const protocol: ModelConnectivityProtocol = isCodexAnthropicWireApi(wire)
      ? "anthropic"
      : isCodexChatWireApi(wire)
        ? "openai_chat"
        : "openai_responses";
    const defaultModel = extractTomlModel(configText);
    const catalogModels = Array.isArray(settings.catalogModels)
      ? settings.catalogModels
      : [];
    const availableModels = uniqueModels([
      defaultModel,
      ...catalogModels.map((row) => nonEmpty(asRecord(row)?.model)),
    ]);
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset:
        protocol === "anthropic" && meta?.impersonateClaudeCode
          ? "claude_code"
          : protocol === "openai_responses"
            ? "codex_cli"
            : "standard",
      availableModels,
    };
  }

  if (appId === "grokbuild") {
    const configText = nonEmpty(settings.config);
    const formatHint =
      nonEmpty(meta?.apiFormat) || extractTomlApiBackend(configText) || "responses";
    const protocol: ModelConnectivityProtocol = isCodexAnthropicWireApi(
      formatHint,
    )
      ? "anthropic"
      : isCodexChatWireApi(formatHint)
        ? "openai_chat"
        : "openai_responses";
    const defaultModel = extractTomlModel(configText);
    return {
      protocol,
      defaultModel,
      defaultPreset:
        protocol === "anthropic" && meta?.impersonateClaudeCode
          ? "claude_code"
          : protocol === "openai_responses"
            ? "codex_cli"
            : "standard",
      availableModels: uniqueModels([defaultModel]),
    };
  }

  if (appId === "gemini" || appId === "agy") {
    const env = asRecord(settings.env);
    const cfg = asRecord(settings.config);
    const cfgModel = asRecord(cfg?.model);
    const defaultModel =
      nonEmpty(env?.GEMINI_MODEL) ||
      nonEmpty(cfgModel?.name) ||
      nonEmpty(cfg?.model) ||
      "";
    return {
      protocol: "gemini",
      defaultModel,
      defaultPreset: "standard",
      availableModels: uniqueModels([defaultModel]),
    };
  }

  if (appId === "opencode") {
    const pkg = nonEmpty(settings.package) || nonEmpty(settings.npm);
    const protocol = inferModelTestProtocolFromHint(pkg);
    const models = asRecord(settings.models);
    const availableModels = uniqueModels(
      models
        ? Object.entries(models).map(
            ([key, val]) => nonEmpty(asRecord(val)?.modelID) || key,
          )
        : [],
    );
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "mcode" || appId === "dsh") {
    const protocol = inferModelTestProtocolFromHint(nonEmpty(settings.api));
    const models = asRecord(settings.models);
    const availableModels = uniqueModels(
      models
        ? Object.entries(models).map(
            ([key, val]) => nonEmpty(asRecord(val)?.id) || key,
          )
        : [],
    );
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "kimi") {
    const providerNode = asRecord(settings.provider);
    const protocol = inferModelTestProtocolFromHint(
      nonEmpty(providerNode?.type),
    );
    const models = asRecord(settings.models);
    const availableModels = uniqueModels(
      models
        ? Object.entries(models).map(
            ([key, val]) => nonEmpty(asRecord(val)?.model) || key,
          )
        : [],
    );
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "copilot") {
    const providerNode = asRecord(settings.provider);
    const kind = nonEmpty(providerNode?.type);
    const wireApi = nonEmpty(providerNode?.wireApi);
    const protocol: ModelConnectivityProtocol = kind.toLowerCase() === "anthropic"
      ? "anthropic"
      : wireApi.toLowerCase() === "responses"
        ? "openai_responses"
        : inferModelTestProtocolFromHint(kind);
    const models = Array.isArray(settings.models) ? settings.models : [];
    const availableModels = uniqueModels(
      models.map((item) => {
        const rec = asRecord(item);
        return nonEmpty(rec?.wireModel) || nonEmpty(rec?.id);
      }),
    );
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "openclaw" || appId === "pi" || appId === "omp") {
    const protocol = inferModelTestProtocolFromHint(nonEmpty(settings.api));
    const models = Array.isArray(settings.models) ? settings.models : [];
    const availableModels = uniqueModels(
      models.map((item) => nonEmpty(asRecord(item)?.id)),
    );
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  if (appId === "hermes") {
    const protocol = inferModelTestProtocolFromHint(
      nonEmpty(settings.api_mode),
    );
    const models = Array.isArray(settings.models) ? settings.models : [];
    const availableModels = uniqueModels([
      nonEmpty(settings.model),
      ...models.map((item) => nonEmpty(asRecord(item)?.id)),
    ]);
    return {
      protocol,
      defaultModel: availableModels[0] ?? "",
      defaultPreset: "standard",
      availableModels,
    };
  }

  const providerNode = asRecord(settings.provider);
  const models = Array.isArray(settings.models) ? settings.models : [];
  const availableModels = uniqueModels([
    ...models.map((item) => nonEmpty(asRecord(item)?.id)),
    nonEmpty(settings.model),
  ]);
  return {
    protocol: inferModelTestProtocolFromHint(
      nonEmpty(providerNode?.type) || nonEmpty(settings.api),
    ),
    defaultModel: availableModels[0] ?? "",
    defaultPreset: "standard",
    availableModels,
  };
}
