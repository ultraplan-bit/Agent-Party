import { webcrypto } from "node:crypto";
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useClaudeModelFetch } from "@/components/providers/forms/claude/useClaudeModelFetch";
import type { FetchedModel } from "@/lib/api/model-fetch";

const mocks = vi.hoisted(() => ({
  api: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/model-fetch")>()),
  fetchModelsForConfig: mocks.api,
  showFetchModelsError: mocks.error,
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
  apiKeyField: "ANTHROPIC_AUTH_TOKEN",
  isFullUrl: false,
  customUserAgent: "",
  localProxyHeadersOverride: "",
  variant: "models",
  modelSuggestions: [],
  onStackModelRowsChange: undefined,
};
const models: FetchedModel[] = [{ id: "model-one", ownedBy: "owner" }];
const otherModels: FetchedModel[] = [{ id: "model-two", ownedBy: null }];

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("crypto", webcrypto);
  vi.clearAllMocks();
  mocks.api.mockReset().mockResolvedValue(models);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("Claude model candidates persist across editor visits", () => {
  it("does not let an unmounted api request overwrite a newer editor's cache", async () => {
    let finishOld!: (value: FetchedModel[]) => void;
    mocks.api.mockImplementationOnce(
      () =>
        new Promise<FetchedModel[]>((resolve) => {
          finishOld = resolve;
        }),
    );
    const previous = renderHook(() => useClaudeModelFetch(props));
    act(() => previous.result.current.handleModelFetchClick());
    previous.unmount();

    mocks.api.mockResolvedValueOnce(otherModels);
    const current = renderHook(() => useClaudeModelFetch(props));
    act(() => current.result.current.handleModelFetchClick());
    await waitFor(() =>
      expect(current.result.current.fetchedModels).toEqual(otherModels),
    );
    await waitFor(() => expect(localStorage.length).toBe(1));
    const saved = localStorage.getItem(localStorage.key(0)!);
    await act(async () => finishOld(models));
    expect(current.result.current.fetchedModels).toEqual(otherModels);
    expect(localStorage.getItem(localStorage.key(0)!)).toBe(saved);
    current.unmount();

    const reopened = renderHook(() => useClaudeModelFetch(props));
    await waitFor(() =>
      expect(reopened.result.current.fetchedModels).toEqual(otherModels),
    );
    expect(mocks.api).toHaveBeenCalledTimes(2);
  });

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
});
