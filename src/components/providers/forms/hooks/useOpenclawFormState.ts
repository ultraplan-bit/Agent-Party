import { useState, useCallback, useMemo } from "react";
import type { OpenClawModel, OpenClawProviderConfig } from "@/types";
import type { AppId } from "@/lib/api";
import { useProvidersQuery } from "@/lib/query/queries";
import { OPENCLAW_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import { normalizeRequestHeaders } from "../helpers/requestHeaders";

interface UseOpenclawFormStateParams {
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
  appId: AppId;
  providerId?: string;
  onSettingsConfigChange: (config: string) => void;
  getSettingsConfig: () => string;
}

export const OPENCLAW_DEFAULT_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:148.0) Gecko/20100101 Firefox/148.0";

export interface OpenclawFormState {
  openclawProviderKey: string;
  setOpenclawProviderKey: (key: string) => void;
  openclawBaseUrl: string;
  openclawApiKey: string;
  openclawApi: string;
  openclawModels: OpenClawModel[];
  openclawHeaders: Record<string, string>;
  openclawAuthHeader: boolean;
  openclawUserAgent: boolean;
  existingOpenclawKeys: string[];
  handleOpenclawBaseUrlChange: (baseUrl: string) => void;
  handleOpenclawApiKeyChange: (apiKey: string) => void;
  handleOpenclawApiChange: (api: string) => void;
  handleOpenclawModelsChange: (models: OpenClawModel[]) => void;
  handleOpenclawHeadersChange: (headers: Record<string, string>) => void;
  handleOpenclawAuthHeaderChange: (enabled: boolean) => void;
  handleOpenclawUserAgentChange: (enabled: boolean) => void;
  syncOpenclawUserAgentFromConfig: (config: string) => void;
  resetOpenclawState: (config?: OpenClawProviderConfig) => void;
}

function parseOpenclawField<T>(
  initialData: UseOpenclawFormStateParams["initialData"],
  field: string,
  fallback: T,
): T {
  try {
    const config = JSON.parse(
      initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig)
        : OPENCLAW_DEFAULT_CONFIG,
    );
    return (config[field] as T) || fallback;
  } catch {
    return fallback;
  }
}

function hasUserAgentHeader(headers?: Record<string, string>): boolean {
  return Object.keys(headers ?? {}).some(
    (key) => key.toLowerCase() === "user-agent",
  );
}

function parseOpenclawHeaders(
  initialData: UseOpenclawFormStateParams["initialData"],
): Record<string, string> {
  const headers = parseOpenclawField<unknown>(initialData, "headers", {});
  if (!headers || typeof headers !== "object" || Array.isArray(headers)) {
    return {};
  }
  return Object.fromEntries(
    Object.entries(headers).filter(
      (entry): entry is [string, string] => typeof entry[1] === "string",
    ),
  );
}

export function useOpenclawFormState({
  initialData,
  appId,
  providerId,
  onSettingsConfigChange,
  getSettingsConfig,
}: UseOpenclawFormStateParams): OpenclawFormState {
  // Query existing providers for duplicate key checking
  const { data: openclawProvidersData } = useProvidersQuery("openclaw");
  const existingOpenclawKeys = useMemo(() => {
    if (!openclawProvidersData?.providers) return [];
    return Object.keys(openclawProvidersData.providers).filter(
      (k) => k !== providerId,
    );
  }, [openclawProvidersData?.providers, providerId]);

  const [openclawProviderKey, setOpenclawProviderKey] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return providerId || "";
  });

  const [openclawBaseUrl, setOpenclawBaseUrl] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return parseOpenclawField(initialData, "baseUrl", "");
  });

  const [openclawApiKey, setOpenclawApiKey] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return parseOpenclawField(initialData, "apiKey", "");
  });

  const [openclawApi, setOpenclawApi] = useState<string>(() => {
    if (appId !== "openclaw") return "openai-completions";
    return parseOpenclawField(initialData, "api", "openai-completions");
  });

  const [openclawModels, setOpenclawModels] = useState<OpenClawModel[]>(() => {
    if (appId !== "openclaw") return [];
    return parseOpenclawField<OpenClawModel[]>(initialData, "models", []);
  });

  const [openclawHeaders, setOpenclawHeaders] = useState<
    Record<string, string>
  >(() => {
    if (appId !== "openclaw") return {};
    return parseOpenclawHeaders(initialData);
  });

  const [openclawAuthHeader, setOpenclawAuthHeader] = useState<boolean>(() => {
    if (appId !== "openclaw") return false;
    return parseOpenclawField<boolean>(initialData, "authHeader", false);
  });

  const [openclawUserAgent, setOpenclawUserAgent] = useState<boolean>(() => {
    if (appId !== "openclaw") return true;
    const headers = parseOpenclawField<Record<string, string>>(
      initialData,
      "headers",
      {},
    );
    return hasUserAgentHeader(headers);
  });

  const updateOpenclawConfig = useCallback(
    (updater: (config: Record<string, any>) => void) => {
      try {
        const config = JSON.parse(
          getSettingsConfig() || OPENCLAW_DEFAULT_CONFIG,
        );
        updater(config);
        onSettingsConfigChange(JSON.stringify(config, null, 2));
      } catch {
        // ignore
      }
    },
    [getSettingsConfig, onSettingsConfigChange],
  );

  const handleOpenclawBaseUrlChange = useCallback(
    (baseUrl: string) => {
      setOpenclawBaseUrl(baseUrl);
      updateOpenclawConfig((config) => {
        config.baseUrl = baseUrl.trim().replace(/\/+$/, "");
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawApiKeyChange = useCallback(
    (apiKey: string) => {
      setOpenclawApiKey(apiKey);
      updateOpenclawConfig((config) => {
        config.apiKey = apiKey;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawApiChange = useCallback(
    (api: string) => {
      setOpenclawApi(api);
      updateOpenclawConfig((config) => {
        config.api = api;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawModelsChange = useCallback(
    (models: OpenClawModel[]) => {
      setOpenclawModels(models);
      updateOpenclawConfig((config) => {
        config.models = models;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawHeadersChange = useCallback(
    (headers: Record<string, string>) => {
      setOpenclawHeaders(headers);
      const normalized = normalizeRequestHeaders(headers);
      setOpenclawUserAgent(hasUserAgentHeader(normalized));
      updateOpenclawConfig((config) => {
        if (Object.keys(normalized).length > 0) {
          config.headers = normalized;
        } else {
          delete config.headers;
        }
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawAuthHeaderChange = useCallback(
    (enabled: boolean) => {
      setOpenclawAuthHeader(enabled);
      updateOpenclawConfig((config) => {
        if (enabled) {
          config.authHeader = true;
        } else {
          delete config.authHeader;
        }
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawUserAgentChange = useCallback(
    (enabled: boolean) => {
      setOpenclawUserAgent(enabled);
      const nextHeaders = { ...openclawHeaders };
      for (const key of Object.keys(nextHeaders)) {
        if (key.toLowerCase() === "user-agent") delete nextHeaders[key];
      }
      if (enabled) {
        nextHeaders["User-Agent"] = OPENCLAW_DEFAULT_USER_AGENT;
      }
      setOpenclawHeaders(nextHeaders);
      const normalized = normalizeRequestHeaders(nextHeaders);
      updateOpenclawConfig((config) => {
        if (Object.keys(normalized).length > 0) {
          config.headers = normalized;
        } else {
          delete config.headers;
        }
      });
    },
    [openclawHeaders, updateOpenclawConfig],
  );

  // The JSON editor writes settingsConfig directly; keep the switch in step
  // with header edits made there. Invalid drafts keep the last known state.
  const syncOpenclawUserAgentFromConfig = useCallback((config: string) => {
    try {
      const parsed = JSON.parse(config);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        return;
      }
      const headers = parseOpenclawHeaders({ settingsConfig: parsed });
      setOpenclawHeaders(headers);
      setOpenclawUserAgent(hasUserAgentHeader(headers));
      setOpenclawAuthHeader(parsed.authHeader === true);
    } catch {
      // ignore incomplete JSON while typing
    }
  }, []);

  const resetOpenclawState = useCallback((config?: OpenClawProviderConfig) => {
    setOpenclawProviderKey("");
    setOpenclawBaseUrl(config?.baseUrl || "");
    setOpenclawApiKey(config?.apiKey || "");
    setOpenclawApi(config?.api || "openai-completions");
    setOpenclawModels(config?.models || []);
    const headers = Object.fromEntries(
      Object.entries(config?.headers ?? {}).filter(
        (entry): entry is [string, string] => typeof entry[1] === "string",
      ),
    );
    setOpenclawHeaders(headers);
    setOpenclawAuthHeader(config?.authHeader === true);
    const ua = hasUserAgentHeader(headers);
    setOpenclawUserAgent(ua);
  }, []);

  return {
    openclawProviderKey,
    setOpenclawProviderKey,
    openclawBaseUrl,
    openclawApiKey,
    openclawApi,
    openclawModels,
    openclawHeaders,
    openclawAuthHeader,
    openclawUserAgent,
    existingOpenclawKeys,
    handleOpenclawBaseUrlChange,
    handleOpenclawApiKeyChange,
    handleOpenclawApiChange,
    handleOpenclawModelsChange,
    handleOpenclawHeadersChange,
    handleOpenclawAuthHeaderChange,
    handleOpenclawUserAgentChange,
    syncOpenclawUserAgentFromConfig,
    resetOpenclawState,
  };
}
