import type { ProviderAuth, ProviderProtocol, UnifiedProvider } from "@/types";

export const PROTOCOL_LABELS: Record<ProviderProtocol, string> = {
  anthropic: "Anthropic",
  openai_responses: "OpenAI Responses",
  openai_chat: "OpenAI Chat",
  gemini: "Gemini",
  bedrock: "Bedrock",
  vertex: "Vertex",
  azure: "Azure",
  mistral: "Mistral",
  official: "Official",
};

export const PROTOCOL_SELECT_OPTIONS: {
  value: ProviderProtocol;
  label: string;
}[] = [
  { value: "anthropic", label: "Anthropic Messages" },
  { value: "openai_responses", label: "OpenAI Responses" },
  { value: "openai_chat", label: "OpenAI Chat Completions" },
  { value: "gemini", label: "Google Gemini" },
  { value: "bedrock", label: "AWS Bedrock" },
  { value: "vertex", label: "Google Vertex AI" },
  { value: "azure", label: "Azure OpenAI" },
  { value: "mistral", label: "Mistral" },
];

export const MANAGED_AUTH_PROVIDERS = [
  { value: "claude_official", label: "Claude Official" },
  { value: "codex_oauth", label: "Codex / ChatGPT OAuth" },
  { value: "github_copilot", label: "GitHub Copilot" },
  { value: "xai_oauth", label: "xAI OAuth" },
  { value: "kimi_oauth", label: "Kimi OAuth" },
  { value: "agy_oauth", label: "Antigravity OAuth" },
  { value: "workbuddy_account", label: "WorkBuddy Account" },
];

export function computeCompatibilityBadges(input: {
  protocol: ProviderProtocol;
  auth: ProviderAuth;
  isFullUrl?: boolean;
  officialApp?: string;
}): string[] {
  const badges: string[] = [];
  const { protocol, auth, isFullUrl, officialApp } = input;
  if (
    protocol === "anthropic" &&
    auth.type === "static_key" &&
    !isFullUrl &&
    !officialApp
  ) {
    badges.push("Claude 直连 / 项目直连");
  }
  if (
    ["anthropic", "openai_chat", "openai_responses", "gemini"].includes(
      protocol,
    ) ||
    (auth.type === "managed_account" &&
      ["codex_oauth", "github_copilot", "xai_oauth"].includes(
        auth.authProvider,
      ))
  ) {
    badges.push("CPA 路由 / 项目聚合");
  }
  if (
    protocol === "openai_responses" &&
    auth.type === "static_key" &&
    !officialApp
  ) {
    badges.push("Codex 直连");
  }
  if (protocol === "gemini" && !officialApp) {
    badges.push("Gemini");
  }
  if (protocol === "bedrock") {
    badges.push("AWS Bedrock");
  }
  if (protocol === "azure") {
    badges.push("Azure OpenAI");
  }
  if (protocol === "vertex") {
    badges.push("Google Vertex");
  }
  if (officialApp) {
    badges.push(`${officialApp} 官方`);
  }
  return badges;
}

export function providerCompatibilityBadges(
  provider: UnifiedProvider,
): string[] {
  return computeCompatibilityBadges({
    protocol: provider.protocol,
    auth: provider.connection.auth,
    isFullUrl: provider.connection.isFullUrl,
    officialApp: provider.connection.officialApp,
  });
}

export function formatAuthBadge(
  auth: ProviderAuth,
  t: (key: string, opts?: Record<string, unknown>) => string,
): string {
  if (auth.type === "static_key") {
    if (auth.authScheme === "api_key") return "API Key";
    if (auth.authScheme === "google_api_key") return "Gemini Key";
    return "Auth Token";
  }
  if (auth.type === "managed_account") {
    const label =
      MANAGED_AUTH_PROVIDERS.find((p) => p.value === auth.authProvider)
        ?.label ?? auth.authProvider;
    return `OAuth · ${label}`;
  }
  return t("providerLibrary.authNativeLogin", { defaultValue: "原生登录" });
}
