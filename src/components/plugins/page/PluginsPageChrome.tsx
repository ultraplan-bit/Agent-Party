import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Plus, Puzzle, RefreshCw } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { PageTabs } from "@/components/ui/page-tabs";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { usePluginWrites } from "@/hooks/usePlugins";
import {
  PLUGIN_APP_FEATURES,
  type PluginApp,
  type PluginEntry,
} from "@/lib/api/plugins";
import type { TFunction } from "i18next";
import type { PluginsView } from "./pluginPageData";

export function PluginsPageHeader({
  t,
  features,
  loaded,
  anyBusy,
  busy,
  refreshMarketplaces,
  setAddOpen,
}: {
  t: TFunction;
  features: (typeof PLUGIN_APP_FEATURES)[PluginApp];
  loaded: boolean;
  anyBusy: boolean;
  busy: ReturnType<typeof usePluginWrites>["busy"];
  refreshMarketplaces: () => Promise<boolean>;
  setAddOpen: (open: boolean) => void;
}) {
  return (
    <AppPageHeader
      icon={<Puzzle className="h-5 w-5" strokeWidth={1.5} />}
      title={t("pluginsPage.title")}
      titleExtra={
        <HelpTip title={t("pluginsPage.helpTitle")}>
          {t("pluginsPage.help")}
        </HelpTip>
      }
      actions={
        features.refresh || features.marketplaces ? (
          <>
            {features.refresh && (
              <Button
                type="button"
                variant="quiet"
                size="regular"
                disabled={!loaded || anyBusy}
                onClick={() => void refreshMarketplaces()}
              >
                <RefreshCw
                  className={cn("h-4 w-4", busy["market:*"] && "animate-spin")}
                  strokeWidth={2}
                />
                {t(
                  features.marketplaces
                    ? "pluginsPage.refreshMarketplaces"
                    : "pluginsPage.refreshCatalog",
                )}
              </Button>
            )}
            {features.marketplaces && (
              <Button
                type="button"
                variant="solid"
                size="regular"
                disabled={!loaded}
                onClick={() => setAddOpen(true)}
              >
                <Plus className="h-4 w-4" strokeWidth={2} />
                {t("pluginsPage.addMarketplace")}
              </Button>
            )}
          </>
        ) : undefined
      }
    />
  );
}

export function PluginsPageTabs({
  t,
  embedded = false,
  view,
  setView,
  loaded,
  anyBusy = false,
  busy = {},
  refreshMarketplaces,
  setAddOpen,
  installedAll,
  catalogReady,
  availableAll,
  features,
  appChoices,
  app,
  switchApp,
}: {
  t: TFunction;
  embedded?: boolean;
  features: (typeof PLUGIN_APP_FEATURES)[PluginApp];
  loaded: boolean;
  anyBusy?: boolean;
  busy?: ReturnType<typeof usePluginWrites>["busy"];
  refreshMarketplaces?: () => Promise<boolean>;
  setAddOpen?: (open: boolean) => void;
  view: PluginsView;
  setView: (view: PluginsView) => void;
  installedAll: PluginEntry[];
  catalogReady: boolean;
  availableAll: PluginEntry[];
  appChoices: PluginApp[];
  app: PluginApp;
  switchApp: (app: PluginApp) => void;
}) {
  const embeddedActions =
    embedded && (features.refresh || features.marketplaces) ? (
      <div className="flex items-center gap-2">
        {features.refresh && refreshMarketplaces && (
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={!loaded || anyBusy}
            onClick={() => void refreshMarketplaces()}
          >
            <RefreshCw
              className={cn("h-3.5 w-3.5", busy["market:*"] && "animate-spin")}
              strokeWidth={2}
            />
            {t(
              features.marketplaces
                ? "pluginsPage.refreshMarketplaces"
                : "pluginsPage.refreshCatalog",
            )}
          </Button>
        )}
        {features.marketplaces && setAddOpen && (
          <Button
            type="button"
            variant="solid"
            size="compact"
            disabled={!loaded}
            onClick={() => setAddOpen(true)}
          >
            <Plus className="h-3.5 w-3.5" strokeWidth={2} />
            {t("pluginsPage.addMarketplace")}
          </Button>
        )}
      </div>
    ) : undefined;

  return (
    <PageTabs<PluginsView>
      size={embedded ? "sm" : undefined}
      aria-label={t("pluginsPage.viewAria")}
      idPrefix="plugins-view"
      className="h-11"
      value={view}
      onValueChange={setView}
      items={[
        {
          value: "installed",
          label: loaded
            ? t("pluginsPage.viewInstalledCount", {
                count: installedAll.length,
              })
            : t("pluginsPage.viewInstalled"),
        },
        ...(features.discover
          ? [
              {
                value: "discover" as const,
                label:
                  loaded && catalogReady
                    ? t("pluginsPage.viewDiscoverCount", {
                        count: availableAll.length,
                      })
                    : t("pluginsPage.viewDiscover"),
              },
            ]
          : []),
        ...(features.marketplaces
          ? [
              {
                value: "marketplaces" as const,
                label: t("pluginsPage.viewMarketplaces"),
              },
            ]
          : []),
      ]}
      trailing={
        embeddedActions ??
        (appChoices.length > SEGMENTED_APP_LIMIT ? (
          <AppPicker apps={appChoices} value={app} onChange={switchApp} />
        ) : appChoices.length > 1 ? (
          <SegmentedControl<PluginApp>
            size="sm"
            aria-label={t("pluginsPage.appAria")}
            value={app}
            onValueChange={switchApp}
            items={appChoices.map((choice) => ({
              value: choice,
              label: (
                <span className="flex items-center gap-1.5">
                  <AppGlyph app={choice} size={14} />
                  {APP_DISPLAY_NAME[choice]}
                </span>
              ),
            }))}
          />
        ) : undefined)
      }
    />
  );
}

/** 应用多于这个数时，分段控件放不下，改用下拉选择。 */
const SEGMENTED_APP_LIMIT = 3;

/** 应用多时的选择器：按钮显示当前应用，点开是列表（同提示词页）。 */
function AppPicker({
  apps,
  value,
  onChange,
}: {
  apps: PluginApp[];
  value: PluginApp;
  onChange: (app: PluginApp) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          aria-label={t("pluginsPage.appAria")}
          className="shrink-0 gap-1.5 pe-1.5 ps-2"
        >
          <AppGlyph app={value} size={14} />
          <span>{APP_DISPLAY_NAME[value]}</span>
          <ChevronDown
            aria-hidden="true"
            className="h-3.5 w-3.5 shrink-0 text-fg-2"
          />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        aria-label={t("pluginsPage.appAria")}
        className="flex w-[240px] flex-col rounded-panel border-border bg-surface p-1 shadow-v7-md"
      >
        {apps.map((id) => {
          const selected = id === value;
          return (
            <button
              key={id}
              type="button"
              aria-pressed={selected}
              onClick={() => {
                setOpen(false);
                if (!selected) onChange(id);
              }}
              className={cn(
                "flex min-h-8 w-full items-center gap-2 rounded-control pe-2 ps-2.5 text-left text-body text-fg-1 transition-colors hover:bg-subtle",
                selected ? "font-medium" : "font-normal",
              )}
            >
              <AppGlyph app={id} size={16} badgeClassName="bg-surface" />
              <span className="min-w-0 flex-1 truncate">
                {APP_DISPLAY_NAME[id]}
              </span>
              <Check
                aria-hidden="true"
                strokeWidth={1.5}
                className={cn(
                  "h-3.5 w-3.5 shrink-0",
                  selected ? "visible" : "invisible",
                )}
              />
            </button>
          );
        })}
      </PopoverContent>
    </Popover>
  );
}
