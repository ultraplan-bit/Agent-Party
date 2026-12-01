import { useTranslation } from "react-i18next";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import type { ParsedDeepLinkConfig } from "@/utils/deepLinkConfigPreview";
import { ProviderIcon } from "../ProviderIcon";
import { Switch } from "@/components/ui/switch";
import { getAppLabel } from "@/config/appConfig";
import { appHas } from "@/config/appSpecs";
import {
  classifyEndpoint,
  decodeDeeplinkPayload,
  riskI18nKey,
} from "@/utils/deeplinkRisk";
import { decodeBase64Utf8 } from "@/lib/utils/base64";
import {
  CODING_PLAN_PROVIDERS,
  codingPlanEnabledByDefault,
  detectCodingPlanProvider,
} from "@/config/codingPlanProviders";
import { ProviderConfigPreview } from "./ProviderConfigPreview";

const API_FORMAT_LABELS: Record<
  NonNullable<DeepLinkImportRequest["apiFormat"]>,
  string
> = {
  anthropic: "Anthropic Messages",
  openai_chat: "OpenAI Chat Completions",
  openai_responses: "OpenAI Responses",
  gemini_native: "Gemini",
};

export function ProviderConfirmation({
  request,
  linkIcon,
  parsedConfig,
  activateAfterImport,
  onActivateAfterImportChange,
}: {
  request: DeepLinkImportRequest;
  linkIcon?: string;
  parsedConfig: ParsedDeepLinkConfig | null;
  activateAfterImport: boolean;
  onActivateAfterImportChange: (enabled: boolean) => void;
}) {
  const { t } = useTranslation();

  // Mask API key for display (show first 4 chars + ***)
  const maskedApiKey =
    request?.apiKey && request.apiKey.length > 4
      ? `${request.apiKey.substring(0, 4)}${"*".repeat(20)}`
      : "****";

  // 主地址是套餐地址且链接没带脚本时，按套餐额度查询（与后端 `link_coding_plan_provider`
  // 一致：所有应用都认，只有 ZenMux 限 Claude）
  const detectedCodingPlan = detectCodingPlanProvider(
    request?.endpoint?.split(",")[0]?.trim(),
  );
  const codingPlan =
    !request?.usageScript &&
    detectedCodingPlan &&
    (detectedCodingPlan !== "zenmux" || request?.app === "claude")
      ? CODING_PLAN_PROVIDERS.find((cp) => cp.id === detectedCodingPlan)
      : undefined;

  // 导入后用量查询是否启用：链接写了 usageEnabled 就照办；没写时带脚本或是套餐地址即启用
  // （火山要另填 AccessKey，套餐地址也不启用；与后端一致）
  const usageWillBeEnabled =
    request?.usageEnabled ??
    (Boolean(request?.usageScript) ||
      (codingPlan ? codingPlanEnabledByDefault(codingPlan.id) : false));

  return (
    <>
      {/* Provider Icon - enlarge and center near the top */}
      {(request.icon || request.iconUrl) && (
        <div className="flex justify-center pt-2 pb-1">
          {/* 下载中或下载失败时显示内置图标或首字母 */}
          <ProviderIcon
            icon={linkIcon ?? request.icon}
            name={request.name || request.icon || ""}
            size={80}
            className="drop-shadow-sm"
          />
        </div>
      )}

      {/* App Type */}
      <div className="grid grid-cols-3 items-center gap-4">
        <div className="font-medium text-sm text-fg-2">{t("deeplink.app")}</div>
        <div className="col-span-2 text-sm font-medium capitalize">
          {request.app}
        </div>
      </div>

      {/* Provider Name */}
      <div className="grid grid-cols-3 items-center gap-4">
        <div className="font-medium text-sm text-fg-2">
          {t("deeplink.providerName")}
        </div>
        <div className="col-span-2 text-sm font-medium">{request.name}</div>
      </div>

      {/* Homepage */}
      <div className="grid grid-cols-3 items-center gap-4">
        <div className="font-medium text-sm text-fg-2">
          {t("deeplink.homepage")}
        </div>
        <div className="col-span-2 text-sm break-all text-fg-1">
          {request.homepage}
        </div>
      </div>

      {/* API Endpoint */}
      <div className="grid grid-cols-3 items-start gap-4">
        <div className="font-medium text-sm text-fg-2 pt-0.5">
          {t("deeplink.endpoint")}
        </div>
        <div className="col-span-2 text-sm break-all space-y-1">
          {request.endpoint?.split(",").map((ep, idx) => {
            const endpointRisk = classifyEndpoint(ep.trim());
            return (
              <div
                key={idx}
                className={
                  endpointRisk
                    ? "text-warning-text font-semibold"
                    : idx === 0
                      ? "font-medium"
                      : "text-fg-2"
                }
              >
                {idx === 0 ? "🔹 " : "└ "}
                {endpointRisk && <span aria-hidden="true">⚠ </span>}
                {ep.trim()}
                {idx === 0 && request.endpoint?.includes(",") && (
                  <span className="text-xs text-fg-2 ml-2">
                    ({t("deeplink.primaryEndpoint")})
                  </span>
                )}
                {endpointRisk && (
                  <div className="text-xs font-normal mt-0.5">
                    {t(riskI18nKey(endpointRisk))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* API Key (masked) */}
      <div className="grid grid-cols-3 items-center gap-4">
        <div className="font-medium text-sm text-fg-2">
          {t("deeplink.apiKey")}
        </div>
        <div className="col-span-2 text-sm font-mono text-fg-2">
          {maskedApiKey}
        </div>
      </div>

      {/* Model Fields - 根据应用类型显示不同的模型字段 */}
      {request.app === "claude" || request.app === "claude-desktop" ? (
        <>
          {/* Claude 四种模型字段 */}
          {request.haikuModel && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.haikuModel")}
              </div>
              <div className="col-span-2 text-sm font-mono">
                {request.haikuModel}
              </div>
            </div>
          )}
          {request.sonnetModel && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.sonnetModel")}
              </div>
              <div className="col-span-2 text-sm font-mono">
                {request.sonnetModel}
              </div>
            </div>
          )}
          {request.opusModel && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.opusModel")}
              </div>
              <div className="col-span-2 text-sm font-mono">
                {request.opusModel}
              </div>
            </div>
          )}
          {request.model && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.multiModel")}
              </div>
              <div className="col-span-2 text-sm font-mono">
                {request.model}
              </div>
            </div>
          )}
        </>
      ) : (
        <>
          {/* Codex 和 Gemini 使用通用 model 字段 */}
          {request.model && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.model")}
              </div>
              <div className="col-span-2 text-sm font-mono">
                {request.model}
              </div>
            </div>
          )}
        </>
      )}

      {request.apiFormat && (
        <div className="grid grid-cols-3 items-center gap-4">
          <div className="font-medium text-sm text-fg-2">
            {t("deeplink.apiFormat")}
          </div>
          <div className="col-span-2 text-sm">
            {API_FORMAT_LABELS[request.apiFormat] ?? request.apiFormat}
          </div>
        </div>
      )}

      {/* Notes (if present) */}
      {request.notes && (
        <div className="grid grid-cols-3 items-start gap-4">
          <div className="font-medium text-sm text-fg-2">
            {t("deeplink.notes")}
          </div>
          <div className="col-span-2 text-sm text-fg-2">{request.notes}</div>
        </div>
      )}

      <ProviderConfigPreview request={request} parsedConfig={parsedConfig} />

      {/*
                    Usage Script Configuration (v3.9+)
                    区块门槛必须与后端 `build_provider_meta` 的持久化条件对齐：
                    任一 usage 字段存在即落库。若只按 usageScript 开门，一条仅携带
                    usageAccessToken/usageUserId 等字段的链接会在对话框毫无展示的
                    情况下把凭据写进供应商配置——展示是用户同意机制的承重部分。
                  */}
      {(request.usageScript ||
        codingPlan ||
        request.usageEnabled !== undefined ||
        request.usageApiKey ||
        request.usageBaseUrl ||
        request.usageAccessToken ||
        request.usageUserId ||
        request.usageAutoInterval !== undefined) && (
        <div className="space-y-3 pt-2 border-t border-border">
          {(request.usageScript ||
            codingPlan ||
            request.usageEnabled !== undefined) && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.usageScript", {
                  defaultValue: "用量查询",
                })}
              </div>
              <div className="col-span-2 text-sm">
                {/*
                            与后端 `build_provider_meta` 严格对齐：链接写了就照办，
                            没写时带脚本或是套餐地址即启用。徽章必须显示实际会发生
                            的事，不能比后端更乐观，也不能更保守。
                          */}
                <span
                  className={`inline-flex items-center px-2 py-0.5 rounded-md text-xs font-medium ${
                    usageWillBeEnabled
                      ? "bg-success-soft text-success-text"
                      : "bg-subtle text-fg-2"
                  }`}
                >
                  {usageWillBeEnabled
                    ? t("deeplink.usageScriptEnabled", {
                        defaultValue: "已启用",
                      })
                    : t("deeplink.usageScriptDisabled", {
                        defaultValue: "未启用",
                      })}
                </span>
                {codingPlan && (
                  <span className="ml-2 text-xs text-fg-2">
                    {t("deeplink.usageCodingPlan", {
                      name: codingPlan.label,
                      defaultValue: "套餐额度：{{name}}",
                    })}
                  </span>
                )}
              </div>
            </div>
          )}

          {request.usageScript && (
            <>
              {/*
                        脚本正文必须完整展示。这段是会执行的 JavaScript，而 payload
                        常常整条藏在中间——`whitespace-pre-wrap break-all` + 可滚动容器，
                        不用 truncate，任何字符都不得被 CSS 藏起来。
                      */}
              <div className="space-y-1">
                <div className="font-medium text-sm text-fg-2">
                  {t("deeplink.usageScriptCode")}
                </div>
                <pre className="max-h-48 overflow-auto rounded border border-border bg-subtle p-2 text-xs font-mono whitespace-pre-wrap break-all">
                  {decodeDeeplinkPayload(request.usageScript, decodeBase64Utf8)}
                </pre>
              </div>

              {/*
                        无条件显示，不看 `usageEnabled`：代码无论启用与否都会被写入供应商
                        配置，用户之后在应用内一键即可开启。挂条件等于让攻击者省略参数就能
                        关掉这条警告。
                      */}
              <div className="text-warning-text text-sm flex items-start gap-2">
                <span aria-hidden="true">⚠️</span>
                <span>{t("deeplink.usageScriptWarning")}</span>
              </div>
            </>
          )}

          {/* Usage API Key (if different from provider) */}
          {request.usageApiKey && request.usageApiKey !== request.apiKey && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.usageApiKey", {
                  defaultValue: "用量 API Key",
                })}
              </div>
              <div className="col-span-2 text-sm font-mono text-fg-2">
                {request.usageApiKey.length > 4
                  ? `${request.usageApiKey.substring(0, 4)}${"*".repeat(12)}`
                  : "****"}
              </div>
            </div>
          )}

          {/* Usage Base URL (if different from provider) */}
          {request.usageBaseUrl &&
            request.usageBaseUrl.trim() !== request.endpoint?.trim() &&
            (() => {
              const trimmedUsageBaseUrl = request.usageBaseUrl.trim();
              const usageBaseUrlRisk = classifyEndpoint(trimmedUsageBaseUrl);
              return (
                <div className="grid grid-cols-3 items-start gap-4">
                  <div className="font-medium text-sm text-fg-2 pt-0.5">
                    {t("deeplink.usageBaseUrl", {
                      defaultValue: "用量查询地址",
                    })}
                  </div>
                  <div
                    className={`col-span-2 text-sm break-all ${
                      usageBaseUrlRisk ? "text-warning-text font-semibold" : ""
                    }`}
                  >
                    {usageBaseUrlRisk && <span aria-hidden="true">⚠ </span>}
                    {trimmedUsageBaseUrl}
                    {usageBaseUrlRisk && (
                      <div className="text-xs font-normal mt-0.5">
                        {t(riskI18nKey(usageBaseUrlRisk))}
                      </div>
                    )}
                  </div>
                </div>
              );
            })()}

          {/* Usage Access Token (if present) */}
          {request.usageAccessToken && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.usageAccessToken", {
                  defaultValue: "用量访问令牌",
                })}
              </div>
              <div className="col-span-2 text-sm font-mono text-fg-2">
                {request.usageAccessToken.length > 4
                  ? `${request.usageAccessToken.substring(0, 4)}${"*".repeat(12)}`
                  : "****"}
              </div>
            </div>
          )}

          {/* Usage User ID (if present) */}
          {request.usageUserId && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.usageUserId", {
                  defaultValue: "用量用户 ID",
                })}
              </div>
              <div className="col-span-2 text-sm font-mono break-all">
                {request.usageUserId}
              </div>
            </div>
          )}

          {/* Auto Query Interval */}
          {request.usageAutoInterval && request.usageAutoInterval > 0 && (
            <div className="grid grid-cols-3 items-center gap-4">
              <div className="font-medium text-sm text-fg-2">
                {t("deeplink.usageAutoInterval", {
                  defaultValue: "自动查询",
                })}
              </div>
              <div className="col-span-2 text-sm">
                {t("deeplink.usageAutoIntervalValue", {
                  defaultValue: "每 {{minutes}} 分钟",
                  minutes: request.usageAutoInterval,
                })}
              </div>
            </div>
          )}
        </div>
      )}

      {/* Antigravity 的卡没有「启用」，只导入，不给这个开关 */}
      {request.app !== "agy" && (
        <>
          {/*
                        导入后是否立即生效由用户决定，链接里的 enabled 只是初始值。切换式应用打开后
                        会立即切到这家，客户端流量随之改走链接里的地址，所以打开时要给出提示。
                      */}
          <div className="flex items-center justify-between gap-4 pt-2 border-t border-border">
            <label
              htmlFor="deeplink-activate-after-import"
              className="text-sm font-medium"
            >
              {request.app && appHas(request.app, "additive")
                ? request.app === "pi"
                  ? t("deeplink.enableInPiAfterImport")
                  : t("deeplink.addToAppAfterImport", {
                      app: getAppLabel(request.app),
                    })
                : t("deeplink.switchAfterImport")}
            </label>
            <Switch
              id="deeplink-activate-after-import"
              checked={activateAfterImport}
              onCheckedChange={onActivateAfterImportChange}
            />
          </div>
          {activateAfterImport &&
            !(request.app && appHas(request.app, "additive")) && (
              <div className="text-warning-text text-sm flex items-start gap-2">
                <span aria-hidden="true">⚠️</span>
                <span>{t("deeplink.providerEnabledWarning")}</span>
              </div>
            )}
        </>
      )}

      {/* Warning */}
      <div className="rounded-lg bg-warning-soft p-3 text-sm text-warning-text">
        {t("deeplink.warning")}
      </div>
    </>
  );
}
