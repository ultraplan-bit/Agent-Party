import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, Code2 } from "lucide-react";
import JsonEditor from "../JsonEditor";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Label } from "@/components/ui/label";
import { TEMPLATE_TYPES } from "@/config/constants";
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
  const isCustomTemplate = selectedTemplate === TEMPLATE_TYPES.CUSTOM;
  const [expanded, setExpanded] = useState(isCustomTemplate);

  useEffect(() => {
    setExpanded(isCustomTemplate);
  }, [isCustomTemplate, selectedTemplate]);

  if (NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "")) {
    return null;
  }

  const editorAndHelp = (
    <>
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
          onChange={(value) => setScript((prev) => ({ ...prev, code: value }))}
          height={480}
          language="javascript"
          showMinimap={false}
          darkMode={isDarkMode}
        />
      </div>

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
    </>
  );

  // 仅自定义模板时默认展开 JS 脚本代码区；内置模板默认收起，避免新手面对 480px 代码框
  if (isCustomTemplate) {
    return <div className="space-y-6">{editorAndHelp}</div>;
  }

  return (
    <Collapsible
      open={expanded}
      onOpenChange={setExpanded}
      className="rounded-xl border border-border bg-subtle px-5 py-3"
    >
      <CollapsibleTrigger asChild>
        <Button
          type="button"
          variant={null}
          size="sm"
          className="h-8 w-full justify-between gap-2 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
        >
          <span className="flex items-center gap-1.5">
            {expanded ? (
              <ChevronDown className="h-4 w-4" />
            ) : (
              <ChevronRight className="h-4 w-4" />
            )}
            <Code2 className="h-3.5 w-3.5 text-fg-2" />
            {t("usageScript.advancedScriptToggle")}
          </span>
          <span className="text-caption font-normal text-fg-3">
            {t("usageScript.builtinTemplateAutoHandled")}
          </span>
        </Button>
      </CollapsibleTrigger>
      <CollapsibleContent className="space-y-6 pt-4">
        {editorAndHelp}
      </CollapsibleContent>
    </Collapsible>
  );
}
