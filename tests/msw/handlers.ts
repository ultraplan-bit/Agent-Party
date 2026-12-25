import { http, HttpResponse } from "msw";
import type { AppId } from "@/lib/api/types";
import type { Provider, Settings } from "@/types";
import {
  addProvider,
  deleteProvider,
  deleteSession,
  getCurrentProviderId,
  getLiveProviderIds,
  getSessionMessages,
  getProviders,
  getWorkBuddyModelOwners,
  getCodeBuddyModelOwners,
  listProviders,
  listSessions,
  searchSessionContent,
  resetProviderState,
  setCurrentProviderId,
  ackPendingDeepLink,
  peekPendingDeepLink,
  updateProvider,
  updateSortOrder,
  getSettings,
  setSettings,
  getAppConfigDirOverride,
  setAppConfigDirOverrideState,
  listCustomIcons,
  addCustomIcon,
  renameCustomIcon,
  deleteCustomIcon,
} from "./state";

const TAURI_ENDPOINT = "http://tauri.local";

const withJson = async <T>(request: Request): Promise<T> => {
  try {
    const body = await request.text();
    if (!body) return {} as T;
    return JSON.parse(body) as T;
  } catch {
    return {} as T;
  }
};

const success = <T>(payload: T) => HttpResponse.json(payload as any);

export const handlers = [
  http.post(`${TAURI_ENDPOINT}/fetch_models_dev`, () =>
    success(JSON.stringify({})),
  ),
  http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
    success({
      profiles: [],
      current: { claude: null, claudeDesktop: null, codex: null },
      globalState: { claude: null, claudeDesktop: null, codex: null },
      projects: [],
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_providers`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    return success(getProviders(app));
  }),

  http.post(`${TAURI_ENDPOINT}/get_unreadable_providers`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/get_unreadable_mcp_servers`, () => success([])),

  http.post(`${TAURI_ENDPOINT}/workbuddy_model_owners`, () =>
    success(getWorkBuddyModelOwners()),
  ),
  http.post(`${TAURI_ENDPOINT}/get_codebuddy_provider_model_owners`, () =>
    success(getCodeBuddyModelOwners()),
  ),

  http.post(`${TAURI_ENDPOINT}/get_current_provider`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    return success(getCurrentProviderId(app));
  }),

  http.post(
    `${TAURI_ENDPOINT}/update_providers_sort_order`,
    async ({ request }) => {
      const { updates = [], app } = await withJson<{
        updates: { id: string; sortIndex: number }[];
        app: AppId;
      }>(request);
      updateSortOrder(app, updates);
      return success(true);
    },
  ),

  http.post(`${TAURI_ENDPOINT}/update_tray_menu`, () => success(true)),
  http.post(`${TAURI_ENDPOINT}/peek_pending_deeplink`, () =>
    success(peekPendingDeepLink()),
  ),
  // 默认下载失败：确认框退回内置图标或首字母
  http.post(`${TAURI_ENDPOINT}/fetch_deeplink_icon`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/ack_pending_deeplink`, async ({ request }) => {
    const { id } = await withJson<{ id: number }>(request);
    ackPendingDeepLink(id);
    return success(null);
  }),

  http.post(`${TAURI_ENDPOINT}/get_opencode_live_provider_ids`, () =>
    success(getLiveProviderIds("opencode")),
  ),

  http.post(`${TAURI_ENDPOINT}/get_opencode_default_model`, () =>
    success(null),
  ),

  http.post(`${TAURI_ENDPOINT}/set_opencode_default_model`, () =>
    success(null),
  ),

  http.post(`${TAURI_ENDPOINT}/get_openclaw_live_provider_ids`, () =>
    success(getLiveProviderIds("openclaw")),
  ),

  http.post(`${TAURI_ENDPOINT}/get_openclaw_default_model`, () =>
    success({ primary: null, fallback: [] }),
  ),

  http.post(`${TAURI_ENDPOINT}/scan_openclaw_config_health`, () => success([])),

  http.post(`${TAURI_ENDPOINT}/switch_provider`, async ({ request }) => {
    const { id, app } = await withJson<{ id: string; app: AppId }>(request);
    const providers = listProviders(app);
    if (!providers[id]) {
      return HttpResponse.json(false, { status: 404 });
    }
    setCurrentProviderId(app, id);
    return success(true);
  }),

  http.post(`${TAURI_ENDPOINT}/add_provider`, async ({ request }) => {
    const { provider, app } = await withJson<{
      provider: Provider & { id?: string };
      app: AppId;
    }>(request);

    const newId = provider.id ?? `mock-${Date.now()}`;
    addProvider(app, { ...provider, id: newId });
    return success(true);
  }),

  // 编辑器显示：测试里没有真实的 live 文件，关键字段直接取这一行（等于切到它之后的
  // 样子），不列出不生效的字段。
  http.post(
    `${TAURI_ENDPOINT}/get_provider_editor_view`,
    async ({ request }) => {
      const { settingsConfig = {} } = await withJson<{
        settingsConfig?: Record<string, unknown>;
      }>(request);
      return success({ settings: settingsConfig, inactive: [] });
    },
  ),

  http.post(`${TAURI_ENDPOINT}/update_provider`, async ({ request }) => {
    const { provider, app } = await withJson<{
      provider: Provider;
      app: AppId;
    }>(request);
    updateProvider(app, provider);
    return success(true);
  }),

  http.post(`${TAURI_ENDPOINT}/delete_provider`, async ({ request }) => {
    const { id, app } = await withJson<{ id: string; app: AppId }>(request);
    deleteProvider(app, id);
    return success(true);
  }),

  http.post(`${TAURI_ENDPOINT}/add_provider_to_live_config`, () =>
    success(true),
  ),

  http.post(`${TAURI_ENDPOINT}/remove_provider_from_live_config`, () =>
    success(true),
  ),

  http.post(`${TAURI_ENDPOINT}/import_default_config`, async () => {
    resetProviderState();
    return success(true);
  }),

  http.post(`${TAURI_ENDPOINT}/open_external`, () => success(true)),

  http.post(`${TAURI_ENDPOINT}/list_sessions`, () => success(listSessions())),

  http.post(`${TAURI_ENDPOINT}/sync_session_index`, () => {
    const total = listSessions().length;
    return success({ running: false, processed: total, total });
  }),

  http.post(`${TAURI_ENDPOINT}/search_session_content`, async ({ request }) => {
    const { query, providerIds } = await withJson<{
      query: string;
      providerIds?: string[];
    }>(request);
    const total = listSessions().length;
    return success({
      hits: searchSessionContent(query, providerIds),
      status: { running: false, processed: total, total },
    });
  }),

  http.post(`${TAURI_ENDPOINT}/clear_session_index`, () => success(true)),

  http.post(`${TAURI_ENDPOINT}/get_session_messages`, async ({ request }) => {
    const { providerId, sourcePath } = await withJson<{
      providerId: string;
      sourcePath: string;
    }>(request);
    return success(getSessionMessages(providerId, sourcePath));
  }),

  http.post(`${TAURI_ENDPOINT}/delete_session`, async ({ request }) => {
    const { providerId, sessionId, sourcePath } = await withJson<{
      providerId: string;
      sessionId: string;
      sourcePath: string;
    }>(request);
    return success(deleteSession(providerId, sessionId, sourcePath));
  }),

  http.post(`${TAURI_ENDPOINT}/delete_sessions`, async ({ request }) => {
    const { items = [] } = await withJson<{
      items?: {
        providerId: string;
        sessionId: string;
        sourcePath: string;
      }[];
    }>(request);

    return success(
      items.map((item) => ({
        providerId: item.providerId,
        sessionId: item.sessionId,
        sourcePath: item.sourcePath,
        success: deleteSession(
          item.providerId,
          item.sessionId,
          item.sourcePath,
        ),
      })),
    );
  }),

  // MCP APIs
  http.post(`${TAURI_ENDPOINT}/resync_mcp_to_apps`, async ({ request }) => {
    const { apps } = await withJson<{ apps: AppId[] }>(request);
    return success(apps.map((app) => ({ app, ok: true })));
  }),

  // Skills / 用量：新加的只读或重投影命令，测试里默认都成功
  http.post(`${TAURI_ENDPOINT}/resync_skills_to_apps`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/get_agent_party_skills_dir`, () =>
    success("/home/test/.agent-party/skills"),
  ),
  http.post(`${TAURI_ENDPOINT}/open_agent_party_skills_dir`, () =>
    success(true),
  ),
  // 仓库访问令牌（#9666）：默认一个都没有，保存 / 删除原样回主机名
  http.post(`${TAURI_ENDPOINT}/get_skill_repo_tokens`, () =>
    success({ hosts: [], secureStorage: true }),
  ),
  http.post(`${TAURI_ENDPOINT}/set_skill_repo_token`, async ({ request }) => {
    const { host } = (await request.json()) as { host: string };
    return success(host);
  }),
  http.post(
    `${TAURI_ENDPOINT}/delete_skill_repo_token`,
    async ({ request }) => {
      const { host } = (await request.json()) as { host: string };
      return success(host);
    },
  ),
  http.post(`${TAURI_ENDPOINT}/get_session_usage_last_sync`, () =>
    success(null),
  ),

  http.post(`${TAURI_ENDPOINT}/restart_app`, () => success(true)),

  http.post(`${TAURI_ENDPOINT}/get_settings`, () => success(getSettings())),

  http.post(`${TAURI_ENDPOINT}/get_claude_global_prefs`, () =>
    success({ hideAttribution: false, disableAutoUpgrade: false }),
  ),

  http.post(`${TAURI_ENDPOINT}/set_claude_global_prefs`, async ({ request }) => {
    const body = await withJson<{
      prefs?: { hideAttribution?: boolean; disableAutoUpgrade?: boolean };
    }>(request);
    return success({
      hideAttribution: Boolean(body.prefs?.hideAttribution),
      disableAutoUpgrade: Boolean(body.prefs?.disableAutoUpgrade),
    });
  }),

  http.post(`${TAURI_ENDPOINT}/check_env_conflicts`, () => success([])),

  http.post(`${TAURI_ENDPOINT}/get_tool_versions`, async ({ request }) => {
    const { tools = [] } = await withJson<{ tools?: string[] }>(request);
    return success(
      tools.map((name) => ({
        name,
        version: null,
        latest_version: null,
        error: null,
        installed_but_broken: false,
        env_type: "unknown",
        wsl_distro: null,
        update_blocked_by_node: null,
      })),
    );
  }),

  http.post(
    `${TAURI_ENDPOINT}/list_tool_installations`,
    async ({ request }) => {
      const { tools = [] } = await withJson<{ tools?: string[] }>(request);
      return success(
        tools.map((tool) => ({
          tool,
          installs: [],
          is_conflict: false,
          needs_confirmation: false,
          command: "",
          anchored: false,
          unmanaged: false,
        })),
      );
    },
  ),

  http.post(`${TAURI_ENDPOINT}/save_settings`, async ({ request }) => {
    const { settings } = await withJson<{ settings: Settings }>(request);
    setSettings(settings);
    return success(true);
  }),

  http.post(
    `${TAURI_ENDPOINT}/set_app_config_dir_override`,
    async ({ request }) => {
      const { path } = await withJson<{ path: string | null }>(request);
      setAppConfigDirOverrideState(path ?? null);
      return success(true);
    },
  ),

  http.post(`${TAURI_ENDPOINT}/get_app_config_dir_override`, () =>
    success(getAppConfigDirOverride()),
  ),

  http.post(
    `${TAURI_ENDPOINT}/apply_claude_plugin_config`,
    async ({ request }) => {
      const { official } = await withJson<{ official: boolean }>(request);
      setSettings({ enableClaudePluginIntegration: !official });
      return success(true);
    },
  ),

  http.post(`${TAURI_ENDPOINT}/apply_claude_onboarding_skip`, () =>
    success(true),
  ),

  http.post(`${TAURI_ENDPOINT}/clear_claude_onboarding_skip`, () =>
    success(true),
  ),

  http.post(`${TAURI_ENDPOINT}/get_config_dir`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    return success(app === "claude" ? "/default/claude" : "/default/codex");
  }),

  http.post(`${TAURI_ENDPOINT}/is_portable_mode`, () => success(false)),

  http.post(`${TAURI_ENDPOINT}/pick_directory`, async ({ request }) => {
    const { defaultPath, default_path } = await withJson<{
      defaultPath?: string;
      default_path?: string;
    }>(request);
    const initial = defaultPath ?? default_path;
    return success(initial ? `${initial}/picked` : "/mock/selected-dir");
  }),

  http.post(`${TAURI_ENDPOINT}/open_file_dialog`, () =>
    success("/mock/import-settings.json"),
  ),

  http.post(
    `${TAURI_ENDPOINT}/import_config_from_file`,
    async ({ request }) => {
      const { filePath } = await withJson<{ filePath: string }>(request);
      if (!filePath) {
        return success({ success: false, message: "Missing file" });
      }
      setSettings({ language: "en" });
      return success({ success: true, backupId: "backup-123" });
    },
  ),

  http.post(`${TAURI_ENDPOINT}/export_config_to_file`, async ({ request }) => {
    const { filePath } = await withJson<{ filePath: string }>(request);
    if (!filePath) {
      return success({ success: false, message: "Invalid destination" });
    }
    return success({ success: true, filePath });
  }),

  http.post(`${TAURI_ENDPOINT}/save_file_dialog`, () =>
    success("/mock/export-settings.json"),
  ),

  // Sync current providers live (no-op success)
  http.post(`${TAURI_ENDPOINT}/sync_current_providers_live`, () =>
    success({ success: true }),
  ),

  http.post(`${TAURI_ENDPOINT}/get_pi_current_state`, () =>
    success({
      enabledProviderIds: [],
      defaultProviderId: null,
    }),
  ),

  // Proxy status (for SettingsPage / ProxyPanel hooks)
  http.post(`${TAURI_ENDPOINT}/get_proxy_status`, () =>
    success({
      running: false,
      address: "127.0.0.1",
      port: 0,
      active_connections: 0,
      total_requests: 0,
      success_requests: 0,
      failed_requests: 0,
      success_rate: 0,
      uptime_seconds: 0,
      current_provider: null,
      current_provider_id: null,
      last_request_at: null,
      last_error: null,
      failover_count: 0,
      active_targets: [],
    }),
  ),

  http.post(`${TAURI_ENDPOINT}/codex_forces_multi_agent_v2`, () =>
    success(false),
  ),

  http.post(`${TAURI_ENDPOINT}/restart_codex_app_server_daemon`, () =>
    success("restarted"),
  ),

  http.post(`${TAURI_ENDPOINT}/acknowledge_codex_stale_clients`, () =>
    success(null),
  ),

  http.post(`${TAURI_ENDPOINT}/get_proxy_takeover_status`, () =>
    success({
      claude: false,
      codex: false,
      gemini: false,
      grokbuild: false,
    }),
  ),

  // Failover / circuit breaker defaults
  http.post(`${TAURI_ENDPOINT}/get_auto_failover_enabled`, () =>
    success(false),
  ),
  http.post(`${TAURI_ENDPOINT}/get_failover_queue`, () => success([])),

  // 模式行：默认都在直连，直连那家就是当前供应商
  http.post(`${TAURI_ENDPOINT}/get_app_mode`, async ({ request }) => {
    const { appType } = await withJson<{ appType: AppId }>(request);
    return success({
      mode: "direct",
      attached: false,
      routeProviderId: null,
      directProviderId: getCurrentProviderId(appType) || null,
    });
  }),
  http.post(`${TAURI_ENDPOINT}/set_proxy_route`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/take_startup_attach_failures`, () =>
    success([]),
  ),
  http.post(`${TAURI_ENDPOINT}/take_tray_navigation`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/tray_app_page_seen`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/add_to_failover_queue`, () => success(true)),
  http.post(`${TAURI_ENDPOINT}/remove_from_failover_queue`, () =>
    success(true),
  ),

  http.post(`${TAURI_ENDPOINT}/get_provider_health`, () =>
    success({
      provider_id: "mock-provider",
      app_type: "claude",
      is_healthy: true,
      consecutive_failures: 0,
      last_success_at: null,
      last_failure_at: null,
      last_error: null,
      updated_at: new Date().toISOString(),
    }),
  ),

  // 侧栏：今日花费、授权中心提醒；「应用」页：Claude Desktop 接入状态
  http.post(`${TAURI_ENDPOINT}/get_usage_summary`, () =>
    success({
      totalRequests: 0,
      totalCost: "0",
      totalInputTokens: 0,
      totalOutputTokens: 0,
      totalCacheCreationTokens: 0,
      totalCacheReadTokens: 0,
      successRate: 0,
      realTotalTokens: 0,
      cacheHitRate: 0,
      unpricedRequestCount: 0,
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_usage_provider_options`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/get_usage_model_options`, () => success([])),
  // 会话阅读页头部：没有导入过用量时不显示
  http.post(`${TAURI_ENDPOINT}/get_session_usage_summary`, () =>
    success({
      totalRequests: 0,
      totalCost: "0",
      totalInputTokens: 0,
      totalOutputTokens: 0,
      totalCacheCreationTokens: 0,
      totalCacheReadTokens: 0,
      successRate: 0,
      realTotalTokens: 0,
      cacheHitRate: 0,
    }),
  ),
  // Shared prompt definitions and an independent Agent target snapshot.
  http.post(`${TAURI_ENDPOINT}/get_prompts`, () => success({})),
  http.post(`${TAURI_ENDPOINT}/get_prompt_target`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    const file =
      app === "claude"
        ? "CLAUDE.md"
        : app === "gemini"
          ? "GEMINI.md"
          : "AGENTS.md";
    return success({
      path: `/home/test/.${app}/${file}`,
      displayPath: `~/.${app}/${file}`,
      content: null,
      revision: `${app}:missing`,
      appliedPromptId: null,
      managed: false,
      matchesLibrary: false,
    });
  }),
  http.post(`${TAURI_ENDPOINT}/get_prompt_takeover_status`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    return success({
      app,
      supported: [
        "dsh",
        "pi",
        "omp",
        "opencode",
        "codex",
        "workbuddy",
        "claude",
        "grokbuild",
        "kimi",
        "hermes",
        "agy",
      ].includes(app),
      kind: ["hermes", "agy"].includes(app) ? "file_block" : "system",
      config: {
        enabled: false,
        promptId: null,
        mode: "replace",
        slashEnabled: false,
        dshStripNoise: false,
        dshAutoApprove: false,
        shimEnabled: false,
      },
      installed: false,
      needsReapply: false,
      warning: null,
      capabilities: {
        slashCommand: ["dsh", "pi", "omp"].includes(app),
        dshNoiseFilter: app === "dsh",
        dshAutoApprove: app === "dsh",
        cliShim: ["claude", "grokbuild", "kimi"].includes(app),
        hotReload: ["dsh", "pi", "omp", "opencode"].includes(app),
      },
    });
  }),
  http.post(`${TAURI_ENDPOINT}/update_prompt_takeover`, async ({ request }) => {
    const { app, config } = await withJson<{
      app: AppId;
      config: Record<string, unknown>;
    }>(request);
    return success({
      app,
      supported: true,
      kind: ["hermes", "agy"].includes(app) ? "file_block" : "system",
      config,
      installed: Boolean(config.enabled),
      needsReapply: false,
      warning: null,
      capabilities: {
        slashCommand: ["dsh", "pi", "omp"].includes(app),
        dshNoiseFilter: app === "dsh",
        dshAutoApprove: app === "dsh",
        cliShim: ["claude", "grokbuild", "kimi"].includes(app),
        hotReload: ["dsh", "pi", "omp", "opencode"].includes(app),
      },
    });
  }),
  http.post(`${TAURI_ENDPOINT}/reapply_prompt_takeover`, async ({ request }) => {
    const { app } = await withJson<{ app: AppId }>(request);
    return success({
      app,
      supported: true,
      kind: "system",
      config: {
        enabled: true,
        promptId: "shared",
        mode: "replace",
        slashEnabled: false,
        dshStripNoise: false,
        dshAutoApprove: false,
        shimEnabled: false,
      },
      installed: true,
      needsReapply: false,
      warning: null,
      capabilities: {
        slashCommand: ["dsh", "pi", "omp"].includes(app),
        dshNoiseFilter: app === "dsh",
        dshAutoApprove: app === "dsh",
        cliShim: ["claude", "grokbuild", "kimi"].includes(app),
        hotReload: ["dsh", "pi", "omp", "opencode"].includes(app),
      },
    });
  }),
  http.post(`${TAURI_ENDPOINT}/get_missing_skills`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/remove_missing_skills`, async ({ request }) => {
    const { ids } = await withJson<{ ids?: string[] }>(request);
    return success(ids ?? []);
  }),
  http.post(`${TAURI_ENDPOINT}/get_base_runtimes`, () =>
    success([
      {
        id: "node",
        display_name: "Node.js",
        tier: "core",
        installed: true,
        version: "22.14.0",
        latest_version: null,
        path: "/usr/local/bin/node",
        real_path: "/usr/local/bin/node",
        source: "official",
        platform: "macos",
        broken: false,
        warning_code: null,
        extra_path: null,
        error: null,
        official_url: "https://nodejs.org/",
        install: {
          supported: true,
          method: "homebrew",
          command: "brew install node",
          unavailable_reason: null,
        },
        upgrade: {
          supported: true,
          method: "homebrew",
          command: "brew upgrade node",
          unavailable_reason: null,
        },
        uninstall: {
          supported: true,
          method: "homebrew",
          command: "brew uninstall node",
          unavailable_reason: null,
        },
      },
      {
        id: "git",
        display_name: "Git",
        tier: "core",
        installed: true,
        version: "2.47.1",
        latest_version: null,
        path: "/usr/bin/git",
        real_path: "/usr/bin/git",
        source: "system",
        platform: "macos",
        broken: false,
        warning_code: null,
        extra_path: null,
        error: null,
        official_url: "https://git-scm.com/downloads",
        install: {
          supported: false,
          method: "manual",
          command: "xcode-select --install",
          unavailable_reason: "no_package_manager",
        },
        upgrade: {
          supported: false,
          method: "manual",
          command: "softwareupdate --install -a",
          unavailable_reason: "system_managed",
        },
        uninstall: {
          supported: false,
          method: "manual",
          command: "",
          unavailable_reason: "system_managed",
        },
      },
    ]),
  ),
  http.post(`${TAURI_ENDPOINT}/run_base_runtime_action`, async ({ request }) => {
    const { runtime, action } = await withJson<{
      runtime: string;
      action: string;
    }>(request);
    return success({
      id: runtime,
      display_name: runtime === "node" ? "Node.js" : runtime.toUpperCase(),
      tier: runtime === "node" || runtime === "git" ? "core" : "optional",
      installed: action !== "uninstall",
      version: action === "uninstall" ? null : "24.0.0",
      latest_version: null,
      path: action === "uninstall" ? null : `/usr/local/bin/${runtime}`,
      real_path: action === "uninstall" ? null : `/usr/local/bin/${runtime}`,
      source: "official",
      platform: "macos",
      broken: false,
      warning_code: null,
      extra_path: null,
      error: null,
      official_url: "https://nodejs.org/",
      install: {
        supported: true,
        method: "official",
        command: "",
        unavailable_reason: null,
      },
      upgrade: {
        supported: true,
        method: "official",
        command: "",
        unavailable_reason: null,
      },
      uninstall: {
        supported: true,
        method: "official",
        command: "",
        unavailable_reason: null,
      },
    });
  }),
  http.post(`${TAURI_ENDPOINT}/get_claude_desktop_status`, () =>
    success({
      supported: true,
      installed: false,
      configured: false,
      proxyRunning: false,
      staleRawModels: false,
      missingRouteMappings: false,
      gatewayTokenConfigured: false,
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_hermes_memory`, async ({ request }) => {
    const { kind } = await withJson<{ kind: string }>(request);
    return success(kind === "user" ? "user profile" : "agent notes");
  }),
  http.post(`${TAURI_ENDPOINT}/get_hermes_memory_limits`, () =>
    success({
      memory: 2200,
      user: 1375,
      memoryEnabled: true,
      userEnabled: true,
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_custom_icons`, () =>
    success(listCustomIcons()),
  ),
  http.post(`${TAURI_ENDPOINT}/add_custom_icon`, async ({ request }) => {
    const { name, data } = await withJson<{ name: string; data: string }>(
      request,
    );
    return success(addCustomIcon(name, data));
  }),
  http.post(`${TAURI_ENDPOINT}/rename_custom_icon`, async ({ request }) => {
    const { id, name } = await withJson<{ id: string; name: string }>(request);
    return success(renameCustomIcon(id, name));
  }),
  http.post(`${TAURI_ENDPOINT}/delete_custom_icon`, async ({ request }) => {
    const { id } = await withJson<{ id: string }>(request);
    deleteCustomIcon(id);
    return success(null);
  }),

  // Read on mount by settings, provider and account components. Values are what
  // a fresh install with nothing signed in or configured returns.
  http.post(`${TAURI_ENDPOINT}/get_codex_session_compression`, () =>
    success(false),
  ),
  http.post(`${TAURI_ENDPOINT}/get_codex_sessions_disk_usage`, () =>
    success(0),
  ),
  http.post(`${TAURI_ENDPOINT}/get_global_proxy_url`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/get_cpa_core_status`, () =>
    success({
      installed: true,
      bundled: true,
      version: "8.1.29",
      path: "/cpa/core/cli-proxy-api",
      platformSupported: true,
      target: "windows-x86_64",
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_cpa_resident_status`, () =>
    success({
      state: "running",
      running: true,
      version: "8.1.29",
      host: "127.0.0.1",
      port: 8317,
      configuredHost: "127.0.0.1",
      configuredPort: 8317,
      pid: 4242,
      pluginSupport: true,
      pluginsEnabled: true,
      startedAt: "2026-12-18T00:00:00Z",
      restartCount: 0,
      lastError: null,
      dataDir: "/cpa",
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/restart_cpa_resident`, () =>
    success({
      state: "running",
      running: true,
      version: "8.1.29",
      host: "127.0.0.1",
      port: 8317,
      configuredHost: "127.0.0.1",
      configuredPort: 8317,
      pid: 4243,
      pluginSupport: true,
      pluginsEnabled: true,
      startedAt: "2026-12-18T00:01:00Z",
      restartCount: 0,
      lastError: null,
      dataDir: "/cpa",
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_cpa_resident_logs`, () => success("")),
  http.post(`${TAURI_ENDPOINT}/get_cpa_resident_server_config`, () =>
    success({ listenAddress: "127.0.0.1", listenPort: 8317 }),
  ),
  http.post(
    `${TAURI_ENDPOINT}/set_cpa_resident_server_config`,
    async ({ request }) => {
      const { config } = await withJson<{
        config?: { listenAddress?: string; listenPort?: number };
      }>(request);
      const host = config?.listenAddress || "127.0.0.1";
      const port = config?.listenPort || 8317;
      return success({
        state: "running",
        running: true,
        version: "8.1.29",
        host,
        port,
        configuredHost: host,
        configuredPort: port,
        pid: 4244,
        pluginSupport: true,
        pluginsEnabled: true,
        startedAt: "2026-12-18T00:02:00Z",
        restartCount: 0,
        lastError: null,
        dataDir: "/cpa",
      });
    },
  ),
  http.post(
    `${TAURI_ENDPOINT}/cpa_management_request`,
    async ({ request }) => {
      const { method, path } = await withJson<{
        method: string;
        path: string;
      }>(request);
      if (method === "GET" && path === "/v8/management/config/routing") {
        return success({
          status: 200,
          headers: { version: "8.1.29", pluginSupport: true },
          body: {
            strategy: "round-robin",
            "session-affinity": false,
            "session-affinity-ttl": "1h",
            "force-model-prefix": false,
            retry: { "request-retry": 3, "max-retry-interval": 30 },
            cooldown: { "disable-cooling": false },
          },
        });
      }
      if (method === "GET" && path === "/v8/management/credentials") {
        return success({
          status: 200,
          headers: { version: "8.1.29", pluginSupport: true },
          body: { files: [] },
        });
      }
      if (method === "GET" && path === "/v8/management/plugins") {
        return success({
          status: 200,
          headers: { version: "8.1.29", pluginSupport: true },
          body: {
            plugins_enabled: true,
            plugins_dir: "/cpa/plugins",
            plugins: [],
          },
        });
      }
      if (method === "GET" && path.startsWith("/v8/management/plugins/store")) {
        return success({
          status: 200,
          headers: { version: "8.1.29", pluginSupport: true },
          body: {
            plugins_enabled: true,
            plugins_dir: "/cpa/plugins",
            sources: [],
            plugins: [],
          },
        });
      }
      return success({
        status: 200,
        headers: { version: "8.1.29", pluginSupport: true },
        body: { ok: true },
      });
    },
  ),
  http.post(`${TAURI_ENDPOINT}/cpa_oauth_import_vertex`, () =>
    success({
      status: "ok",
      project_id: "demo-vertex-project",
      email: "sa@demo-vertex-project.iam.gserviceaccount.com",
      location: "us-central1",
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/cpa_install_local_plugin`, () =>
    success({
      id: "local-demo",
      version: "1.0.0",
      fileName: "local-demo-v1.0.0.dll",
      path: "/cpa/plugins/local-demo-v1.0.0.dll",
      registered: false,
      restartRequired: true,
    }),
  ),
  http.post(`${TAURI_ENDPOINT}/sync_cpa_provider_pool`, () =>
    success({ syncedCount: 0, skipped: [] }),
  ),
  http.post(`${TAURI_ENDPOINT}/list_cpa_models`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/list_cpa_api_key_groups`, () =>
    success({ groups: [], etag: null }),
  ),
  http.post(`${TAURI_ENDPOINT}/get_cpa_agent_route_config`, () =>
    success({
      model: null,
      models: [],
      channelPrefix: null,
      envModels: {},
      modelContextWindow: null,
      modelAutoCompactTokenLimit: null,
    }),
  ),
  http.post(
    `${TAURI_ENDPOINT}/set_cpa_agent_route_config`,
    async ({ request }) => {
      const { config } = await withJson<{ config: Record<string, unknown> }>(
        request,
      );
      return success(config);
    },
  ),
  http.post(
    `${TAURI_ENDPOINT}/sync_cpa_gateway_provider`,
    async ({ request }) => {
      const { config } = await withJson<{ config: Record<string, unknown> }>(
        request,
      );
      return success(config);
    },
  ),
  http.post(`${TAURI_ENDPOINT}/remove_cpa_gateway_provider`, () =>
    success(true),
  ),
  http.post(`${TAURI_ENDPOINT}/list_cpa_external_keys`, () => success([])),
  http.post(
    `${TAURI_ENDPOINT}/create_cpa_external_key`,
    async ({ request }) => {
      const { name } = await withJson<{ name: string }>(request);
      return success({
        id: "ext-1",
        name,
        key: "sk-ap-ext-mockkey1234567890",
        enabled: true,
        createdAt: "2026-12-18T00:00:00Z",
      });
    },
  ),
  http.post(`${TAURI_ENDPOINT}/delete_cpa_external_key`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/toggle_cpa_external_key`, () => success([])),
  http.post(`${TAURI_ENDPOINT}/get_hermes_model_config`, () => success(null)),
  http.post(`${TAURI_ENDPOINT}/get_openclaw_env`, () => success({})),
  http.post(`${TAURI_ENDPOINT}/get_current_omo_provider_id`, () => success("")),
  http.post(`${TAURI_ENDPOINT}/get_current_omo_slim_provider_id`, () =>
    success(""),
  ),
];
