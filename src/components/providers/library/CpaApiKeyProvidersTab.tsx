import { useEffect, useMemo, useState } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ClipboardPaste,
  Cloud,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  Laptop,
  Loader2,
  Lock,
  Plus,
  RefreshCw,
  Save,
  Server,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  XCircle,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { HelpTip } from "@/components/ui/help-tip";
import { Input, fieldClass } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import {
  CPA_API_KEY_BUCKETS,
  type CpaApiKeyBucket,
  type CpaApiKeyEntry,
  type CpaApiKeyGroup,
  type CpaApiKeyModel,
  type CpaClaudeCloakConfig,
  type SaveCpaApiKeyGroupInput,
} from "@/lib/api/cpa";
import {
  KNOWN_THINKING_LEVELS,
  buildThinkingConfigWithLevels,
  extractThinkingLevels,
  normalizeChannelModelName,
  removeThinkingLevelsConfig,
  supportsInferenceProbe,
  supportsModelDiscovery,
  testCpaChannelConnectivity,
  type ChannelConnectivityProbeMode,
  type ChannelConnectivityTestResult,
  type DiscoveredChannelModel,
  type ThinkingLevel,
} from "@/lib/cpa/channelDiscovery";
import {
  useCpaApiKeyGroups,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
  useDeleteCpaApiKeyGroup,
  useSaveCpaApiKeyGroup,
  useToggleCpaApiKeyGroup,
} from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import type { ProviderProtocol, UnifiedProvider } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import {
  looksLikeSmartPasteSnippet,
  parseUnifiedProviderPaste,
  type ParsedUnifiedPaste,
} from "./unifiedSmartPaste";
import { protocolToCpaBucket } from "./cpaBucketMapping";
import {
  UNIFIED_PROVIDER_PRESETS,
  unifiedPresetDisplayName,
  type UnifiedProviderPreset,
} from "./unifiedProviderPresets";
import { CpaModelDiscoveryPanel } from "./CpaModelDiscoveryPanel";

type StatusFilter = "all" | "enabled" | "disabled";
type BucketFilter = "all" | CpaApiKeyBucket;
type CoolingSelectValue = "inherit" | "enable" | "disable";

interface KeyRowDraft {
  id: string;
  apiKey: string;
  weight: string;
  proxyUrl: string;
  revealed: boolean;
  extra?: Record<string, unknown>;
}

interface ModelRowDraft {
  id: string;
  name: string;
  alias: string;
  forceMapping: boolean;
  inputModalitiesText: string;
  outputModalitiesText: string;
  thinking: Record<string, unknown> | null;
  extra?: Record<string, unknown>;
}

interface HeaderRowDraft {
  id: string;
  key: string;
  value: string;
}

const BUCKET_LABELS: Record<string, string> = {
  claude: "Claude (Anthropic)",
  codex: "Codex (OpenAI Responses)",
  "openai-compatibility": "OpenAI Compatible",
  gemini: "Gemini",
  vertex: "Vertex AI",
  xai: "xAI (Grok)",
  interactions: "Gemini Interactions",
  meta: "Meta AI",
};

const BUCKET_SHORT_LABELS: Record<string, string> = {
  claude: "Claude",
  codex: "Codex",
  "openai-compatibility": "OpenAI 兼容",
  gemini: "Gemini",
  vertex: "Vertex",
  xai: "xAI",
  interactions: "Interactions",
  meta: "Meta",
};

let draftRowCounter = 0;
function nextDraftId(prefix: string): string {
  draftRowCounter += 1;
  return `${prefix}-${draftRowCounter}`;
}

function isStandardBucket(bucket: string): bucket is CpaApiKeyBucket {
  return (CPA_API_KEY_BUCKETS as readonly string[]).includes(bucket);
}

function groupSelectionKey(
  group: Pick<CpaApiKeyGroup, "bucket" | "index" | "name">,
): string {
  return `${group.bucket}::${group.index}::${group.name ?? ""}`;
}

function compactHost(url?: string | null): string {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    return parsed.port ? `${parsed.hostname}:${parsed.port}` : parsed.hostname;
  } catch {
    return url;
  }
}

function maskSecretValue(secret: string): string {
  const trimmed = secret.trim();
  if (!trimmed) return "";
  if (trimmed.length <= 10) return "••••••••";
  return `${trimmed.slice(0, 6)}••••••${trimmed.slice(-4)}`;
}

function isValidHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return (
      ["http:", "https:"].includes(parsed.protocol) &&
      !parsed.username &&
      !parsed.password &&
      !parsed.search &&
      !parsed.hash
    );
  } catch {
    return false;
  }
}

function bucketToUnifiedProtocol(bucket: string): ProviderProtocol {
  switch (bucket) {
    case "claude":
      return "anthropic";
    case "codex":
      return "openai_responses";
    case "openai-compatibility":
      return "openai_chat";
    case "gemini":
      return "gemini";
    case "vertex":
      return "vertex";
    default:
      return "openai_chat";
  }
}

function bucketToAuthScheme(
  bucket: string,
): "bearer" | "api_key" | "google_api_key" {
  switch (bucket) {
    case "gemini":
      return "google_api_key";
    case "claude":
      return "bearer";
    default:
      return "api_key";
  }
}

function buildImportDraftFromCpaGroup(
  group: CpaApiKeyGroup,
): ParsedUnifiedPaste {
  const protocol = bucketToUnifiedProtocol(group.bucket);
  const authScheme = bucketToAuthScheme(group.bucket);
  const firstKey = group.keys.find((k) => k.apiKey.trim())?.apiKey.trim();
  const firstModel = group.models.find((m) => m.name.trim())?.name.trim();
  const detectedFields: ParsedUnifiedPaste["detectedFields"] = ["protocol"];
  if (group.name?.trim()) detectedFields.push("name");
  if (group.baseUrl?.trim()) detectedFields.push("baseUrl");
  if (firstKey) detectedFields.push("apiKey", "authScheme");
  if (firstModel) detectedFields.push("model");
  return {
    name: group.name?.trim() || undefined,
    protocol,
    authScheme,
    baseUrl: group.baseUrl?.trim() || undefined,
    extraUrls: [],
    apiKey: firstKey,
    model: firstModel,
    detectedFields,
  };
}

function buildInitialKeys(group: CpaApiKeyGroup | null): KeyRowDraft[] {
  if (!group || group.keys.length === 0) {
    return [
      {
        id: nextDraftId("key"),
        apiKey: "",
        weight: "",
        proxyUrl: "",
        revealed: false,
      },
    ];
  }
  return group.keys.map((entry) => ({
    id: nextDraftId("key"),
    apiKey: entry.apiKey ?? "",
    weight: entry.weight != null ? String(entry.weight) : "",
    proxyUrl: entry.proxyUrl ?? "",
    revealed: false,
    extra: entry.extra,
  }));
}

function parseCommaOrLineList(raw: string): string[] {
  return raw
    .split(/[\n,]+/)
    .map((s) => s.trim())
    .filter(Boolean);
}

function excludedPlaceholderForBucket(bucket: CpaApiKeyBucket): string {
  switch (bucket) {
    case "claude":
      return "claude-3-5-haiku*\n*-legacy";
    case "codex":
      return "gpt-4o-mini*\no1-preview*";
    case "xai":
      return "grok-2*\n*-vision-beta";
    case "gemini":
    case "vertex":
    case "interactions":
      return "gemini-1.5-*\n*-exp";
    default:
      return "model-name-1\n*-legacy";
  }
}

function modelNamePlaceholderForBucket(bucket: CpaApiKeyBucket): string {
  switch (bucket) {
    case "claude":
      return "例如 claude-sonnet-4-6";
    case "codex":
      return "例如 gpt-5.3-codex";
    case "xai":
      return "例如 grok-3";
    case "gemini":
    case "interactions":
    case "vertex":
      return "例如 gemini-2.5-pro";
    case "openai-compatibility":
      return "例如 deepseek-chat 或 gpt-4.1";
    default:
      return "上游模型名（name）";
  }
}

function buildInitialModels(group: CpaApiKeyGroup | null): ModelRowDraft[] {
  if (!group || group.models.length === 0) return [];
  const isOpenAiCompat = group.bucket === "openai-compatibility";
  return group.models.map((item) => {
    const rawName = item.name ?? "";
    const rawAlias = item.alias ?? "";
    const normalizedAlias =
      isOpenAiCompat && rawAlias.trim() === rawName.trim() ? "" : rawAlias;
    return {
      id: nextDraftId("model"),
      name: rawName,
      alias: normalizedAlias,
      forceMapping: Boolean(item.forceMapping),
      inputModalitiesText: (item.inputModalities ?? []).join(", "),
      outputModalitiesText: (item.outputModalities ?? []).join(", "),
      thinking:
        item.thinking && typeof item.thinking === "object"
          ? { ...item.thinking }
          : null,
      extra: item.extra,
    };
  });
}

function buildInitialHeaders(group: CpaApiKeyGroup | null): HeaderRowDraft[] {
  if (!group || !group.headers) return [];
  return Object.entries(group.headers).map(([key, value]) => ({
    id: nextDraftId("hdr"),
    key,
    value,
  }));
}

function coolingToSelect(val?: boolean | null): CoolingSelectValue {
  if (val === true) return "disable";
  if (val === false) return "enable";
  return "inherit";
}

function selectToCooling(val: CoolingSelectValue): boolean | null {
  if (val === "disable") return true;
  if (val === "enable") return false;
  return null;
}

function CpaApManagedGroupDetail({
  group,
  localProvider,
  onJumpToLocalProvider,
  onBackMobile,
}: {
  group: CpaApiKeyGroup;
  localProvider: UnifiedProvider | null;
  onJumpToLocalProvider?: (providerId: string) => void;
  onBackMobile: () => void;
}) {
  const { t } = useTranslation();
  const [revealedKeys, setRevealedKeys] = useState<Record<number, boolean>>({});
  const headerEntries = Object.entries(group.headers ?? {});

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto scroll-stable px-5 pb-8 pt-4 lg:px-6">
      <div className="mx-auto w-full max-w-3xl space-y-4">
        <div className="lg:hidden">
          <Button
            type="button"
            size="compact"
            variant="quiet"
            onClick={onBackMobile}
          >
            <ChevronLeft className="h-4 w-4" aria-hidden="true" />
            {t("providerLibrary.backToList", { defaultValue: "返回列表" })}
          </Button>
        </div>

        {/* Read-only AP managed notice */}
        <div className="flex flex-wrap items-start justify-between gap-3 rounded-panel border border-action-border/60 bg-action-soft/35 p-4">
          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <Lock
                className="h-4 w-4 shrink-0 text-action-text"
                aria-hidden="true"
              />
              <h2 className="truncate text-base font-semibold text-fg-1">
                {localProvider?.name ?? group.name ?? group.bucket}
              </h2>
              <Badge variant="secondary" className="text-badge">
                {t("providerLibrary.cpaTab.apManagedBadge", {
                  defaultValue: "AP 托管（只读）",
                })}
              </Badge>
              <Badge variant="outline" className="text-badge">
                {BUCKET_LABELS[group.bucket] ?? group.bucket}
              </Badge>
            </div>
            <p className="text-caption leading-relaxed text-fg-2">
              {t("providerLibrary.cpaTab.apManagedHint", {
                groupName: group.name ?? "",
                defaultValue: `该分组（${group.name ?? ""}）由 Agent Party 本地供应商库单向热同步生成。请前往「我的供应商」修改，保存后会自动同步至 CPA。`,
              })}
            </p>
          </div>
          {localProvider && onJumpToLocalProvider && (
            <Button
              type="button"
              size="sm"
              onClick={() => onJumpToLocalProvider(localProvider.id)}
            >
              <ArrowUpRight className="h-4 w-4" aria-hidden="true" />
              {t("providerLibrary.cpaTab.editInLocalLibrary", {
                defaultValue: "前往本地编辑",
              })}
            </Button>
          )}
        </div>

        {/* Effective runtime configuration summary */}
        <div className={cn("space-y-4 p-5", SURFACE_CARD_CLASS)}>
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <div className="text-caption text-fg-3">
                {t("providerLibrary.cpaTab.groupName", {
                  defaultValue: "CPA 分组名称",
                })}
              </div>
              <div className="mt-0.5 font-mono text-body text-fg-1">
                {group.name || "—"}
              </div>
            </div>
            <div>
              <div className="text-caption text-fg-3">Base URL</div>
              <div className="mt-0.5 break-all font-mono text-body text-fg-1">
                {group.baseUrl ||
                  t("providerLibrary.cpaTab.officialDefaultUrl", {
                    defaultValue: "默认官方地址",
                  })}
              </div>
            </div>
            <div>
              <div className="text-caption text-fg-3">Prefix</div>
              <div className="mt-0.5 font-mono text-body text-fg-1">
                {group.prefix || "—"}
              </div>
            </div>
            <div>
              <div className="text-caption text-fg-3">
                {t("providerLibrary.cpaTab.routingSummary", {
                  defaultValue: "优先级 / 重试 / 冷却",
                })}
              </div>
              <div className="mt-0.5 text-body text-fg-1">
                {`priority=${group.priority ?? "默认"} · retry=${group.requestRetry ?? "继承"} · cooling=${
                  group.disableCooling === true
                    ? "禁用"
                    : group.disableCooling === false
                      ? "启用"
                      : "继承"
                }`}
              </div>
            </div>
          </div>

          {group.proxyUrl && (
            <div>
              <div className="text-caption text-fg-3">Proxy URL</div>
              <div className="mt-0.5 font-mono text-caption text-fg-1">
                {group.proxyUrl}
              </div>
            </div>
          )}

          {/* Keys */}
          <div className="space-y-1.5 border-t border-border pt-3">
            <div className="text-caption font-medium text-fg-2">
              {t("providerLibrary.cpaTab.apiKeysCount", {
                count: group.keys.length,
                defaultValue: `API Keys (${group.keys.length})`,
              })}
            </div>
            <div className="space-y-1.5">
              {group.keys.map((entry, idx) => {
                const revealed = Boolean(revealedKeys[idx]);
                return (
                  <div
                    key={idx}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-border bg-subtle/50 px-3 py-1.5"
                  >
                    <span className="font-mono text-caption text-fg-1">
                      {revealed ? entry.apiKey : maskSecretValue(entry.apiKey)}
                    </span>
                    <div className="flex items-center gap-2">
                      {entry.weight != null && (
                        <Badge variant="outline" className="text-badge">
                          weight: {entry.weight}
                        </Badge>
                      )}
                      {entry.proxyUrl && (
                        <Badge
                          variant="outline"
                          className="font-mono text-badge"
                        >
                          {entry.proxyUrl}
                        </Badge>
                      )}
                      <Button
                        type="button"
                        size="compact"
                        variant="ghost"
                        aria-label={
                          revealed
                            ? t("common.hide", { defaultValue: "隐藏" })
                            : t("common.show", { defaultValue: "显示" })
                        }
                        onClick={() =>
                          setRevealedKeys((prev) => ({
                            ...prev,
                            [idx]: !prev[idx],
                          }))
                        }
                      >
                        {revealed ? (
                          <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
                        ) : (
                          <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* Models */}
          {group.models.length > 0 && (
            <div className="space-y-1.5 border-t border-border pt-3">
              <div className="text-caption font-medium text-fg-2">
                {t("providerLibrary.cpaTab.modelsSection", {
                  defaultValue: "模型映射",
                })}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {group.models.map((m, idx) => (
                  <Badge
                    key={idx}
                    variant="outline"
                    className="font-mono text-badge"
                  >
                    {m.alias && m.alias !== m.name
                      ? `${m.name} → ${m.alias}${m.forceMapping ? " (force)" : ""}`
                      : m.name}
                  </Badge>
                ))}
              </div>
            </div>
          )}

          {/* Excluded models */}
          {group.excludedModels.length > 0 && (
            <div className="space-y-1.5 border-t border-border pt-3">
              <div className="text-caption font-medium text-fg-2">
                {t("providerLibrary.cpaTab.excludedModels", {
                  defaultValue: "排除模型",
                })}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {group.excludedModels.map((model) => (
                  <Badge
                    key={model}
                    variant="secondary"
                    className="font-mono text-badge"
                  >
                    {model}
                  </Badge>
                ))}
              </div>
            </div>
          )}

          {/* Headers */}
          {headerEntries.length > 0 && (
            <div className="space-y-1.5 border-t border-border pt-3">
              <div className="text-caption font-medium text-fg-2">
                {t("providerLibrary.cpaTab.headersSection", {
                  defaultValue: "自定义请求头",
                })}
              </div>
              <div className="space-y-1">
                {headerEntries.map(([k, v]) => (
                  <div key={k} className="font-mono text-caption text-fg-2">
                    <span className="text-fg-1">{k}</span>: {v}
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function sanitizeCpaGroupName(raw?: string | null): string {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return "";
  return trimmed.toLowerCase().startsWith("ap:")
    ? trimmed.slice(3).trim()
    : trimmed;
}

const CPA_COMPATIBLE_PRESETS = UNIFIED_PROVIDER_PRESETS.filter(
  (preset) =>
    preset.authType === "static_key" &&
    Boolean(protocolToCpaBucket(preset.protocol)),
);

export function CpaApiKeyGroupForm({
  group,
  defaultBucket,
  initialDraft,
  initialPreset,
  formId,
  showFooter = true,
  embedded = false,
  isSaving,
  isDeleting,
  isToggling,
  onSave,
  onDelete,
  onToggleEnabled,
  onCancelCreate,
  onImportToLocal,
  onBackMobile,
}: {
  group: CpaApiKeyGroup | null;
  defaultBucket: CpaApiKeyBucket;
  initialDraft?: ParsedUnifiedPaste | null;
  initialPreset?: UnifiedProviderPreset | null;
  formId?: string;
  showFooter?: boolean;
  embedded?: boolean;
  isSaving: boolean;
  isDeleting?: boolean;
  isToggling?: boolean;
  onSave: (input: SaveCpaApiKeyGroupInput) => Promise<void>;
  onDelete?: (group: CpaApiKeyGroup) => Promise<void>;
  onToggleEnabled?: (group: CpaApiKeyGroup, enabled: boolean) => Promise<void>;
  onCancelCreate?: () => void;
  onImportToLocal?: (group: CpaApiKeyGroup) => void;
  onBackMobile?: () => void;
}) {
  const { t } = useTranslation();
  const isEdit = Boolean(group);

  const initialSeedBucket = (() => {
    if (group && isStandardBucket(group.bucket)) return group.bucket;
    const fromDraft = protocolToCpaBucket(
      initialDraft?.protocol ?? initialDraft?.matchedPreset?.protocol,
    );
    if (fromDraft) return fromDraft;
    const fromPreset = protocolToCpaBucket(initialPreset?.protocol);
    if (fromPreset) return fromPreset;
    return defaultBucket;
  })();

  const initialSeedName = (() => {
    if (group?.name) return group.name;
    if (initialDraft) {
      return sanitizeCpaGroupName(
        initialDraft.name ||
          (initialDraft.matchedPreset
            ? unifiedPresetDisplayName(initialDraft.matchedPreset, t)
            : compactHost(initialDraft.baseUrl)),
      );
    }
    if (initialPreset) {
      return sanitizeCpaGroupName(unifiedPresetDisplayName(initialPreset, t));
    }
    return "";
  })();

  const initialSeedBaseUrl =
    group?.baseUrl ??
    initialDraft?.baseUrl ??
    initialPreset?.baseUrl ??
    "";

  const [bucket, setBucket] = useState<CpaApiKeyBucket>(initialSeedBucket);
  const [disabled, setDisabled] = useState(Boolean(group?.disabled));
  const [name, setName] = useState(initialSeedName);
  const [baseUrl, setBaseUrl] = useState(initialSeedBaseUrl);
  const [prefix, setPrefix] = useState(group?.prefix ?? "");
  const [priority, setPriority] = useState(
    group?.priority != null ? String(group.priority) : "",
  );
  const [requestRetry, setRequestRetry] = useState(
    group?.requestRetry != null ? String(group.requestRetry) : "",
  );
  const [coolingPolicy, setCoolingPolicy] = useState<CoolingSelectValue>(() =>
    coolingToSelect(group?.disableCooling),
  );
  const [proxyUrl, setProxyUrl] = useState(group?.proxyUrl ?? "");
  const [testModel, setTestModel] = useState(
    group?.testModel ??
      initialDraft?.model ??
      initialPreset?.defaultModel ??
      "",
  );
  const [websockets, setWebsockets] = useState(Boolean(group?.websockets));
  const [fingerprintProfile, setFingerprintProfile] = useState(
    group?.fingerprintProfile ?? "",
  );
  const [rebuildMidSystemMessage, setRebuildMidSystemMessage] = useState(
    Boolean(group?.rebuildMidSystemMessage),
  );
  const [cloakEnabled, setCloakEnabled] = useState(Boolean(group?.cloak));
  const [cloakMode, setCloakMode] = useState(group?.cloak?.mode ?? "auto");
  const [cloakStrictMode, setCloakStrictMode] = useState(
    Boolean(group?.cloak?.strictMode),
  );
  const [cloakCacheUserId, setCloakCacheUserId] = useState(
    Boolean(group?.cloak?.cacheUserId),
  );
  const [cloakSensitiveWordsText, setCloakSensitiveWordsText] = useState(
    (group?.cloak?.sensitiveWords ?? []).join("\n"),
  );
  const [advancedOpen, setAdvancedOpen] = useState(() =>
    Boolean(
      group?.websockets ||
        group?.fingerprintProfile ||
        group?.rebuildMidSystemMessage ||
        group?.cloak,
    ),
  );
  const [keys, setKeys] = useState<KeyRowDraft[]>(() => {
    if (group) return buildInitialKeys(group);
    const seedKeys =
      initialDraft?.apiKeys && initialDraft.apiKeys.length > 0
        ? initialDraft.apiKeys
        : initialDraft?.apiKey
          ? [initialDraft.apiKey]
          : [];
    if (seedKeys.length > 0) {
      return seedKeys.map((apiKey) => ({
        id: nextDraftId("key"),
        apiKey,
        weight: "",
        proxyUrl: "",
        revealed: false,
      }));
    }
    return buildInitialKeys(null);
  });
  const [models, setModels] = useState<ModelRowDraft[]>(() => {
    if (group) return buildInitialModels(group);
    const seedModel =
      initialDraft?.model?.trim() || initialPreset?.defaultModel?.trim();
    if (seedModel) {
      return [
        {
          id: nextDraftId("model"),
          name: seedModel,
          alias: "",
          forceMapping: false,
          inputModalitiesText: "",
          outputModalitiesText: "",
          thinking: null,
        },
      ];
    }
    return [];
  });
  const [smartPasteInput, setSmartPasteInput] = useState("");
  const [smartPasteExpanded, setSmartPasteExpanded] = useState(false);
  const [smartPasteSummary, setSmartPasteSummary] = useState<string | null>(
    null,
  );
  const [excludedModelsText, setExcludedModelsText] = useState(
    (group?.excludedModels ?? []).join("\n"),
  );
  const [headers, setHeaders] = useState<HeaderRowDraft[]>(() =>
    buildInitialHeaders(group),
  );
  const [discoveryOpen, setDiscoveryOpen] = useState(false);
  const [discoveredCache, setDiscoveredCache] = useState<
    DiscoveredChannelModel[]
  >([]);
  const [modelFilter, setModelFilter] = useState("");
  const [expandedModelIds, setExpandedModelIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [probeMode, setProbeMode] =
    useState<ChannelConnectivityProbeMode>("models");
  const [probeModel, setProbeModel] = useState(
    () => group?.testModel ?? group?.models?.[0]?.name ?? "",
  );
  const [probing, setProbing] = useState(false);
  const [probeResult, setProbeResult] =
    useState<ChannelConnectivityTestResult | null>(null);
  const [probeDetailOpen, setProbeDetailOpen] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [validationError, setValidationError] = useState<string | null>(null);

  const isOpenAiCompat = bucket === "openai-compatibility";
  const requiresBaseUrl =
    bucket === "codex" || bucket === "openai-compatibility";
  const canDiscoverModels = supportsModelDiscovery(bucket);
  const canProbeConnectivity = supportsInferenceProbe(bucket);
  const hasProtocolAdvanced =
    bucket === "claude" || bucket === "codex" || bucket === "xai";
  const extraFieldCount = Object.keys(group?.extra ?? {}).length;

  useEffect(() => {
    setDisabled(Boolean(group?.disabled));
  }, [group?.disabled]);

  const compiledDraftHeaders = useMemo(() => {
    const map: Record<string, string> = {};
    for (const row of headers) {
      const k = row.key.trim();
      const v = row.value.trim();
      if (k && v) map[k] = v;
    }
    return map;
  }, [headers]);

  const primaryDraftKey = useMemo(() => {
    const nonEmpty = keys.find((row) => row.apiKey.trim());
    return nonEmpty ?? keys[0] ?? null;
  }, [keys]);

  const effectiveDiscoveryProxy = useMemo(
    () =>
      isOpenAiCompat
        ? primaryDraftKey?.proxyUrl.trim() || ""
        : proxyUrl.trim(),
    [isOpenAiCompat, primaryDraftKey, proxyUrl],
  );

  const multiCredentialBlocked = useMemo(
    () =>
      isOpenAiCompat &&
      keys.filter(
        (row) =>
          Boolean(row.apiKey.trim()) ||
          Boolean(row.proxyUrl.trim()) ||
          Boolean(row.weight.trim()),
      ).length > 1,
    [isOpenAiCompat, keys],
  );

  const configuredModelCount = useMemo(
    () => models.filter((m) => m.name.trim()).length,
    [models],
  );

  const filteredModels = useMemo(() => {
    const q = modelFilter.trim().toLowerCase();
    if (!q) return models;
    return models.filter(
      (row) =>
        row.name.toLowerCase().includes(q) ||
        row.alias.toLowerCase().includes(q),
    );
  }, [models, modelFilter]);

  const probeModelCandidates = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    const push = (val?: string | null) => {
      const trimmed = String(val ?? "").trim();
      if (!trimmed) return;
      const key = trimmed.toLowerCase();
      if (seen.has(key)) return;
      seen.add(key);
      list.push(trimmed);
    };
    push(testModel);
    for (const row of models) push(row.name);
    for (const item of discoveredCache) push(item.name);
    return list;
  }, [discoveredCache, models, testModel]);

  const handleApplyDiscoveredModels = (selected: DiscoveredChannelModel[]) => {
    if (selected.length === 0) return;
    let addedCount = 0;
    setModels((prev) => {
      const existingKeys = new Set(
        prev
          .map((row) => normalizeChannelModelName(bucket, row.name).toLowerCase())
          .filter(Boolean),
      );
      const preserved = prev.filter(
        (row) => row.name.trim() !== "" || row.alias.trim() !== "",
      );
      const appended: ModelRowDraft[] = [];
      for (const item of selected) {
        const cleanName = normalizeChannelModelName(bucket, item.name);
        const dedupeKey = cleanName.toLowerCase();
        if (!cleanName || existingKeys.has(dedupeKey)) continue;
        existingKeys.add(dedupeKey);
        appended.push({
          id: nextDraftId("model"),
          name: cleanName,
          alias: item.alias && item.alias !== cleanName ? item.alias : "",
          forceMapping: false,
          inputModalitiesText: "",
          outputModalitiesText: "",
          thinking: null,
        });
      }
      addedCount = appended.length;
      return [...preserved, ...appended];
    });
    if (!probeModel.trim() && selected[0]?.name) {
      setProbeModel(selected[0].name);
    }
    setDiscoveryOpen(false);
    if (addedCount > 0) {
      toast.success(
        t("providerLibrary.cpaTab.modelsAddedToast", {
          count: addedCount,
          defaultValue: `已添加 ${addedCount} 个模型`,
        }),
      );
    }
  };

  const handleRemoveMissingModelRows = (rowIds: ReadonlySet<string>) => {
    if (rowIds.size === 0) return;
    setModels((prev) => prev.filter((row) => !rowIds.has(row.id)));
    toast.success(
      t("providerLibrary.cpaTab.missingModelsRemovedToast", {
        count: rowIds.size,
        defaultValue: `已移除 ${rowIds.size} 个未返回模型`,
      }),
    );
  };

  const handleRunConnectivityTest = async () => {
    if (probing || !canProbeConnectivity) return;
    setProbing(true);
    setProbeDetailOpen(false);
    const chosenModel = probeModel.trim() || probeModelCandidates[0] || "";
    try {
      const result = await testCpaChannelConnectivity({
        bucket,
        baseUrl,
        apiKey: primaryDraftKey?.apiKey ?? "",
        proxyUrl: effectiveDiscoveryProxy,
        headers: compiledDraftHeaders,
        mode: probeMode,
        model: chosenModel,
      });
      setProbeResult(result);
    } finally {
      setProbing(false);
    }
  };

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setValidationError(null);

    const trimmedName = name.trim();
    if (isOpenAiCompat && !trimmedName) {
      setValidationError(
        t("providerLibrary.cpaTab.openAiNameRequired", {
          defaultValue: "OpenAI 兼容渠道必须填写分组名称",
        }),
      );
      return;
    }
    if (trimmedName.toLowerCase().startsWith("ap:")) {
      setValidationError(
        t("providerLibrary.cpaTab.apPrefixForbidden", {
          defaultValue:
            "分组名称不能以 ap: 开头，该前缀保留给 Agent Party 单向同步使用",
        }),
      );
      return;
    }

    const trimmedBaseUrl = baseUrl.trim();
    if (requiresBaseUrl && !trimmedBaseUrl) {
      setValidationError(
        t("providerLibrary.cpaTab.baseUrlRequired", {
          bucket,
          defaultValue: `${bucket} 协议桶必须填写 Base URL`,
        }),
      );
      return;
    }
    if (trimmedBaseUrl && !isValidHttpUrl(trimmedBaseUrl)) {
      setValidationError(
        t("providerLibrary.cpaTab.invalidBaseUrl", {
          defaultValue:
            "Base URL 必须是有效的 HTTP(S) 地址，且不能包含凭据、查询参数或锚点",
        }),
      );
      return;
    }

    const compiledKeys: CpaApiKeyEntry[] = [];
    for (const row of keys) {
      const secret = row.apiKey.trim();
      if (!secret && !isOpenAiCompat) continue;
      if (!secret && !row.weight.trim() && !row.proxyUrl.trim() && !row.extra) {
        continue;
      }
      let parsedWeight: number | null = null;
      if (row.weight.trim()) {
        const w = Number.parseInt(row.weight.trim(), 10);
        if (!Number.isInteger(w) || w <= 0) {
          setValidationError(
            t("providerLibrary.cpaTab.invalidWeight", {
              defaultValue: "权重必须是大于 0 的整数",
            }),
          );
          return;
        }
        parsedWeight = w;
      }
      compiledKeys.push({
        apiKey: secret,
        weight: parsedWeight,
        proxyUrl: isOpenAiCompat ? row.proxyUrl.trim() || null : null,
        extra: row.extra,
      });
    }
    if (compiledKeys.length === 0 && !isOpenAiCompat) {
      setValidationError(
        t("providerLibrary.cpaTab.atLeastOneKey", {
          defaultValue: "至少需要填写一条有效的 API Key",
        }),
      );
      return;
    }

    let parsedPriority: number | null = null;
    if (priority.trim()) {
      const p = Number.parseInt(priority.trim(), 10);
      if (!Number.isInteger(p)) {
        setValidationError(
          t("providerLibrary.cpaTab.invalidPriority", {
            defaultValue: "优先级必须是整数",
          }),
        );
        return;
      }
      parsedPriority = p;
    }

    let parsedRetry: number | null = null;
    if (requestRetry.trim()) {
      const r = Number.parseInt(requestRetry.trim(), 10);
      if (!Number.isInteger(r) || r < 0) {
        setValidationError(
          t("providerLibrary.cpaTab.invalidRetry", {
            defaultValue: "重试次数必须是非负整数",
          }),
        );
        return;
      }
      parsedRetry = r;
    }

    const compiledHeaders: Record<string, string> = {};
    for (const row of headers) {
      const k = row.key.trim();
      const v = row.value.trim();
      if (k && v) {
        compiledHeaders[k] = v;
      }
    }

    if (isOpenAiCompat) {
      for (const row of models) {
        if (!row.name.trim()) continue;
        const tInfo = extractThinkingLevels(row.thinking);
        if (
          tInfo.configured &&
          tInfo.known.length === 0 &&
          tInfo.unknown.length === 0
        ) {
          setValidationError(
            t("providerLibrary.cpaTab.thinkingLevelRequired", {
              model: row.name.trim(),
              defaultValue: `模型 ${row.name.trim()} 开启了自定义思考等级，请至少勾选一个等级`,
            }),
          );
          return;
        }
      }
    }

    const compiledModels: CpaApiKeyModel[] = models
      .map((row) => {
        const cleanName = row.name.trim();
        const cleanAlias = row.alias.trim();
        const inputModalities = isOpenAiCompat
          ? parseCommaOrLineList(row.inputModalitiesText)
          : [];
        const outputModalities = isOpenAiCompat
          ? parseCommaOrLineList(row.outputModalitiesText)
          : [];
        return {
          name: cleanName,
          alias: cleanAlias || null,
          forceMapping:
            row.forceMapping && cleanAlias && cleanAlias !== cleanName
              ? true
              : null,
          ...(inputModalities.length > 0 ? { inputModalities } : {}),
          ...(outputModalities.length > 0 ? { outputModalities } : {}),
          ...(isOpenAiCompat && row.thinking ? { thinking: row.thinking } : {}),
          extra: row.extra,
        };
      })
      .filter((row) => row.name.length > 0);

    const excludedModels = isOpenAiCompat
      ? []
      : parseCommaOrLineList(excludedModelsText).filter((s) => s !== "*");

    const compiledCloak: CpaClaudeCloakConfig | null =
      bucket === "claude" && cloakEnabled
        ? {
            mode: cloakMode || "auto",
            strictMode: cloakStrictMode,
            cacheUserId: cloakCacheUserId,
            sensitiveWords: parseCommaOrLineList(cloakSensitiveWordsText),
            ...(group?.cloak?.extra ? { extra: group.cloak.extra } : {}),
          }
        : null;

    const payload: SaveCpaApiKeyGroupInput = {
      target: group
        ? {
            bucket: group.bucket,
            index: group.index,
            originalName: group.name ?? null,
          }
        : null,
      group: {
        bucket,
        disabled,
        name: trimmedName || null,
        baseUrl: trimmedBaseUrl || null,
        prefix: prefix.trim() || null,
        priority: parsedPriority,
        requestRetry: parsedRetry,
        disableCooling: selectToCooling(coolingPolicy),
        proxyUrl: !isOpenAiCompat ? proxyUrl.trim() || null : null,
        testModel: isOpenAiCompat ? testModel.trim() || null : null,
        websockets:
          bucket === "codex" || bucket === "xai"
            ? websockets || group?.websockets === false
              ? websockets
              : null
            : null,
        fingerprintProfile:
          bucket === "claude" ? fingerprintProfile.trim() || null : null,
        rebuildMidSystemMessage:
          bucket === "claude"
            ? rebuildMidSystemMessage || group?.rebuildMidSystemMessage === false
              ? rebuildMidSystemMessage
              : null
            : null,
        cloak: compiledCloak,
        headers: compiledHeaders,
        models: compiledModels,
        excludedModels,
        keys: compiledKeys,
        extra: group?.extra,
      },
    };

    try {
      await onSave(payload);
    } catch (err) {
      setValidationError(extractErrorMessage(err));
    }
  };

  const applySmartPaste = (raw: string): boolean => {
    const trimmed = raw.trim();
    if (!trimmed) return false;
    const parsed = parseUnifiedProviderPaste(trimmed);
    const detectedKeys =
      parsed.apiKeys && parsed.apiKeys.length > 0
        ? parsed.apiKeys
        : parsed.apiKey
          ? [parsed.apiKey]
          : [];

    // Also allow pasting a plain multi-line / comma-separated list of API keys directly.
    let fallbackMultiKeys: string[] = [];
    if (parsed.detectedFields.length === 0) {
      const tokens = trimmed
        .split(/[\r\n,]+/)
        .map((item) => item.trim())
        .filter((item) => item.length >= 12 && !/\s/.test(item) && !/^https?:\/\//i.test(item));
      if (tokens.length >= 2) {
        fallbackMultiKeys = Array.from(new Set(tokens));
      }
    }

    const keysToApply = detectedKeys.length > 0 ? detectedKeys : fallbackMultiKeys;
    if (parsed.detectedFields.length === 0 && keysToApply.length === 0) {
      toast.warning(
        t("providerForm.smartPasteNoMatch", {
          defaultValue: "未识别到可用的接口地址、API Key 或模型配置。",
        }),
      );
      return false;
    }

    const summaryParts: string[] = [];
    const inferredBucket = protocolToCpaBucket(
      parsed.protocol ?? parsed.matchedPreset?.protocol,
    );
    if (inferredBucket) {
      setBucket(inferredBucket);
      summaryParts.push(BUCKET_SHORT_LABELS[inferredBucket] ?? inferredBucket);
    }
    if (parsed.baseUrl) {
      setBaseUrl(parsed.baseUrl);
      summaryParts.push("Base URL");
    }
    const candidateName = sanitizeCpaGroupName(
      parsed.name ||
        (parsed.matchedPreset
          ? unifiedPresetDisplayName(parsed.matchedPreset, t)
          : compactHost(parsed.baseUrl)),
    );
    if (candidateName && (!name.trim() || !isEdit)) {
      setName(candidateName);
      summaryParts.push(candidateName);
    }
    if (keysToApply.length > 0) {
      setKeys((prev) => {
        const nonEmpty = prev.filter((item) => item.apiKey.trim());
        const existingSet = new Set(nonEmpty.map((item) => item.apiKey.trim()));
        const additions = keysToApply
          .filter((k) => !existingSet.has(k))
          .map((apiKey) => ({
            id: nextDraftId("key"),
            apiKey,
            weight: "",
            proxyUrl: "",
            revealed: false,
          }));
        const merged = [...nonEmpty, ...additions];
        return merged.length > 0 ? merged : buildInitialKeys(null);
      });
      summaryParts.push(
        keysToApply.length > 1 ? `${keysToApply.length} Keys` : "API Key",
      );
    }
    if (parsed.model) {
      const m = parsed.model.trim();
      if (m) {
        setModels((prev) =>
          prev.some((row) => row.name.trim() === m)
            ? prev
            : [
                ...prev,
                {
                  id: nextDraftId("model"),
                  name: m,
                  alias: "",
                  forceMapping: false,
                  inputModalitiesText: "",
                  outputModalitiesText: "",
                  thinking: null,
                },
              ],
        );
        if (!testModel.trim()) setTestModel(m);
        if (!probeModel.trim()) setProbeModel(m);
        summaryParts.push(m);
      }
    }

    const summary = summaryParts.join(" · ");
    setSmartPasteSummary(summary || null);
    setSmartPasteInput("");
    setSmartPasteExpanded(false);
    setValidationError(null);
    if (summary) {
      toast.success(
        t("providerLibrary.cpaTab.smartPasteApplied", {
          summary,
          defaultValue: `已智能填入：${summary}`,
        }),
      );
    }
    return true;
  };

  const applyPresetQuickFill = (presetId: string) => {
    const preset = CPA_COMPATIBLE_PRESETS.find((item) => item.id === presetId);
    if (!preset) return;
    const nextBucket = protocolToCpaBucket(preset.protocol);
    if (nextBucket) setBucket(nextBucket);
    const presetName = sanitizeCpaGroupName(unifiedPresetDisplayName(preset, t));
    if (presetName) setName(presetName);
    if (preset.baseUrl) setBaseUrl(preset.baseUrl);
    if (preset.defaultModel) {
      const defaultModel = preset.defaultModel.trim();
      setModels((prev) =>
        prev.some((row) => row.name.trim() === defaultModel)
          ? prev
          : [
              ...prev,
              {
                id: nextDraftId("model"),
                name: defaultModel,
                alias: "",
                forceMapping: false,
                inputModalitiesText: "",
                outputModalitiesText: "",
                thinking: null,
              },
            ],
      );
      if (!testModel.trim()) setTestModel(defaultModel);
      if (!probeModel.trim()) setProbeModel(defaultModel);
    }
    setValidationError(null);
  };

  const formContent = (
    <>
      {onBackMobile && !embedded && (
        <div className="lg:hidden">
          <Button
            type="button"
            size="compact"
            variant="quiet"
            onClick={onBackMobile}
          >
            <ChevronLeft className="h-4 w-4" aria-hidden="true" />
            {t("providerLibrary.backToList", { defaultValue: "返回列表" })}
          </Button>
        </div>
      )}

      {/* Summary Header */}
      {!embedded && (
        <div className="flex flex-wrap items-start justify-between gap-3 rounded-panel border border-black/[0.07] bg-surface p-4 shadow-v7-card dark:border-white/[0.08]">
          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <KeyRound
                className="h-4 w-4 shrink-0 text-fg-2"
                aria-hidden="true"
              />
              <h2 className="truncate text-base font-semibold text-fg-1">
                {isEdit
                  ? group?.name ||
                    t("providerLibrary.cpaTab.unnamedGroup", {
                      index: (group?.index ?? 0) + 1,
                      defaultValue: `未命名渠道 #${(group?.index ?? 0) + 1}`,
                    })
                  : t("providerLibrary.cpaTab.createTitle", {
                      defaultValue: "新建 CPA 自建渠道",
                    })}
              </h2>
              <Badge variant="outline" className="text-badge">
                {BUCKET_LABELS[bucket] ?? bucket}
              </Badge>
              {disabled && (
                <Badge
                  variant="outline"
                  className="border-border bg-subtle text-badge text-fg-3"
                >
                  {t("providerLibrary.cpaTab.disabledBadge", {
                    defaultValue: "已禁用",
                  })}
                </Badge>
              )}
              {extraFieldCount > 0 && (
                <Badge variant="outline" className="text-badge text-fg-2">
                  {t("providerLibrary.cpaTab.preservedExtraFields", {
                    count: extraFieldCount,
                    defaultValue: `保留 ${extraFieldCount} 个扩展字段`,
                  })}
                </Badge>
              )}
            </div>
            {isEdit && group?.baseUrl && (
              <p className="truncate font-mono text-xs text-fg-2">
                {group.baseUrl}
              </p>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-3">
            <label className="flex items-center gap-2 text-caption text-fg-2">
              <span>
                {disabled
                  ? t("providerLibrary.cpaTab.statusDisabled", {
                      defaultValue: "已禁用",
                    })
                  : t("providerLibrary.cpaTab.statusEnabled", {
                      defaultValue: "已启用",
                    })}
              </span>
              <Switch
                checked={!disabled}
                disabled={isSaving || isDeleting || isToggling}
                aria-label={t("providerLibrary.cpaTab.toggleEnabledAria", {
                  defaultValue: "启用或禁用该 CPA 渠道",
                })}
                onCheckedChange={(checked) => {
                  if (isEdit && group && onToggleEnabled) {
                    void onToggleEnabled(group, checked);
                  } else {
                    setDisabled(!checked);
                  }
                }}
              />
            </label>
            {isEdit && group && onImportToLocal && (
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => onImportToLocal(group)}
              >
                <Download className="h-3.5 w-3.5" aria-hidden="true" />
                {t("providerLibrary.cpaTab.importToLocal", {
                  defaultValue: "导入到直连库",
                })}
              </Button>
            )}
          </div>
        </div>
      )}

      {/* Smart Paste & Quick Preset Bar */}
      <div className="space-y-2 rounded-panel border border-action-border/50 bg-action-soft/30 px-3.5 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <Sparkles
            className="h-3.5 w-3.5 shrink-0 text-action-text"
            aria-hidden="true"
          />
          {!smartPasteExpanded ? (
            <Input
              value={smartPasteInput}
              onChange={(e) => setSmartPasteInput(e.target.value)}
              onPaste={(e) => {
                const pasted = e.clipboardData.getData("text");
                if (pasted.trim()) {
                  e.preventDefault();
                  applySmartPaste(pasted);
                }
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && smartPasteInput.trim()) {
                  e.preventDefault();
                  applySmartPaste(smartPasteInput);
                }
              }}
              placeholder={t("providerLibrary.cpaTab.smartPastePlaceholder", {
                defaultValue:
                  "智能粘贴：粘贴 curl / .env / JSON / URL 与多条 API Key，自动识别协议桶与表单",
              })}
              aria-label={t("providerForm.smartPasteButton", {
                defaultValue: "智能粘贴",
              })}
              className="h-8 min-w-[200px] flex-1 border-transparent bg-transparent px-1 text-caption shadow-none focus-visible:ring-0"
            />
          ) : (
            <span className="flex-1 text-caption font-medium text-fg-1">
              {t("providerForm.smartPasteButton", {
                defaultValue: "智能粘贴",
              })}
            </span>
          )}
          <div className="flex shrink-0 items-center gap-1.5">
            {!isEdit && !embedded && (
              <Select value="" onValueChange={applyPresetQuickFill}>
                <SelectTrigger
                  aria-label={t("providerLibrary.cpaTab.quickPresetAria", {
                    defaultValue: "从预设快速填入",
                  })}
                  className="h-7 w-auto min-w-[132px] bg-surface text-caption"
                >
                  <SelectValue
                    placeholder={t("providerLibrary.cpaTab.quickPresetPlaceholder", {
                      defaultValue: "从预设填入…",
                    })}
                  />
                </SelectTrigger>
                <SelectContent>
                  {CPA_COMPATIBLE_PRESETS.map((preset) => (
                    <SelectItem key={preset.id} value={preset.id}>
                      {unifiedPresetDisplayName(preset, t)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Button
              type="button"
              size="compact"
              variant={smartPasteExpanded ? "solid" : "outline"}
              onClick={() => setSmartPasteExpanded((prev) => !prev)}
            >
              <ClipboardPaste className="h-3.5 w-3.5" aria-hidden="true" />
              {smartPasteExpanded
                ? t("common.collapse", { defaultValue: "收起" })
                : t("providerLibrary.cpaTab.smartPasteExpand", {
                    defaultValue: "多行粘贴",
                  })}
            </Button>
          </div>
        </div>
        {smartPasteExpanded && (
          <div className="space-y-2 pt-1">
            <textarea
              rows={4}
              value={smartPasteInput}
              onChange={(e) => setSmartPasteInput(e.target.value)}
              placeholder={t("providerLibrary.cpaTab.smartPasteTextareaPlaceholder", {
                defaultValue:
                  "粘贴 curl 命令、.env 环境变量、JSON、Codex TOML，或直接粘贴接口地址 + 多行 API Key…",
              })}
              className={cn(fieldClass, "min-h-[88px] resize-y py-2 font-mono text-xs")}
            />
            <div className="flex justify-end gap-2">
              <Button
                type="button"
                size="compact"
                variant="outline"
                onClick={() => {
                  setSmartPasteInput("");
                  setSmartPasteExpanded(false);
                }}
              >
                {t("common.cancel")}
              </Button>
              <Button
                type="button"
                size="compact"
                disabled={!smartPasteInput.trim()}
                onClick={() => applySmartPaste(smartPasteInput)}
              >
                <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
                {t("providerForm.smartPasteApply", {
                  defaultValue: "识别并填入",
                })}
              </Button>
            </div>
          </div>
        )}
        {smartPasteSummary && (
          <div className="flex items-center justify-between gap-2 border-t border-action-border/30 pt-1.5 text-caption text-action-text">
            <span className="truncate">
              {t("providerLibrary.cpaTab.smartPasteApplied", {
                summary: smartPasteSummary,
                defaultValue: `已智能填入：${smartPasteSummary}`,
              })}
            </span>
            <button
              type="button"
              onClick={() => setSmartPasteSummary(null)}
              className="shrink-0 text-[11px] text-fg-2 hover:text-fg-1"
            >
              {t("common.close", { defaultValue: "关闭" })}
            </button>
          </div>
        )}
      </div>

      {/* Structured Edit Form */}
      <form
        id={formId}
        onSubmit={handleSubmit}
        className="space-y-5 rounded-panel border border-black/[0.07] bg-surface p-5 shadow-v7-card dark:border-white/[0.08]"
      >
          {validationError && (
            <div
              role="alert"
              className="flex items-start gap-2 rounded-control border border-danger-border bg-danger-soft px-3 py-2 text-caption text-danger-text"
            >
              <AlertTriangle
                className="mt-0.5 h-3.5 w-3.5 shrink-0"
                aria-hidden="true"
              />
              <span>{validationError}</span>
            </div>
          )}

          {/* Basic info */}
          <div className="grid gap-3.5 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label
                htmlFor="cpa-group-bucket"
                className="block text-caption font-medium text-fg-1"
              >
                {t("providerLibrary.cpaTab.protocolBucket", {
                  defaultValue: "协议桶 (Bucket)",
                })}
              </label>
              <Select
                value={bucket}
                onValueChange={(value) => setBucket(value as CpaApiKeyBucket)}
              >
                <SelectTrigger id="cpa-group-bucket">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {CPA_API_KEY_BUCKETS.map((b) => (
                    <SelectItem key={b} value={b}>
                      {BUCKET_LABELS[b] ?? b}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center gap-1 text-caption font-medium text-fg-1">
                <label htmlFor="cpa-group-name">
                  {t("providerLibrary.cpaTab.groupName", {
                    defaultValue: "分组名称",
                  })}
                </label>
                {isOpenAiCompat && (
                  <span aria-hidden="true" className="text-danger-text">
                    *
                  </span>
                )}
              </div>
              <Input
                id="cpa-group-name"
                aria-required={isOpenAiCompat || undefined}
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={t("providerLibrary.cpaTab.groupNamePlaceholder", {
                  defaultValue: "例如 team-relay（不能以 ap: 开头）",
                })}
              />
            </div>

            <div className="space-y-1.5 sm:col-span-2">
              <label
                htmlFor="cpa-group-base-url"
                className="block text-caption font-medium text-fg-1"
              >
                Base URL{" "}
                {requiresBaseUrl ? (
                  <span className="text-danger-text">*</span>
                ) : (
                  <span className="font-normal text-fg-3">
                    {t("providerLibrary.cpaTab.optionalOfficial", {
                      defaultValue: "（留空则使用官方默认地址）",
                    })}
                  </span>
                )}
              </label>
              <Input
                id="cpa-group-base-url"
                value={baseUrl}
                onChange={(e) => setBaseUrl(e.target.value)}
                onPaste={(e) => {
                  const pasted = e.clipboardData.getData("text");
                  if (looksLikeSmartPasteSnippet(pasted)) {
                    e.preventDefault();
                    applySmartPaste(pasted);
                  }
                }}
                placeholder={
                  isOpenAiCompat || bucket === "codex"
                    ? "https://api.example.com/v1"
                    : "https://relay.example.com"
                }
                className="font-mono"
              />
            </div>
          </div>

          {/* Multi-Key Editor */}
          <div className="space-y-2.5 border-t border-border pt-4">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1 text-caption font-medium text-fg-1">
                <span>
                  {t("providerLibrary.cpaTab.keysSection", {
                    defaultValue: "API Keys 池",
                  })}{" "}
                  {!isOpenAiCompat ? (
                    <span className="text-danger-text">*</span>
                  ) : (
                    <span className="font-normal text-fg-3">
                      {t("providerLibrary.cpaTab.optionalKeyless", {
                        defaultValue: "（本地无鉴权端点可留空）",
                      })}
                    </span>
                  )}
                </span>
                <HelpTip
                  title={t("providerLibrary.cpaTab.keysSection", {
                    defaultValue: "API Keys 池",
                  })}
                >
                  {isOpenAiCompat
                    ? t("providerLibrary.cpaTab.keysHintOpenAi", {
                        defaultValue:
                          "同一分组可配置多条 API Key、独立权重与单条 Key 代理地址；本地 Ollama / vLLM 等无密钥端点可留空。",
                      })
                    : t("providerLibrary.cpaTab.keysHint", {
                        defaultValue:
                          "同一分组可配置多条 API Key 及权重，由 CPA 按路由策略均衡调度。",
                      })}
                </HelpTip>
              </div>
              <Button
                type="button"
                size="compact"
                variant="outline"
                onClick={() =>
                  setKeys((prev) => [
                    ...prev,
                    {
                      id: nextDraftId("key"),
                      apiKey: "",
                      weight: "",
                      proxyUrl: "",
                      revealed: true,
                    },
                  ])
                }
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                {t("providerLibrary.cpaTab.addKey", {
                  defaultValue: "添加 Key",
                })}
              </Button>
            </div>

            <div className="space-y-2">
              {keys.map((row, idx) => (
                <div
                  key={row.id}
                  className="space-y-2 rounded-control border border-border bg-subtle/40 p-2.5"
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <div className="relative min-w-[200px] flex-1">
                      <Input
                        type={row.revealed ? "text" : "password"}
                        value={row.apiKey}
                        aria-label={`API Key #${idx + 1}`}
                        onChange={(e) =>
                          setKeys((prev) =>
                            prev.map((item) =>
                              item.id === row.id
                                ? { ...item, apiKey: e.target.value }
                                : item,
                            ),
                          )
                        }
                        onPaste={(e) => {
                          const pasted = e.clipboardData.getData("text");
                          if (looksLikeSmartPasteSnippet(pasted)) {
                            e.preventDefault();
                            applySmartPaste(pasted);
                          }
                        }}
                        placeholder="sk-..."
                        className="pe-9 font-mono"
                      />
                      <button
                        type="button"
                        aria-label={
                          row.revealed
                            ? t("common.hide", { defaultValue: "隐藏" })
                            : t("common.show", { defaultValue: "显示" })
                        }
                        onClick={() =>
                          setKeys((prev) =>
                            prev.map((item) =>
                              item.id === row.id
                                ? { ...item, revealed: !item.revealed }
                                : item,
                            ),
                          )
                        }
                        className="absolute inset-y-0 end-0 flex items-center px-2.5 text-fg-3 hover:text-fg-1"
                      >
                        {row.revealed ? (
                          <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
                        ) : (
                          <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                      </button>
                    </div>

                    <Input
                      type="number"
                      min={1}
                      max={1000000}
                      value={row.weight}
                      aria-label={`Weight #${idx + 1}`}
                      onChange={(e) =>
                        setKeys((prev) =>
                          prev.map((item) =>
                            item.id === row.id
                              ? { ...item, weight: e.target.value }
                              : item,
                          ),
                        )
                      }
                      placeholder={t(
                        "providerLibrary.cpaTab.weightPlaceholder",
                        {
                          defaultValue: "权重",
                        },
                      )}
                      className="w-24"
                    />

                    {keys.length > 1 && (
                      <Button
                        type="button"
                        size="compact"
                        variant="ghost"
                        aria-label={t("providerLibrary.cpaTab.removeKey", {
                          defaultValue: "移除 Key",
                        })}
                        onClick={() =>
                          setKeys((prev) =>
                            prev.filter((item) => item.id !== row.id),
                          )
                        }
                      >
                        <Trash2
                          className="h-3.5 w-3.5 text-fg-3"
                          aria-hidden="true"
                        />
                      </Button>
                    )}
                  </div>

                  {isOpenAiCompat && (
                    <Input
                      value={row.proxyUrl}
                      aria-label={`Key Proxy URL #${idx + 1}`}
                      onChange={(e) =>
                        setKeys((prev) =>
                          prev.map((item) =>
                            item.id === row.id
                              ? { ...item, proxyUrl: e.target.value }
                              : item,
                          ),
                        )
                      }
                      placeholder={t(
                        "providerLibrary.cpaTab.keyProxyPlaceholder",
                        {
                          defaultValue:
                            "该 Key 专用代理 URL（可选，如 socks5://127.0.0.1:1080）",
                        },
                      )}
                      className="font-mono text-caption"
                    />
                  )}
                </div>
              ))}
            </div>
          </div>

          {/* Routing & scheduling options */}
          <div className="grid gap-3.5 border-t border-border pt-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label
                htmlFor="cpa-group-prefix"
                className="block text-caption font-medium text-fg-1"
              >
                {t("providerLibrary.cpaPool.prefix", {
                  defaultValue: "模型前缀 (Prefix)",
                })}
              </label>
              <Input
                id="cpa-group-prefix"
                value={prefix}
                onChange={(e) => setPrefix(e.target.value)}
                placeholder="relay"
                className="font-mono"
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="cpa-group-priority"
                className="block text-caption font-medium text-fg-1"
              >
                {t("providerLibrary.cpaPool.priority", {
                  defaultValue: "优先级 (Priority)",
                })}
              </label>
              <Input
                id="cpa-group-priority"
                type="number"
                value={priority}
                onChange={(e) => setPriority(e.target.value)}
                placeholder="0"
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="cpa-group-retry"
                className="block text-caption font-medium text-fg-1"
              >
                {t("providerLibrary.cpaPool.requestRetry", {
                  defaultValue: "请求重试次数",
                })}
              </label>
              <Input
                id="cpa-group-retry"
                type="number"
                min={0}
                value={requestRetry}
                onChange={(e) => setRequestRetry(e.target.value)}
                placeholder={t("providerLibrary.cpaTab.inheritGlobal", {
                  defaultValue: "留空继承全局",
                })}
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="cpa-group-cooling"
                className="block text-caption font-medium text-fg-1"
              >
                {t("providerLibrary.cpaPool.coolingPolicy", {
                  defaultValue: "冷却策略",
                })}
              </label>
              <Select
                value={coolingPolicy}
                onValueChange={(value) =>
                  setCoolingPolicy(value as CoolingSelectValue)
                }
              >
                <SelectTrigger id="cpa-group-cooling">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="inherit">
                    {t("providerLibrary.cpaPool.coolingInherit", {
                      defaultValue: "继承 CPA 全局冷却设置",
                    })}
                  </SelectItem>
                  <SelectItem value="enable">
                    {t("providerLibrary.cpaPool.coolingForceEnable", {
                      defaultValue: "强制启用失败冷却",
                    })}
                  </SelectItem>
                  <SelectItem value="disable">
                    {t("providerLibrary.cpaPool.coolingForceDisable", {
                      defaultValue: "禁用该分组冷却",
                    })}
                  </SelectItem>
                </SelectContent>
              </Select>
            </div>

            {!isOpenAiCompat ? (
              <div className="space-y-1.5 sm:col-span-2">
                <label
                  htmlFor="cpa-group-proxy"
                  className="block text-caption font-medium text-fg-1"
                >
                  {t("providerLibrary.cpaPool.proxyUrl", {
                    defaultValue: "分组代理 URL",
                  })}
                </label>
                <Input
                  id="cpa-group-proxy"
                  value={proxyUrl}
                  onChange={(e) => setProxyUrl(e.target.value)}
                  placeholder={t("providerLibrary.cpaPool.proxyUrlPlaceholder", {
                    defaultValue: "http://127.0.0.1:7890 or socks5://127.0.0.1:1080",
                  })}
                  className="font-mono"
                />
              </div>
            ) : (
              <div className="space-y-1.5 sm:col-span-2">
                <label
                  htmlFor="cpa-group-test-model"
                  className="block text-caption font-medium text-fg-1"
                >
                  {t("providerLibrary.cpaTab.testModelLabel", {
                    defaultValue: "默认测试模型 (test-model)",
                  })}
                </label>
                <Input
                  id="cpa-group-test-model"
                  value={testModel}
                  onChange={(e) => setTestModel(e.target.value)}
                  placeholder={t("providerLibrary.cpaTab.testModelPlaceholder", {
                    defaultValue: "e.g. deepseek-chat or gpt-4.1 (optional)",
                  })}
                  className="font-mono"
                />
              </div>
            )}
          </div>

          {/* Protocol-specific advanced settings (Claude / Codex / xAI) */}
          {hasProtocolAdvanced && (
            <div className="space-y-3 border-t border-border pt-4">
              <button
                type="button"
                onClick={() => setAdvancedOpen((prev) => !prev)}
                className="flex w-full items-center justify-between gap-2 text-start text-caption font-medium text-fg-1 hover:text-action-text"
              >
                <span className="flex items-center gap-1.5">
                  <SlidersHorizontal
                    className="h-3.5 w-3.5 text-fg-2"
                    aria-hidden="true"
                  />
                  {t("providerLibrary.cpaTab.protocolAdvanced", {
                    defaultValue: "协议高级特性",
                  })}
                </span>
                {advancedOpen ? (
                  <ChevronDown
                    className="h-3.5 w-3.5 text-fg-3"
                    aria-hidden="true"
                  />
                ) : (
                  <ChevronRight
                    className="h-3.5 w-3.5 text-fg-3"
                    aria-hidden="true"
                  />
                )}
              </button>

              {advancedOpen && (
                <div className="space-y-3 rounded-control border border-border bg-subtle/35 p-3">
                  {(bucket === "codex" || bucket === "xai") && (
                    <div className="flex items-center justify-between gap-3">
                      <div className="min-w-0 space-y-0.5">
                        <div className="text-caption font-medium text-fg-1">
                          {t("providerLibrary.cpaTab.websocketsLabel", {
                            defaultValue: "启用 WebSockets 传输",
                          })}
                        </div>
                        <p className="text-[11px] text-fg-3">
                          {t("providerLibrary.cpaTab.websocketsHint", {
                            defaultValue:
                              "通过 WebSockets 持久连接与上游 Responses 端点通信（上游需支持）。",
                          })}
                        </p>
                      </div>
                      <Switch
                        checked={websockets}
                        aria-label={t(
                          "providerLibrary.cpaTab.websocketsLabel",
                          {
                            defaultValue: "启用 WebSockets 传输",
                          },
                        )}
                        onCheckedChange={setWebsockets}
                      />
                    </div>
                  )}

                  {bucket === "claude" && (
                    <>
                      <div className="grid gap-3 sm:grid-cols-2">
                        <div className="space-y-1">
                          <label
                            htmlFor="cpa-claude-fingerprint"
                            className="block text-caption font-medium text-fg-1"
                          >
                            {t("providerLibrary.cpaTab.fingerprintLabel", {
                              defaultValue: "请求指纹配置",
                            })}
                          </label>
                          <Select
                            value={fingerprintProfile || "__default__"}
                            onValueChange={(value) =>
                              setFingerprintProfile(
                                value === "__default__" ? "" : value,
                              )
                            }
                          >
                            <SelectTrigger id="cpa-claude-fingerprint">
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value="__default__">
                                {t("providerLibrary.cpaTab.fingerprintDefault", {
                                  defaultValue: "默认（透传调用方指纹）",
                                })}
                              </SelectItem>
                              <SelectItem value="claude-code-cli">
                                Claude Code CLI (claude-code-cli)
                              </SelectItem>
                            </SelectContent>
                          </Select>
                        </div>

                        <div className="flex items-center justify-between gap-3 rounded-control border border-border bg-surface px-3 py-2">
                          <div className="min-w-0 space-y-0.5">
                            <div className="text-caption font-medium text-fg-1">
                              {t(
                                "providerLibrary.cpaTab.rebuildMidSystemLabel",
                                {
                                  defaultValue: "重建中间系统消息",
                                },
                              )}
                            </div>
                            <p className="text-[11px] text-fg-3">
                              rebuild-mid-system-message
                            </p>
                          </div>
                          <Switch
                            checked={rebuildMidSystemMessage}
                            aria-label={t(
                              "providerLibrary.cpaTab.rebuildMidSystemLabel",
                              {
                                defaultValue: "重建中间系统消息",
                              },
                            )}
                            onCheckedChange={setRebuildMidSystemMessage}
                          />
                        </div>
                      </div>

                      <div className="space-y-2.5 border-t border-border/70 pt-2.5">
                        <div className="flex items-center justify-between gap-3">
                          <div className="min-w-0 space-y-0.5">
                            <div className="text-caption font-medium text-fg-1">
                              {t("providerLibrary.cpaTab.cloakTitle", {
                                defaultValue: "请求伪装 (Cloak)",
                              })}
                            </div>
                            <p className="text-[11px] text-fg-3">
                              {t("providerLibrary.cpaTab.cloakHint", {
                                defaultValue:
                                  "按 CPA 规则对非官方客户端请求应用伪装模式、严格检查与敏感词处理。",
                              })}
                            </p>
                          </div>
                          <Switch
                            checked={cloakEnabled}
                            aria-label={t("providerLibrary.cpaTab.cloakTitle", {
                              defaultValue: "请求伪装 (Cloak)",
                            })}
                            onCheckedChange={setCloakEnabled}
                          />
                        </div>

                        {cloakEnabled && (
                          <div className="space-y-2.5 rounded-control border border-border bg-surface p-3">
                            <div className="grid gap-3 sm:grid-cols-3">
                              <div className="space-y-1">
                                <label
                                  htmlFor="cpa-claude-cloak-mode"
                                  className="block text-[11px] font-medium text-fg-2"
                                >
                                  {t("providerLibrary.cpaTab.cloakMode", {
                                    defaultValue: "伪装模式",
                                  })}
                                </label>
                                <Select
                                  value={cloakMode}
                                  onValueChange={setCloakMode}
                                >
                                  <SelectTrigger id="cpa-claude-cloak-mode">
                                    <SelectValue />
                                  </SelectTrigger>
                                  <SelectContent>
                                    <SelectItem value="auto">auto</SelectItem>
                                    <SelectItem value="always">always</SelectItem>
                                    <SelectItem value="never">never</SelectItem>
                                  </SelectContent>
                                </Select>
                              </div>

                              <label className="flex items-center justify-between gap-2 rounded-control border border-border px-2.5 py-2 text-caption text-fg-1">
                                <span>
                                  {t("providerLibrary.cpaTab.cloakStrict", {
                                    defaultValue: "严格模式",
                                  })}
                                </span>
                                <Switch
                                  checked={cloakStrictMode}
                                  onCheckedChange={setCloakStrictMode}
                                />
                              </label>

                              <label className="flex items-center justify-between gap-2 rounded-control border border-border px-2.5 py-2 text-caption text-fg-1">
                                <span>
                                  {t("providerLibrary.cpaTab.cloakCacheUid", {
                                    defaultValue: "缓存用户 ID",
                                  })}
                                </span>
                                <Switch
                                  checked={cloakCacheUserId}
                                  onCheckedChange={setCloakCacheUserId}
                                />
                              </label>
                            </div>

                            <div className="space-y-1">
                              <label
                                htmlFor="cpa-claude-cloak-words"
                                className="block text-[11px] font-medium text-fg-2"
                              >
                                {t(
                                  "providerLibrary.cpaTab.cloakSensitiveWords",
                                  {
                                    defaultValue: "敏感词列表（每行或逗号分隔）",
                                  },
                                )}
                              </label>
                              <textarea
                                id="cpa-claude-cloak-words"
                                rows={2}
                                value={cloakSensitiveWordsText}
                                onChange={(e) =>
                                  setCloakSensitiveWordsText(e.target.value)
                                }
                                placeholder="word1&#10;word2"
                                className={cn(
                                  fieldClass,
                                  "min-h-[60px] py-1.5 font-mono text-caption",
                                )}
                              />
                            </div>
                          </div>
                        )}
                      </div>
                    </>
                  )}
                </div>
              )}
            </div>
          )}

          {/* Models mapping */}
          <div className="space-y-2.5 border-t border-border pt-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-caption font-medium text-fg-1">
                <span>
                  {t("providerLibrary.cpaTab.modelsSection", {
                    defaultValue: "模型白名单与别名映射",
                  })}
                </span>
                {configuredModelCount > 0 && (
                  <Badge variant="secondary" className="text-badge">
                    {configuredModelCount}
                  </Badge>
                )}
                <HelpTip
                  title={t("providerLibrary.cpaTab.modelsSection", {
                    defaultValue: "模型白名单与别名映射",
                  })}
                >
                  {t("providerLibrary.cpaTab.modelsHint", {
                    defaultValue:
                      "留空时使用 CPA 内置模型目录；可直接从上游 /models 端点获取，或配置别名将客户端模型名改写为上游模型名。",
                  })}
                </HelpTip>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {canDiscoverModels && (
                  <Button
                    type="button"
                    size="compact"
                    variant={discoveryOpen ? "secondary" : "outline"}
                    onClick={() => setDiscoveryOpen((prev) => !prev)}
                  >
                    <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
                    {t("providerLibrary.cpaTab.fetchFromModels", {
                      defaultValue: "从 /models 获取",
                    })}
                  </Button>
                )}
                <Button
                  type="button"
                  size="compact"
                  variant="outline"
                  onClick={() => {
                    setModelFilter("");
                    setModels((prev) => [
                      ...prev,
                      {
                        id: nextDraftId("model"),
                        name: "",
                        alias: "",
                        forceMapping: false,
                        inputModalitiesText: "",
                        outputModalitiesText: "",
                        thinking: null,
                      },
                    ]);
                  }}
                >
                  <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                  {t("providerLibrary.cpaTab.addModel", {
                    defaultValue: "添加模型",
                  })}
                </Button>
              </div>
            </div>

            {canDiscoverModels && discoveryOpen && (
              <CpaModelDiscoveryPanel
                bucket={bucket}
                baseUrl={baseUrl}
                apiKey={primaryDraftKey?.apiKey ?? ""}
                proxyUrl={effectiveDiscoveryProxy}
                headers={compiledDraftHeaders}
                configuredModels={models}
                multiCredentialBlocked={multiCredentialBlocked}
                onApplyModels={handleApplyDiscoveredModels}
                onRemoveMissingRows={handleRemoveMissingModelRows}
                onDiscoveredModelsChange={setDiscoveredCache}
                onClose={() => setDiscoveryOpen(false)}
              />
            )}

            {(models.length > 5 || modelFilter.trim().length > 0) && (
              <SearchField
                value={modelFilter}
                onValueChange={setModelFilter}
                clearLabel={t("common.clear", { defaultValue: "清除" })}
                aria-label={t("providerLibrary.cpaTab.filterModelsAria", {
                  defaultValue: "筛选已配置模型",
                })}
                placeholder={t(
                  "providerLibrary.cpaTab.filterModelsPlaceholder",
                  {
                    defaultValue: "筛选已配置的模型名或别名...",
                  },
                )}
                className="h-control-sm text-caption"
              />
            )}

            {models.length > 0 && (
              <div className="space-y-2">
                <div className="hidden grid-cols-[1fr_1fr_auto] gap-2 px-2 text-[11px] text-fg-3 sm:grid">
                  <span>
                    {t("providerLibrary.cpaTab.modelUpstreamColumn", {
                      defaultValue: "上游模型 ID (name)",
                    })}
                  </span>
                  <span>
                    {t("providerLibrary.cpaTab.modelAliasColumn", {
                      defaultValue: "客户端别名 (alias，可选)",
                    })}
                  </span>
                  <span className="w-24" />
                </div>
                {filteredModels.length === 0 ? (
                  <p className="py-3 text-center text-caption text-fg-3">
                    {t("providerLibrary.cpaTab.noMatchingModels", {
                      defaultValue: "没有匹配的模型",
                    })}
                  </p>
                ) : (
                  filteredModels.map((row, idx) => {
                    const thinkingInfo = extractThinkingLevels(row.thinking);
                    const hasModelMeta =
                      Boolean(row.inputModalitiesText.trim()) ||
                      Boolean(row.outputModalitiesText.trim()) ||
                      thinkingInfo.configured;
                    const rowExpanded = expandedModelIds.has(row.id);

                    return (
                      <div
                        key={row.id}
                        className="space-y-2 rounded-control border border-border bg-subtle/40 p-2"
                      >
                        <div className="flex flex-wrap items-center gap-2">
                          <Input
                            value={row.name}
                            aria-label={`Upstream model #${idx + 1}`}
                            onChange={(e) =>
                              setModels((prev) =>
                                prev.map((m) =>
                                  m.id === row.id
                                    ? { ...m, name: e.target.value }
                                    : m,
                                ),
                              )
                            }
                            placeholder={modelNamePlaceholderForBucket(bucket)}
                            className="min-w-[160px] flex-1 font-mono"
                          />
                          <Input
                            value={row.alias}
                            aria-label={`Model alias #${idx + 1}`}
                            onChange={(e) =>
                              setModels((prev) =>
                                prev.map((m) =>
                                  m.id === row.id
                                    ? { ...m, alias: e.target.value }
                                    : m,
                                ),
                              )
                            }
                            placeholder={t(
                              "providerLibrary.cpaTab.modelAliasPlaceholder",
                              {
                                defaultValue: "客户端别名（alias，可选）",
                              },
                            )}
                            className="min-w-[160px] flex-1 font-mono"
                          />
                          <label
                            className="flex items-center gap-1.5 text-caption text-fg-2"
                            title={t(
                              "providerLibrary.cpaTab.forceMappingTooltip",
                              {
                                defaultValue:
                                  "启用后强制将上游响应中的 model 字段改写为客户端别名",
                              },
                            )}
                          >
                            <Checkbox
                              checked={row.forceMapping}
                              onCheckedChange={(checked) =>
                                setModels((prev) =>
                                  prev.map((m) =>
                                    m.id === row.id
                                      ? { ...m, forceMapping: checked === true }
                                      : m,
                                  ),
                                )
                              }
                            />
                            <span>force</span>
                          </label>
                          {isOpenAiCompat && (
                            <Button
                              type="button"
                              size="compact"
                              variant={hasModelMeta ? "secondary" : "ghost"}
                              aria-label={t(
                                "providerLibrary.cpaTab.modelAdvancedAria",
                                {
                                  defaultValue: "配置模型模态与思考等级",
                                },
                              )}
                              onClick={() =>
                                setExpandedModelIds((prev) => {
                                  const next = new Set(prev);
                                  if (next.has(row.id)) next.delete(row.id);
                                  else next.add(row.id);
                                  return next;
                                })
                              }
                            >
                              <SlidersHorizontal
                                className="h-3.5 w-3.5"
                                aria-hidden="true"
                              />
                            </Button>
                          )}
                          <Button
                            type="button"
                            size="compact"
                            variant="ghost"
                            aria-label={t(
                              "providerLibrary.cpaTab.removeModel",
                              {
                                defaultValue: "移除模型",
                              },
                            )}
                            onClick={() =>
                              setModels((prev) =>
                                prev.filter((m) => m.id !== row.id),
                              )
                            }
                          >
                            <Trash2
                              className="h-3.5 w-3.5 text-fg-3"
                              aria-hidden="true"
                            />
                          </Button>
                        </div>

                        {isOpenAiCompat && rowExpanded && (
                          <div className="space-y-2.5 border-t border-border/70 pt-2">
                            <div className="grid gap-2 sm:grid-cols-2">
                              <Input
                                value={row.inputModalitiesText}
                                aria-label={`Input modalities #${idx + 1}`}
                                onChange={(e) =>
                                  setModels((prev) =>
                                    prev.map((m) =>
                                      m.id === row.id
                                        ? {
                                            ...m,
                                            inputModalitiesText: e.target.value,
                                          }
                                        : m,
                                    ),
                                  )
                                }
                                placeholder={t(
                                  "providerLibrary.cpaTab.inputModalitiesPlaceholder",
                                  {
                                    defaultValue: "输入模态：text, image",
                                  },
                                )}
                                className="font-mono text-caption"
                              />
                              <Input
                                value={row.outputModalitiesText}
                                aria-label={`Output modalities #${idx + 1}`}
                                onChange={(e) =>
                                  setModels((prev) =>
                                    prev.map((m) =>
                                      m.id === row.id
                                        ? {
                                            ...m,
                                            outputModalitiesText:
                                              e.target.value,
                                          }
                                        : m,
                                    ),
                                  )
                                }
                                placeholder={t(
                                  "providerLibrary.cpaTab.outputModalitiesPlaceholder",
                                  {
                                    defaultValue: "输出模态：text, image",
                                  },
                                )}
                                className="font-mono text-caption"
                              />
                            </div>

                            <div className="space-y-1.5 rounded-control border border-border bg-surface p-2.5">
                              <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-[11px] font-medium text-fg-2">
                                  {t("providerLibrary.cpaTab.thinkingLevels", {
                                    defaultValue: "思考等级 (thinking.levels)",
                                  })}
                                </span>
                                <label className="flex items-center gap-1.5 text-[11px] text-fg-2">
                                  <Checkbox
                                    checked={thinkingInfo.configured}
                                    onCheckedChange={(checked) => {
                                      setModels((prev) =>
                                        prev.map((m) => {
                                          if (m.id !== row.id) return m;
                                          if (checked === true) {
                                            return {
                                              ...m,
                                              thinking:
                                                buildThinkingConfigWithLevels(
                                                  m.thinking,
                                                  thinkingInfo.known.length > 0
                                                    ? thinkingInfo.known
                                                    : ["low", "medium", "high"],
                                                  thinkingInfo.unknown,
                                                ),
                                            };
                                          }
                                          return {
                                            ...m,
                                            thinking:
                                              removeThinkingLevelsConfig(
                                                m.thinking,
                                              ),
                                          };
                                        }),
                                      );
                                    }}
                                  />
                                  <span>
                                    {t(
                                      "providerLibrary.cpaTab.thinkingCustomMode",
                                      {
                                        defaultValue: "显式配置允许等级",
                                      },
                                    )}
                                  </span>
                                </label>
                              </div>

                              {thinkingInfo.configured && (
                                <div className="space-y-1.5">
                                  <div className="flex flex-wrap items-center gap-2">
                                    {KNOWN_THINKING_LEVELS.map(
                                      (level: ThinkingLevel) => {
                                        const isChecked =
                                          thinkingInfo.known.includes(level);
                                        return (
                                          <label
                                            key={level}
                                            className="flex items-center gap-1 text-[11px] font-mono text-fg-1"
                                          >
                                            <Checkbox
                                              checked={isChecked}
                                              onCheckedChange={(checked) => {
                                                const nextKnown = new Set(
                                                  thinkingInfo.known,
                                                );
                                                if (checked === true) {
                                                  nextKnown.add(level);
                                                } else {
                                                  nextKnown.delete(level);
                                                }
                                                setModels((prev) =>
                                                  prev.map((m) =>
                                                    m.id === row.id
                                                      ? {
                                                          ...m,
                                                          thinking:
                                                            buildThinkingConfigWithLevels(
                                                              m.thinking,
                                                              Array.from(
                                                                nextKnown,
                                                              ),
                                                              thinkingInfo.unknown,
                                                            ),
                                                        }
                                                      : m,
                                                  ),
                                                );
                                              }}
                                            />
                                            <span>{level}</span>
                                          </label>
                                        );
                                      },
                                    )}
                                  </div>
                                  {thinkingInfo.unknown.length > 0 && (
                                    <div className="flex flex-wrap items-center gap-1 text-[11px] text-fg-3">
                                      <span>
                                        {t("providerLibrary.cpaTab.preserveExtraLevels", {
                                          defaultValue: "Preserve extra levels:",
                                        })}
                                      </span>
                                      {thinkingInfo.unknown.map((lvl, i) => (
                                        <Badge
                                          key={i}
                                          variant="outline"
                                          className="font-mono text-[10px]"
                                        >
                                          {String(lvl)}
                                        </Badge>
                                      ))}
                                    </div>
                                  )}
                                </div>
                              )}
                            </div>
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            )}

            {!isOpenAiCompat && (
              <div className="space-y-1.5 pt-1">
                <label
                  htmlFor="cpa-group-excluded"
                  className="block text-caption font-medium text-fg-1"
                >
                  {t("providerLibrary.cpaPool.excludedModels", {
                    defaultValue: "排除模型",
                  })}
                </label>
                <textarea
                  id="cpa-group-excluded"
                  rows={2}
                  value={excludedModelsText}
                  onChange={(e) => setExcludedModelsText(e.target.value)}
                  placeholder={excludedPlaceholderForBucket(bucket)}
                  className={cn(
                    fieldClass,
                    "min-h-[60px] py-1.5 font-mono text-caption",
                  )}
                />
              </div>
            )}
          </div>

          {/* Custom Headers */}
          <div className="space-y-2.5 border-t border-border pt-4">
            <div className="flex items-center justify-between gap-2">
              <div className="text-caption font-medium text-fg-1">
                {t("providerLibrary.cpaTab.headersSection", {
                  defaultValue: "自定义请求头",
                })}
              </div>
              <Button
                type="button"
                size="compact"
                variant="outline"
                onClick={() =>
                  setHeaders((prev) => [
                    ...prev,
                    { id: nextDraftId("hdr"), key: "", value: "" },
                  ])
                }
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                {t("providerLibrary.cpaTab.addHeader", {
                  defaultValue: "添加 Header",
                })}
              </Button>
            </div>
            {headers.length > 0 && (
              <div className="space-y-2">
                {headers.map((row, idx) => (
                  <div key={row.id} className="flex items-center gap-2">
                    <Input
                      value={row.key}
                      aria-label={`Header name #${idx + 1}`}
                      onChange={(e) =>
                        setHeaders((prev) =>
                          prev.map((h) =>
                            h.id === row.id ? { ...h, key: e.target.value } : h,
                          ),
                        )
                      }
                      placeholder="Header-Name"
                      className="w-48 font-mono"
                    />
                    <Input
                      value={row.value}
                      aria-label={`Header value #${idx + 1}`}
                      onChange={(e) =>
                        setHeaders((prev) =>
                          prev.map((h) =>
                            h.id === row.id
                              ? { ...h, value: e.target.value }
                              : h,
                          ),
                        )
                      }
                      placeholder="Value"
                      className="flex-1 font-mono"
                    />
                    <Button
                      type="button"
                      size="compact"
                      variant="ghost"
                      aria-label={t("providerLibrary.cpaTab.removeHeader", {
                        defaultValue: "移除 Header",
                      })}
                      onClick={() =>
                        setHeaders((prev) =>
                          prev.filter((h) => h.id !== row.id),
                        )
                      }
                    >
                      <Trash2
                        className="h-3.5 w-3.5 text-fg-3"
                        aria-hidden="true"
                      />
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Connectivity test */}
          {canProbeConnectivity && (
            <div className="space-y-2.5 border-t border-border pt-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 text-caption font-medium text-fg-1">
                  <Activity
                    className="h-3.5 w-3.5 text-fg-2"
                    aria-hidden="true"
                  />
                  <span>
                    {t("providerLibrary.cpaTab.connectivityTest", {
                      defaultValue: "连通性测试",
                    })}
                  </span>
                </div>
                <div className="flex items-center gap-1 rounded-control border border-border bg-subtle/60 p-0.5 text-[11px]">
                  <button
                    type="button"
                    onClick={() => setProbeMode("models")}
                    className={cn(
                      "rounded-sm px-2 py-0.5 font-medium transition-colors",
                      probeMode === "models"
                        ? "bg-surface text-fg-1 shadow-xs"
                        : "text-fg-2 hover:text-fg-1",
                    )}
                  >
                    {t("providerLibrary.cpaTab.probeModelsMode", {
                      defaultValue: "/models 探测",
                    })}
                  </button>
                  <button
                    type="button"
                    onClick={() => setProbeMode("inference")}
                    className={cn(
                      "rounded-sm px-2 py-0.5 font-medium transition-colors",
                      probeMode === "inference"
                        ? "bg-surface text-fg-1 shadow-xs"
                        : "text-fg-2 hover:text-fg-1",
                    )}
                  >
                    {t("providerLibrary.cpaTab.probeInferenceMode", {
                      defaultValue: "推理请求",
                    })}
                  </button>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {probeMode === "inference" && (
                  <>
                    <Input
                      list="cpa-channel-probe-models"
                      value={probeModel}
                      onChange={(e) => setProbeModel(e.target.value)}
                      aria-label={t("providerLibrary.cpaTab.probeModelAria", {
                        defaultValue: "测试模型",
                      })}
                      placeholder={
                        probeModelCandidates[0] ||
                        modelNamePlaceholderForBucket(bucket)
                      }
                      className="min-w-[180px] flex-1 font-mono text-caption"
                    />
                    <datalist id="cpa-channel-probe-models">
                      {probeModelCandidates.map((m) => (
                        <option key={m} value={m} />
                      ))}
                    </datalist>
                  </>
                )}
                <Button
                  type="button"
                  size="compact"
                  variant="outline"
                  disabled={probing}
                  onClick={() => void handleRunConnectivityTest()}
                >
                  {probing ? (
                    <Loader2
                      className="h-3.5 w-3.5 animate-spin"
                      aria-hidden="true"
                    />
                  ) : (
                    <Activity className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  {probing
                    ? t("providerLibrary.cpaTab.testingConnectivity", {
                        defaultValue: "测试中...",
                      })
                    : t("providerLibrary.cpaTab.runConnectivityTest", {
                        defaultValue: "测试连通性",
                      })}
                </Button>
              </div>

              {probeResult && (
                <div
                  role="status"
                  className={cn(
                    "space-y-1.5 rounded-control border px-3 py-2 text-caption",
                    probeResult.ok
                      ? "border-success/35 bg-success-soft text-success-text"
                      : "border-danger/35 bg-danger-soft text-danger-text",
                  )}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-1.5">
                      {probeResult.ok ? (
                        <CheckCircle2
                          className="h-3.5 w-3.5 shrink-0"
                          aria-hidden="true"
                        />
                      ) : (
                        <XCircle
                          className="h-3.5 w-3.5 shrink-0"
                          aria-hidden="true"
                        />
                      )}
                      <span className="min-w-0 break-words font-medium">
                        {probeResult.message}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {probeResult.statusCode != null && (
                        <Badge
                          variant="outline"
                          className="font-mono text-[10px]"
                        >
                          HTTP {probeResult.statusCode}
                        </Badge>
                      )}
                      {probeResult.latencyMs > 0 && (
                        <Badge
                          variant="outline"
                          className="font-mono text-[10px]"
                        >
                          {probeResult.latencyMs} ms
                        </Badge>
                      )}
                    </div>
                  </div>
                  {probeResult.endpoint && (
                    <div className="truncate font-mono text-[11px] opacity-80">
                      {probeResult.endpoint}
                    </div>
                  )}
                  {probeResult.responseBody && (
                    <div>
                      <button
                        type="button"
                        onClick={() => setProbeDetailOpen((prev) => !prev)}
                        className="text-[11px] underline underline-offset-2 opacity-85 hover:opacity-100"
                      >
                        {probeDetailOpen
                          ? t("providerLibrary.cpaTab.hideErrorBody", {
                              defaultValue: "收起响应详情",
                            })
                          : t("providerLibrary.cpaTab.showErrorBody", {
                              defaultValue: "查看响应详情",
                            })}
                      </button>
                      {probeDetailOpen && (
                        <pre className="mt-1.5 max-h-40 overflow-auto rounded-control border border-border/60 bg-surface/80 p-2 font-mono text-[11px] text-fg-1">
                          {probeResult.responseBody}
                        </pre>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {/* Sticky footer actions with in-place delete confirmation */}
          {showFooter && (
            <div className="sticky bottom-0 z-10 -mx-5 -mb-5 rounded-b-panel border-t border-border/80 bg-surface/95 px-5 py-3 backdrop-blur-md">
            {isEdit && group && confirmingDelete && onDelete ? (
              <div
                role="alert"
                className="flex flex-wrap items-center justify-between gap-3 rounded-[8px] border border-danger/30 bg-danger-soft/70 px-3 py-2 text-xs"
              >
                <p className="min-w-0 flex-1 font-medium text-danger-text">
                  {t("providerLibrary.cpaTab.confirmDeleteMessage", {
                    name:
                      group.name ||
                      t("providerLibrary.cpaTab.unnamedGroup", {
                        index: group.index + 1,
                        defaultValue: `未命名渠道 #${group.index + 1}`,
                      }),
                    defaultValue: `确认从当前 CPA 中删除渠道「${group.name || `#${group.index + 1}`}」？删除后将立即生效。`,
                  })}
                </p>
                <div className="flex shrink-0 items-center gap-1.5">
                  <Button
                    type="button"
                    size="compact"
                    variant="outline"
                    disabled={isDeleting}
                    onClick={() => setConfirmingDelete(false)}
                  >
                    {t("common.cancel")}
                  </Button>
                  <Button
                    type="button"
                    size="compact"
                    variant="destructive"
                    disabled={isDeleting}
                    onClick={() => void onDelete(group)}
                  >
                    {t("common.delete")}
                  </Button>
                </div>
              </div>
            ) : (
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  {isEdit && onDelete && (
                    <Button
                      type="button"
                      size="compact"
                      variant="ghost"
                      className="text-danger-text hover:bg-danger-soft hover:text-danger-text"
                      disabled={isSaving || isDeleting}
                      onClick={() => setConfirmingDelete(true)}
                    >
                      <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                      {t("common.delete")}
                    </Button>
                  )}
                  {!isEdit && onCancelCreate && (
                    <Button
                      type="button"
                      size="compact"
                      variant="outline"
                      disabled={isSaving}
                      onClick={onCancelCreate}
                    >
                      {t("common.cancel")}
                    </Button>
                  )}
                </div>

                <Button
                  type="submit"
                  size="compact"
                  disabled={isSaving || isDeleting}
                >
                  {isSaving ? (
                    <Loader2
                      className="h-3.5 w-3.5 animate-spin"
                      aria-hidden="true"
                    />
                  ) : (
                    <Save className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  {isEdit
                    ? t("common.save", { defaultValue: "保存" })
                    : t("providerLibrary.cpaTab.createAction", {
                        defaultValue: "创建 CPA 渠道",
                      })}
                </Button>
              </div>
            )}
          </div>
          )}
      </form>
    </>
  );

  if (embedded) {
    return <div className="space-y-4">{formContent}</div>;
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto scroll-stable px-5 pb-8 pt-4 lg:px-6">
      <div className="mx-auto w-full max-w-3xl space-y-4">{formContent}</div>
    </div>
  );
}

export interface CpaApiKeyProvidersTabProps {
  localProvidersById?: Record<string, UnifiedProvider>;
  onJumpToLocalProvider?: (providerId: string) => void;
  onImportToLocalLibrary?: (draft: ParsedUnifiedPaste) => void;
}

export function CpaApiKeyProvidersTab({
  localProvidersById = {},
  onJumpToLocalProvider,
  onImportToLocalLibrary,
}: CpaApiKeyProvidersTabProps) {
  const { t } = useTranslation();
  const resident = useCpaResidentStatus(true);
  const serverConfig = useCpaResidentServerConfig(true);
  const residentRunning = resident.data?.running === true;
  const isRemote = resident.data?.mode === "remote";

  const groupsQuery = useCpaApiKeyGroups(residentRunning);
  const saveMutation = useSaveCpaApiKeyGroup();
  const deleteMutation = useDeleteCpaApiKeyGroup();
  const toggleMutation = useToggleCpaApiKeyGroup();

  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [bucketFilter, setBucketFilter] = useState<BucketFilter>("all");
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [mobileDetailOpen, setMobileDetailOpen] = useState(false);

  const groups = groupsQuery.data?.groups ?? [];

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return groups.filter((group) => {
      if (statusFilter === "enabled" && group.disabled) return false;
      if (statusFilter === "disabled" && !group.disabled) return false;
      if (bucketFilter !== "all" && group.bucket !== bucketFilter) return false;
      if (!q) return true;
      const localName = group.apProviderId
        ? localProvidersById[group.apProviderId]?.name
        : undefined;
      return [
        group.name,
        localName,
        group.bucket,
        group.baseUrl,
        group.prefix,
        ...group.models.map((m) => m.name),
        ...group.models.map((m) => m.alias),
      ].some((field) => field?.toLowerCase().includes(q));
    });
  }, [groups, statusFilter, bucketFilter, search, localProvidersById]);

  const effectiveSelected = useMemo(() => {
    if (creating) return null;
    if (selectedKey) {
      const exact = filtered.find((g) => groupSelectionKey(g) === selectedKey);
      if (exact) return exact;
    }
    return filtered[0] ?? null;
  }, [creating, filtered, selectedKey]);

  const disabledCount = useMemo(
    () => groups.filter((g) => g.disabled).length,
    [groups],
  );
  const enabledCount = groups.length - disabledCount;

  const targetAddressLabel = isRemote
    ? resident.data?.remoteUrl ||
      serverConfig.data?.remoteManagementUrl ||
      t("providerLibrary.cpaTab.remoteUnconfigured", {
        defaultValue: "远程 CPA",
      })
    : `${resident.data?.host ?? resident.data?.configuredHost ?? "127.0.0.1"}:${resident.data?.port ?? resident.data?.configuredPort ?? 8317}`;

  const handleToggleGroup = async (group: CpaApiKeyGroup, enabled: boolean) => {
    try {
      await toggleMutation.mutateAsync({
        target: {
          bucket: group.bucket,
          index: group.index,
          originalName: group.name ?? null,
        },
        disabled: !enabled,
      });
      toast.success(
        enabled
          ? t("providerLibrary.cpaTab.enabledToast", {
              defaultValue: "已启用 CPA 渠道",
            })
          : t("providerLibrary.cpaTab.disabledToast", {
              defaultValue: "已禁用 CPA 渠道",
            }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err));
    }
  };

  const handleSaveGroup = async (input: SaveCpaApiKeyGroupInput) => {
    const snapshot = await saveMutation.mutateAsync(input);
    const savedName = input.group.name?.trim() || null;
    const matched =
      (savedName &&
        snapshot.groups.find(
          (g) => g.bucket === input.group.bucket && g.name === savedName,
        )) ||
      [...snapshot.groups]
        .reverse()
        .find((g) => g.bucket === input.group.bucket && !g.managedByAp);
    if (matched) {
      setSelectedKey(groupSelectionKey(matched));
    }
    setCreating(false);
    toast.success(
      input.target
        ? t("providerLibrary.cpaTab.saved", { defaultValue: "已更新 CPA 渠道" })
        : t("providerLibrary.cpaTab.created", {
            defaultValue: "已创建 CPA 渠道",
          }),
    );
  };

  const handleDeleteGroup = async (group: CpaApiKeyGroup) => {
    try {
      await deleteMutation.mutateAsync({
        bucket: group.bucket,
        index: group.index,
        originalName: group.name ?? null,
      });
      setSelectedKey(null);
      setMobileDetailOpen(false);
      toast.success(
        t("providerLibrary.cpaTab.deleted", {
          defaultValue: "已删除 CPA 渠道",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err));
    }
  };

  const defaultCreateBucket: CpaApiKeyBucket =
    bucketFilter !== "all" ? bucketFilter : "claude";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Connection target strip */}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border bg-subtle/35 px-6 py-2.5">
        <div className="flex min-w-0 flex-wrap items-center gap-2 text-caption">
          {isRemote ? (
            <Cloud
              className="h-4 w-4 shrink-0 text-action-text"
              aria-hidden="true"
            />
          ) : (
            <Laptop className="h-4 w-4 shrink-0 text-fg-2" aria-hidden="true" />
          )}
          <Badge
            variant={isRemote ? "default" : "secondary"}
            className="text-badge"
          >
            {isRemote
              ? t("providerLibrary.cpaTab.remoteTarget", {
                  defaultValue: "远程 CPA",
                })
              : t("providerLibrary.cpaTab.localTarget", {
                  defaultValue: "本地常驻 CPA",
                })}
          </Badge>
          <span className="truncate font-mono text-fg-1">
            {targetAddressLabel}
          </span>
          <Badge
            variant={residentRunning ? "outline" : "destructive"}
            className="text-badge"
          >
            {residentRunning
              ? t("providerLibrary.cpaTab.connected", {
                  defaultValue: "已连接",
                })
              : t("providerLibrary.cpaTab.disconnected", {
                  defaultValue: "未连接",
                })}
          </Badge>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button
            type="button"
            size="compact"
            variant="outline"
            disabled={!residentRunning || groupsQuery.isFetching}
            onClick={() => void groupsQuery.refetch()}
          >
            <RefreshCw
              className={cn(
                "h-3.5 w-3.5",
                groupsQuery.isFetching && "animate-spin",
              )}
              aria-hidden="true"
            />
            {t("common.refresh", { defaultValue: "刷新" })}
          </Button>
          <Button
            type="button"
            size="compact"
            disabled={!residentRunning}
            onClick={() => {
              setCreating(true);
              setMobileDetailOpen(true);
            }}
          >
            <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            {t("providerLibrary.cpaTab.newChannel", {
              defaultValue: "新建 CPA 渠道",
            })}
          </Button>
        </div>
      </div>

      {/* Main content area */}
      {resident.isPending ? (
        <div className="flex flex-1 items-center justify-center p-8">
          <p role="status" className="text-sm text-fg-2">
            {t("common.loading")}
          </p>
        </div>
      ) : !residentRunning ? (
        <div className="flex flex-1 items-center justify-center p-6">
          <div className={cn("max-w-md space-y-2 p-6 text-center", SURFACE_CARD_CLASS)}>
            <div className="mx-auto flex h-10 w-10 items-center justify-center rounded-full border border-border bg-subtle text-fg-2">
              <Server className="h-5 w-5" aria-hidden="true" />
            </div>
            <h2 className="text-base font-semibold text-fg-1">
              {isRemote
                ? t("providerLibrary.cpaTab.remoteOfflineTitle", {
                    defaultValue: "当前未连接到远程 CPA",
                  })
                : t("providerLibrary.cpaTab.localOfflineTitle", {
                    defaultValue: "常驻 CPA 内核未运行",
                  })}
            </h2>
            <p className="text-caption leading-relaxed text-fg-2">
              {resident.data?.lastError ||
                t("providerLibrary.cpaTab.offlineDescription", {
                  defaultValue:
                    "请先在「设置 → 路由与网关」确认本地 CPA 已启动或远程 CPA 管理连接正常。",
                })}
            </p>
          </div>
        </div>
      ) : groupsQuery.isPending ? (
        <div className="flex flex-1 items-center justify-center p-8">
          <p role="status" className="text-sm text-fg-2">
            {t("common.loading")}
          </p>
        </div>
      ) : groupsQuery.isError ? (
        <div className="flex flex-1 items-center justify-center p-6">
          <div className="max-w-md space-y-3 rounded-panel border border-danger-border bg-danger-soft/40 p-5 text-center">
            <p className="text-body font-medium text-danger-text">
              {t("providerLibrary.cpaTab.loadFailed", {
                defaultValue: "读取 CPA api-keys 渠道失败",
              })}
            </p>
            <p className="text-caption text-fg-2">
              {extractErrorMessage(groupsQuery.error)}
            </p>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => void groupsQuery.refetch()}
            >
              {t("common.retry", { defaultValue: "重试" })}
            </Button>
          </div>
        </div>
      ) : groups.length === 0 && !creating ? (
        <div className="flex flex-1 items-center justify-center p-6">
          <div className={cn("max-w-lg space-y-3 p-6 text-center", SURFACE_CARD_CLASS)}>
            <div className="mx-auto flex h-11 w-11 items-center justify-center rounded-full border border-action-border bg-action-soft text-action-text">
              <KeyRound className="h-5 w-5" aria-hidden="true" />
            </div>
            <h2 className="text-base font-semibold text-fg-1">
              {t("providerLibrary.cpaTab.emptyTitle", {
                defaultValue: "当前 CPA 还没有 API Key 上游渠道",
              })}
            </h2>
            <p className="text-caption leading-relaxed text-fg-2">
              {t("providerLibrary.cpaTab.emptyDescription", {
                defaultValue:
                  "你可以直接在这里为当前 CPA 新建多 Key 上游渠道，或在「我的供应商」中将本地直连配置一键复制到 CPA。",
              })}
            </p>
            <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
              <Button
                type="button"
                size="sm"
                onClick={() => {
                  setCreating(true);
                  setMobileDetailOpen(true);
                }}
              >
                <Plus className="h-4 w-4" aria-hidden="true" />
                {t("providerLibrary.cpaTab.newChannel", {
                  defaultValue: "新建 CPA 渠道",
                })}
              </Button>
            </div>
          </div>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col lg:grid lg:grid-cols-[340px_minmax(0,1fr)]">
          {/* Left Master List */}
          <aside
            aria-label={t("providerLibrary.cpaTab.listAria", {
              defaultValue: "CPA 渠道列表",
            })}
            className={cn(
              "flex min-h-0 flex-col border-border lg:border-e",
              mobileDetailOpen ? "hidden lg:flex" : "flex flex-1 lg:flex-none",
            )}
          >
            <div className="shrink-0 space-y-2.5 border-b border-border px-4 py-3">
              <SearchField
                value={search}
                onValueChange={setSearch}
                clearLabel={t("common.clear", { defaultValue: "清除" })}
                aria-label={t("providerLibrary.cpaTab.searchAria", {
                  defaultValue: "搜索 CPA 渠道",
                })}
                placeholder={t("providerLibrary.cpaTab.searchPlaceholder", {
                  defaultValue: "搜索名称、地址、前缀或模型...",
                })}
                className="h-control-sm text-caption"
                pageShortcut
              />

              {/* Status filter */}
              <div className="flex flex-wrap gap-1">
                {(
                  [
                    [
                      "all",
                      `${t("common.all", { defaultValue: "全部" })} (${groups.length})`,
                    ],
                    [
                      "enabled",
                      `${t("providerLibrary.cpaTab.statusEnabled", { defaultValue: "已启用" })} (${enabledCount})`,
                    ],
                    [
                      "disabled",
                      `${t("providerLibrary.cpaTab.statusDisabled", { defaultValue: "已禁用" })} (${disabledCount})`,
                    ],
                  ] as Array<[StatusFilter, string]>
                ).map(([value, label]) => (
                  <button
                    key={value}
                    type="button"
                    onClick={() => setStatusFilter(value)}
                    className={cn(
                      "rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors",
                      statusFilter === value
                        ? "bg-action-soft text-action-text"
                        : "bg-subtle text-fg-2 hover:text-fg-1",
                    )}
                  >
                    {label}
                  </button>
                ))}
              </div>

              {/* Bucket filter */}
              <div className="flex flex-wrap gap-1">
                <button
                  type="button"
                  onClick={() => setBucketFilter("all")}
                  className={cn(
                    "rounded-full border px-2 py-0.5 text-[11px] transition-colors",
                    bucketFilter === "all"
                      ? "border-action-border bg-action-soft/50 text-action-text"
                      : "border-border bg-surface text-fg-2 hover:text-fg-1",
                  )}
                >
                  {t("providerLibrary.cpaTab.allBuckets", {
                    defaultValue: "全部协议",
                  })}
                </button>
                {CPA_API_KEY_BUCKETS.map((b) => (
                  <button
                    key={b}
                    type="button"
                    onClick={() => setBucketFilter(b)}
                    className={cn(
                      "rounded-full border px-2 py-0.5 text-[11px] transition-colors",
                      bucketFilter === b
                        ? "border-action-border bg-action-soft/50 text-action-text"
                        : "border-border bg-surface text-fg-2 hover:text-fg-1",
                    )}
                  >
                    {BUCKET_SHORT_LABELS[b] ?? b}
                  </button>
                ))}
              </div>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto p-3">
              {filtered.length === 0 ? (
                <p className="px-2 py-6 text-center text-caption text-fg-3">
                  {t("providerLibrary.noMatches", {
                    defaultValue: "没有匹配的渠道",
                  })}
                </p>
              ) : (
                <ul className="space-y-1.5">
                  {filtered.map((group) => {
                    const key = groupSelectionKey(group);
                    const selected =
                      !creating &&
                      effectiveSelected !== null &&
                      groupSelectionKey(effectiveSelected) === key;
                    const localProvider = group.apProviderId
                      ? localProvidersById[group.apProviderId]
                      : undefined;
                    const displayTitle =
                      localProvider?.name ??
                      group.name ??
                      t("providerLibrary.cpaTab.unnamedGroup", {
                        index: group.index + 1,
                        defaultValue: `未命名渠道 #${group.index + 1}`,
                      });
                    return (
                      <li key={key}>
                        <div
                          className={cn(
                            "flex w-full items-start gap-2.5 rounded-panel border px-3 py-2.5 transition-colors",
                            selected
                              ? "border-action-border/80 bg-selected shadow-v7-card"
                              : "border-transparent bg-transparent hover:bg-subtle/75",
                            group.disabled && "opacity-65",
                          )}
                        >
                          <button
                            type="button"
                            aria-current={selected ? "true" : undefined}
                            onClick={() => {
                              setCreating(false);
                              setSelectedKey(key);
                              setMobileDetailOpen(true);
                            }}
                            className="flex min-w-0 flex-1 items-start gap-2.5 text-start focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          >
                            <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-control border border-border bg-surface text-fg-2">
                              {group.managedByAp ? (
                                <Lock
                                  className="h-4 w-4 text-action-text"
                                  aria-hidden="true"
                                />
                              ) : (
                                <KeyRound
                                  className="h-4 w-4"
                                  aria-hidden="true"
                                />
                              )}
                            </div>
                            <div className="min-w-0 flex-1 space-y-1">
                              <div className="flex items-center justify-between gap-2">
                                <span className="truncate text-body font-medium text-fg-1">
                                  {displayTitle}
                                </span>
                              </div>
                              <div className="flex flex-wrap items-center gap-1">
                                <span className="rounded-full border border-border bg-surface px-1.5 py-0.5 text-[10px] leading-none text-fg-2">
                                  {BUCKET_SHORT_LABELS[group.bucket] ??
                                    group.bucket}
                                </span>
                                {group.disabled && (
                                  <span className="rounded-full border border-border bg-subtle px-1.5 py-0.5 text-[10px] leading-none text-fg-3">
                                    {t("providerLibrary.cpaTab.disabledBadge", {
                                      defaultValue: "已禁用",
                                    })}
                                  </span>
                                )}
                                {group.managedByAp && (
                                  <span className="rounded-full bg-action-soft px-1.5 py-0.5 text-[10px] leading-none text-action-text">
                                    {t(
                                      "providerLibrary.cpaTab.apManagedShort",
                                      {
                                        defaultValue: "AP 托管",
                                      },
                                    )}
                                  </span>
                                )}
                                <span className="rounded-full border border-border px-1.5 py-0.5 text-[10px] leading-none text-fg-3">
                                  {`${group.keys.length} Key${group.keys.length !== 1 ? "s" : ""}`}
                                </span>
                                {group.prefix && (
                                  <span className="rounded-full border border-border px-1.5 py-0.5 font-mono text-[10px] leading-none text-fg-3">
                                    {group.prefix}/
                                  </span>
                                )}
                              </div>
                              {group.baseUrl && (
                                <p className="truncate font-mono text-[11px] text-fg-3">
                                  {compactHost(group.baseUrl)}
                                </p>
                              )}
                            </div>
                          </button>
                          {!group.managedByAp && (
                            <div className="mt-1 shrink-0">
                              <Switch
                                checked={!group.disabled}
                                disabled={toggleMutation.isPending}
                                aria-label={t(
                                  "providerLibrary.cpaTab.toggleEnabledAria",
                                  {
                                    defaultValue: `启用或禁用 ${displayTitle}`,
                                  },
                                )}
                                onCheckedChange={(checked) =>
                                  void handleToggleGroup(group, checked)
                                }
                              />
                            </div>
                          )}
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          </aside>

          {/* Right Detail Workspace */}
          <section
            aria-label={t("providerLibrary.cpaTab.detailAria", {
              defaultValue: "CPA 渠道详情与编辑",
            })}
            className={cn(
              "flex min-h-0 flex-1 flex-col",
              !mobileDetailOpen && "hidden lg:flex",
            )}
          >
            {creating ? (
              <CpaApiKeyGroupForm
                key={`create-${defaultCreateBucket}`}
                group={null}
                defaultBucket={defaultCreateBucket}
                isSaving={saveMutation.isPending}
                isDeleting={false}
                isToggling={false}
                onSave={handleSaveGroup}
                onCancelCreate={() => {
                  setCreating(false);
                  setMobileDetailOpen(false);
                }}
                onBackMobile={() => {
                  setCreating(false);
                  setMobileDetailOpen(false);
                }}
              />
            ) : effectiveSelected ? (
              effectiveSelected.managedByAp ? (
                <CpaApManagedGroupDetail
                  key={groupSelectionKey(effectiveSelected)}
                  group={effectiveSelected}
                  localProvider={
                    effectiveSelected.apProviderId
                      ? (localProvidersById[effectiveSelected.apProviderId] ??
                        null)
                      : null
                  }
                  onJumpToLocalProvider={onJumpToLocalProvider}
                  onBackMobile={() => setMobileDetailOpen(false)}
                />
              ) : (
                <CpaApiKeyGroupForm
                  key={groupSelectionKey(effectiveSelected)}
                  group={effectiveSelected}
                  defaultBucket={defaultCreateBucket}
                  isSaving={saveMutation.isPending}
                  isDeleting={deleteMutation.isPending}
                  isToggling={toggleMutation.isPending}
                  onSave={handleSaveGroup}
                  onDelete={handleDeleteGroup}
                  onToggleEnabled={handleToggleGroup}
                  onImportToLocal={
                    onImportToLocalLibrary
                      ? (g) =>
                          onImportToLocalLibrary(
                            buildImportDraftFromCpaGroup(g),
                          )
                      : undefined
                  }
                  onBackMobile={() => setMobileDetailOpen(false)}
                />
              )
            ) : (
              <div className="flex flex-1 items-center justify-center p-8 text-caption text-fg-3">
                {t("providerLibrary.cpaTab.selectPrompt", {
                  defaultValue: "从左侧选择一个 CPA 渠道查看或编辑",
                })}
              </div>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
