import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({ data: { providers: {} } }),
}));

import {
  OPENCLAW_DEFAULT_USER_AGENT,
  useOpenclawFormState,
} from "@/components/providers/forms/hooks/useOpenclawFormState";

describe("useOpenclawFormState native connection fields", () => {
  let configText: string;
  let onSettingsConfigChange: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    configText = JSON.stringify({
      baseUrl: "https://api.example.test/v1",
      headers: {
        Authorization: "Bearer native-token",
        "user-agent": "existing-agent",
      },
      authHeader: true,
      models: [{ id: "model-id", name: "Model", alias: "Short" }],
      customSetting: { preserve: true },
    });
    onSettingsConfigChange = vi.fn((next: string) => {
      configText = next;
    });
  });

  function renderState() {
    return renderHook(() =>
      useOpenclawFormState({
        appId: "openclaw",
        providerId: "test-provider",
        initialData: { settingsConfig: JSON.parse(configText) },
        onSettingsConfigChange,
        getSettingsConfig: () => configText,
      }),
    );
  }

  it("keeps generic headers in sync with the User-Agent switch", () => {
    const { result } = renderState();
    expect(result.current.openclawHeaders).toEqual({
      Authorization: "Bearer native-token",
      "user-agent": "existing-agent",
    });
    expect(result.current.openclawUserAgent).toBe(true);

    act(() => result.current.handleOpenclawUserAgentChange(false));
    expect(JSON.parse(configText).headers).toEqual({
      Authorization: "Bearer native-token",
    });
    expect(result.current.openclawUserAgent).toBe(false);

    act(() => result.current.handleOpenclawUserAgentChange(true));
    expect(JSON.parse(configText).headers).toEqual({
      Authorization: "Bearer native-token",
      "User-Agent": OPENCLAW_DEFAULT_USER_AGENT,
    });
    expect(result.current.openclawHeaders).toEqual(
      JSON.parse(configText).headers,
    );
  });

  it("writes optional authHeader and omits it when disabled", () => {
    const { result } = renderState();

    act(() => result.current.handleOpenclawAuthHeaderChange(false));
    expect(JSON.parse(configText)).not.toHaveProperty("authHeader");
    expect(JSON.parse(configText).customSetting).toEqual({ preserve: true });

    act(() => result.current.handleOpenclawAuthHeaderChange(true));
    expect(JSON.parse(configText).authHeader).toBe(true);
  });

  it("preserves optional model fields when headers change", () => {
    const { result } = renderState();

    act(() =>
      result.current.handleOpenclawHeadersChange({
        Authorization: "Bearer native-token",
        "X-Title": "Agent Party",
      }),
    );

    expect(JSON.parse(configText)).toMatchObject({
      customSetting: { preserve: true },
      authHeader: true,
      models: [{ id: "model-id", alias: "Short" }],
      headers: {
        Authorization: "Bearer native-token",
        "X-Title": "Agent Party",
      },
    });
    expect(result.current.openclawUserAgent).toBe(false);
  });
});
