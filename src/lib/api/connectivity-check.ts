import { invoke } from "@tauri-apps/api/core";
import type { AppId } from "./types";

// ===== 连通性检查类型 =====
// 注意：本检查只探测 base_url 是否可达，不发真实大模型请求，也不触碰故障转移熔断器。

export type HealthStatus = "operational" | "degraded" | "failed";

export interface StreamCheckResult {
  status: HealthStatus;
  success: boolean;
  message: string;
  responseTimeMs?: number;
  httpStatus?: number;
  testedAt: number;
  retryCount: number;
}

// ===== 连通性检查 API =====

/**
 * 连通性检查（单个供应商）
 */
export async function streamCheckProvider(
  appType: AppId,
  providerId: string,
): Promise<StreamCheckResult> {
  return invoke("stream_check_provider", { appType, providerId });
}

// ===== 真实模型连通性测试类型与 API =====
// 显式手动触发，发一次最小流式模型请求以验证 API Key / 模型名 / 请求头预设，不触碰熔断器。

export type ModelConnectivityProtocol =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini";

export type ModelConnectivityPreset =
  | "standard"
  | "claude_code"
  | "codex_cli"
  | "gemini_cli";

export interface ModelConnectivityTestRequest {
  protocol: ModelConnectivityProtocol;
  baseUrl: string;
  apiKey: string;
  authScheme?: string;
  isFullUrl?: boolean;
  model: string;
  preset?: ModelConnectivityPreset;
  prompt?: string;
  customUserAgent?: string;
  extraHeaders?: Record<string, string>;
  extraBody?: Record<string, unknown>;
  timeoutSecs?: number;
}

export interface ModelConnectivityTestResult {
  success: boolean;
  httpStatus?: number;
  ttfbMs?: number;
  totalMs: number;
  endpointUrl: string;
  protocol: string;
  preset: string;
  model: string;
  replyPreview?: string;
  errorMessage?: string;
  testedAt: number;
}

export async function testModelConnectivity(
  request: ModelConnectivityTestRequest,
): Promise<ModelConnectivityTestResult> {
  return invoke("test_model_connectivity", { request });
}

export async function testProviderModelConnectivity(params: {
  appType: AppId;
  providerId: string;
  model?: string;
  preset?: ModelConnectivityPreset;
  prompt?: string;
}): Promise<ModelConnectivityTestResult> {
  return invoke("test_provider_model_connectivity", params);
}
