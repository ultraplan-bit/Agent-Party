import { useTranslation } from "react-i18next";
import { ChevronRight, Monitor, Moon, Sun } from "lucide-react";
import type { SettingsFormState } from "@/hooks/useSettings";
import { LANGUAGES, type Language } from "@/i18n/languages";
import { useTheme } from "@/components/theme-provider";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Button } from "@/components/ui/button";
import { isLinux, isMac } from "@/lib/platform";
import {
  ACCENT_COLORS,
  setAccentColor,
  setDensity,
  setZoom,
  useInterfacePrefs,
  ZOOM_LEVELS,
  type AccentColor,
  type Density,
  type ZoomLevel,
} from "@/lib/interfacePrefs";
import { cn } from "@/lib/utils";
import { TerminalSelect } from "@/components/settings/TerminalSettings";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "@/components/settings/SettingsLayout";

interface GeneralSectionProps {
  settings: SettingsFormState;
  onAutoSave: (updates: Partial<SettingsFormState>) => Promise<boolean>;
  onOpenApps: () => void;
}

const ACCENT_SWATCH: Record<AccentColor, { color: string; labelKey: string }> =
  {
    blue: { color: "#007aff", labelKey: "settings.general.accentBlue" },
    graphite: { color: "#636366", labelKey: "settings.general.accentGraphite" },
    orange: { color: "#f97316", labelKey: "settings.general.accentOrange" },
    purple: { color: "#7c3aed", labelKey: "settings.general.accentPurple" },
    green: { color: "#16a34a", labelKey: "settings.general.accentGreen" },
  };

export function GeneralSection({
  settings,
  onAutoSave,
  onOpenApps,
}: GeneralSectionProps) {
  const { t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { density, zoom, accent } = useInterfacePrefs();

  return (
    <>
      <SettingsBlock title={t("settings.general.appearance")}>
        <SettingsCard>
          <SettingsRow
            label={t("settings.language")}
            control={
              <Select
                value={settings.language}
                onValueChange={(value) =>
                  void onAutoSave({ language: value as Language })
                }
              >
                <SelectTrigger
                  className="w-[160px]"
                  aria-label={t("settings.language")}
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {LANGUAGES.map((language) => (
                    <SelectItem key={language.id} value={language.id}>
                      {t(language.labelKey)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            }
          />
          <SettingsRow
            label={t("settings.theme")}
            control={
              <SegmentedControl
                size="sm"
                aria-label={t("settings.theme")}
                value={theme}
                onValueChange={setTheme}
                items={[
                  {
                    value: "system",
                    label: t("settings.themeSystem"),
                    icon: Monitor,
                  },
                  {
                    value: "light",
                    label: t("settings.themeLight"),
                    icon: Sun,
                  },
                  {
                    value: "dark",
                    label: t("settings.themeDark"),
                    icon: Moon,
                  },
                ]}
              />
            }
          />
          <SettingsRow
            label={t("settings.general.accentColor")}
            control={
              <div
                role="radiogroup"
                aria-label={t("settings.general.accentColor")}
                className="flex items-center gap-2"
              >
                {ACCENT_COLORS.map((item) => {
                  const swatch = ACCENT_SWATCH[item];
                  const selected = accent === item;
                  const label = t(swatch.labelKey);
                  return (
                    <button
                      key={item}
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      aria-label={label}
                      title={label}
                      onClick={() => setAccentColor(item)}
                      className={cn(
                        "flex h-5 w-5 items-center justify-center rounded-full transition-transform duration-150 hover:scale-110 active:scale-95",
                        selected &&
                          "ring-2 ring-ring ring-offset-2 ring-offset-surface",
                      )}
                      style={{ backgroundColor: swatch.color }}
                    >
                      {selected && (
                        <span
                          aria-hidden="true"
                          className="h-1.5 w-1.5 rounded-full bg-white shadow-sm"
                        />
                      )}
                    </button>
                  );
                })}
              </div>
            }
          />
          <SettingsRow
            label={t("settings.general.quotaDisplay")}
            help={{
              title: t("settings.general.quotaDisplay"),
              body: t("settings.general.quotaDisplayHelp"),
            }}
            control={
              <SegmentedControl
                size="sm"
                aria-label={t("settings.general.quotaDisplay")}
                value={settings.quotaDisplay ?? "left"}
                onValueChange={(value) =>
                  void onAutoSave({ quotaDisplay: value })
                }
                items={[
                  {
                    value: "left",
                    label: t("settings.general.quotaDisplayLeft"),
                  },
                  {
                    value: "used",
                    label: t("settings.general.quotaDisplayUsed"),
                  },
                ]}
              />
            }
          />
          <SettingsRow
            label={t("settings.general.density")}
            help={{
              title: t("settings.general.density"),
              body: t("settings.general.densityHelp"),
            }}
            control={
              <SegmentedControl<Density>
                size="sm"
                aria-label={t("settings.general.density")}
                value={density}
                onValueChange={setDensity}
                items={[
                  {
                    value: "compact",
                    label: t("settings.general.densityCompact"),
                  },
                  {
                    value: "comfortable",
                    label: t("settings.general.densityComfortable"),
                  },
                ]}
              />
            }
          />
          <SettingsRow
            label={t("settings.general.zoom")}
            help={{
              title: t("settings.general.zoom"),
              body: t("settings.general.zoomHelp", {
                shortcut: isMac() ? "⌘" : "Ctrl",
              }),
            }}
            control={
              <SegmentedControl<`${ZoomLevel}`>
                size="sm"
                aria-label={t("settings.general.zoom")}
                value={`${zoom}`}
                onValueChange={(value) => setZoom(Number(value) as ZoomLevel)}
                items={ZOOM_LEVELS.map((level) => ({
                  value: `${level}` as const,
                  label: `${Math.round(level * 100)}%`,
                }))}
              />
            }
          />
        </SettingsCard>
      </SettingsBlock>

      <SettingsBlock title={t("settings.general.sidebarAndHeader")}>
        <SettingsCard>
          <SettingsRow
            label={t("settings.general.visibleApps")}
            control={
              <Button variant="quiet" size="compact" onClick={onOpenApps}>
                {t("settings.general.goToApps")}
                <ChevronRight className="h-3.5 w-3.5" />
              </Button>
            }
          />
          <SettingsSwitchRow
            label={t("settings.appVisibility.showProviderSearch")}
            help={{
              title: t("settings.appVisibility.showProviderSearch"),
              body: t("settings.appVisibility.showProviderSearchDescription"),
            }}
            checked={settings.showProviderSearch ?? true}
            onCheckedChange={(value) =>
              void onAutoSave({ showProviderSearch: value })
            }
          />
        </SettingsCard>
      </SettingsBlock>

      <SettingsBlock title={t("settings.general.updates")}>
        <SettingsCard>
          <SettingsSwitchRow
            label={t("settings.general.checkToolUpdates")}
            help={{
              title: t("settings.general.checkToolUpdates"),
              body: t("settings.general.checkToolUpdatesHelp"),
            }}
            checked={settings.checkToolUpdatesOnStartup ?? false}
            onCheckedChange={(value) =>
              void onAutoSave({ checkToolUpdatesOnStartup: value })
            }
          />
        </SettingsCard>
      </SettingsBlock>

      <SettingsBlock title={t("settings.general.windowAndTerminal")}>
        <SettingsCard>
          <SettingsSwitchRow
            label={t("settings.launchOnStartup")}
            checked={!!settings.launchOnStartup}
            onCheckedChange={(value) =>
              void onAutoSave({ launchOnStartup: value })
            }
          />
          {settings.launchOnStartup && (
            <SettingsSwitchRow
              label={t("settings.silentStartup")}
              help={{
                title: t("settings.silentStartup"),
                body: t("settings.silentStartupDescription"),
              }}
              checked={!!settings.silentStartup}
              onCheckedChange={(value) =>
                void onAutoSave({ silentStartup: value })
              }
            />
          )}
          <SettingsSwitchRow
            label={t("settings.minimizeToTray")}
            help={{
              title: t("settings.minimizeToTray"),
              body: t("settings.general.minimizeToTrayHelp"),
            }}
            checked={settings.minimizeToTrayOnClose}
            onCheckedChange={(value) =>
              void onAutoSave({ minimizeToTrayOnClose: value })
            }
          />
          {/* Linux（AppIndicator）只能出原生菜单，没得选 */}
          {!isLinux() && (
            <SettingsRow
              label={t("settings.general.trayStyle")}
              help={{
                title: t("settings.general.trayStyle"),
                body: t("settings.general.trayStyleHelp"),
              }}
              control={
                <SegmentedControl
                  size="sm"
                  aria-label={t("settings.general.trayStyle")}
                  value={settings.nativeTrayMenu ? "menu" : "panel"}
                  onValueChange={(value) =>
                    void onAutoSave({ nativeTrayMenu: value === "menu" })
                  }
                  items={[
                    {
                      value: "panel",
                      label: t("settings.general.trayStylePanel"),
                    },
                    {
                      value: "menu",
                      label: t("settings.general.trayStyleMenu"),
                    },
                  ]}
                />
              }
            />
          )}
          {isLinux() && (
            <SettingsSwitchRow
              label={t("settings.useAppWindowControls")}
              help={{
                title: t("settings.useAppWindowControls"),
                body: t("settings.useAppWindowControlsDescription"),
              }}
              checked={!!settings.useAppWindowControls}
              onCheckedChange={(value) =>
                void onAutoSave({ useAppWindowControls: value })
              }
            />
          )}
          <SettingsRow
            label={t("settings.terminal.title")}
            help={{
              title: t("settings.terminal.title"),
              body: t("settings.general.terminalHelp"),
            }}
            control={
              <TerminalSelect
                className="h-8 w-[160px]"
                value={settings.preferredTerminal}
                onChange={(terminal) =>
                  void onAutoSave({ preferredTerminal: terminal })
                }
              />
            }
          />
        </SettingsCard>
      </SettingsBlock>
    </>
  );
}
