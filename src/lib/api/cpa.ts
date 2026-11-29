import { invoke } from "@tauri-apps/api/core";

export interface CpaCoreStatus {
  installed: boolean;
  version: string;
  path: string | null;
  platformSupported: boolean;
}

export const cpaApi = {
  status: (): Promise<CpaCoreStatus> => invoke("get_cpa_core_status"),
  install: (): Promise<CpaCoreStatus> => invoke("install_cpa_core"),
};

export const cpaCoreQueryKey = ["cpa-core-status"] as const;
