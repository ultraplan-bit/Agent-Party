import { invoke } from "@tauri-apps/api/core";

export const BASE_RUNTIME_IDS = ["node", "git", "uv", "pnpm", "bun"] as const;
export type BaseRuntimeId = (typeof BASE_RUNTIME_IDS)[number];

export type BaseRuntimeAction = "install" | "upgrade" | "uninstall";

export interface BaseRuntimeActionCapability {
  supported: boolean;
  method: string;
  command: string;
  unavailable_reason: string | null;
}

export interface BaseRuntimeStatus {
  id: BaseRuntimeId;
  display_name: string;
  tier: "core" | "optional";
  installed: boolean;
  version: string | null;
  latest_version: string | null;
  path: string | null;
  real_path: string | null;
  source: string;
  platform: "windows" | "macos" | "linux" | "unknown";
  broken: boolean;
  warning_code: string | null;
  extra_path: string | null;
  error: string | null;
  official_url: string;
  install: BaseRuntimeActionCapability;
  upgrade: BaseRuntimeActionCapability;
  uninstall: BaseRuntimeActionCapability;
}

export interface BaseRuntimeProgressEvent {
  runtime: BaseRuntimeId;
  action: BaseRuntimeAction;
  stage: "queued" | "running" | "output";
  line?: string;
}

export const BASE_RUNTIME_ACTION_CANCELLED = "BASE_RUNTIME_ACTION_CANCELLED";

export const baseRuntimesApi = {
  async getBaseRuntimes(
    runtimes?: BaseRuntimeId[],
    localOnly = true,
  ): Promise<BaseRuntimeStatus[]> {
    return await invoke("get_base_runtimes", {
      runtimes,
      localOnly,
    });
  },

  async runBaseRuntimeAction(
    runtime: BaseRuntimeId,
    action: BaseRuntimeAction,
  ): Promise<BaseRuntimeStatus> {
    return await invoke("run_base_runtime_action", {
      runtime,
      action,
    });
  },

  async cancelBaseRuntimeAction(runtime: BaseRuntimeId): Promise<boolean> {
    return await invoke("cancel_base_runtime_action", { runtime });
  },
};
