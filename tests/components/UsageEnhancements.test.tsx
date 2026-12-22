import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UsageHero } from "@/components/usage/UsageHero";
import { ProviderStatsTable } from "@/components/usage/ProviderStatsTable";
import { ModelStatsTable } from "@/components/usage/ModelStatsTable";
import { RequestDetailPanel } from "@/components/usage/RequestDetailPanel";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";

const mocks = vi.hoisted(() => ({
  summaryByApp: vi.fn(),
  previousSummary: vi.fn(),
  providerStats: vi.fn(),
  modelStats: vi.fn(),
  requestDetail: vi.fn(),
  firstDate: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: unknown) =>
      typeof opts === "string" ? opts : key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useUsageSummaryByApp: (...args: unknown[]) => mocks.summaryByApp(...args),
  usePreviousUsageSummary: (...args: unknown[]) =>
    mocks.previousSummary(...args),
  useProviderStats: (...args: unknown[]) => mocks.providerStats(...args),
  useModelStats: (...args: unknown[]) => mocks.modelStats(...args),
  useRequestDetail: (...args: unknown[]) => mocks.requestDetail(...args),
  useUsageFirstDate: (...args: unknown[]) => mocks.firstDate(...args),
}));

vi.mock("@/hooks/useMoneyFormat", () => ({
  useMoneyFormat: () => ({
    currency: "USD",
    rate: 1,
    money: (value: unknown, digits = 2) =>
      `$${Number(value ?? 0).toFixed(digits)}`,
    moneyTitle: (value: unknown, digits = 6) =>
      `$${Number(value ?? 0).toFixed(digits)}`,
    moneyTick: (value: unknown) => `$${value}`,
    usdHint: () => undefined,
  }),
}));

describe("Usage UI enhancements", () => {
  beforeEach(() => {
    mocks.summaryByApp.mockReset();
    mocks.previousSummary.mockReset();
    mocks.providerStats.mockReset();
    mocks.modelStats.mockReset();
    mocks.requestDetail.mockReset();
    mocks.firstDate.mockReset();
  });

  it("renders period delta badges, unpriced attention button, app mix strip, and token meter in UsageHero", async () => {
    const user = userEvent.setup();
    const onSelectApp = vi.fn();
    const onOpenPricing = vi.fn();

    mocks.summaryByApp.mockReturnValue({
      isLoading: false,
      data: [
        {
          appType: "claude",
          summary: {
            totalRequests: 80,
            totalCost: "12.000000",
            totalInputTokens: 1000,
            totalOutputTokens: 500,
            totalCacheCreationTokens: 200,
            totalCacheReadTokens: 8300,
            successRate: 100,
            realTotalTokens: 10000,
            cacheHitRate: 0.8737,
            unpricedRequestCount: 3,
          },
        },
        {
          appType: "codex",
          summary: {
            totalRequests: 20,
            totalCost: "3.000000",
            totalInputTokens: 500,
            totalOutputTokens: 500,
            totalCacheCreationTokens: 0,
            totalCacheReadTokens: 1000,
            successRate: 100,
            realTotalTokens: 2000,
            cacheHitRate: 0.6667,
            unpricedRequestCount: 0,
          },
        },
      ],
    });
    mocks.previousSummary.mockReturnValue({
      data: {
        totalRequests: 50,
        totalCost: "10.000000",
        totalInputTokens: 1000,
        totalOutputTokens: 500,
        totalCacheCreationTokens: 0,
        totalCacheReadTokens: 4500,
        successRate: 100,
        realTotalTokens: 6000,
        cacheHitRate: 0.8181,
      },
    });

    render(
      <UsageHero
        range={{ preset: "7d" }}
        metric="cost"
        refreshIntervalMs={0}
        onMetricChange={vi.fn()}
        onSelectApp={onSelectApp}
        onOpenPricing={onOpenPricing}
      />,
    );

    // Period-over-period delta badges (+50.0% cost, +100% requests & tokens)
    expect(screen.getByText("↑50.0%")).toBeInTheDocument();
    expect(screen.getAllByText("↑100%").length).toBeGreaterThanOrEqual(2);

    // Unpriced attention pill opens pricing config
    await user.click(screen.getByRole("button", { name: "3" }));
    expect(onOpenPricing).toHaveBeenCalledTimes(1);

    // Zero-cost App Mix strip filters to clicked app
    const claudeChip = screen.getByRole("button", { name: /Claude Code/ });
    expect(claudeChip).toHaveTextContent("80%");
    await user.click(claudeChip);
    expect(onSelectApp).toHaveBeenCalledWith("claude");

    // Expandable drawer includes token composition meter
    await user.click(screen.getByRole("button", { name: "usage.metrics.more" }));
    expect(
      screen.getByRole("img", { name: "usage.metrics.tokenComposition" }),
    ).toBeInTheDocument();
  });

  it("sorts ProviderStatsTable by clicked column header and drills into provider on row click", async () => {
    const user = userEvent.setup();
    const onSelectProvider = vi.fn();
    mocks.providerStats.mockReturnValue({
      isLoading: false,
      data: [
        {
          providerId: "p1",
          appType: "claude",
          providerName: "Alpha",
          requestCount: 50,
          totalTokens: 1000,
          totalCost: "1.00",
          successRate: 100,
          avgLatencyMs: 500,
          cacheReadTokens: 500,
          cacheableInputTokens: 1000,
        },
        {
          providerId: "p2",
          appType: "claude",
          providerName: "Beta",
          requestCount: 10,
          totalTokens: 5000,
          totalCost: "9.00",
          successRate: 95,
          avgLatencyMs: 900,
          cacheReadTokens: 4000,
          cacheableInputTokens: 5000,
        },
      ],
    });

    render(
      <ProviderStatsTable
        range={{ preset: "7d" }}
        refreshIntervalMs={0}
        onSelectProvider={onSelectProvider}
      />,
    );

    const getFirstProvider = () =>
      within(screen.getAllByRole("row")[1]).getAllByRole("cell")[0].textContent;

    // Default sort is requests desc -> Alpha (50) first
    expect(getFirstProvider()).toBe("Alpha");

    // Sort by cost desc -> Beta ($9.00) first
    await user.click(screen.getByRole("button", { name: "usage.cost" }));
    expect(getFirstProvider()).toBe("Beta");

    // Toggle to cost asc -> Alpha ($1.00) first
    await user.click(screen.getByRole("button", { name: "usage.cost" }));
    expect(getFirstProvider()).toBe("Alpha");

    // Clicking a row drills to that provider
    await user.click(screen.getByText("Beta"));
    expect(onSelectProvider).toHaveBeenCalledWith("Beta");
  });

  it("sorts ModelStatsTable and drills into model on row click", async () => {
    const user = userEvent.setup();
    const onSelectModel = vi.fn();
    mocks.modelStats.mockReturnValue({
      isLoading: false,
      data: [
        {
          model: "model-cheap",
          requestCount: 100,
          totalTokens: 1000,
          totalCost: "0.50",
          avgCostPerRequest: "0.005",
          successRate: 100,
          cacheReadTokens: 0,
          cacheableInputTokens: 1000,
        },
        {
          model: "model-heavy",
          requestCount: 20,
          totalTokens: 9000,
          totalCost: "8.50",
          avgCostPerRequest: "0.425",
          successRate: 98,
          cacheReadTokens: 5000,
          cacheableInputTokens: 8000,
        },
      ],
    });

    render(
      <ModelStatsTable
        range={{ preset: "7d" }}
        refreshIntervalMs={0}
        onSelectModel={onSelectModel}
      />,
    );

    await user.click(screen.getByRole("button", { name: "usage.tokens" }));
    const firstModelCell = within(screen.getAllByRole("row")[1]).getAllByRole(
      "cell",
    )[0];
    expect(firstModelCell).toHaveTextContent("model-heavy");

    await user.click(screen.getByText("model-heavy"));
    expect(onSelectModel).toHaveBeenCalledWith("model-heavy");
  });

  it("navigates adjacent requests with buttons & arrow keys in RequestDetailPanel inspector", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const onSelectRequest = vi.fn();
    mocks.requestDetail.mockReturnValue({
      isLoading: false,
      error: null,
      refetch: vi.fn(),
      data: {
        requestId: "req-1",
        providerId: "p1",
        providerName: "Packy",
        appType: "claude",
        model: "claude-sonnet-4-6",
        costMultiplier: "1",
        inputTokens: 1000,
        freshInputTokens: 1000,
        outputTokens: 300,
        cacheReadTokens: 4000,
        cacheCreationTokens: 200,
        inputCostUsd: "0.003",
        outputCostUsd: "0.0045",
        cacheReadCostUsd: "0.0012",
        cacheCreationCostUsd: "0.0007",
        totalCostUsd: "0.0094",
        isStreaming: true,
        latencyMs: 2400,
        firstTokenMs: 600,
        statusCode: 200,
        createdAt: 1_700_000_000,
        dataSource: "proxy",
      },
    });

    render(
      <RequestDetailPanel
        requestId="req-1"
        requestIds={["req-1", "req-2"]}
        onClose={onClose}
        onSelectRequest={onSelectRequest}
      />,
    );

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("1 / 2")).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "usage.detail.nextRequest" }),
    );
    expect(onSelectRequest).toHaveBeenCalledWith("req-2");

    fireEvent.keyDown(window, { key: "ArrowDown" });
    expect(onSelectRequest).toHaveBeenCalledTimes(2);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("defers useUsageFirstDate query until UsageDateRangePicker popover opens", () => {
    mocks.firstDate.mockReturnValue({
      isSuccess: true,
      isError: false,
      data: "2025-06-01",
    });

    render(
      <UsageDateRangePicker
        selection={{ preset: "7d" }}
        triggerLabel="7d"
        triggerVariant="attached"
        onApply={vi.fn()}
      />,
    );

    expect(mocks.firstDate).toHaveBeenLastCalledWith(
      undefined,
      expect.objectContaining({ enabled: false }),
    );

    fireEvent.click(screen.getByRole("button"));
    expect(mocks.firstDate).toHaveBeenLastCalledWith(
      undefined,
      expect.objectContaining({ enabled: true }),
    );
  });
});
