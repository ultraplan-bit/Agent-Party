import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  BookOpen,
  ChartColumn,
  Clock,
  Database,
  Globe,
  History,
  Info,
  KeyRound,
  Keyboard,
  LayoutGrid,
  Monitor,
  Moon,
  Plug,
  Plus,
  Puzzle,
  Route,
  Rows3,
  Server,
  SlidersHorizontal,
  Sun,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import type { McpServer, Provider, VisibleApps } from "@/types";
import type { InstalledSkill } from "@/hooks/useSkills";
import {
  agentPagesFor,
  type AppPage,
  type GlobalPage,
  type SettingsSection,
} from "@/lib/navigation";
import {
  setDensity,
  useInterfacePrefs,
  type Density,
} from "@/lib/interfacePrefs";
import {
  readRecentCommands,
  recordRecentCommand,
  type RecentCommandEntry,
} from "@/lib/commandPaletteHistory";
import { orderAppIds } from "@/config/appConfig";
import { useSettingsQuery } from "@/lib/query";
import { isMac, isPrimaryMod } from "@/lib/platform";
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
import { cn } from "@/lib/utils";

interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  activeApp?: AppId;
  providers?: Record<string, Provider>;
  currentProviderId?: string;
  onSwitchProvider?: (provider: Provider) => void;
  onEditProvider?: (provider: Provider) => void;
  onOpenProviderTerminal?: (provider: Provider) => void;
  onCreateProvider?: () => void;
  visibleApps: VisibleApps;
  onSelectApp: (app: AppId) => void;
  onSelectAgentPage?: (page: AppPage) => void;
  onSelectPage: (page: GlobalPage | "settings") => void;
  onOpenSettings: (section: SettingsSection) => void;
  onOpenShortcuts?: () => void;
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
  { page: "cpaChannels", labelKey: "gatewayHub.tabs.channels", icon: Route },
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

const PROVIDER_VALUE_PREFIX = "__provider__:";

export function CommandPalette({
  open,
  onOpenChange,
  activeApp,
  providers,
  currentProviderId,
  onSwitchProvider,
  onEditProvider,
  onOpenProviderTerminal,
  onCreateProvider,
  visibleApps,
  onSelectApp,
  onSelectAgentPage,
  onSelectPage,
  onOpenSettings,
  onOpenShortcuts,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const themeContext = useOptionalTheme();
  const { density } = useInterfacePrefs();
  const [search, setSearch] = useState("");
  const [selectedValue, setSelectedValue] = useState("");
  const [recents, setRecents] = useState<RecentCommandEntry[]>([]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        isPrimaryMod(event) &&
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

  useEffect(() => {
    if (open) {
      setSearch("");
      setSelectedValue("");
      setRecents(readRecentCommands());
    }
  }, [open]);

  const apps = useMemo(
    () =>
      orderAppIds(settings?.appOrder).filter((app) => visibleApps[app]),
    [settings?.appOrder, visibleApps],
  );
  const providerList = useMemo(
    () => (providers ? Object.values(providers) : []),
    [providers],
  );
  const activeAppName = activeApp ? APP_DISPLAY_NAME[activeApp] : undefined;

  // 读取缓存中的 MCP 与 Skills，用于输入搜索时直达资源
  const cachedMcpEntries = useMemo(() => {
    if (!open) return [] as Array<[string, McpServer]>;
    const map = queryClient.getQueryData<Record<string, McpServer>>([
      "mcp",
      "all",
    ]);
    return map ? Object.entries(map) : [];
  }, [open, queryClient]);

  const cachedSkills = useMemo(() => {
    if (!open) return [] as InstalledSkill[];
    return (
      queryClient.getQueryData<InstalledSkill[]>(["skills", "installed"]) ?? []
    );
  }, [open, queryClient]);

  // 选中某个供应商项时提取对应的 Provider，支持 ⌘↵ 打开终端、⌥↵ 编辑
  const selectedProvider = useMemo(() => {
    if (!selectedValue.startsWith(PROVIDER_VALUE_PREFIX)) return null;
    const providerId = selectedValue
      .slice(PROVIDER_VALUE_PREFIX.length)
      .split(" ")[0];
    return providers?.[providerId] ?? null;
  }, [selectedValue, providers]);

  if (!open) return null;

  const run = (action: () => void, recent?: RecentCommandEntry) => {
    if (recent) {
      setRecents(recordRecentCommand(recent));
    }
    onOpenChange(false);
    action();
  };

  const replayRecent = (entry: RecentCommandEntry) => {
    switch (entry.kind) {
      case "provider": {
        const provider = entry.payload ? providers?.[entry.payload] : undefined;
        if (provider && onSwitchProvider) {
          run(() => onSwitchProvider(provider), entry);
        }
        break;
      }
      case "app": {
        const app = entry.payload as AppId | undefined;
        if (app && visibleApps[app]) {
          run(() => onSelectApp(app), entry);
        }
        break;
      }
      case "page": {
        const page = entry.payload as GlobalPage | undefined;
        if (page) run(() => onSelectPage(page), entry);
        break;
      }
      case "agentPage": {
        const page = entry.payload as AppPage | undefined;
        if (page && onSelectAgentPage) {
          run(() => onSelectAgentPage(page), entry);
        }
        break;
      }
      case "settings": {
        const section = entry.payload as SettingsSection | undefined;
        if (section) run(() => onOpenSettings(section), entry);
        break;
      }
      case "action": {
        if (entry.payload === "createProvider" && onCreateProvider) {
          run(onCreateProvider, entry);
        } else if (entry.payload === "shortcuts" && onOpenShortcuts) {
          run(onOpenShortcuts, entry);
        }
        break;
      }
    }
  };

  const validRecents = recents.filter((entry) => {
    if (entry.kind === "provider") {
      return Boolean(
        entry.payload && providers?.[entry.payload] && onSwitchProvider,
      );
    }
    if (entry.kind === "app") {
      return Boolean(entry.payload && visibleApps[entry.payload as AppId]);
    }
    if (entry.kind === "agentPage") {
      return Boolean(
        activeApp &&
          entry.payload &&
          agentPagesFor(activeApp).includes(entry.payload as AppPage),
      );
    }
    return true;
  });

  const handleCommandKeyDown = (event: React.KeyboardEvent) => {
    if (event.key !== "Enter" || !selectedProvider) return;
    if ((event.metaKey || event.ctrlKey) && onOpenProviderTerminal) {
      event.preventDefault();
      event.stopPropagation();
      run(() => onOpenProviderTerminal(selectedProvider));
      return;
    }
    if (event.altKey && onEditProvider) {
      event.preventDefault();
      event.stopPropagation();
      run(() => onEditProvider(selectedProvider));
    }
  };

  const mod = isMac() ? "⌘" : "Ctrl";
  const alt = isMac() ? "⌥" : "Alt";
  const hasQuery = search.trim().length > 0;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        dismissOnOutsideClick
        zIndex="top"
        className="macos-popover max-w-[540px] overflow-hidden border-black/[0.09] p-0 dark:border-white/[0.12]"
      >
        <DialogTitle className="sr-only">
          {t("commandPalette.trigger")}
        </DialogTitle>
        <DialogDescription className="sr-only">
          {t("commandPalette.placeholder")}
        </DialogDescription>
        <Command
          label={t("commandPalette.trigger")}
          value={selectedValue}
          onValueChange={setSelectedValue}
          onKeyDown={handleCommandKeyDown}
        >
          <CommandInput
            value={search}
            onValueChange={setSearch}
            placeholder={t("commandPalette.placeholder")}
          />
          <CommandList>
            <CommandEmpty>{t("commandPalette.empty")}</CommandEmpty>

            {!hasQuery && validRecents.length > 0 && (
              <CommandGroup heading={t("commandPalette.groupRecent")}>
                {validRecents.map((entry) => (
                  <CommandItem
                    key={`recent:${entry.id}`}
                    value={`__recent__ ${entry.label} ${entry.id}`}
                    onSelect={() => replayRecent(entry)}
                  >
                    <Clock className="text-fg-3" />
                    <span className="min-w-0 flex-1 truncate">
                      {entry.label}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}

            {onSwitchProvider && providerList.length > 0 && (
              <CommandGroup
                heading={
                  activeAppName
                    ? t("commandPalette.groupProvidersForApp", {
                        app: activeAppName,
                      })
                    : t("commandPalette.groupProviders")
                }
              >
                {providerList.map((provider) => {
                  const active = provider.id === currentProviderId;
                  return (
                    <CommandItem
                      key={provider.id}
                      value={`${PROVIDER_VALUE_PREFIX}${provider.id} ${provider.name} ${provider.notes ?? ""}`}
                      onSelect={() =>
                        run(() => onSwitchProvider(provider), {
                          id: `provider:${activeApp ?? ""}:${provider.id}`,
                          label: activeAppName
                            ? `${activeAppName} · ${provider.name}`
                            : provider.name,
                          kind: "provider",
                          payload: provider.id,
                        })
                      }
                    >
                      <span
                        aria-hidden="true"
                        className={cn(
                          "h-2 w-2 shrink-0 rounded-full",
                          active ? "bg-success" : "bg-border-strong",
                        )}
                      />
                      <span className="min-w-0 flex-1 truncate">
                        {provider.name}
                      </span>
                      {active && (
                        <span className="text-caption font-medium text-success-text">
                          {t("commandPalette.activeBadge")}
                        </span>
                      )}
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            )}

            {hasQuery && cachedMcpEntries.length > 0 && (
              <CommandGroup heading={t("commandPalette.groupMcp")}>
                {cachedMcpEntries.map(([id, server]) => {
                  const name = server.name?.trim() || id;
                  return (
                    <CommandItem
                      key={`mcp:${id}`}
                      value={`mcp ${name} ${id} ${server.description ?? ""}`}
                      onSelect={() =>
                        run(() => onSelectPage("mcp"), {
                          id: "page:mcp",
                          label: t("nav.mcpLibrary"),
                          kind: "page",
                          payload: "mcp",
                        })
                      }
                    >
                      <Server className="text-fg-2" />
                      <span className="min-w-0 flex-1 truncate">{name}</span>
                      <span className="text-caption text-fg-3">MCP</span>
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            )}

            {hasQuery && cachedSkills.length > 0 && (
              <CommandGroup heading={t("commandPalette.groupSkills")}>
                {cachedSkills.map((skill) => (
                  <CommandItem
                    key={`skill:${skill.id}`}
                    value={`skill ${skill.name} ${skill.directory} ${skill.description ?? ""}`}
                    onSelect={() =>
                      run(() => onSelectPage("skills"), {
                        id: "page:skills",
                        label: t("nav.skillsLibrary"),
                        kind: "page",
                        payload: "skills",
                      })
                    }
                  >
                    <SkillsIcon className="text-fg-2" />
                    <span className="min-w-0 flex-1 truncate">
                      {skill.name}
                    </span>
                    <span className="text-caption text-fg-3">
                      {t("nav.skills")}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}

            {(onCreateProvider || onSelectAgentPage || onOpenShortcuts) && (
              <CommandGroup heading={t("commandPalette.groupActions")}>
                {onCreateProvider && activeApp && activeAppName && (
                  <CommandItem
                    value={`${t("commandPalette.addProvider", { app: activeAppName })} add create new`}
                    onSelect={() =>
                      run(onCreateProvider, {
                        id: `action:createProvider:${activeApp}`,
                        label: t("commandPalette.addProvider", {
                          app: activeAppName,
                        }),
                        kind: "action",
                        payload: "createProvider",
                      })
                    }
                  >
                    <Plus className="text-fg-2" />
                    <span>
                      {t("commandPalette.addProvider", { app: activeAppName })}
                    </span>
                  </CommandItem>
                )}
                {onSelectAgentPage &&
                  activeApp &&
                  activeAppName &&
                  agentPagesFor(activeApp)
                    .filter((page) => page !== "providers")
                    .map((page) => {
                      const label =
                        page === "agentMcp"
                          ? "MCP"
                          : page === "agentSkills"
                            ? t("nav.skills")
                            : page === "agentPrompts"
                              ? t("nav.prompts")
                              : page === "agentPlugins"
                                ? t("nav.plugins")
                                : page === "workspace"
                                  ? t("appPage.workspace")
                                  : page === "openclawConfig"
                                    ? t("appPage.openclawConfig")
                                    : page === "hermesMemory"
                                      ? t("appPage.memory")
                                      : t("nav.settings");
                      return (
                        <CommandItem
                          key={page}
                          value={`${activeAppName} ${label} ${page}`}
                          onSelect={() =>
                            run(() => onSelectAgentPage(page), {
                              id: `agentPage:${activeApp}:${page}`,
                              label: `${activeAppName} · ${label}`,
                              kind: "agentPage",
                              payload: page,
                            })
                          }
                        >
                          <AppGlyph
                            app={activeApp}
                            size={15}
                            badgeClassName="bg-transparent"
                          />
                          <span>
                            {activeAppName} · {label}
                          </span>
                        </CommandItem>
                      );
                    })}
                {onOpenShortcuts && (
                  <CommandItem
                    value={`${t("shortcuts.title")} shortcuts keyboard keys ? /`}
                    onSelect={() =>
                      run(onOpenShortcuts, {
                        id: "action:shortcuts",
                        label: t("shortcuts.title"),
                        kind: "action",
                        payload: "shortcuts",
                      })
                    }
                  >
                    <Keyboard className="text-fg-2" />
                    <span className="min-w-0 flex-1 truncate">
                      {t("shortcuts.title")}
                    </span>
                    <kbd className="rounded bg-subtle px-1 py-0.5 font-sans text-[10px] font-medium text-fg-3">
                      {mod}/
                    </kbd>
                  </CommandItem>
                )}
              </CommandGroup>
            )}

            {apps.length > 0 && (
              <CommandGroup heading={t("commandPalette.groupAgents")}>
                {apps.map((app, index) => (
                  <CommandItem
                    key={app}
                    value={`${APP_DISPLAY_NAME[app]} ${app}`}
                    onSelect={() =>
                      run(() => onSelectApp(app), {
                        id: `app:${app}`,
                        label: APP_DISPLAY_NAME[app],
                        kind: "app",
                        payload: app,
                      })
                    }
                  >
                    <AppGlyph
                      app={app}
                      size={16}
                      badgeClassName="bg-transparent"
                    />
                    <span className="min-w-0 flex-1 truncate">
                      {APP_DISPLAY_NAME[app]}
                    </span>
                    {index < 9 && (
                      <kbd className="rounded bg-subtle px-1 py-0.5 font-sans text-[10px] font-medium text-fg-3">
                        {mod}
                        {index + 1}
                      </kbd>
                    )}
                    {activeApp === app && (
                      <span className="text-caption text-fg-3">✓</span>
                    )}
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
                    onSelect={() =>
                      run(() => onSelectPage(page), {
                        id: `page:${page}`,
                        label,
                        kind: "page",
                        payload: page,
                      })
                    }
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
                    onSelect={() =>
                      run(() => onOpenSettings(section), {
                        id: `settings:${section}`,
                        label: `${t("nav.settings")} · ${label}`,
                        kind: "settings",
                        payload: section,
                      })
                    }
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
                {(
                  [
                    {
                      value: "compact" as Density,
                      label: t("settings.general.densityCompact", {
                        defaultValue: "紧凑",
                      }),
                    },
                    {
                      value: "comfortable" as Density,
                      label: t("settings.general.densityComfortable", {
                        defaultValue: "舒适",
                      }),
                    },
                  ] as const
                ).map(({ value, label }) => (
                  <CommandItem
                    key={`density-${value}`}
                    value={`${t("settings.general.density", { defaultValue: "界面密度" })} ${label} ${value}`}
                    onSelect={() => run(() => setDensity(value))}
                  >
                    <Rows3 className="text-fg-2" />
                    <span>
                      {t("settings.general.density", {
                        defaultValue: "界面密度",
                      })}{" "}
                      · {label}
                    </span>
                    {density === value && (
                      <span className="ms-auto text-caption text-fg-3">✓</span>
                    )}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
          </CommandList>

          {/* 底部克制快捷键提示条 */}
          <div className="flex h-8 shrink-0 items-center justify-between gap-3 border-t border-border bg-subtle px-3 text-[11px] text-fg-3">
            <div className="flex items-center gap-2.5 truncate">
              <span>↵ {t("commandPalette.footer.run")}</span>
              {selectedProvider && onOpenProviderTerminal && (
                <span>
                  {mod}↵ {t("commandPalette.footer.terminal")}
                </span>
              )}
              {selectedProvider && onEditProvider && (
                <span>
                  {alt}↵ {t("commandPalette.footer.edit")}
                </span>
              )}
            </div>
            <span className="shrink-0">Esc {t("commandPalette.footer.close")}</span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
