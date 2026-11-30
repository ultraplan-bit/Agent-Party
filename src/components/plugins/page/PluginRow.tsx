import { useTranslation } from "react-i18next";
import { Download, Loader2, MoreHorizontal } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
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
import { pluginLabel } from "./pluginPageData";

export function PluginRow({
  entry,
  isLast,
  busyAction,
  canUpdate,
  onInstall,
  onToggle,
  onUpdate,
  onUninstall,
}: {
  entry: PluginEntry;
  isLast: boolean;
  busyAction?: string;
  /** 这个应用的 CLI 有更新命令 */
  canUpdate: boolean;
  onInstall: () => void;
  onToggle: (enabled: boolean) => void;
  onUpdate: () => void;
  onUninstall: () => void;
}) {
  const { t } = useTranslation();
  const label = pluginLabel(entry);
  const busy = Boolean(busyAction);
  const readOnlyScope = entry.installed && !entry.manageable;
  // 随应用自带、只能开关的插件（OpenClaw 的 bundled）
  const builtIn = entry.installed && entry.manageable && !isRemovable(entry);
  const showMenu = entry.installed && !builtIn;

  return (
    <div
      className={cn(
        "flex items-center gap-3 px-4 py-2.5",
        !isLast && "border-b border-border",
      )}
    >
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate text-body font-medium text-fg-1">
            {label}
          </span>
          {entry.marketplace && (
            <span className="shrink-0 truncate font-mono text-caption text-fg-3">
              @{entry.marketplace}
            </span>
          )}
          {entry.version && (
            <span className="shrink-0 font-mono text-caption tabular-nums text-fg-3">
              {entry.version}
            </span>
          )}
          {builtIn && (
            <HoverTip content={t("pluginsPage.builtInPlugin")}>
              <span
                tabIndex={0}
                className="shrink-0 rounded-[4px] bg-subtle px-1.5 text-caption text-fg-2"
              >
                {t("pluginsPage.builtIn")}
              </span>
            </HoverTip>
          )}
          {entry.scope && entry.scope !== "user" && (
            <HoverTip
              content={t("pluginsPage.scopeReadOnly", { scope: entry.scope })}
            >
              <span
                tabIndex={0}
                className="shrink-0 rounded-[4px] bg-subtle px-1.5 text-caption text-fg-2"
              >
                {t("pluginsPage.scope", { scope: entry.scope })}
              </span>
            </HoverTip>
          )}
        </div>
        {entry.description && (
          <p
            className="m-0 truncate text-caption text-fg-2"
            title={entry.description}
          >
            {entry.description}
          </p>
        )}
      </div>

      {busy && (
        <Loader2
          className="h-4 w-4 shrink-0 animate-spin text-fg-2"
          aria-label={t("pluginsPage.working")}
        />
      )}

      {entry.installed ? (
        <>
          <Switch
            size="sm"
            checked={entry.enabled}
            disabled={busy || readOnlyScope}
            aria-label={t("pluginsPage.enableAria", { name: label })}
            onCheckedChange={onToggle}
          />
          {showMenu ? (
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
          ) : (
            // 占住菜单按钮的位置，开关和其它行对齐
            <span aria-hidden="true" className="size-7 shrink-0" />
          )}
        </>
      ) : entry.installable ? (
        <Button
          type="button"
          variant="neutral"
          size="compact"
          disabled={busy}
          onClick={onInstall}
        >
          <Download className="h-3.5 w-3.5" />
          {busyAction === "install"
            ? t("pluginsPage.installing")
            : t("pluginsPage.install")}
        </Button>
      ) : (
        <span className="shrink-0 text-caption text-fg-3">
          {t("pluginsPage.notInstallable")}
        </span>
      )}
    </div>
  );
}
