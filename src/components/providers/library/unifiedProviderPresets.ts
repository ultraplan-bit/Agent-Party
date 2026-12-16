import {
  providerPresets as claudeProviderPresets,
  type ProviderPreset,
  type TemplateValueConfig,
} from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import {
  PRESET_FAMILIES,
  PRESET_REGION_KEYS,
  type PresetFamilyId,
  type PresetFamilyInfo,
  type PresetPlanKey,
  type PresetRegionKey,
} from "@/config/presetFamilies";
import { PRESET_SEARCH_ALIASES } from "@/config/presetSearchAliases";
import type {
  ProviderAuth,
  ProviderCategory,
  ProviderProtocol,
  UnifiedProvider,
} from "@/types";
import {
  extractCodexBaseUrl,
  extractCodexModelName,
  extractCodexWireApi,
  isCodexChatWireApi,
} from "@/utils/codexConfigUtils";

export type UnifiedPresetGroup =
  | "vendor"
  | "cloud"
  | "local"
  | "gateway"
  | "managed";

export const UNIFIED_PRESET_GROUP_ORDER: readonly UnifiedPresetGroup[] = [
  "vendor",
  "cloud",
  "local",
  "gateway",
  "managed",
];

export interface UnifiedPresetProtocolOption {
  protocol: ProviderProtocol;
  baseUrl: string;
  authScheme?: "bearer" | "api_key" | "google_api_key";
  defaultModel?: string;
  endpointCandidates?: string[];
}

export interface UnifiedProviderPreset {
  id: string;
  name: string;
  nameKey?: string;
  group: UnifiedPresetGroup;
  category: ProviderCategory;
  family?: PresetFamilyId;
  planKey?: PresetPlanKey;
  regionKey?: PresetRegionKey;
  protocol: ProviderProtocol;
  authType: ProviderAuth["type"];
  authScheme?: "bearer" | "api_key" | "google_api_key";
  managedAuthProvider?: string;
  baseUrl: string;
  defaultModel?: string;
  defaultSecretPlaceholder?: string;
  endpointCandidates?: string[];
  websiteUrl?: string;
  apiKeyUrl?: string;
  icon?: string;
  iconColor?: string;
  description?: string;
  templateValues?: Record<string, TemplateValueConfig>;
  protocolOptions?: UnifiedPresetProtocolOption[];
}

export interface UnifiedPresetRowItem {
  key: string;
  family?: PresetFamilyId;
  versions: UnifiedProviderPreset[];
}

export type UnifiedVersionLayout =
  | { kind: "single"; dimension: "plan" | "region" | null }
  | { kind: "grid"; plans: PresetPlanKey[]; regions: PresetRegionKey[] }
  | { kind: "list" };

type Translate = (key: string, options?: Record<string, unknown>) => unknown;

const EXTRA_SEARCH_ALIASES: Record<string, string> = {
  "Anthropic API": "claude anthropic 官方 api key",
  "Google Gemini API": "google gemini aistudio 谷歌",
  NewAPI: "newapi oneapi gateway 中转 聚合 自建 网关 cpa",
};

const SUPPLEMENTAL_PRESETS: UnifiedProviderPreset[] = [
  {
    id: "builtin:anthropic-api",
    name: "Anthropic API",
    group: "vendor",
    category: "cn_official",
    protocol: "anthropic",
    authType: "static_key",
    authScheme: "api_key",
    baseUrl: "https://api.anthropic.com",
    defaultModel: "claude-sonnet-4-6",
    endpointCandidates: ["https://api.anthropic.com"],
    websiteUrl: "https://console.anthropic.com",
    apiKeyUrl: "https://console.anthropic.com/settings/keys",
    icon: "anthropic",
    iconColor: "#D4915D",
    description: "Anthropic 官方 API Key 直连",
  },
  {
    id: "builtin:google-gemini-api",
    name: "Google Gemini API",
    group: "vendor",
    category: "cn_official",
    protocol: "gemini",
    authType: "static_key",
    authScheme: "google_api_key",
    baseUrl: "https://generativelanguage.googleapis.com",
    defaultModel: "gemini-2.5-pro",
    endpointCandidates: ["https://generativelanguage.googleapis.com"],
    websiteUrl: "https://aistudio.google.com",
    apiKeyUrl: "https://aistudio.google.com/apikey",
    icon: "gemini",
    iconColor: "#4285F4",
    description: "Google AI Studio Gemini API Key",
  },
  {
    id: "builtin:azure-openai",
    name: "Azure OpenAI",
    group: "cloud",
    category: "cloud_provider",
    protocol: "azure",
    authType: "static_key",
    authScheme: "api_key",
    baseUrl: "https://${AZURE_RESOURCE_NAME}.openai.azure.com/openai",
    defaultModel: "gpt-5.6-sol",
    websiteUrl: "https://portal.azure.com",
    icon: "azure",
    iconColor: "#0078D4",
    templateValues: {
      AZURE_RESOURCE_NAME: {
        label: "Azure Resource Name",
        placeholder: "my-openai-resource",
        editorValue: "",
      },
    },
    protocolOptions: [
      {
        protocol: "azure",
        baseUrl: "https://${AZURE_RESOURCE_NAME}.openai.azure.com/openai",
        authScheme: "api_key",
        defaultModel: "gpt-5.6-sol",
      },
      {
        protocol: "openai_responses",
        baseUrl: "https://${AZURE_RESOURCE_NAME}.openai.azure.com/openai/v1",
        authScheme: "api_key",
        defaultModel: "gpt-5.6-sol",
      },
    ],
  },
  {
    id: "builtin:newapi",
    name: "NewAPI",
    group: "gateway",
    category: "aggregator",
    protocol: "anthropic",
    authType: "static_key",
    authScheme: "bearer",
    baseUrl: "",
    websiteUrl: "https://www.newapi.pro",
    icon: "newapi",
    iconColor: "#00A67E",
    description: "自部署或团队聚合 API 网关（支持多协议）",
    protocolOptions: [
      { protocol: "anthropic", baseUrl: "", authScheme: "bearer" },
      { protocol: "openai_responses", baseUrl: "", authScheme: "bearer" },
      { protocol: "openai_chat", baseUrl: "", authScheme: "bearer" },
      { protocol: "gemini", baseUrl: "", authScheme: "google_api_key" },
    ],
  },
];

function slugify(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function readEnv(preset: ProviderPreset): Record<string, string> {
  const cfg = preset.settingsConfig as
    | { env?: Record<string, unknown> }
    | undefined;
  const raw = cfg?.env ?? {};
  const result: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw)) {
    if (typeof v === "string") result[k] = v;
  }
  return result;
}

function mapClaudePresetProtocol(
  preset: ProviderPreset,
  env: Record<string, string>,
): ProviderProtocol {
  if (env.CLAUDE_CODE_USE_BEDROCK === "1" || preset.family === "aws-bedrock") {
    return "bedrock";
  }
  switch (preset.apiFormat) {
    case "openai_chat":
      return "openai_chat";
    case "openai_responses":
      return "openai_responses";
    case "gemini_native":
      return "gemini";
    default:
      return "anthropic";
  }
}

function mapClaudePresetGroup(
  preset: ProviderPreset,
): UnifiedPresetGroup | null {
  if (preset.hidden) return null;
  if (preset.category === "official") return null;
  if (preset.requiresOAuth || preset.providerType) return "managed";
  switch (preset.category) {
    case "cn_official":
      return "vendor";
    case "cloud_provider":
      return "cloud";
    case "local":
      return "local";
    default:
      return null;
  }
}

function buildCodexEndpointMap(): Map<string, UnifiedPresetProtocolOption> {
  const map = new Map<string, UnifiedPresetProtocolOption>();
  for (const preset of codexProviderPresets) {
    if (preset.category === "official" || preset.category === "third_party") {
      continue;
    }
    const baseUrl = extractCodexBaseUrl(preset.config)?.trim();
    if (!baseUrl) continue;
    const wireApi = extractCodexWireApi(preset.config);
    const protocol: ProviderProtocol =
      preset.apiFormat === "openai_chat" || isCodexChatWireApi(wireApi)
        ? "openai_chat"
        : "openai_responses";
    const defaultModel =
      extractCodexModelName(preset.config)?.trim() || undefined;
    map.set(preset.name.trim().toLowerCase(), {
      protocol,
      baseUrl,
      authScheme: "bearer",
      defaultModel,
      endpointCandidates: preset.endpointCandidates,
    });
  }
  return map;
}

function buildUnifiedProviderPresets(): UnifiedProviderPreset[] {
  const codexEndpoints = buildCodexEndpointMap();
  const derived: UnifiedProviderPreset[] = [];
  const seenIds = new Set<string>(SUPPLEMENTAL_PRESETS.map((p) => p.id));

  for (const preset of claudeProviderPresets) {
    const group = mapClaudePresetGroup(preset);
    if (!group) continue;

    const env = readEnv(preset);
    const protocol = mapClaudePresetProtocol(preset, env);
    const authType: ProviderAuth["type"] =
      group === "managed" ? "managed_account" : "static_key";
    const authScheme: "bearer" | "api_key" | "google_api_key" =
      protocol === "gemini"
        ? "google_api_key"
        : preset.apiKeyField === "ANTHROPIC_API_KEY"
          ? "api_key"
          : "bearer";

    let baseUrl =
      env.ANTHROPIC_BASE_URL ?? preset.endpointCandidates?.[0] ?? "";
    const defaultModel = env.ANTHROPIC_MODEL || undefined;
    const defaultSecretPlaceholder =
      group === "local"
        ? env.ANTHROPIC_AUTH_TOKEN || env.ANTHROPIC_API_KEY || "ollama"
        : undefined;

    // OpenAI API prefers /v1 for direct Codex + CPA compatibility.
    const codexAlt = codexEndpoints.get(preset.name.trim().toLowerCase());
    if (preset.name === "OpenAI API" && codexAlt?.baseUrl) {
      baseUrl = codexAlt.baseUrl;
    }

    const protocolOptions: UnifiedPresetProtocolOption[] = [];
    if (
      authType === "static_key" &&
      codexAlt &&
      codexAlt.protocol !== protocol
    ) {
      protocolOptions.push(
        {
          protocol,
          baseUrl,
          authScheme,
          defaultModel,
          endpointCandidates: preset.endpointCandidates,
        },
        codexAlt,
      );
    }

    const baseId = `preset:${slugify(preset.name) || derived.length}`;
    let id = baseId;
    let suffix = 2;
    while (seenIds.has(id)) {
      id = `${baseId}-${suffix++}`;
    }
    seenIds.add(id);

    derived.push({
      id,
      name: preset.name,
      nameKey: preset.nameKey,
      group,
      category:
        group === "managed" ? "official" : (preset.category ?? "third_party"),
      family: preset.family,
      planKey: preset.planKey,
      regionKey: preset.regionKey,
      protocol,
      authType,
      authScheme,
      managedAuthProvider: preset.providerType,
      baseUrl,
      defaultModel,
      defaultSecretPlaceholder,
      endpointCandidates: preset.endpointCandidates,
      websiteUrl: preset.websiteUrl,
      apiKeyUrl: preset.apiKeyUrl,
      icon: preset.icon,
      iconColor: preset.iconColor,
      templateValues: preset.templateValues,
      protocolOptions: protocolOptions.length > 1 ? protocolOptions : undefined,
    });
  }

  return [...SUPPLEMENTAL_PRESETS, ...derived];
}

export const UNIFIED_PROVIDER_PRESETS: UnifiedProviderPreset[] =
  buildUnifiedProviderPresets();

export const QUICK_START_PRESET_IDS: readonly string[] = [
  "builtin:anthropic-api",
  "preset:openai-api",
  "builtin:google-gemini-api",
  "preset:deepseek",
  "preset:kimi",
  "preset:zhipu-glm",
  "preset:ollama",
  "builtin:newapi",
];

/**
 * Built-in native-login official seeds (Claude Official / OpenAI Official / etc.)
 * belong to per-Agent native login switching rather than the reusable Provider Library.
 */
export function isBuiltInNativeOfficialProvider(
  provider: UnifiedProvider,
): boolean {
  return (
    provider.protocol === "official" &&
    provider.connection.auth.type === "native_login" &&
    Boolean(provider.connection.officialApp)
  );
}

export function applyTemplateValues(
  template: string,
  values: Record<string, string>,
): string {
  return template.replace(/\$\{([A-Z0-9_]+)\}/g, (match, key: string) => {
    const replacement = values[key]?.trim();
    return replacement ? replacement : match;
  });
}

export function hasUnresolvedTemplateVars(value: string): boolean {
  return /\$\{[A-Z0-9_]+\}/.test(value);
}

export function unifiedPresetDomain(preset: UnifiedProviderPreset): string {
  const url = preset.websiteUrl || preset.baseUrl;
  if (!url || hasUnresolvedTemplateVars(url)) return "";
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}

const DOMAIN_PREFIXES =
  /^(www|api|platform|open|console|cloud|dashboard|app)\./;
const DOMAIN_SUFFIXES =
  /(\.(com|cn|ai|io|net|org|dev|app|top|xyz|cc|co|me|tech|site|pro|vip|us|hk|jp))+$/;

function domainBody(domain: string): string {
  return domain.replace(DOMAIN_PREFIXES, "").replace(DOMAIN_SUFFIXES, "");
}

export function unifiedPresetDisplayName(
  preset: UnifiedProviderPreset,
  t: Translate,
): string {
  return preset.nameKey ? String(t(preset.nameKey)) : preset.name;
}

export function unifiedFamilyDisplayName(
  family: PresetFamilyId,
  t: Translate,
): string {
  const info: PresetFamilyInfo = PRESET_FAMILIES[family];
  return info.nameKey ? String(t(info.nameKey)) : info.name;
}

export function unifiedPresetRowName(
  row: UnifiedPresetRowItem,
  t: Translate,
): string {
  return row.family
    ? unifiedFamilyDisplayName(row.family, t)
    : unifiedPresetDisplayName(row.versions[0], t);
}

export function unifiedVersionLabel(
  preset: UnifiedProviderPreset,
  t: Translate,
): string {
  const parts = [
    preset.planKey ? String(t(`providerPreset.plan.${preset.planKey}`)) : "",
    preset.regionKey
      ? String(t(`providerPreset.region.${preset.regionKey}`))
      : "",
  ].filter(Boolean);
  if (parts.length > 0) return parts.join(" · ");
  return unifiedPresetDomain(preset) || unifiedPresetDisplayName(preset, t);
}

export function unifiedVersionShortLabel(
  preset: UnifiedProviderPreset,
  dimension: "plan" | "region" | null,
  t: Translate,
): string {
  if (dimension === "plan" && preset.planKey) {
    return String(t(`providerPreset.plan.${preset.planKey}`));
  }
  if (dimension === "region" && preset.regionKey) {
    return String(t(`providerPreset.region.${preset.regionKey}`));
  }
  return unifiedVersionLabel(preset, t);
}

function distinct<T>(values: T[]): T[] {
  return values.filter((value, index) => values.indexOf(value) === index);
}

export function unifiedVersionLayout(
  versions: UnifiedProviderPreset[],
): UnifiedVersionLayout {
  const planOf = versions.map((item) => item.planKey);
  const regionOf = versions.map((item) => item.regionKey);
  const plans = distinct(planOf);
  const regions = distinct(regionOf);
  const unique = (values: unknown[]) =>
    distinct(values).length === versions.length;

  if (plans.length > 1 && regions.length > 1) {
    const complete =
      !plans.includes(undefined) &&
      !regions.includes(undefined) &&
      plans.length * regions.length === versions.length &&
      unique(planOf.map((plan, i) => `${plan}|${regionOf[i]}`));
    if (!complete) return { kind: "list" };
    return {
      kind: "grid",
      plans: plans as PresetPlanKey[],
      regions: [...(regions as PresetRegionKey[])].sort(
        (a, b) => PRESET_REGION_KEYS.indexOf(a) - PRESET_REGION_KEYS.indexOf(b),
      ),
    };
  }
  if (plans.length > 1) {
    return !plans.includes(undefined) && unique(planOf)
      ? { kind: "single", dimension: "plan" }
      : { kind: "list" };
  }
  if (regions.length > 1) {
    return !regions.includes(undefined) && unique(regionOf)
      ? { kind: "single", dimension: "region" }
      : { kind: "list" };
  }
  return unique(versions.map((item) => unifiedPresetDomain(item)))
    ? { kind: "single", dimension: null }
    : { kind: "list" };
}

function sortFamilyVersions(
  family: PresetFamilyId,
  versions: UnifiedProviderPreset[],
): UnifiedProviderPreset[] {
  const listed: readonly string[] =
    (PRESET_FAMILIES[family] as PresetFamilyInfo).planOrder ?? [];
  const plans: string[] = [...listed];
  for (const item of versions) {
    if (item.planKey && !plans.includes(item.planKey)) {
      plans.push(item.planKey);
    }
  }
  const planRank = (item: UnifiedProviderPreset) =>
    item.planKey ? plans.indexOf(item.planKey) : plans.length;
  const regionRank = (item: UnifiedProviderPreset) =>
    item.regionKey ? PRESET_REGION_KEYS.indexOf(item.regionKey) : -1;
  return [...versions].sort(
    (a, b) => planRank(a) - planRank(b) || regionRank(a) - regionRank(b),
  );
}

export function groupUnifiedPresets(
  presets: UnifiedProviderPreset[],
): UnifiedPresetRowItem[] {
  const byFamily = new Map<PresetFamilyId, UnifiedProviderPreset[]>();
  for (const preset of presets) {
    if (preset.family) {
      byFamily.set(preset.family, [
        ...(byFamily.get(preset.family) ?? []),
        preset,
      ]);
    }
  }
  const rows: UnifiedPresetRowItem[] = [];
  const done = new Set<PresetFamilyId>();
  for (const preset of presets) {
    const family = preset.family;
    const versions = family ? byFamily.get(family) : undefined;
    if (family && versions && versions.length > 1) {
      if (done.has(family)) continue;
      done.add(family);
      rows.push({
        key: `family:${family}`,
        family,
        versions: sortFamilyVersions(family, versions),
      });
    } else {
      rows.push({ key: preset.id, versions: [preset] });
    }
  }
  return rows;
}

export function unifiedFamilyVersions(
  preset: UnifiedProviderPreset,
  allPresets: UnifiedProviderPreset[] = UNIFIED_PROVIDER_PRESETS,
): UnifiedProviderPreset[] {
  if (!preset.family) return [preset];
  const same = allPresets.filter((item) => item.family === preset.family);
  return same.length > 1 ? sortFamilyVersions(preset.family, same) : [preset];
}

function fieldsMatch(
  query: string,
  texts: string[],
  domains: string[] = [],
): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  const haystack = texts.join(" ").toLowerCase();
  const hosts = domains.filter(Boolean).map((d) => d.toLowerCase());
  return needle
    .split(/\s+/)
    .every(
      (part) =>
        part.length > 0 &&
        (haystack.includes(part) ||
          (part.includes(".") && hosts.some((host) => host.includes(part)))),
    );
}

function presetAliases(preset: UnifiedProviderPreset): string {
  return [
    PRESET_SEARCH_ALIASES[preset.name] ?? "",
    EXTRA_SEARCH_ALIASES[preset.name] ?? "",
  ]
    .filter(Boolean)
    .join(" ");
}

export function matchUnifiedPresetRow(
  row: UnifiedPresetRowItem,
  query: string,
  t: Translate,
): { versions: number[] } | null {
  if (!query.trim()) return { versions: [] };
  const first = row.versions[0];
  const mainDomain = unifiedPresetDomain(first);
  if (
    row.family &&
    fieldsMatch(
      query,
      [unifiedFamilyDisplayName(row.family, t), domainBody(mainDomain)],
      [mainDomain],
    )
  ) {
    return { versions: [] };
  }
  const hits: number[] = [];
  row.versions.forEach((preset, idx) => {
    const domain = unifiedPresetDomain(preset);
    if (
      fieldsMatch(
        query,
        [
          unifiedPresetDisplayName(preset, t),
          preset.name,
          unifiedVersionLabel(preset, t),
          preset.description ?? "",
          preset.protocol,
          domainBody(domain),
          presetAliases(preset),
        ],
        [domain],
      )
    ) {
      hits.push(idx);
    }
  });
  return hits.length > 0 ? { versions: hits } : null;
}

const collator = new Intl.Collator(["zh-Hans-u-co-pinyin", "en"], {
  sensitivity: "base",
  numeric: true,
});
const PINYIN_LETTERS = "abcdefghjklmnopqrstwxyz";
const PINYIN_BOUNDARIES = "阿八嚓哒妸发旮哈讥咔垃痳拏噢妑七呥扨它穵夕丫帀";
const HAN = /[㐀-鿿]/;

function sortKey(name: string): string {
  const first = name.charAt(0);
  if (!HAN.test(first)) return name.toLowerCase();
  let letter = "z";
  for (let i = PINYIN_BOUNDARIES.length - 1; i >= 0; i -= 1) {
    if (collator.compare(PINYIN_BOUNDARIES[i], first) <= 0) {
      letter = PINYIN_LETTERS[i];
      break;
    }
  }
  return `${letter}${name}`;
}

export function sortUnifiedPresetRows<T extends { row: UnifiedPresetRowItem }>(
  items: T[],
  t: Translate,
): T[] {
  return items
    .map((item) => ({ item, key: sortKey(unifiedPresetRowName(item.row, t)) }))
    .sort((a, b) => collator.compare(a.key, b.key))
    .map(({ item }) => item);
}

function collectCandidateUrls(preset: UnifiedProviderPreset): string[] {
  const urls: string[] = [];
  const push = (raw?: string) => {
    if (raw && raw.startsWith("http") && !hasUnresolvedTemplateVars(raw)) {
      urls.push(raw.trim().replace(/\/+$/, "").toLowerCase());
    }
  };
  push(preset.baseUrl);
  preset.endpointCandidates?.forEach(push);
  preset.protocolOptions?.forEach((opt) => {
    push(opt.baseUrl);
    opt.endpointCandidates?.forEach(push);
  });
  push(preset.websiteUrl);
  return urls;
}

function extractHost(url: string): string | null {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return null;
  }
}

export function matchUnifiedPresetByCredentials(
  creds: {
    baseUrl?: string;
    apiKey?: string;
    protocol?: ProviderProtocol;
  },
  presets: UnifiedProviderPreset[] = UNIFIED_PROVIDER_PRESETS,
): UnifiedProviderPreset | null {
  const targetUrl = creds.baseUrl?.trim().replace(/\/+$/, "").toLowerCase();
  const targetHost = targetUrl ? extractHost(targetUrl) : null;
  const staticPresets = presets.filter((p) => p.authType === "static_key");

  if (targetHost) {
    // 1. Exact or path-prefix URL match
    for (const preset of staticPresets) {
      for (const candidate of collectCandidateUrls(preset)) {
        if (
          candidate === targetUrl ||
          (targetUrl && targetUrl.startsWith(candidate)) ||
          (targetUrl && candidate.startsWith(targetUrl))
        ) {
          return preset;
        }
      }
    }
    // 2. Hostname match
    for (const preset of staticPresets) {
      for (const candidate of collectCandidateUrls(preset)) {
        const host = extractHost(candidate);
        if (
          host &&
          (host === targetHost ||
            targetHost.endsWith(`.${host}`) ||
            host.endsWith(`.${targetHost}`))
        ) {
          return preset;
        }
      }
    }
    // 3. Special template host hints (Azure / Bedrock / Cloudflare)
    if (targetHost.endsWith(".openai.azure.com")) {
      return presets.find((p) => p.id === "builtin:azure-openai") ?? null;
    }
    if (targetHost.endsWith(".services.ai.azure.com")) {
      return presets.find((p) => p.name === "Microsoft Foundry") ?? null;
    }
    if (
      targetHost.startsWith("bedrock-runtime.") &&
      targetHost.endsWith(".amazonaws.com")
    ) {
      return presets.find((p) => p.name === "AWS Bedrock (API Key)") ?? null;
    }
    if (targetHost === "gateway.ai.cloudflare.com") {
      return presets.find((p) => p.name === "Cloudflare AI Gateway") ?? null;
    }
  }

  // 4. Key prefix fallback
  const key = creds.apiKey?.trim() ?? "";
  if (key.startsWith("sk-ant-")) {
    return presets.find((p) => p.id === "builtin:anthropic-api") ?? null;
  }
  if (key.startsWith("AIza")) {
    return presets.find((p) => p.id === "builtin:google-gemini-api") ?? null;
  }
  if (key.startsWith("sk-proj-")) {
    return presets.find((p) => p.name === "OpenAI API") ?? null;
  }
  if (creds.protocol === "gemini" && !targetHost) {
    return presets.find((p) => p.id === "builtin:google-gemini-api") ?? null;
  }

  return null;
}
