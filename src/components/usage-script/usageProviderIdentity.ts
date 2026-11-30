import { Provider } from "@/types";
import { type AppId } from "@/lib/api";
import { isCopilotByok } from "@/config/copilotConfig";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { resolveCodexOfficialIdentity } from "@/utils/providerCapabilities";
import {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
} from "@/utils/codexConfigUtils";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";
import { PROVIDER_TYPES } from "@/config/constants";
import { detectBalanceProvider } from "@/config/balanceProviders";
import { appHas } from "@/config/appSpecs";
function isOfficialSubscriptionProvider(provider: Provider, appId: AppId) {
  if (!appHas(appId, "officialSubscription")) return false;
  if (provider.category === "official") return true;

  const config = provider.settingsConfig as Record<string, any>;
  if (appId === "claude") {
    const baseUrl = config?.env?.ANTHROPIC_BASE_URL;
    return !baseUrl || (typeof baseUrl === "string" && baseUrl.trim() === "");
  }
  if (appId === "codex") {
    const apiKey = config?.auth?.OPENAI_API_KEY;
    const bearerToken =
      typeof config?.config === "string"
        ? extractCodexExperimentalBearerToken(config.config)
        : undefined;
    return (
      !bearerToken &&
      (!apiKey || (typeof apiKey === "string" && apiKey.trim() === ""))
    );
  }
  if (appId === "gemini" || appId === "agy") {
    const env = config?.env || {};
    const apiKey = env.GEMINI_API_KEY;
    const baseUrl = env.GOOGLE_GEMINI_BASE_URL;
    return (
      (!apiKey || (typeof apiKey === "string" && apiKey.trim() === "")) &&
      (!baseUrl || (typeof baseUrl === "string" && baseUrl.trim() === ""))
    );
  }
  // grokbuild 不做配置启发式，只认上方的 category === "official"：官方态判定
  // 在后端是 TOML 解析（grok_config::is_official_live_config），正则无法忠实
  // 镜像（引号键/inline table/非法 TOML 均会误判为官方），误判会让本组件的
  // state 初始化丢弃已保存的非官方脚本。claude/codex/gemini 的启发式建立在
  // 已解析的 JSON 字段上是精确的，不受此限。官方判定以 category 为 SSOT 的
  // 理由见 ProviderCard 中的注释。
  return false;
}
export function usageProviderIdentity(provider: Provider, appId: AppId) {
  const getProviderCredentials = (): {
    apiKey: string | undefined;
    baseUrl: string | undefined;
  } => {
    const trimTrailingSlash = (url: string | undefined) =>
      typeof url === "string" ? url.replace(/\/+$/, "") : url;
    const raw = ((): {
      apiKey: string | undefined;
      baseUrl: string | undefined;
    } => {
      try {
        const config = provider.settingsConfig;
        if (!config) return { apiKey: undefined, baseUrl: undefined };

        // 处理不同应用的配置格式
        if (appId === "claude" || appId === "claude-desktop") {
          // Claude / Claude Desktop: { env: { ANTHROPIC_AUTH_TOKEN | ANTHROPIC_API_KEY, ANTHROPIC_BASE_URL } }
          // Key fallbacks mirror the backend resolver (Provider::resolve_usage_credentials).
          const env = (config as any).env || {};
          return {
            apiKey:
              env.ANTHROPIC_AUTH_TOKEN ||
              env.ANTHROPIC_API_KEY ||
              env.OPENROUTER_API_KEY ||
              env.GOOGLE_API_KEY,
            baseUrl: env.ANTHROPIC_BASE_URL,
          };
        } else if (appId === "codex") {
          // Codex: { auth: { OPENAI_API_KEY }, config: TOML string with base_url }
          const auth = (config as any).auth || {};
          const configToml = (config as any).config || "";
          const apiKey =
            typeof auth.OPENAI_API_KEY === "string" &&
            auth.OPENAI_API_KEY.trim()
              ? auth.OPENAI_API_KEY
              : extractCodexExperimentalBearerToken(configToml);
          return {
            apiKey,
            baseUrl: extractCodexBaseUrl(configToml),
          };
        } else if (appId === "gemini" || appId === "agy") {
          // Gemini: { env: { GEMINI_API_KEY, GOOGLE_GEMINI_BASE_URL } }
          // Key fallback mirrors the backend resolver (Provider::resolve_usage_credentials).
          const env = (config as any).env || {};
          return {
            apiKey: env.GEMINI_API_KEY || env.GOOGLE_API_KEY,
            baseUrl: env.GOOGLE_GEMINI_BASE_URL,
          };
        } else if (appId === "grokbuild") {
          const grokConfig = parseGrokBuildConfig(
            (config as any).config,
            provider.name,
          );
          return {
            apiKey: grokConfig.apiKey,
            baseUrl: grokConfig.baseUrl,
          };
        } else if (appId === "hermes") {
          // Hermes: settingsConfig 顶层扁平（snake_case，对应 config.yaml）
          return {
            apiKey: (config as any).api_key,
            baseUrl: (config as any).base_url,
          };
        } else if (appId === "kimi") {
          // Kimi Code: 凭据在 provider.{base_url, api_key}（snake_case，对应 config.toml）
          const kimiProvider = (config as any).provider || {};
          return {
            apiKey: kimiProvider.api_key,
            baseUrl: kimiProvider.base_url,
          };
        } else if (appHas(appId, "piFamily")) {
          // Pi / Oh My Pi: provider values are camelCase; a model may override baseUrl.
          const root = config as any;
          const firstModel = Array.isArray(root.models)
            ? root.models[0]
            : undefined;
          return {
            apiKey: root.apiKey,
            baseUrl: firstModel?.baseUrl || root.baseUrl,
          };
        } else if (appId === "workbuddy") {
          // WorkBuddy models.json: shared url / apiKey, or the first model's overrides.
          // url is the full chat/completions endpoint, same trim as the backend resolver.
          const root = config as any;
          const firstModel = Array.isArray(root.models)
            ? root.models[0]
            : undefined;
          const url: string | undefined = root.url || firstModel?.url;
          return {
            apiKey: root.apiKey || firstModel?.apiKey,
            baseUrl: url
              ?.replace(/\/+$/, "")
              .replace(/\/chat\/completions$/, ""),
          };
        } else if (appId === "openclaw") {
          // OpenClaw: settingsConfig 顶层扁平（camelCase，对应 openclaw.json）
          return {
            apiKey: (config as any).apiKey,
            baseUrl: (config as any).baseUrl,
          };
        } else if (
          appId === "opencode" ||
          appId === "dsh" ||
          appId === "mcode"
        ) {
          // OpenCode / DeepSeek Harness / MiniMax Code: 凭据嵌在 options.{baseURL, apiKey}。
          const options = (config as any).options || {};
          return {
            apiKey: options.apiKey,
            baseUrl: options.baseURL,
          };
        }
        return { apiKey: undefined, baseUrl: undefined };
      } catch (error) {
        console.error("Failed to extract provider credentials:", error);
        return { apiKey: undefined, baseUrl: undefined };
      }
    })();
    // Trim the trailing slash to mirror the backend resolver
    // (Provider::resolve_usage_credentials), so `{{baseUrl}}/path` never
    // produces a double slash regardless of which path runs the query.
    return { apiKey: raw.apiKey, baseUrl: trimTrailingSlash(raw.baseUrl) };
  };

  const providerCredentials = getProviderCredentials();
  const balanceProvider = detectBalanceProvider(providerCredentials.baseUrl);
  const isBoundCodexOfficial =
    resolveCodexOfficialIdentity(appId, provider) === "managed_account";
  const isOfficialSubscription = isOfficialSubscriptionProvider(
    provider,
    appId,
  );
  // Copilot CLI 官方卡：只有 Copilot Premium 额度一种查询；没设置过时，绑了授权中心账号的卡
  // 默认打开（和卡片上的显示一致）。
  const isCopilotCliOfficial =
    appId === "copilot" && !isCopilotByok(provider.settingsConfig);
  const copilotBoundAccountId = resolveManagedAccountId(
    provider.meta,
    PROVIDER_TYPES.GITHUB_COPILOT,
  );
  // 绑了授权中心账号的 Claude 官方卡：额度按这个号查（同 ProviderCard 的 claudeBoundAccountId）
  const claudeBoundAccountId =
    appId === "claude" && isOfficialSubscription
      ? resolveManagedAccountId(provider.meta, "claude_official")?.trim() ||
        null
      : null;
  // 绑了账号的官方卡没保存过开关时默认开（卡片和托盘同一规则）
  const defaultsToEnabled =
    isBoundCodexOfficial || Boolean(claudeBoundAccountId);
  return {
    providerCredentials,
    balanceProvider,
    isBoundCodexOfficial,
    isOfficialSubscription,
    isCopilotCliOfficial,
    copilotBoundAccountId,
    claudeBoundAccountId,
    defaultsToEnabled,
  };
}
