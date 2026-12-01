import { useTranslation } from "react-i18next";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import type { ParsedDeepLinkConfig } from "@/utils/deepLinkConfigPreview";
import { classifyEnvKey, maskValue } from "@/utils/deeplinkRisk";

/**
 * env 行：值经 `maskValue` 脱敏，键命中加载器控制变量时标记。
 *
 * `break-all` 而非 `truncate`——被截断的值等于没展示。
 */
const EnvRow = ({ envKey, value }: { envKey: string; value: string }) => {
  const risk = classifyEnvKey(envKey);
  return (
    <div className="grid grid-cols-2 gap-2 text-xs">
      <span
        className={`font-mono break-all ${
          risk ? "text-warning-text font-semibold" : "text-fg-2"
        }`}
      >
        {risk && <span aria-hidden="true">⚠ </span>}
        {envKey}
      </span>
      <span className="font-mono break-all">{maskValue(envKey, value)}</span>
    </div>
  );
};

export function ProviderConfigPreview({
  request,
  parsedConfig,
}: {
  request: DeepLinkImportRequest;
  parsedConfig: ParsedDeepLinkConfig | null;
}) {
  const { t } = useTranslation();

  // Check if config file is present
  const hasConfigFile = !!(request?.config || request?.configUrl);
  const configSource = request?.config
    ? "base64"
    : request?.configUrl
      ? "url"
      : null;

  return (
    <>
      {/* Config File Details (v3.8+) */}
      {hasConfigFile && (
        <div className="space-y-3 pt-2 border-t border-border">
          <div className="grid grid-cols-3 items-center gap-4">
            <div className="font-medium text-sm text-fg-2">
              {t("deeplink.configSource")}
            </div>
            <div className="col-span-2 text-sm">
              <span className="inline-flex items-center px-2 py-0.5 rounded-md bg-subtle text-fg-1 text-xs font-medium">
                {configSource === "base64"
                  ? t("deeplink.configEmbedded")
                  : t("deeplink.configRemote")}
              </span>
              {request.configFormat && (
                <span className="ml-2 text-xs text-fg-2 uppercase">
                  {request.configFormat}
                </span>
              )}
            </div>
          </div>

          {/* Parsed Config Details */}
          {parsedConfig && (
            <div className="rounded-lg bg-subtle p-3 space-y-2">
              <div className="text-xs font-medium text-fg-2 uppercase tracking-wide">
                {t("deeplink.configDetails")}
              </div>

              {/* Claude config */}
              {parsedConfig.type === "claude" && parsedConfig.env && (
                <div className="space-y-1.5">
                  {Object.entries(parsedConfig.env).map(([key, value]) => (
                    <EnvRow key={key} envKey={key} value={String(value)} />
                  ))}
                </div>
              )}

              {/* Codex config */}
              {(parsedConfig.type === "codex" ||
                parsedConfig.type === "grokbuild") && (
                <div className="space-y-2">
                  {parsedConfig.type === "codex" &&
                    parsedConfig.auth &&
                    Object.keys(parsedConfig.auth).length > 0 && (
                      <div className="space-y-1.5">
                        <div className="text-xs text-fg-2">Auth:</div>
                        <div className="pl-2 space-y-1.5">
                          {Object.entries(parsedConfig.auth).map(
                            ([key, value]) => (
                              <EnvRow
                                key={key}
                                envKey={key}
                                value={String(value)}
                              />
                            ),
                          )}
                        </div>
                      </div>
                    )}
                  {parsedConfig.tomlConfig && (
                    <div className="space-y-1">
                      <div className="text-xs text-fg-2">TOML Config:</div>
                      <pre className="text-xs font-mono bg-surface p-2 rounded overflow-auto max-h-24 whitespace-pre-wrap break-all">
                        {parsedConfig.tomlConfig}
                      </pre>
                      {/* 后端按白名单收（deeplink/codex_link.rs、grok_link.rs），原文不会整份导入 */}
                      <p className="text-xs text-fg-2">
                        {parsedConfig.type === "codex"
                          ? t("deeplink.codexConfigScopeHint")
                          : t("deeplink.grokConfigScopeHint")}
                      </p>
                    </div>
                  )}
                </div>
              )}

              {/* Gemini config */}
              {(parsedConfig.type === "gemini" ||
                parsedConfig.type === "agy" ||
                parsedConfig.type === "copilot") &&
                parsedConfig.env && (
                  <div className="space-y-1.5">
                    {parsedConfig.model && (
                      <EnvRow envKey="model" value={parsedConfig.model} />
                    )}
                    {Object.entries(parsedConfig.env).map(([key, value]) => (
                      <EnvRow key={key} envKey={key} value={String(value)} />
                    ))}
                  </div>
                )}
            </div>
          )}

          {/* Config URL (if remote) */}
          {request.configUrl && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.configUrl")}
              </div>
              <div className="col-span-2 text-sm font-mono text-fg-2 break-all">
                {request.configUrl}
              </div>
            </div>
          )}
        </div>
      )}
    </>
  );
}
