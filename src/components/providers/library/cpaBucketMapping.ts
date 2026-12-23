import type { AppId } from "@/lib/api";
import type { CpaApiKeyBucket } from "@/lib/api/cpa";
import type { ProviderProtocol } from "@/types";

export function protocolToCpaBucket(
  protocol?: ProviderProtocol,
): CpaApiKeyBucket | null {
  switch (protocol) {
    case "anthropic":
      return "claude";
    case "openai_responses":
      return "codex";
    case "openai_chat":
      return "openai-compatibility";
    case "gemini":
      return "gemini";
    case "vertex":
      return "vertex";
    default:
      return null;
  }
}

export function defaultCpaBucketForApp(appId?: AppId): CpaApiKeyBucket {
  switch (appId) {
    case "claude":
    case "claude-desktop":
      return "claude";
    case "codex":
      return "codex";
    case "gemini":
    case "agy":
      return "gemini";
    case "grokbuild":
      return "xai";
    default:
      return "openai-compatibility";
  }
}

/**
 * Check whether a detected upstream protocol can be used directly by the given
 * Agent without protocol translation. Returns `true` for multi-protocol agents
 * (OpenCode, OpenClaw, Hermes, Pi, etc.) or when protocol matches native wire API.
 */
export function isProtocolCompatibleWithDirectApp(
  appId: AppId,
  protocol: ProviderProtocol,
): boolean {
  switch (appId) {
    case "claude":
    case "claude-desktop":
      return protocol === "anthropic";
    case "codex":
    case "grokbuild":
      return protocol === "openai_responses";
    case "gemini":
    case "agy":
      return protocol === "gemini";
    default:
      return true;
  }
}
