import { listen } from "@tauri-apps/api/event";
import {
  BASE_RUNTIME_IDS,
  type BaseRuntimeAction,
  type BaseRuntimeId,
  type BaseRuntimeProgressEvent,
  type BaseRuntimeStatus,
} from "@/lib/api/baseRuntimes";

const BASE_RUNTIME_PROGRESS_EVENT = "base-runtime-progress";

export interface BaseRuntimeProgress {
  action: BaseRuntimeAction;
  stage: "queued" | "running";
  line?: string;
  startedAt: number;
}

export interface BaseRuntimeStoreState {
  runtimes: BaseRuntimeStatus[];
  hasLoaded: boolean;
  checkedAt: number | null;
  isLoading: boolean;
  isCheckingUpdates: boolean;
  busyRuntimes: Map<BaseRuntimeId, BaseRuntimeAction>;
  cancellingRuntimes: Set<BaseRuntimeId>;
  runtimeProgress: Map<BaseRuntimeId, BaseRuntimeProgress>;
  runtimeErrors: Partial<Record<BaseRuntimeId, string>>;
  loadError: string | null;
}

function createInitialState(): BaseRuntimeStoreState {
  return {
    runtimes: [],
    hasLoaded: false,
    checkedAt: null,
    isLoading: false,
    isCheckingUpdates: false,
    busyRuntimes: new Map(),
    cancellingRuntimes: new Set(),
    runtimeProgress: new Map(),
    runtimeErrors: {},
    loadError: null,
  };
}

export let baseRuntimeState: BaseRuntimeStoreState = createInitialState();

const listeners = new Set<() => void>();
let progressListenerStarted = false;
let progressUnlisten: (() => void) | null = null;
let latestFetchRequestId = 0;

export function nextBaseRuntimeRequestId(): number {
  latestFetchRequestId += 1;
  return latestFetchRequestId;
}

export function isLatestBaseRuntimeRequest(id: number): boolean {
  return id === latestFetchRequestId;
}

export function getBaseRuntimeState(): BaseRuntimeStoreState {
  return baseRuntimeState;
}

export function subscribeBaseRuntimeStore(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function updateBaseRuntimeState(
  patch: Partial<BaseRuntimeStoreState>,
): void {
  baseRuntimeState = { ...baseRuntimeState, ...patch };
  listeners.forEach((listener) => listener());
}

export function mergeBaseRuntimes(
  incoming: BaseRuntimeStatus[],
  options?: { preserveLatestIfMissing?: boolean },
): BaseRuntimeStatus[] {
  const byId = new Map<BaseRuntimeId, BaseRuntimeStatus>(
    baseRuntimeState.runtimes.map((item) => [item.id, item]),
  );
  for (const item of incoming) {
    const prev = byId.get(item.id);
    const latestVersion =
      item.latest_version ??
      (options?.preserveLatestIfMissing ? (prev?.latest_version ?? null) : null);
    byId.set(item.id, { ...item, latest_version: latestVersion });
  }
  return BASE_RUNTIME_IDS.map((id) => byId.get(id)).filter(
    (item): item is BaseRuntimeStatus => Boolean(item),
  );
}

export function ensureBaseRuntimeProgressListener(): () => void {
  if (!progressListenerStarted) {
    progressListenerStarted = true;
    void listen<BaseRuntimeProgressEvent>(
      BASE_RUNTIME_PROGRESS_EVENT,
      (event) => {
        const payload = event.payload;
        if (!payload?.runtime) return;
        const current = baseRuntimeState.runtimeProgress.get(payload.runtime);
        const now = Date.now();
        const next = new Map(baseRuntimeState.runtimeProgress);
        if (payload.stage === "queued") {
          next.set(payload.runtime, {
            action: payload.action,
            stage: "queued",
            startedAt: current?.startedAt ?? now,
          });
        } else if (payload.stage === "running") {
          next.set(payload.runtime, {
            action: payload.action,
            stage: "running",
            line: current?.line,
            startedAt: now,
          });
        } else {
          next.set(payload.runtime, {
            action: payload.action,
            stage: "running",
            line: payload.line ?? current?.line,
            startedAt: current?.startedAt ?? now,
          });
        }
        updateBaseRuntimeState({ runtimeProgress: next });
      },
    )
      .then((unlisten) => {
        progressUnlisten = unlisten;
      })
      .catch(() => {
        progressListenerStarted = false;
      });
  }
  return () => {
    // 保持全局监听跨页面存活，直到测试显式重置。
  };
}

export function resetBaseRuntimeStore(): void {
  progressUnlisten?.();
  progressUnlisten = null;
  progressListenerStarted = false;
  latestFetchRequestId = 0;
  baseRuntimeState = createInitialState();
  listeners.forEach((listener) => listener());
}
