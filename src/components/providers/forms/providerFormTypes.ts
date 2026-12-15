import { type ProviderFormData } from "@/lib/schemas/provider";
import { type AppId, type AuthCenterTarget } from "@/lib/api";
import type {
  EndpointChanges,
  ProviderEditorInactiveField,
} from "@/lib/api/providers";
import type { ProviderCategory, ProviderMeta } from "@/types";
import { type ProviderPreset } from "@/config/claudeProviderPresets";
import { type CodexProviderPreset } from "@/config/codexProviderPresets";
import { type GeminiProviderPreset } from "@/config/geminiProviderPresets";
import { type OpenCodeProviderPreset } from "@/config/opencodeProviderPresets";
import {
  type OpenClawProviderPreset,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { type HermesProviderPreset } from "@/config/hermesProviderPresets";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import type { AppMode } from "@/types/proxy";
import { type EditorBaseChange } from "./hooks";

export type PresetEntry = {
  id: string;
  preset:
    | ProviderPreset
    | CodexProviderPreset
    | GeminiProviderPreset
    | OpenCodeProviderPreset
    | OpenClawProviderPreset
    | HermesProviderPreset;
};

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onManageAuthAccounts?: (target: AuthCenterTarget) => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  onSubmitReadyChange?: (isReady: boolean) => void;
  /** Native account login supplies its own actions instead of the provider-save footer. */
  onAccountLoginChange?: (accountLogin: boolean) => void;
  initialData?: {
    name?: string;
    websiteUrl?: string;
    notes?: string;
    settingsConfig?: Record<string, unknown>;
    category?: ProviderCategory;
    meta?: ProviderMeta;
    icon?: string;
    iconColor?: string;
  };
  showButtons?: boolean;
  inlineEdit?: { detailsOpen: boolean; showDetails: () => void };
  inlineValidation?: boolean;
  isProxyTakeover?: boolean;
  /** Profile owns Agent models and behavior; this form edits the reusable connection. */
  connectionsOnly?: boolean;
  /** 编辑器里行保存着、但不随切换生效的字段（Claude Code、Codex、Gemini CLI、Grok Build）。 */
  inactiveFields?: ProviderEditorInactiveField[];
  /**
   * Claude 新增：当前 live 去掉当前供应商的关键字段后的样子。预设的关键字段套在它上面
   * 显示，保存时其余部分的改动写进 live。
   */
  claudeLiveBase?: Record<string, unknown>;
  /**
   * Codex、Gemini CLI、Grok Build 新增：预设或模板投影到当前配置文件上之后的内容，保存时
   * 作为三方比较的底；投影进行中或失败时为 `null`。
   */
  onEditorBaseChange?: EditorBaseChange;
  /**
   * 从供应商页哪一格（直连 / 路由 / 聚合）打开的：Claude Code、Codex 按它选布局，在聚合那格
   * 打开就用聚合的简化表单。不传时按应用实际生效的模式。
   */
  modeView?: AppMode;
  /** 用不用聚合的简化表单：页头据此在应用名后标「聚合模式」。卸载时报 false */
  onStackLayoutChange?: (stackLayout: boolean) => void;
}

export type ProviderFormValues = ProviderFormData & {
  endpointChanges?: EndpointChanges;
  presetId?: string;
  presetCategory?: ProviderCategory;
  isPartner?: boolean;
  meta?: ProviderMeta;
  providerKey?: string; // OpenCode/OpenClaw: user-defined provider key
  suggestedDefaults?: OpenClawSuggestedDefaults; // OpenClaw: suggested default model configuration
};

export type ActivePreset = {
  id: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  suggestedDefaults?: OpenClawSuggestedDefaults;
};
