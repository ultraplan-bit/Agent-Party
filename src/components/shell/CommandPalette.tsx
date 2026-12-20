import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import {
  BookOpen,
  ChartColumn,
  Database,
  Globe,
  History,
  Info,
  KeyRound,
  LayoutGrid,
  Monitor,
  Moon,
  Plug,
  Puzzle,
  Route,
  Server,
  SlidersHorizontal,
  Sun,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import type { GlobalPage, SettingsSection } from "@/lib/navigation";
import { orderAppIds } from "@/config/appConfig";
import { useSettingsQuery } from "@/lib/query";
import { useOptionalTheme } from "@/components/theme-provider";
import { SkillsIcon } from "@/components/BrandIcons";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";

interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  visibleApps: VisibleApps;
  onSelectApp: (app: AppId) => void;
  onSelectPage: (page: GlobalPage | "settings") => void;
  onOpenSettings: (section: SettingsSection) => void;
}

const GLOBAL_PAGE_ITEMS: {
  page: GlobalPage;
  labelKey: string;
  icon: React.ComponentType<{ className?: string }>;
}[] = [
  { page: "providerLibrary", labelKey: "nav.providerLibrary", icon: Plug },
  { page: "mcp", labelKey: "nav.mcpLibrary", icon: Server },
  { page: "skills", labelKey: "nav.skillsLibrary", icon: SkillsIcon },
  { page: "prompts", labelKey: "nav.promptsLibrary", icon: BookOpen },
  { page: "sessions", labelKey: "nav.sessions", icon: History },
  { page: "auth", labelKey: "nav.auth", icon: KeyRound },
  { page: "cpaPlugins", labelKey: "nav.cpaPlugins", icon: Puzzle },
  { page: "usage", labelKey: "nav.usage", icon: ChartColumn },
  { page: "apps", labelKey: "nav.apps", icon: LayoutGrid },
];

const SETTINGS_SECTION_ITEMS: {
  section: SettingsSection;
  icon: React.ComponentType<{ className?: string }>;
}[] = [
  { section: "general", icon: SlidersHorizontal },
  { section: "routing", icon: Route },
  { section: "network", icon: Globe },
  { section: "data", icon: Database },
  { section: "about", icon: Info },
];

export function CommandPalette({
  open,
  onOpenChange,
  visibleApps,
  onSelectApp,
  onSelectPage,
  onOpenSettings,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const themeContext = useOptionalTheme();

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.metaKey || event.ctrlKey) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "k"
      ) {
        event.preventDefault();
        onOpenChange(!open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onOpenChange]);

  if (!open) return null;

  const apps = orderAppIds(settings?.appOrder).filter(
    (app) => visibleApps[app],
  );

  const run = (action: () => void) => {
    onOpenChange(false);
    action();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        dismissOnOutsideClick
        zIndex="top"
        className="macos-popover max-w-[520px] overflow-hidden border-black/[0.09] p-0 dark:border-white/[0.12]"
      >
        <DialogTitle className="sr-only">
          {t("commandPalette.trigger")}
        </DialogTitle>
        <DialogDescription className="sr-only">
          {t("commandPalette.placeholder")}
        </DialogDescription>
        <Command label={t("commandPalette.trigger")}>
          <CommandInput placeholder={t("commandPalette.placeholder")} />
          <CommandList>
            <CommandEmpty>{t("commandPalette.empty")}</CommandEmpty>

            {apps.length > 0 && (
              <CommandGroup heading={t("commandPalette.groupAgents")}>
                {apps.map((app) => (
                  <CommandItem
                    key={app}
                    value={`${APP_DISPLAY_NAME[app]} ${app}`}
                    onSelect={() => run(() => onSelectApp(app))}
                  >
                    <AppGlyph
                      app={app}
                      size={16}
                      badgeClassName="bg-transparent"
                    />
                    <span>{APP_DISPLAY_NAME[app]}</span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}

            <CommandGroup heading={t("commandPalette.groupPages")}>
              {GLOBAL_PAGE_ITEMS.map(({ page, labelKey, icon: Icon }) => {
                const label = t(labelKey);
                return (
                  <CommandItem
                    key={page}
                    value={`${label} ${page}`}
                    onSelect={() => run(() => onSelectPage(page))}
                  >
                    <Icon className="text-fg-2" />
                    <span>{label}</span>
                  </CommandItem>
                );
              })}
            </CommandGroup>

            <CommandGroup heading={t("commandPalette.groupSettings")}>
              {SETTINGS_SECTION_ITEMS.map(({ section, icon: Icon }) => {
                const label = t(`settings.sections.${section}`);
                return (
                  <CommandItem
                    key={section}
                    value={`${t("nav.settings")} ${label} ${section}`}
                    onSelect={() => run(() => onOpenSettings(section))}
                  >
                    <Icon className="text-fg-2" />
                    <span>
                      {t("nav.settings")} · {label}
                    </span>
                  </CommandItem>
                );
              })}
            </CommandGroup>

            {themeContext && (
              <CommandGroup heading={t("commandPalette.groupAppearance")}>
                {(
                  [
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
                  ] as const
                ).map(({ value, label, icon: Icon }) => (
                  <CommandItem
                    key={value}
                    value={`${t("settings.theme")} ${label} ${value}`}
                    onSelect={() => run(() => themeContext.setTheme(value))}
                  >
                    <Icon className="text-fg-2" />
                    <span>
                      {t("settings.theme")} · {label}
                    </span>
                    {themeContext.theme === value && (
                      <span className="ms-auto text-caption text-fg-3">✓</span>
                    )}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
