import { webcrypto } from "node:crypto";
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useClaudeModelFetch } from "@/components/providers/forms/claude/useClaudeModelFetch";
import type { CopilotModel } from "@/lib/api/copilot";
import type { FetchedModel } from "@/lib/api/model-fetch";

const mocks = vi.hoisted(() => ({
  api: vi.fn(),
  copilot: vi.fn(),
  copilotCurrent: vi.fn(),
  codex: vi.fn(),
  xai: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/model-fetch")>()),
  fetchModelsForConfig: mocks.api,
  fetchCodexOauthModels: mocks.codex,
  fetchXaiOauthModels: mocks.xai,
  showFetchModelsError: mocks.error,
}));
vi.mock("@/lib/api/copilot", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/copilot")>()),
  copilotGetModels: mocks.copilotCurrent,
  copilotGetModelsForAccount: mocks.copilot,
}));
vi.mock("@/lib/toast", () => ({
  toast: { error: vi.fn(), info: vi.fn(), success: vi.fn() },
}));

type FetchProps = Parameters<typeof useClaudeModelFetch>[0];
const props: FetchProps = {
  providerId: "provider",
  apiKey: "api-key",
  baseUrl: "https://models.example/v1",
  apiFormat: "anthropic",
  isFullUrl: false,
  customUserAgent: "",
  localProxyHeadersOverride: "",
  isCopilotPreset: false,
  isCopilotAuthenticated: false,
  selectedGitHubAccountId: null,
  isCodexOauthPreset: false,
  isCodexOauthAuthenticated: false,
  selectedCodexAccountId: null,
  isXaiOauthPreset: false,
  isXaiOauthAuthenticated: false,
  selectedXaiAccountId: null,
  variant: "models",
  modelSuggestions: [],
  onStackModelRowsChange: undefined,
};
const models: FetchedModel[] = [{ id: "model-one", ownedBy: "owner" }];
const otherModels: FetchedModel[] = [{ id: "model-two", ownedBy: null }];
const copilotModels: CopilotModel[] = [
  {
    id: "copilot-model",
    name: "Copilot model",
    vendor: "vendor",
    model_picker_enabled: true,
    context_window: 1_000_000,
    supported_endpoints: ["/chat/completions"],
    supports_parallel_tool_calls: true,
    supports_vision: true,
    reasoning_effort: ["high", "xhigh"],
  },
];

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("crypto", webcrypto);
  vi.clearAllMocks();
  mocks.api.mockReset().mockResolvedValue(models);
  mocks.copilot.mockReset().mockResolvedValue(copilotModels);
  mocks.copilotCurrent.mockReset().mockResolvedValue(copilotModels);
  mocks.codex.mockReset().mockResolvedValue(models);
  mocks.xai.mockReset().mockResolvedValue(models);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("Claude model candidates persist across editor visits", () => {
  it.each(["api", "copilot"] as const)(
    "does not let an unmounted %s request overwrite a newer editor's cache",
    async (source) => {
      const selected: FetchProps =
        source === "copilot"
          ? {
              ...props,
              isCopilotPreset: true,
              isCopilotAuthenticated: true,
              selectedGitHubAccountId: "account-one",
            }
          : props;
      const resultKey =
        source === "copilot" ? "copilotModels" : "fetchedModels";
      const oldModels = source === "copilot" ? copilotModels : models;
      const newModels =
        source === "copilot"
          ? [{ ...copilotModels[0], id: "new-copilot-model" }]
          : otherModels;
      let finishOld!: (value: typeof oldModels) => void;
      mocks[source].mockImplementationOnce(
        () =>
          new Promise<typeof oldModels>((resolve) => {
            finishOld = resolve;
          }),
      );
      const previous = renderHook(() => useClaudeModelFetch(selected));
      act(() => previous.result.current.handleModelFetchClick());
      previous.unmount();

      mocks[source].mockResolvedValueOnce(newModels);
      const current = renderHook(() => useClaudeModelFetch(selected));
      act(() => current.result.current.handleModelFetchClick());
      await waitFor(() =>
        expect(current.result.current[resultKey]).toEqual(newModels),
      );
      await waitFor(() => expect(localStorage.length).toBe(1));
      const saved = localStorage.getItem(localStorage.key(0)!);
      await act(async () => finishOld(oldModels));
      expect(current.result.current[resultKey]).toEqual(newModels);
      expect(localStorage.getItem(localStorage.key(0)!)).toBe(saved);
      current.unmount();

      const reopened = renderHook(() => useClaudeModelFetch(selected));
      await waitFor(() =>
        expect(reopened.result.current[resultKey]).toEqual(newModels),
      );
      expect(mocks[source]).toHaveBeenCalledTimes(2);
    },
  );

  it("reuses the fetched connection list after saving a newly created provider", async () => {
    const draft = renderHook(() =>
      useClaudeModelFetch({ ...props, providerId: undefined }),
    );
    expect(mocks.api).not.toHaveBeenCalled();
    act(() => draft.result.current.handleModelFetchClick());
    await waitFor(() =>
      expect(draft.result.current.fetchedModels).toEqual(models),
    );
    await waitFor(() => expect(localStorage.length).toBe(1));
    draft.unmount();

    const reopened = renderHook(() => useClaudeModelFetch(props));
    await waitFor(() =>
      expect(reopened.result.current.fetchedModels).toEqual(models),
    );
    expect(mocks.api).toHaveBeenCalledOnce();
    expect(reopened.result.current.modelFetchLoading).toBe(false);
    // Restoring candidates does not choose a model or update a draft.
    expect(reopened.result.current.withSuggestions([])).toEqual([]);
  });

  it("keeps the last successful list when a manual refresh fails", async () => {
    const mounted = renderHook(() => useClaudeModelFetch(props));
    act(() => mounted.result.current.handleModelFetchClick());
    await waitFor(() =>
      expect(mounted.result.current.fetchedModels).toEqual(models),
    );
    await waitFor(() => expect(localStorage.length).toBe(1));
    const stored = localStorage.getItem(localStorage.key(0)!);
    const error = new Error("offline");
    mocks.api.mockRejectedValueOnce(error);
    vi.spyOn(console, "warn").mockImplementation(() => {});
    act(() => mounted.result.current.handleModelFetchClick());
    await waitFor(() =>
      expect(mocks.error).toHaveBeenCalledWith(error, expect.any(Function)),
    );
    await waitFor(() =>
      expect(mounted.result.current.isFetchingModels).toBe(false),
    );
    expect(mounted.result.current.fetchedModels).toEqual(models);
    expect(localStorage.getItem(localStorage.key(0)!)).toBe(stored);
  });

  it.each([
    { baseUrl: "https://another.example/v1" },
    { apiKey: "different-api-key" },
    { localProxyHeadersOverride: '{"X-Account":"another-account"}' },
  ] satisfies Partial<FetchProps>[])(
    "discards late requests after connection changes: %j",
    async (change) => {
      let finish!: (value: FetchedModel[]) => void;
      mocks.api.mockImplementationOnce(
        () =>
          new Promise<FetchedModel[]>((resolve) => {
            finish = resolve;
          }),
      );
      const { result, rerender } = renderHook(
        (current: FetchProps) => useClaudeModelFetch(current),
        { initialProps: props },
      );
      act(() => result.current.handleModelFetchClick());
      rerender({ ...props, ...change });
      await act(async () => finish(models));
      expect(result.current.fetchedModels).toEqual([]);
      expect(localStorage.length).toBe(0);
      mocks.api.mockResolvedValueOnce(otherModels);
      act(() => result.current.handleModelFetchClick());
      await waitFor(() =>
        expect(result.current.fetchedModels).toEqual(otherModels),
      );
      await waitFor(() => expect(localStorage.length).toBe(1));
      rerender(props);
      expect(result.current.fetchedModels).toEqual([]);
    },
  );

  it("reuses an equivalent request header identity despite JSON key ordering", async () => {
    const mounted = renderHook(() =>
      useClaudeModelFetch({
        ...props,
        localProxyHeadersOverride: '{"X-Account":"a","X-Plan":"pro"}',
      }),
    );
    act(() => mounted.result.current.handleModelFetchClick());
    await waitFor(() => expect(localStorage.length).toBe(1));
    mounted.unmount();
    const reopened = renderHook(() =>
      useClaudeModelFetch({
        ...props,
        localProxyHeadersOverride: '{ "X-Plan": "pro", "X-Account": "a" }',
      }),
    );
    await waitFor(() =>
      expect(reopened.result.current.fetchedModels).toEqual(models),
    );
    expect(mocks.api).toHaveBeenCalledOnce();
  });

  it.each([
    {
      source: "copilot",
      preset: "isCopilotPreset",
      authenticated: "isCopilotAuthenticated",
      account: "selectedGitHubAccountId",
      result: "copilotModels",
    },
    {
      source: "codex",
      preset: "isCodexOauthPreset",
      authenticated: "isCodexOauthAuthenticated",
      account: "selectedCodexAccountId",
      result: "codexOauthModels",
    },
    {
      source: "xai",
      preset: "isXaiOauthPreset",
      authenticated: "isXaiOauthAuthenticated",
      account: "selectedXaiAccountId",
      result: "xaiOauthModels",
    },
  ] as const)(
    "persists $source results per authenticated account and restores all metadata",
    async ({ source, preset, authenticated, account, result: resultKey }) => {
      const selected = {
        ...props,
        [preset]: true,
        [authenticated]: true,
        [account]: "account-one",
      };
      const expected = source === "copilot" ? copilotModels : models;
      const mounted = renderHook(() => useClaudeModelFetch(selected));
      act(() => mounted.result.current.handleModelFetchClick());
      await waitFor(() =>
        expect(mounted.result.current[resultKey]).toEqual(expected),
      );
      await waitFor(() => expect(localStorage.length).toBe(1));
      mounted.unmount();

      const reopened = renderHook(
        (current: FetchProps) => useClaudeModelFetch(current),
        { initialProps: selected },
      );
      await waitFor(() =>
        expect(reopened.result.current[resultKey]).toEqual(expected),
      );
      expect(mocks[source]).toHaveBeenCalledOnce();
      reopened.rerender({ ...selected, [account]: "account-two" });
      expect(reopened.result.current[resultKey]).toEqual([]);
      reopened.rerender({ ...selected, [authenticated]: false });
      expect(reopened.result.current[resultKey]).toEqual([]);
      reopened.rerender(selected);
      await waitFor(() =>
        expect(reopened.result.current[resultKey]).toEqual(expected),
      );
      expect(mocks[source]).toHaveBeenCalledOnce();
    },
  );
});
