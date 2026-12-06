import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { readLocalCache, writeLocalCache } from "@/lib/localCache";

const EMPTY: never[] = [];

async function cacheKey(identity: string | null): Promise<string | undefined> {
  if (identity === null) return undefined;
  try {
    // Connection identity may contain credentials. Only its digest reaches storage.
    const digest = await crypto.subtle.digest(
      "SHA-256",
      new TextEncoder().encode(identity),
    );
    return `model-list.v1:${Array.from(new Uint8Array(digest), (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("")}`;
  } catch {
    // An unavailable cache must not prevent fetching or selecting models.
    return undefined;
  }
}

/** Restore fetched candidates without making a request or changing model selections. */
export function useCachedModelList<T>(
  identity: string | null,
  isModel: (value: unknown) => value is T,
) {
  const key = useMemo(() => cacheKey(identity), [identity]);
  const [state, setState] = useState<{ identity: string | null; models: T[] }>({
    identity,
    models: [],
  });
  const writes = useRef(0);

  useEffect(() => {
    let active = true;
    const revision = writes.current;
    void key.then((resolved) => {
      if (!active || !resolved || revision !== writes.current) return;
      const cached = readLocalCache<unknown>(resolved);
      if (Array.isArray(cached) && cached.every(isModel)) {
        setState({ identity, models: cached });
      }
    });
    return () => {
      active = false;
    };
  }, [identity, isModel, key]);

  const save = useCallback(
    (models: T[]) => {
      writes.current += 1;
      setState({ identity, models });
      void key.then((resolved) => {
        if (resolved) writeLocalCache(resolved, models);
      });
    },
    [identity, key],
  );

  return [state.identity === identity ? state.models : EMPTY, save] as const;
}
