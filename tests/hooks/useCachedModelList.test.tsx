import { webcrypto } from "node:crypto";
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCachedModelList } from "@/hooks/useCachedModelList";

type Model = { id: string; ownedBy: string | null };
const isModel = (value: unknown): value is Model =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as Model).id === "string" &&
  (typeof (value as Model).ownedBy === "string" ||
    (value as Model).ownedBy === null);
const first: Model[] = [{ id: "first", ownedBy: "provider" }];
const second: Model[] = [{ id: "second", ownedBy: null }];

function storageSnapshot() {
  return Array.from({ length: localStorage.length }, (_, index) => {
    const key = localStorage.key(index)!;
    return [key, localStorage.getItem(key)];
  });
}

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("crypto", webcrypto);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("useCachedModelList", () => {
  it("restores saved models after remount without storing connection secrets", async () => {
    const identity = JSON.stringify({
      provider: "saved-provider",
      endpoint: "https://private-models.example/v1",
      apiKey: "secret-api-key",
      headers: { Authorization: "secret-header" },
    });
    const mounted = renderHook(() => useCachedModelList(identity, isModel));
    act(() => mounted.result.current[1](first));
    expect(mounted.result.current[0]).toEqual(first);
    await waitFor(() => expect(localStorage.length).toBe(1));
    const stored = JSON.stringify(storageSnapshot());
    expect(stored).toContain("first");
    for (const secret of [
      "saved-provider",
      "private-models.example",
      "secret-api-key",
      "secret-header",
    ]) {
      expect(stored).not.toContain(secret);
    }
    mounted.unmount();

    const reopened = renderHook(() => useCachedModelList(identity, isModel));
    await waitFor(() => expect(reopened.result.current[0]).toEqual(first));
  });

  it("keeps connection identities separate and restores each selected identity", async () => {
    const { result, rerender } = renderHook(
      ({ identity }) => useCachedModelList(identity, isModel),
      { initialProps: { identity: "provider-a" } },
    );
    act(() => result.current[1](first));
    await waitFor(() => expect(localStorage.length).toBe(1));
    rerender({ identity: "provider-b" });
    expect(result.current[0]).toEqual([]);
    act(() => result.current[1](second));
    await waitFor(() => expect(localStorage.length).toBe(2));
    rerender({ identity: "provider-a" });
    await waitFor(() => expect(result.current[0]).toEqual(first));
    rerender({ identity: "provider-b" });
    await waitFor(() => expect(result.current[0]).toEqual(second));
  });

  it("replaces cached results on refresh and persists an explicitly empty result", async () => {
    const mounted = renderHook(() => useCachedModelList("provider", isModel));
    act(() => mounted.result.current[1](first));
    await waitFor(() => expect(localStorage.length).toBe(1));
    act(() => mounted.result.current[1](second));
    await waitFor(() =>
      expect(JSON.stringify(storageSnapshot())).toContain("second"),
    );
    expect(JSON.stringify(storageSnapshot())).not.toContain("first");
    act(() => mounted.result.current[1]([]));
    await waitFor(() =>
      expect(JSON.stringify(storageSnapshot())).not.toContain("second"),
    );
    mounted.unmount();

    const reopened = renderHook(() => useCachedModelList("provider", isModel));
    await act(async () => {});
    expect(reopened.result.current[0]).toEqual([]);
    expect(localStorage.length).toBe(1);
  });

  it("keeps an unidentified account's models in memory only", async () => {
    const mounted = renderHook(() => useCachedModelList(null, isModel));
    act(() => mounted.result.current[1](first));
    expect(mounted.result.current[0]).toEqual(first);
    await act(async () => {});
    expect(localStorage.length).toBe(0);
    mounted.unmount();
    const reopened = renderHook(() => useCachedModelList(null, isModel));
    expect(reopened.result.current[0]).toEqual([]);
  });

  it.each(["not-json", '{"id":"wrong-container"}', '[{"id":7}]'])(
    "ignores invalid cached data: %s",
    async (invalid) => {
      const mounted = renderHook(() => useCachedModelList("provider", isModel));
      act(() => mounted.result.current[1](first));
      await waitFor(() => expect(localStorage.length).toBe(1));
      const key = localStorage.key(0)!;
      mounted.unmount();
      localStorage.setItem(key, invalid);
      const getItem = vi.spyOn(Storage.prototype, "getItem");

      const reopened = renderHook(() =>
        useCachedModelList("provider", isModel),
      );
      await waitFor(() => expect(getItem).toHaveBeenCalledWith(key));
      expect(reopened.result.current[0]).toEqual([]);
      // Reading a failed cache does not silently rewrite it.
      expect(localStorage.getItem(key)).toBe(invalid);
    },
  );

  it("keeps fetched results usable when SHA-256 is unavailable", async () => {
    vi.stubGlobal("crypto", {});
    const { result } = renderHook(() => useCachedModelList("secret", isModel));
    act(() => result.current[1](first));
    await act(async () => {});
    expect(result.current[0]).toEqual(first);
    expect(localStorage.length).toBe(0);
  });

  it("keeps fetched results usable when persistent storage rejects writes", async () => {
    const setItem = vi
      .spyOn(Storage.prototype, "setItem")
      .mockImplementation(() => {
        throw new DOMException("Quota exceeded", "QuotaExceededError");
      });
    const { result } = renderHook(() =>
      useCachedModelList("provider", isModel),
    );
    act(() => result.current[1](first));
    await waitFor(() => expect(setItem).toHaveBeenCalled());
    expect(result.current[0]).toEqual(first);
    expect(localStorage.length).toBe(0);
  });

  it("does not replace a fresh fetched result with late cache hydration", async () => {
    const identity = "provider";
    const seeded = renderHook(() => useCachedModelList(identity, isModel));
    act(() => seeded.result.current[1](first));
    await waitFor(() => expect(localStorage.length).toBe(1));
    seeded.unmount();

    const hash = await webcrypto.subtle.digest(
      "SHA-256",
      new TextEncoder().encode(identity),
    );
    let resolveHash!: (hash: ArrayBuffer) => void;
    const pendingHash = new Promise<ArrayBuffer>((resolve) => {
      resolveHash = resolve;
    });
    vi.stubGlobal("crypto", { subtle: { digest: () => pendingHash } });
    const mounted = renderHook(() => useCachedModelList(identity, isModel));
    act(() => mounted.result.current[1](second));
    expect(mounted.result.current[0]).toEqual(second);
    await act(async () => {
      resolveHash(hash);
      await pendingHash;
    });
    await waitFor(() =>
      expect(JSON.stringify(storageSnapshot())).toContain("second"),
    );
    expect(mounted.result.current[0]).toEqual(second);
    mounted.unmount();

    vi.stubGlobal("crypto", webcrypto);
    const reopened = renderHook(() => useCachedModelList(identity, isModel));
    await waitFor(() => expect(reopened.result.current[0]).toEqual(second));
  });
});
