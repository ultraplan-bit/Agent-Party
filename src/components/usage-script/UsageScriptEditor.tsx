import { useTranslation } from "react-i18next";
import JsonEditor from "../JsonEditor";
import { Label } from "@/components/ui/label";
import { NATIVE_USAGE_TEMPLATES } from "./usageScriptTemplates";
import type { UsageScriptDraft } from "./useUsageScriptDraft";
export function UsageScriptEditor({
  draft,
}: {
  draft: Pick<
    UsageScriptDraft,
    "isDarkMode" | "script" | "setScript" | "selectedTemplate"
  >;
}) {
  const { t } = useTranslation();
  const { isDarkMode, script, setScript, selectedTemplate } = draft;
  return (
    <>
      {/* 提取器代码 - 专用模板不需要 */}
      {!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "") && (
        <div className="space-y-4 glass rounded-xl border border-white/10 p-6">
          <div className="flex items-center justify-between">
            <Label className="text-base font-medium">
              {t("usageScript.extractorCode")}
            </Label>
            <div className="text-xs text-fg-2">
              {t("usageScript.extractorHint")}
            </div>
          </div>
          <JsonEditor
            id="usage-code"
            value={script.code || ""}
            onChange={(value) =>
              setScript((prev) => ({ ...prev, code: value }))
            }
            height={480}
            language="javascript"
            showMinimap={false}
            darkMode={isDarkMode}
          />
        </div>
      )}

      {/* 帮助信息 - 专用模板不需要 */}
      {!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "") && (
        <div className="glass rounded-xl border border-white/10 p-6 text-sm text-fg-1">
          <h4 className="font-medium mb-2">{t("usageScript.scriptHelp")}</h4>
          <div className="space-y-3 text-xs">
            <div>
              <strong>{t("usageScript.configFormat")}</strong>
              <pre className="mt-1 p-2 bg-black/20 text-fg-1 rounded border border-white/10 text-badge overflow-x-auto">
                {`({
  request: {
    url: "{{baseUrl}}/api/usage",
    method: "POST",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "agent-party/1.0"
    }
  },
  extractor: function(response) {
    return {
      isValid: !response.error,
      remaining: response.balance,
      unit: "USD"
    };
  }
})`}
              </pre>
            </div>

            <div>
              <strong>{t("usageScript.extractorFormat")}</strong>
              <ul className="mt-1 space-y-0.5 ml-2">
                <li>{t("usageScript.fieldIsValid")}</li>
                <li>{t("usageScript.fieldInvalidMessage")}</li>
                <li>{t("usageScript.fieldRemaining")}</li>
                <li>{t("usageScript.fieldUnit")}</li>
                <li>{t("usageScript.fieldPlanName")}</li>
                <li>{t("usageScript.fieldTotal")}</li>
                <li>{t("usageScript.fieldUsed")}</li>
                <li>{t("usageScript.fieldExtra")}</li>
              </ul>
            </div>

            <div className="text-fg-2">
              <strong>{t("usageScript.tips")}</strong>
              <ul className="mt-1 space-y-0.5 ml-2">
                <li>
                  {t("usageScript.tip1", {
                    apiKey: "{{apiKey}}",
                    baseUrl: "{{baseUrl}}",
                  })}
                </li>
                <li>{t("usageScript.tip2")}</li>
                <li>{t("usageScript.tip3")}</li>
              </ul>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
