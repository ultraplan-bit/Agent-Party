import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const config = vi.hoisted(() => ({
  appType: "claude",
  enabled: true,
  autoFailoverEnabled: true,
  maxRetries: 3,
  streamingFirstByteTimeout: 60,
  streamingIdleTimeout: 120,
  nonStreamingTimeout: 600,
  circuitFailureThreshold: 5,
  circuitSuccessThreshold: 2,
  circuitTimeoutSeconds: 60,
  circuitErrorRateThreshold: 0.5,
  circuitMinRequests: 10,
}));
const save = vi.hoisted(() => vi.fn());
const savePolicy = vi.hoisted(() => vi.fn());
const policy = vi.hoisted(() => ({
  strategy: "fill-first" as const,
  maxRetryInterval: 0,
}));
vi.mock("@/lib/query/proxy", () => ({
  useAppProxyConfig: () => ({ data: config, isLoading: false, error: null }),
  useUpdateAppProxyConfig: () => ({ mutateAsync: save, isPending: false }),
}));
vi.mock("@/lib/query/cpa", () => ({
  useCpaRoutingPolicy: () => ({ data: policy, isLoading: false, error: null }),
  useSetCpaRoutingPolicy: () => ({ mutateAsync: savePolicy, isPending: false }),
}));

describe("CPA request settings", () => {
  beforeEach(() => {
    save.mockReset().mockResolvedValue(undefined);
    savePolicy.mockReset().mockResolvedValue(policy);
  });

  it("edits retry, routing policy, and timeouts without exposing obsolete circuit controls or overwriting other config", async () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    fireEvent.click(
      screen.getByRole("button", {
        name: /proxy\.autoFailover\.advancedNumericToggle/,
      }),
    );
    expect(screen.getAllByRole("spinbutton")).toHaveLength(5);
    expect(
      screen.queryByLabelText("proxy.autoFailover.failureThreshold"),
    ).toBeNull();
    expect(
      screen.queryByText("proxy.autoFailover.circuitBreakerSettings"),
    ).toBeNull();
    fireEvent.change(screen.getByLabelText("proxy.autoFailover.maxRetries"), {
      target: { value: "7" },
    });
    fireEvent.change(screen.getByLabelText("cpaPolicy.maxRetryInterval"), {
      target: { value: "15" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(save).toHaveBeenCalledWith({ ...config, maxRetries: 7 }),
    );
    expect(savePolicy).toHaveBeenCalledWith({
      appType: "claude",
      policy: { strategy: "fill-first", maxRetryInterval: 15 },
    });
  });

  it("rejects an invalid visible timeout before saving", () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    fireEvent.click(
      screen.getByRole("button", {
        name: /proxy\.autoFailover\.advancedNumericToggle/,
      }),
    );
    fireEvent.change(
      screen.getByLabelText("proxy.autoFailover.streamingFirstByte"),
      { target: { value: "0" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(save).not.toHaveBeenCalled();
    expect(savePolicy).not.toHaveBeenCalled();
  });
});
