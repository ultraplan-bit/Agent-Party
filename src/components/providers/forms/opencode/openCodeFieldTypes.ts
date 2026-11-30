import { type OpenCodeModelDialect } from "../helpers/opencodeFormUtils";
import type { ProviderCategory, OpenCodeModel } from "@/types";
import type { PresetModelSource } from "@/lib/modelMetadata";
export interface OpenCodeFormFieldsProps {
  allowBuiltinDefaults?: boolean;
  /** 模型字段方言：DeepSeek Harness 多出思考档位和接口兼容性。 */
  modelDialect?: OpenCodeModelDialect;
  /** 选中拉取到的模型时补参数所查的预设（MiniMax Code 传自己的）。 */
  presetModelSources?: () => readonly PresetModelSource[];
  apiFormats?: ReadonlyArray<{ value: string; label: string }>;
  // NPM Package
  npm: string;
  onNpmChange: (value: string) => void;

  // API Key
  apiKey: string;
  onApiKeyChange: (value: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // Base URL
  baseUrl: string;
  onBaseUrlChange: (value: string) => void;

  // Headers
  headers: Record<string, string>;
  onHeadersChange: (headers: Record<string, string>) => void;

  // Models
  models: Record<string, OpenCodeModel>;
  onModelsChange: (models: Record<string, OpenCodeModel>) => void;

  // Extra Options
  extraOptions: Record<string, string>;
  onExtraOptionsChange: (options: Record<string, string>) => void;
}
