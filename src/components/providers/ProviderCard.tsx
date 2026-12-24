import { useMemo, useState, useEffect } from "react";
import { motion } from "framer-motion";
import {
  Activity,
  Copy,
  Gauge,
  GripVertical,
  ChevronDown,
  ChevronUp,
  Pencil,
  Sparkles,
  SquareTerminal,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type {
  DraggableAttributes,
  DraggableSyntheticListeners,
} from "@dnd-kit/core";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { cn } from "@/lib/utils";
import { ProviderIconBox } from "@/components/ProviderIconBox";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  PointerContextMenu,
  type ContextMenuItemDef,
  type ContextMenuPosition,
} from "@/components/ui/pointer-context-menu";
import UsageFooter from "@/components/UsageFooter";
import SubscriptionQuotaFooter from "@/components/SubscriptionQuotaFooter";
import { TEMPLATE_TYPES } from "@/config/constants";
import {
  extractCodexExperimentalBearerToken,
  extractProviderBaseUrl,
} from "@/utils/codexConfigUtils";
import {
  copilotByokConfigOf,
  copilotEnvOf,
  isCopilotByok,
} from "@/config/copilotConfig";
import {
  isOfficialAccount,
  resolveCodexOfficialIdentity,
  supportsConnectivityCheck,
} from "@/utils/providerCapabilities";
import { useProviderHealth } from "@/lib/query/failover";
import { useUsageQuery } from "@/lib/query/queries";
import { resolveProviderIcon } from "@/utils/providerIcon";
import { ProviderCardActions } from "./ProviderCardActions";
import {
  terminalAvailable,
  terminalIsIsolated,
  terminalNeedsRoute,
} from "./OpenTerminalDialog";
import { CardChipBadge, HealthChip } from "./CardChipBadge";
import type { CardPresentation, CardTone } from "./presentation";
import { appHas } from "@/config/appSpecs";

interface DragHandleProps {
  attributes: DraggableAttributes;
  listeners: DraggableSyntheticListeners;
  isDragging: boolean;
}

interface ProviderCardProps {
  provider: Provider;
  appId: AppId;
  /** 卡片怎么画：模式色、状态 / 按钮、徽标（由列表按模式算好） */
  presentation: CardPresentation;
  /** 用来决定官方订阅额度是否自动查询 */
  isCurrent: boolean;
  onEdit: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onConfigureUsage: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onDuplicate?: (provider: Provider) => void;
  onTest?: (provider: Provider) => void;
  onTestModel?: (provider: Provider) => void;
  onOpenTerminal?: (provider: Provider) => void;
  isTesting?: boolean;
  dragHandleProps?: DragHandleProps;
}

/** 当前那张：克制的柔和底色 + 细腻外描边 + 左侧 3px 圆角强调条。 */
const TONE_CLASS: Record<CardTone, string> = {
  direct: "border-direct-border bg-direct-soft shadow-v7-card",
  route: "border-route-border bg-route-soft shadow-v7-card",
  stack: "border-stack-border bg-stack-soft shadow-v7-card",
};

const TONE_ACCENT_BAR: Record<CardTone, string> = {
  direct: "bg-direct",
  route: "bg-route",
  stack: "bg-stack",
};

/** 判断是否为官方供应商（无自定义 base URL / API key，直连官方 API） */
function isOfficialProvider(provider: Provider, appId: AppId): boolean {
  if (appId === "kimi") return isOfficialAccount(appId, provider);
  if (provider.category === "official") {
    return true;
  }
  if (appId === "copilot") return !isCopilotByok(provider.settingsConfig);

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
    const apiKey = config?.env?.GEMINI_API_KEY;
    const baseUrl = config?.env?.GOOGLE_GEMINI_BASE_URL;
    return (
      (!apiKey || (typeof apiKey === "string" && apiKey.trim() === "")) &&
      (!baseUrl || (typeof baseUrl === "string" && baseUrl.trim() === ""))
    );
  }
  return false;
}

/** Copilot CLI 卡片显示模型（`COPILOT_MODEL`），自带模型卡再带上地址。 */
function extractCopilotSummary(provider: Provider): string | null {
  if (!isCopilotByok(provider.settingsConfig)) {
    return copilotEnvOf(provider.settingsConfig).COPILOT_MODEL?.trim() || null;
  }
  const { provider: node, models } = copilotByokConfigOf(
    provider.settingsConfig,
  );
  const ids = models.map((model) => model.id.trim()).filter(Boolean);
  const model = ids.length > 1 ? `${ids[0]} +${ids.length - 1}` : ids[0];
  const baseUrl = node.baseUrl.trim();
  if (model && baseUrl) return `${model} · ${baseUrl}`;
  return model || baseUrl || null;
}

/** Antigravity 卡片直接显示当前模型，省得进编辑才知道。 */
function extractAgyModel(provider: Provider): string | null {
  const config = provider.settingsConfig as Record<string, any>;
  const model = config?.config?.model?.name;
  if (typeof model === "string" && model.trim()) return model.trim();
  const envModel = config?.env?.GEMINI_MODEL;
  return typeof envModel === "string" && envModel.trim()
    ? envModel.trim()
    : null;
}

const extractApiUrl = (provider: Provider, fallbackText: string) => {
  if (provider.notes?.trim()) {
    return provider.notes.trim();
  }

  if (provider.websiteUrl) {
    return provider.websiteUrl;
  }

  return extractProviderBaseUrl(provider.settingsConfig) ?? fallbackText;
};

export function ProviderCard({
  provider,
  appId,
  presentation,
  isCurrent,
  onEdit,
  onDelete,
  onConfigureUsage,
  onOpenWebsite,
  onDuplicate,
  onTest,
  onTestModel,
  onOpenTerminal,
  isTesting,
  dragHandleProps,
}: ProviderCardProps) {
  const { t } = useTranslation();
  const codexOfficialIdentity = resolveCodexOfficialIdentity(appId, provider);
  const manualNote = provider.notes?.trim() || undefined;
  const { data: health } = useProviderHealth(
    provider.id,
    appId,
    Boolean(presentation.showHealth) && appHas(appId, "localProxy"),
  );

  const fallbackUrlText = t("provider.notConfigured", {
    defaultValue: "未配置接口地址",
  });

  const displayUrl = useMemo(() => {
    return extractApiUrl(provider, fallbackUrlText);
  }, [provider, fallbackUrlText]);

  const agyModel = useMemo(
    () =>
      appId === "agy"
        ? extractAgyModel(provider)
        : appId === "copilot"
          ? extractCopilotSummary(provider)
          : null,
    [appId, provider],
  );

  const isClickableUrl = useMemo(() => {
    if (provider.notes?.trim()) {
      return false;
    }
    if (displayUrl === fallbackUrlText) {
      return false;
    }
    return true;
  }, [provider.notes, displayUrl, fallbackUrlText]);

  const isOfficial = isOfficialProvider(provider, appId);
  const usageEnabled = provider.meta?.usage_script?.enabled ?? false;
  const supportsOfficialSubscription =
    isOfficial && appHas(appId, "officialSubscription");
  const isOfficialSubscriptionUsage =
    provider.meta?.usage_script?.templateType ===
    TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
  const officialSubscriptionEnabled =
    supportsOfficialSubscription && usageEnabled && isOfficialSubscriptionUsage;

  const autoQueryInterval = provider.meta?.usage_script?.autoQueryInterval ?? 0;

  const scriptUsageActive =
    usageEnabled && !isOfficial && !isOfficialSubscriptionUsage;
  const { data: usage } = useUsageQuery(provider.id, appId, {
    enabled: scriptUsageActive,
    autoQueryInterval,
  });

  const isTokenPlan =
    provider.meta?.usage_script?.templateType === "token_plan";
  const hasMultiplePlans =
    scriptUsageActive &&
    !isTokenPlan &&
    usage?.success &&
    usage.data &&
    usage.data.length > 1;

  const [isExpanded, setIsExpanded] = useState(false);
  const [contextPos, setContextPos] = useState<ContextMenuPosition | null>(
    null,
  );
  const expandLabel = isExpanded
    ? t("usage.collapse", { defaultValue: "收起" })
    : t("usage.expand", { defaultValue: "展开" });

  useEffect(() => {
    if (hasMultiplePlans) {
      setIsExpanded(true);
    }
  }, [hasMultiplePlans]);

  const handleOpenWebsite = () => {
    if (!isClickableUrl) {
      return;
    }
    onOpenWebsite(displayUrl);
  };
  const handleCardDoubleClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if (presentation.editDisabledReason) return;
    const target = event.target as HTMLElement | null;
    if (
      target?.closest(
        'button, a, input, select, textarea, [role="button"], [role="menuitem"]',
      )
    ) {
      return;
    }
    onEdit(provider);
  };

  const handleCardContextMenu = (event: React.MouseEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest("input, textarea")) return;
    event.preventDefault();
    setContextPos({ x: event.clientX, y: event.clientY });
  };

  const canOpenTerminal = Boolean(
    onOpenTerminal && terminalAvailable(provider, appId, isCurrent),
  );
  const openTerminalDisabledReason = terminalNeedsRoute(provider, appId)
    ? t("provider.openTerminalNeedsRoute")
    : appId === "copilot" &&
        !isOfficial &&
        provider.meta?.liveConfigManaged !== true
      ? t("copilot.terminalNeedsAdd")
      : undefined;
  const canDuplicate = Boolean(
    onDuplicate && !(appId === "kimi" && isOfficial),
  );
  const canTest = Boolean(onTest && supportsConnectivityCheck(appId, provider));
  const canTestModel = Boolean(
    onTestModel && supportsConnectivityCheck(appId, provider),
  );
  const canConfigureUsage = !(isOfficial && !supportsOfficialSubscription);

  const contextItems = useMemo<ContextMenuItemDef[]>(() => {
    const items: ContextMenuItemDef[] = [];
    for (const button of presentation.buttons) {
      items.push({
        key: `primary-${button.key}`,
        label: button.label,
        disabled: Boolean(button.disabledReason),
        description: button.disabledReason,
        onSelect: button.onClick,
      });
    }
    for (const item of presentation.menuItems ?? []) {
      items.push({
        key: `mode-${item.key}`,
        label: item.label,
        disabled: Boolean(item.disabledReason),
        description: item.disabledReason,
        onSelect: item.onSelect,
        submenu:
          item.submenu && !item.disabledReason
            ? item.submenu.options.map((opt) => ({
                key: opt.key,
                label: opt.label,
                description: opt.detail,
                onSelect: opt.onSelect,
              }))
            : undefined,
      });
    }
    if (items.length > 0) {
      items.push({ key: "sep-primary", type: "separator" });
    }
    items.push({
      key: "edit",
      label: t("common.edit"),
      icon: <Pencil className="h-3.5 w-3.5" />,
      disabled: Boolean(presentation.editDisabledReason),
      description: presentation.editDisabledReason,
      onSelect: () => onEdit(provider),
    });
    if (canOpenTerminal && onOpenTerminal) {
      items.push({
        key: "terminal",
        label: t(
          terminalIsIsolated(provider, appId)
            ? "provider.openTerminalIsolated"
            : "provider.openTerminal",
        ),
        icon: <SquareTerminal className="h-3.5 w-3.5" />,
        disabled: Boolean(openTerminalDisabledReason),
        description: openTerminalDisabledReason,
        onSelect: () => onOpenTerminal(provider),
      });
    }
    if (canDuplicate && onDuplicate) {
      items.push({
        key: "duplicate",
        label: t("provider.duplicate"),
        icon: <Copy className="h-3.5 w-3.5" />,
        onSelect: () => onDuplicate(provider),
      });
    }
    if (canTest && onTest) {
      items.push({
        key: "test",
        label: t("provider.connectivityCheck"),
        icon: <Activity className="h-3.5 w-3.5" />,
        disabled: isTesting,
        onSelect: () => onTest(provider),
      });
    }
    if (canTestModel && onTestModel) {
      items.push({
        key: "testModel",
        label: t("provider.modelConnectivityTest"),
        icon: <Sparkles className="h-3.5 w-3.5" />,
        onSelect: () => onTestModel(provider),
      });
    }
    if (canConfigureUsage) {
      items.push({
        key: "usage",
        label: t("provider.configureUsage"),
        icon: <Gauge className="h-3.5 w-3.5" />,
        onSelect: () => onConfigureUsage(provider),
      });
    }
    items.push(
      { key: "sep-delete", type: "separator" },
      {
        key: "delete",
        label: t("common.delete"),
        icon: <Trash2 className="h-3.5 w-3.5" />,
        danger: true,
        disabled: Boolean(presentation.deleteDisabledReason),
        description: presentation.deleteDisabledReason,
        onSelect: () => onDelete(provider),
      },
    );
    return items;
  }, [
    presentation,
    t,
    onEdit,
    provider,
    canOpenTerminal,
    onOpenTerminal,
    appId,
    openTerminalDisabledReason,
    canDuplicate,
    onDuplicate,
    canTest,
    onTest,
    isTesting,
    canTestModel,
    onTestModel,
    canConfigureUsage,
    onConfigureUsage,
    onDelete,
  ]);

  const showUsageBlock =
    (isOfficial && officialSubscriptionEnabled) ||
    hasMultiplePlans ||
    (!isOfficial && usageEnabled);

  return (
    <div
      onDoubleClick={handleCardDoubleClick}
      onContextMenu={handleCardContextMenu}
      className={cn(
        "group relative flex h-full flex-col justify-between overflow-hidden rounded-panel border transition-[border-color,box-shadow,background-color] duration-150",
        presentation.tone
          ? TONE_CLASS[presentation.tone]
          : "border-black/[0.07] bg-surface shadow-v7-card hover:border-border-strong hover:shadow-v7-sm dark:border-white/[0.08] dark:hover:border-white/[0.14]",
        dragHandleProps?.isDragging && "cursor-grabbing shadow-v7-md",
      )}
    >
      {presentation.tone && (
        <motion.span
          layoutId={`provider-active-bar-${appId}-${presentation.tone}`}
          transition={{ type: "spring", stiffness: 520, damping: 38 }}
          aria-hidden="true"
          className={cn(
            "pointer-events-none absolute inset-y-2 start-0 w-[3px] rounded-e-full",
            TONE_ACCENT_BAR[presentation.tone],
          )}
        />
      )}
      <div className="flex flex-1 flex-col gap-2.5 p-4 pb-3">
        <div className="flex items-start gap-2.5">
          {dragHandleProps ? (
            <button
              type="button"
              className={cn(
                "-ms-1 mt-1 flex h-6 w-4 shrink-0 cursor-grab items-center justify-center text-fg-3 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 active:cursor-grabbing",
                dragHandleProps.isDragging && "cursor-grabbing opacity-100",
              )}
              aria-label={t("provider.dragHandle")}
              {...dragHandleProps.attributes}
              {...dragHandleProps.listeners}
            >
              <GripVertical className="h-4 w-4" />
            </button>
          ) : null}

          <ProviderIconBox
            icon={resolveProviderIcon(appId, provider.icon, provider.iconColor)}
            name={provider.name}
            color={provider.iconColor}
            className={cn(
              "mt-0.5 bg-transparent text-fg-1",
              presentation.dim && "opacity-60",
            )}
            fallbackClassName="bg-transparent text-fg-2"
          />

          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <h3
                className={cn(
                  "m-0 min-w-0 truncate text-strong",
                  presentation.dim ? "text-fg-2" : "text-fg-1",
                )}
                title={provider.name}
              >
                {provider.name}
              </h3>
              {presentation.chips.map((chip) => (
                <CardChipBadge key={chip.key} chip={chip} />
              ))}
              {presentation.showHealth && health && (
                <HealthChip
                  consecutiveFailures={health.consecutive_failures}
                  isHealthy={health.is_healthy}
                />
              )}
            </div>

            {codexOfficialIdentity === "native_login" ? (
              <div className="mt-1 flex min-w-0 items-center gap-2 text-caption text-fg-2">
                <span className="min-w-0 truncate" title={manualNote}>
                  {manualNote ??
                    t("codex.followCodexLoginDescription", {
                      defaultValue: "账号会随 Codex CLI 当前登录变化",
                    })}
                </span>
              </div>
            ) : agyModel ? (
              <div className="mt-1 flex min-w-0 items-center gap-1.5 font-mono text-caption text-fg-2">
                <span className="min-w-0 truncate" title={agyModel}>
                  {agyModel}
                </span>
              </div>
            ) : displayUrl ? (
              <button
                type="button"
                onClick={handleOpenWebsite}
                className={cn(
                  "mt-1 inline-flex max-w-full items-center overflow-hidden text-start text-caption text-fg-2",
                  isClickableUrl
                    ? "cursor-pointer decoration-border-strong underline-offset-[3px] hover:underline"
                    : "cursor-default",
                )}
                title={displayUrl}
                disabled={!isClickableUrl}
              >
                <span className="min-w-0 truncate">{displayUrl}</span>
              </button>
            ) : null}
          </div>
        </div>

        {showUsageBlock && (
          <div className="rounded-control border border-border/70 bg-subtle/50 px-2.5 py-2">
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0 flex-1">
                {isOfficial ? (
                  officialSubscriptionEnabled ? (
                    <SubscriptionQuotaFooter
                      appId={appId}
                      inline={true}
                      isCurrent={isCurrent}
                      autoQueryInterval={
                        provider.meta?.usage_script?.autoQueryInterval ?? 0
                      }
                    />
                  ) : null
                ) : hasMultiplePlans ? (
                  <span className="text-caption text-fg-2">
                    {t("usage.multiplePlans", {
                      count: usage?.data?.length || 0,
                      defaultValue: `${usage?.data?.length || 0} 个套餐`,
                    })}
                  </span>
                ) : (
                  <UsageFooter
                    provider={provider}
                    providerId={provider.id}
                    appId={appId}
                    usageEnabled={usageEnabled}
                    inline={true}
                  />
                )}
              </div>
              {hasMultiplePlans && (
                <HoverTip content={expandLabel}>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      setIsExpanded(!isExpanded);
                    }}
                    className="shrink-0 rounded-control p-1 text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1"
                    aria-label={expandLabel}
                    aria-expanded={isExpanded}
                  >
                    {isExpanded ? (
                      <ChevronUp size={14} />
                    ) : (
                      <ChevronDown size={14} />
                    )}
                  </button>
                </HoverTip>
              )}
            </div>
            {isExpanded && hasMultiplePlans && (
              <div className="mt-2 border-t border-border/70 pt-2">
                <UsageFooter
                  provider={provider}
                  providerId={provider.id}
                  appId={appId}
                  usageEnabled={usageEnabled}
                  inline={false}
                />
              </div>
            )}
          </div>
        )}
      </div>

      <div className="flex items-center justify-end gap-2 border-t border-border/70 px-4 py-2.5">
        <ProviderCardActions
          providerName={provider.name}
          presentation={presentation}
          onEdit={() => onEdit(provider)}
          onDelete={() => onDelete(provider)}
          onDuplicate={
            onDuplicate && !(appId === "kimi" && isOfficial)
              ? () => onDuplicate(provider)
              : undefined
          }
          onTest={
            onTest && supportsConnectivityCheck(appId, provider)
              ? () => onTest(provider)
              : undefined
          }
          onTestModel={
            onTestModel && supportsConnectivityCheck(appId, provider)
              ? () => onTestModel(provider)
              : undefined
          }
          isTesting={isTesting}
          onConfigureUsage={
            isOfficial && !supportsOfficialSubscription
              ? undefined
              : () => onConfigureUsage(provider)
          }
          onOpenTerminal={
            onOpenTerminal && terminalAvailable(provider, appId, isCurrent)
              ? () => onOpenTerminal(provider)
              : undefined
          }
          openTerminalIsolated={terminalIsIsolated(provider, appId)}
          openTerminalDisabledReason={openTerminalDisabledReason}
        />
      </div>

      <PointerContextMenu
        open={contextPos !== null}
        position={contextPos}
        items={contextItems}
        onClose={() => setContextPos(null)}
        ariaLabel={provider.name}
      />
    </div>
  );
}
