import { createContext, useContext } from "react";
import type { AppId } from "@/lib/api";
import type { ParsedUnifiedPaste } from "@/components/providers/library/unifiedSmartPaste";
import type { ReusableProviderItem } from "./helpers/providerReuse";

export interface SmartFillPayload {
  presetId?: string;
  name?: string;
  baseUrl?: string;
  apiKey?: string;
  model?: string;
  websiteUrl?: string;
}

/**
 * 添加供应商分两步（v7）：先选预设，再填写。表单一直挂着（预设列表和填写状态都在表单里），
 * 选预设那一步由预设选择器画进 `host`，表单本身先藏起来。
 */
export interface PresetStepState {
  appId: AppId;
  step: "pick" | "form";
  setStep: (step: "pick" | "form") => void;
  /** 第 1 步的画布（添加页的内容区） */
  host: HTMLElement | null;
  /** 预设选择器挂上时登记；表单里没有选择器时外壳直接进第 2 步 */
  registerSelector: () => () => void;
  /** 其他 Agent 已配置的、可一键复用的供应商连接列表 */
  reusableProviders?: ReusableProviderItem[];
  /** 从空状态卡片直达某个预设时传入 */
  initialPresetId?: string | null;
  /** 智能粘贴识别到非当前 Agent 原生协议时，一键转交到「添加到 CPA 网关」路径 */
  onRedirectToCpa?: (draft: ParsedUnifiedPaste) => void;
}

export const PresetStepContext = createContext<PresetStepState | null>(null);

export const usePresetStep = () => useContext(PresetStepContext);
