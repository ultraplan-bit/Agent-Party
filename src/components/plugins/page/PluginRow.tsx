import { useTranslation } from "react-i18next";
import {
  Download,
  ExternalLink,
  Loader2,
  MoreHorizontal,
  Star,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { settingsApi } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { CancellableActionButton } from "@/components/ui/cancellable-action-button";
import { Switch } from "@/components/ui/switch";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { isRemovable } from "@/hooks/usePlugins";
import { type PluginEntry } from "@/lib/api/plugins";
import {
  formatCompactCount,
  formatShortDate,
  safeExternalUrl,
} from "@/utils/formatMarketMeta";
import { pluginLabel } from "./pluginPageData";

export function PluginRow({
  entry,
  busyAction,
  cancelling = false,
  canUpdate,
  onInstall,
  onCancel,
  onToggle,
  onUpdate,
  onUninstall,
}: {
  entry: PluginEntry;
  busyAction?: string;
  cancelling?: boolean;
  /** 这个应用的 CLI 有更新命令 */
  canUpdate: boolean;
  onInstall: () => void;
  onCancel?: () => void;
  onToggle: (enabled: boolean) => void;
  onUpdate: () => void;
  onUninstall: () => void;
}) {
  const { t, i18n } = useTranslation();
  const label = pluginLabel(entry);
  const busy = Boolean(busyAction);
  const readOnlyScope = entry.installed && !entry.manageable;
  // 随应用自带、只能开关的插件（OpenClaw 的 bundled）
  const builtIn = entry.installed && entry.manageable && !isRemovable(entry);
  const showMenu = entry.installed && !builtIn;
  const externalUrl =
    safeExternalUrl(entry.homepage) ?? safeExternalUrl(entry.repositoryUrl);
  const updatedLabel = formatShortDate(entry.updatedAt);
  const tags = entry.tags?.filter(Boolean).slice(0, 4) ?? [];
  const hasSecondaryMeta =
    Boolean(entry.author) ||
    Boolean(entry.category) ||
    Boolean(entry.license) ||
    Boolean(updatedLabel) ||
    tags.length > 0;

  return (
    <div
      className={cn(
        "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
        SURFACE_CARD_CLASS,
      )}
    >
      <div className="space-y-2">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="truncate text-body font-semibold text-fg-1">
                {label}
              </span>
              {entry.version && (
                <span className="shrink-0 font-mono text-badge tabular-nums text-fg-3">
                  {entry.version}
                </span>
              )}
              {builtIn && (
                <HoverTip content={t("pluginsPage.builtInPlugin")}>
                  <span
                    tabIndex={0}
                    className="shrink-0 rounded-full bg-subtle px-2 py-0.5 text-badge text-fg-2"
                  >
                    {t("pluginsPage.builtIn")}
                  </span>
                </HoverTip>
              )}
              {entry.scope && entry.scope !== "user" && (
                <HoverTip
                  content={t("pluginsPage.scopeReadOnly", {
                    scope: entry.scope,
                  })}
                >
                  <span
                    tabIndex={0}
                    className="shrink-0 rounded-full bg-subtle px-2 py-0.5 text-badge text-fg-2"
                  >
                    {t("pluginsPage.scope", { scope: entry.scope })}
                  </span>
                </HoverTip>
              )}
              {typeof entry.downloads === "number" && entry.downloads > 0 && (
                <span
                  className="inline-flex items-center gap-0.5 text-badge tabular-nums text-fg-2"
                  title={t("marketplaceMeta.downloads", {
                    count: entry.downloads,
                    defaultValue: "{{count}} downloads",
                  })}
                >
                  <Download
                    className="h-3 w-3 shrink-0"
                    strokeWidth={2}
                    aria-hidden="true"
                  />
                  {formatCompactCount(entry.downloads, i18n.language)}
                </span>
              )}
              {typeof entry.stars === "number" && entry.stars > 0 && (
                <span
                  className="inline-flex items-center gap-0.5 text-badge tabular-nums text-fg-2"
                  title={t("marketplaceMeta.stars", {
                    count: entry.stars,
                    defaultValue: "{{count}} stars",
                  })}
                >
                  <Star
                    className="h-3 w-3 shrink-0"
                    strokeWidth={2}
                    aria-hidden="true"
                  />
                  {formatCompactCount(entry.stars, i18n.language)}
                </span>
              )}
            </div>
            {entry.marketplace && (
              <span className="block truncate font-mono text-caption text-fg-3">
                @{entry.marketplace}
              </span>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-2">
            {busy && busyAction !== "install" && busyAction !== "update" && (
              <Loader2
                className="h-4 w-4 shrink-0 animate-spin text-fg-2"
                aria-label={t("pluginsPage.working")}
              />
            )}
            {entry.installed && (
              <Switch
                size="sm"
                checked={entry.enabled}
                disabled={busy || readOnlyScope}
                aria-label={t("pluginsPage.enableAria", { name: label })}
                onCheckedChange={onToggle}
              />
            )}
          </div>
        </div>

        {entry.description && (
          <p className="m-0 whitespace-normal break-words text-caption leading-relaxed text-fg-2">
            {entry.description}
          </p>
        )}

        {hasSecondaryMeta && (
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-badge text-fg-3">
            {entry.category && (
              <span className="rounded-full bg-subtle px-2 py-0.5 text-fg-2">
                {entry.category}
              </span>
            )}
            {entry.author && (
              <span className="truncate font-mono">{entry.author}</span>
            )}
            {entry.license && (
              <span className="font-mono">{entry.license}</span>
            )}
            {updatedLabel && (
              <span className="tabular-nums">{updatedLabel}</span>
            )}
            {tags.map((tag) => (
              <span
                key={tag}
                className="rounded-full border border-border bg-subtle/60 px-1.5 py-0.5 text-fg-3"
              >
                #{tag}
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
        {externalUrl ? (
          <button
            type="button"
            aria-label={t("mcpPage.openDocs")}
            onClick={() =>
              void settingsApi.openExternal(externalUrl).catch(() => undefined)
            }
            className="inline-flex min-w-0 items-center gap-1 truncate text-caption text-fg-2 underline decoration-border-strong underline-offset-2 hover:text-fg-1"
          >
            <ExternalLink className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">{t("mcpPage.openDocs")}</span>
          </button>
        ) : (
          <span />
        )}

        <div className="flex shrink-0 items-center gap-1.5">
          {entry.installed ? (
            busyAction === "update" && onCancel ? (
              <CancellableActionButton
                busyLabel={t("appsPage.baseRuntimes.upgrading")}
                cancelling={cancelling}
                onCancel={onCancel}
              />
            ) : showMenu ? (
              <DropdownMenu>
                <HoverTip content={t("common.more")}>
                  <DropdownMenuTrigger asChild>
                    <Button
                      type="button"
                      variant="quiet"
                      size="icon-compact"
                      disabled={busy || readOnlyScope}
                      aria-label={t("pluginsPage.moreActions", { name: label })}
                    >
                      <MoreHorizontal className="h-4 w-4" strokeWidth={1.5} />
                    </Button>
                  </DropdownMenuTrigger>
                </HoverTip>
                <DropdownMenuContent align="end" className="min-w-[180px]">
                  {canUpdate && (
                    <DropdownMenuItem onSelect={onUpdate}>
                      {t("pluginsPage.update")}
                    </DropdownMenuItem>
                  )}
                  <DropdownMenuItem
                    className="text-danger-text focus:text-danger-text"
                    onSelect={onUninstall}
                  >
                    {t("pluginsPage.uninstall")}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            ) : null
          ) : entry.installable ? (
            busyAction === "install" && onCancel ? (
              <CancellableActionButton
                busyLabel={t("pluginsPage.installing")}
                cancelling={cancelling}
                onCancel={onCancel}
              />
            ) : (
              <Button
                type="button"
                variant="solid"
                size="compact"
                disabled={busy}
                onClick={onInstall}
              >
                <Download className="h-3.5 w-3.5" />
                {busyAction === "install"
                  ? t("pluginsPage.installing")
                  : t("pluginsPage.install")}
              </Button>
            )
          ) : (
            <span className="shrink-0 text-caption text-fg-3">
              {t("pluginsPage.notInstallable")}
            </span>
          )}
        </div>
      </div>
    </div>
  );
}
