import { QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  UsageDashboard,
  resetUsageSyncClockForTests,
} from "@/components/usage/UsageDashboard";
import type { UsageRangeSelection } from "@/types/usage";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import { APP_IDS } from "@/config/appSpecs";

const availability = vi.hoisted(() => ({
  installedApps: {} as Record<string, boolean>,
}));
vi.mock("@/hooks/useAgentAvailability", () => ({
  useAgentAvailability: () => ({
    installedApps: availability.installedApps,
    isPending: false,
  }),
}));

const useProviderOptionsMock = vi.hoisted(() => vi.fn());
const useModelOptionsMock = vi.hoisted(() => vi.fn());
const useSummaryByAppMock = vi.hoisted(() => vi.fn());
const usageHeroMock = vi.hoisted(() => vi.fn());
const requestLogTableMock = vi.hoisted(() => vi.fn());
const detailPanelMock = vi.hoisted(() => vi.fn());
const usageApiMock = vi.hoisted(() => ({
  getUsageSummary: vi.fn(),
  getUsageProviderOptions: vi.fn(),
  getUsageModelOptions: vi.fn(),
  syncSessionUsage: vi.fn(),
  getSessionUsageLastSync: vi.fn(),
  rebuildCodexUsage: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: unknown) => {
      if (typeof options === "string") return options;
      if (options && typeof options === "object") {
        const values = Object.entries(options as Record<string, unknown>)
          .filter(([name]) => name !== "defaultValue")
          .map(([, value]) => String(value));
        return values.length ? `${key}:${values.join(",")}` : key;
      }
      return key;
    },
    i18n: {
      resolvedLanguage: "en",
      language: "en",
    },
  }),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), warning: vi.fn(), error: vi.fn() },
}));

vi.mock("@/hooks/useUsageEventBridge", () => ({
  useUsageEventBridge: () => {},
}));

vi.mock("@/lib/api/usage", () => ({ usageApi: usageApiMock }));

vi.mock("@/lib/query/usage", async () => {
  const actual =
    await vi.importActual<typeof import("@/lib/query/usage")>(
      "@/lib/query/usage",
    );
  return {
    ...actual,
    useUsageProviderOptions: (...args: unknown[]) =>
      useProviderOptionsMock(...args),
    useUsageModelOptions: (...args: unknown[]) => useModelOptionsMock(...args),
    useUsageSummaryByApp: (...args: unknown[]) => useSummaryByAppMock(...args),
  };
});

vi.mock("@/components/usage/UsageHero", () => ({
  UsageHero: (props: unknown) => {
    usageHeroMock(props);
    return <div data-testid="usage-hero" />;
  },
}));

vi.mock("@/components/usage/UsageTrendChart", () => ({
  UsageTrendChart: () => <div data-testid="usage-trend" />,
}));

vi.mock("@/components/usage/UsageHeatmap", () => ({
  UsageHeatmap: () => <div data-testid="usage-heatmap" />,
}));

vi.mock("@/components/usage/RequestLogTable", () => ({
  RequestLogTable: (props: { onOpenDetail?: (id: string) => void }) => {
    requestLogTableMock(props);
    return (
      <button type="button" onClick={() => props.onOpenDetail?.("req-1")}>
        open-row
      </button>
    );
  },
}));

vi.mock("@/components/usage/RequestDetailPanel", () => ({
  RequestDetailPanel: (props: { requestId: string | null }) => {
    detailPanelMock(props);
    return props.requestId ? (
      <div data-testid="request-detail">{props.requestId}</div>
    ) : null;
  },
}));

vi.mock("@/components/usage/ProviderStatsTable", () => ({
  ProviderStatsTable: () => <div data-testid="provider-stats-table" />,
}));

vi.mock("@/components/usage/ModelStatsTable", () => ({
  ModelStatsTable: () => <div data-testid="model-stats-table" />,
}));

vi.mock("@/components/usage/PricingConfigPanel", () => ({
  PricingConfigPanel: () => <div data-testid="pricing-config-panel" />,
}));

vi.mock("@/components/usage/UsageDateRangePicker", () => ({
  UsageDateRangePicker: ({
    triggerLabel,
    onApply,
  }: {
    triggerLabel: string;
    onApply: (selection: UsageRangeSelection) => void;
  }) => (
    <>
      <button type="button" data-testid="custom-range-trigger">
        {triggerLabel}
      </button>
      <button type="button" onClick={() => onApply({ preset: "all" })}>
        pick-all
      </button>
      <button
        type="button"
        onClick={() =>
          onApply({
            preset: "custom",
            customStartDate: 1_700_000_000,
            customEndDate: 1_700_086_400,
          })
        }
      >
        pick-custom
      </button>
    </>
  ),
}));

vi.mock("@/lib/query/proxy", () => ({
  useGlobalProxyConfig: () => ({
    data: { enableLogging: true },
    isLoading: false,
  }),
}));

const renderDashboard = (props: ComponentProps<typeof UsageDashboard> = {}) => {
  const queryClient = createTestQueryClient();
  return render(
    <QueryClientProvider client={queryClient}>
      <UsageDashboard {...props} />
    </QueryClientProvider>,
  );
};

const openSettings = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(
    screen.getByRole("button", { name: "usage.settings.title" }),
  );
};

const pickInterval = async (
  user: ReturnType<typeof userEvent.setup>,
  label: string,
) => {
  // jsdom 没有 scrollIntoView，下拉打开时会调
  Element.prototype.scrollIntoView = vi.fn();
  await user.click(
    await screen.findByRole("combobox", { name: "usage.refreshInterval" }),
  );
  await user.click(await screen.findByRole("option", { name: label }));
};

// 页头同步按钮：文字是上次同步的时间（没同步过时是「立即同步」）
const syncButton = () =>
  screen.getByRole("button", { name: /^usage\.(syncStatus|sessionSync)\./ });

describe("UsageDashboard", () => {
  beforeEach(() => {
    availability.installedApps = Object.fromEntries(
      APP_IDS.map((app) => [app, true]),
    );
    resetUsageSyncClockForTests();
    useProviderOptionsMock.mockReset();
    useModelOptionsMock.mockReset();
    useSummaryByAppMock.mockReset();
    usageHeroMock.mockReset();
    requestLogTableMock.mockReset();
    detailPanelMock.mockReset();
    useProviderOptionsMock.mockReturnValue({
      data: [{ name: "DeepSeek", count: 12 }],
    });
    useModelOptionsMock.mockReturnValue({ data: [] });
    useSummaryByAppMock.mockReturnValue({ data: [] });
    usageApiMock.getUsageSummary.mockResolvedValue({ totalRequests: 5 });
    usageApiMock.getUsageProviderOptions.mockResolvedValue([
      { name: "DeepSeek", count: 12 },
    ]);
    usageApiMock.getUsageModelOptions.mockResolvedValue([]);
    usageApiMock.getSessionUsageLastSync.mockReset().mockResolvedValue(null);
    usageApiMock.syncSessionUsage.mockResolvedValue({
      imported: 2,
      skipped: 0,
      filesScanned: 3,
      suspectedDuplicates: 0,
      deferredFiles: 0,
      errors: [],
    });
  });

  it("swaps the trend chart for the heatmap on the all-time range", async () => {
    const user = userEvent.setup();
    renderDashboard();

    expect(await screen.findByTestId("usage-trend")).toBeInTheDocument();
    expect(screen.queryByTestId("usage-heatmap")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "pick-all" }));

    expect(await screen.findByTestId("usage-heatmap")).toBeInTheDocument();
    expect(screen.queryByTestId("usage-trend")).not.toBeInTheDocument();
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ range: { preset: "all" } }),
    );
  });

  it("reopens on the last tab and preset range, but not on a custom range", async () => {
    const user = userEvent.setup();
    const first = renderDashboard();

    await user.click(screen.getByRole("button", { name: "pick-all" }));
    await user.click(screen.getByRole("tab", { name: /^usage\.tabs\.models/ }));
    first.unmount();

    const second = renderDashboard();
    expect(await screen.findByTestId("usage-heatmap")).toBeInTheDocument();
    expect(
      screen.getByRole("tab", { name: /^usage\.tabs\.models/ }),
    ).toHaveAttribute("aria-selected", "true");

    // 自定义范围不记：下次还是上一个预设
    await user.click(screen.getByRole("button", { name: "pick-custom" }));
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        range: expect.objectContaining({ preset: "custom" }),
      }),
    );
    second.unmount();

    renderDashboard();
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ range: { preset: "all" } }),
    );
  });

  it("ignores a remembered tab or range it does not recognise", () => {
    // 「设置」页签已经并进用量设置页
    localStorage.setItem("agent-party.usage.tab", "settings");
    localStorage.setItem("agent-party.usage.rangePreset", "custom");
    renderDashboard();

    expect(
      screen.getByRole("tab", { name: /^usage\.requestLogs/ }),
    ).toHaveAttribute("aria-selected", "true");
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ range: { preset: "today" } }),
    );
  });

  it("shows the saved refresh interval in the settings page", async () => {
    const user = userEvent.setup();
    renderDashboard({ refreshIntervalMs: 5000 });

    await openSettings(user);
    expect(
      await screen.findByRole("combobox", { name: "usage.refreshInterval" }),
    ).toHaveTextContent("usage.refreshMenu.label:5");
  });

  it("treats a legacy 'off' interval as the 60 second default", async () => {
    const user = userEvent.setup();
    renderDashboard({ refreshIntervalMs: 0 });

    await openSettings(user);
    expect(
      await screen.findByRole("combobox", { name: "usage.refreshInterval" }),
    ).toHaveTextContent("usage.refreshMenu.label:60");
  });

  it("defaults to today", () => {
    renderDashboard();

    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ metric: "tokens" }),
    );
    expect(
      screen.getByRole("button", { name: "usage.presetToday", pressed: true }),
    ).toBeInTheDocument();
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ range: { preset: "today" } }),
    );
  });

  it("filters usage queries to an app from its icon chip", async () => {
    const user = userEvent.setup();
    renderDashboard();

    await user.click(await screen.findByRole("button", { name: "Pi" }));

    await waitFor(() =>
      expect(useProviderOptionsMock).toHaveBeenLastCalledWith(
        expect.anything(),
        { appType: "pi", providerName: undefined, model: undefined },
        expect.anything(),
      ),
    );
    expect(useModelOptionsMock).toHaveBeenLastCalledWith(
      expect.anything(),
      { appType: "pi", providerName: undefined, model: undefined },
      expect.anything(),
    );
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ appType: "pi" }),
    );
    // 芯片只有图标，名字由 aria-label 提供
    expect(
      screen.getByRole("button", { name: "Pi", pressed: true }),
    ).toBeInTheDocument();
  });

  it("filters to Oh My Pi separately from Pi", async () => {
    const user = userEvent.setup();
    renderDashboard();

    // Two products, two filters: the chip must query appType "omp" and must
    // not be confused with Pi's.
    await user.click(await screen.findByRole("button", { name: "Oh My Pi" }));

    await waitFor(() =>
      expect(useProviderOptionsMock).toHaveBeenLastCalledWith(
        expect.anything(),
        { appType: "omp", providerName: undefined, model: undefined },
        expect.anything(),
      ),
    );
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ appType: "omp" }),
    );
    expect(screen.getByRole("button", { name: "Pi" })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Oh My Pi", pressed: true }),
    ).toBeInTheDocument();
  });

  it("starts with the available app filter passed in from an app page", async () => {
    renderDashboard({ initialAppType: "codex" });

    expect(
      await screen.findByRole("button", { name: /Codex/, pressed: true }),
    ).toBeInTheDocument();
    expect(usageHeroMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ appType: "codex" }),
    );
  });

  it("excludes disabled and uninstalled apps and drops an unavailable initial selection", async () => {
    availability.installedApps.codex = false;
    setSettings({
      visibleApps: {
        claude: false,
        "claude-desktop": true,
        codex: true,
        gemini: false,
        grokbuild: false,
        opencode: false,
        openclaw: true,
        hermes: true,
        pi: false,
        mcode: false,
        kimi: false,
        dsh: false,
        agy: false,
        omp: false,
        copilot: false,
        workbuddy: true,
        codebuddy: false,
      },
    });
    renderDashboard({ initialAppType: "gemini" });

    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Pi" }),
      ).not.toBeInTheDocument(),
    );
    await screen.findByRole("button", { name: /WorkBuddy/ });
    expect(
      screen.queryByRole("button", { name: "Claude Code" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Codex/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Gemini/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "usage.appFilter.all",
        pressed: true,
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Grok/ }),
    ).not.toBeInTheDocument();
    await openSettings(userEvent.setup());
    expect(
      screen.queryByText("usage.rebuildCodex.title"),
    ).not.toBeInTheDocument();
  });

  const scopeTrigger = () =>
    screen.getByRole("button", {
      name: /^(usage\.providerFilter\.label|DeepSeek) \/ /,
    });

  it("filters by provider and lists request counts", async () => {
    const user = userEvent.setup();
    renderDashboard();

    await user.click(scopeTrigger());
    const item = await screen.findByRole("menuitem", { name: /DeepSeek/ });
    expect(item).toHaveTextContent("12");
    await user.click(item);

    await waitFor(() =>
      expect(usageHeroMock).toHaveBeenLastCalledWith(
        expect.objectContaining({ providerName: "DeepSeek", model: undefined }),
      ),
    );
    expect(scopeTrigger()).toHaveTextContent(
      "DeepSeek / usage.modelFilter.label",
    );
  });

  it("picks a model from the provider's submenu", async () => {
    const user = userEvent.setup();
    useModelOptionsMock.mockImplementation(
      (_range: unknown, filters: { providerName?: string }) => ({
        data:
          filters.providerName === "DeepSeek"
            ? [{ name: "deepseek-chat", count: 7 }]
            : [],
      }),
    );
    renderDashboard();

    await user.click(scopeTrigger());
    const provider = await screen.findByRole("menuitem", { name: /DeepSeek/ });
    provider.focus();
    await user.keyboard("{ArrowRight}");
    await user.click(
      await screen.findByRole("menuitem", { name: /deepseek-chat/ }),
    );

    await waitFor(() =>
      expect(usageHeroMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          providerName: "DeepSeek",
          model: "deepseek-chat",
        }),
      ),
    );
    expect(scopeTrigger()).toHaveTextContent("DeepSeek / deepseek-chat");
  });

  it("persists refresh interval changes", async () => {
    const user = userEvent.setup();
    const onRefreshIntervalChange = vi.fn().mockResolvedValue(true);
    renderDashboard({ onRefreshIntervalChange });

    await openSettings(user);
    await pickInterval(user, "usage.refreshMenu.label:5");

    await waitFor(() =>
      expect(onRefreshIntervalChange).toHaveBeenCalledWith(5000),
    );
    expect(
      screen.getByRole("combobox", { name: "usage.refreshInterval" }),
    ).toHaveTextContent("usage.refreshMenu.label:5");
  });

  it("rolls back optimistic interval changes when persistence fails", async () => {
    const user = userEvent.setup();
    const onRefreshIntervalChange = vi.fn().mockResolvedValue(false);
    renderDashboard({ onRefreshIntervalChange });

    await openSettings(user);
    await pickInterval(user, "usage.refreshMenu.label:5");

    await waitFor(() =>
      expect(onRefreshIntervalChange).toHaveBeenCalledWith(5000),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("combobox", { name: "usage.refreshInterval" }),
      ).toHaveTextContent("usage.refreshMenu.label:60"),
    );
  });

  it("syncs session logs from the header and shows when it last synced", async () => {
    const user = userEvent.setup();
    renderDashboard();

    // 还没同步过时按钮写「立即同步」
    expect(syncButton()).toHaveTextContent("usage.sessionSync.syncNow");
    // 打开页面会先自动扫一次，等它结束后再手动同步
    await waitFor(() =>
      expect(usageApiMock.syncSessionUsage).toHaveBeenCalledTimes(1),
    );
    await user.click(syncButton());

    await waitFor(() =>
      expect(usageApiMock.syncSessionUsage).toHaveBeenCalledTimes(2),
    );
    await waitFor(() =>
      expect(syncButton()).toHaveTextContent("usage.syncStatus.justNow"),
    );
  });

  it("shows when the background scan last finished", async () => {
    usageApiMock.getSessionUsageLastSync.mockResolvedValue(
      Date.now() - 5 * 60_000 - 1_000,
    );
    renderDashboard();

    await waitFor(() =>
      expect(syncButton()).toHaveTextContent("usage.syncStatus.minutesAgo:5"),
    );
  });

  it("prefers a manual sync that is newer than the last background scan", async () => {
    const user = userEvent.setup();
    usageApiMock.getSessionUsageLastSync.mockResolvedValue(
      Date.now() - 30 * 60_000,
    );
    renderDashboard();
    await waitFor(() =>
      expect(syncButton()).toHaveTextContent("usage.syncStatus.minutesAgo:30"),
    );

    await user.click(syncButton());

    await waitFor(() =>
      expect(syncButton()).toHaveTextContent("usage.syncStatus.justNow"),
    );
  });

  it("does not scan until settings load, and never once they say scanning is off", async () => {
    const client = createTestQueryClient();
    const view = render(
      <QueryClientProvider client={client}>
        <UsageDashboard settingsReady={false} />
      </QueryClientProvider>,
    );
    await act(async () => {});
    expect(usageApiMock.syncSessionUsage).not.toHaveBeenCalled();
    view.rerender(
      <QueryClientProvider client={client}>
        <UsageDashboard settingsReady sessionAutoSyncEnabled={false} />
      </QueryClientProvider>,
    );
    await act(async () => {});
    expect(usageApiMock.syncSessionUsage).not.toHaveBeenCalled();
  });

  it("keeps the sync button about sync time when scanning is off, and hides the scan interval", async () => {
    const user = userEvent.setup();
    renderDashboard({ sessionAutoSyncEnabled: false });

    // 自动扫描开没开不写在同步按钮上
    expect(syncButton()).toHaveTextContent("usage.sessionSync.syncNow");
    expect(syncButton()).not.toHaveTextContent(/usage\.syncStatus\.off/);
    await openSettings(user);
    await screen.findByRole("switch", { name: "usage.sources.scanTitle" });
    expect(
      screen.queryByRole("combobox", { name: "usage.refreshInterval" }),
    ).not.toBeInTheDocument();
    expect(usageApiMock.syncSessionUsage).not.toHaveBeenCalled();
  });

  it("opens the request detail page from a log row", async () => {
    const user = userEvent.setup();
    renderDashboard();

    await user.click(screen.getByRole("button", { name: "open-row" }));

    expect(await screen.findByTestId("request-detail")).toHaveTextContent(
      "req-1",
    );
  });

  it("switches tabs and filters logs by status code", async () => {
    const user = userEvent.setup();
    renderDashboard({ onUsageDisplayChange: vi.fn() });

    await user.click(
      screen.getByRole("button", {
        name: "usage.statusCode: usage.statusFilter.all",
      }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "429" }));
    await waitFor(() =>
      expect(requestLogTableMock).toHaveBeenLastCalledWith(
        expect.objectContaining({ statusCode: 429 }),
      ),
    );

    // 状态筛选和「显示的列」只在请求日志页签的工具栏里
    expect(
      screen.getByRole("button", { name: "usage.display.logColumns" }),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("tab", { name: /^usage\.tabs\.providers/ }),
    );
    expect(screen.getByTestId("provider-stats-table")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /^usage\.statusCode/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("tab", { name: "usage.tabs.settings" }),
    ).not.toBeInTheDocument();
  });

  it("draws the request log with the columns picked in settings", () => {
    renderDashboard({
      usageDisplay: { currency: "CNY", requestLogColumns: { app: false } },
    });

    // 改过的列按设置走，没改过的按默认（新列默认不显示），时间列总在
    const columns = requestLogTableMock.mock.lastCall?.[0].columns;
    expect(columns).toContain("time");
    expect(columns).not.toContain("app");
    expect(columns).not.toContain("statusCode");
  });

  it("puts display settings above the pricing entry in the settings page", async () => {
    const user = userEvent.setup();
    renderDashboard({
      usageDisplay: { currency: "CNY" },
      onUsageDisplayChange: vi.fn(),
    });

    await openSettings(user);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const settingsRegion = screen.getByRole("region", {
      name: "usage.settings.title",
    });
    expect(settingsRegion).toBeInTheDocument();
    const display = await screen.findByRole("heading", {
      name: "usage.display.title",
    });
    const pricing = screen.getByRole("heading", { name: "usage.tabs.pricing" });
    expect(
      display.compareDocumentPosition(pricing) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(within(settingsRegion).getByRole("textbox")).toHaveValue("6.8");

    // 定价表是单独的二级页，打开时先离开设置页
    expect(
      screen.queryByTestId("pricing-config-panel"),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "usage.settings.managePricing" }),
    );
    expect(
      await screen.findByTestId("pricing-config-panel"),
    ).toBeInTheDocument();
    // 不是模态框：新增 / 编辑定价的二级页叠在上面也要能点（模态框会把 body 设成不接指针事件）
    await waitFor(() =>
      expect(document.body.style.pointerEvents).not.toBe("none"),
    );
  });

  it("wires the tabs to the tabpanel and supports arrow / Home / End keys", async () => {
    const user = userEvent.setup();
    renderDashboard();

    const logsTab = screen.getByRole("tab", { name: /^usage\.requestLogs/ });
    expect(logsTab).toHaveAttribute("id", "usage-tab-logs");
    expect(logsTab).toHaveAttribute("aria-controls", "usage-tabpanel");
    expect(screen.getByRole("tabpanel")).toHaveAttribute(
      "aria-labelledby",
      "usage-tab-logs",
    );

    logsTab.focus();
    await user.keyboard("{ArrowRight}");
    const providersTab = screen.getByRole("tab", {
      name: /^usage\.tabs\.providers/,
    });
    expect(providersTab).toHaveAttribute("aria-selected", "true");
    expect(providersTab).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveAttribute(
      "aria-labelledby",
      "usage-tab-providers",
    );

    await user.keyboard("{End}");
    expect(
      screen.getByRole("tab", { name: /^usage\.tabs\.models/ }),
    ).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(logsTab).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowLeft}");
    expect(
      screen.getByRole("tab", { name: /^usage\.tabs\.models/ }),
    ).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{Home}");
    expect(logsTab).toHaveFocus();
  });

  it("toggles session scanning and links to routing settings from the settings page", async () => {
    const user = userEvent.setup();
    const onSessionAutoSyncEnabledChange = vi.fn();
    const onOpenRoutingSettings = vi.fn();
    renderDashboard({ onSessionAutoSyncEnabledChange, onOpenRoutingSettings });

    await openSettings(user);
    await user.click(
      await screen.findByRole("switch", { name: "usage.sources.scanTitle" }),
    );
    expect(onSessionAutoSyncEnabledChange).toHaveBeenCalledWith(false);

    await user.click(
      screen.getByRole("button", { name: /usage.sources.editLogging/ }),
    );
    expect(onOpenRoutingSettings).toHaveBeenCalledTimes(1);
  });

  it("shows the empty state when there is no usage at all", async () => {
    usageApiMock.getUsageSummary.mockResolvedValue({ totalRequests: 0 });
    renderDashboard();

    expect(await screen.findByText("usage.empty.title")).toBeInTheDocument();
    expect(screen.queryByTestId("usage-hero")).not.toBeInTheDocument();
  });

  it("still lets pricing be opened from the empty state", async () => {
    usageApiMock.getUsageSummary.mockResolvedValue({ totalRequests: 0 });
    const user = userEvent.setup();
    renderDashboard();

    await screen.findByText("usage.empty.title");
    expect(
      screen.queryByTestId("pricing-config-panel"),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "usage.empty.configurePricing" }),
    );
    expect(
      await screen.findByTestId("pricing-config-panel"),
    ).toBeInTheDocument();
    // 空库里没有可看的概览，不画全是 0 的卡
    expect(screen.queryByTestId("usage-hero")).not.toBeInTheDocument();
  });
});
