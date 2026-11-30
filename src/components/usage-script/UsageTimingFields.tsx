import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { UsageScriptDraft } from "./useUsageScriptDraft";
export function UsageTimingFields({
  draft,
}: {
  draft: Pick<
    UsageScriptDraft,
    "script" | "setScript" | "validateTimeout" | "validateAndClampInterval"
  >;
}) {
  const { t } = useTranslation();
  const { script, setScript, validateTimeout, validateAndClampInterval } =
    draft;
  return (
    <>
      {/* 通用配置（始终显示） */}
      <div className="grid gap-4 md:grid-cols-2 pt-4 border-t border-white/10">
        {/* 超时时间 */}
        <div className="space-y-2">
          <Label htmlFor="usage-timeout">
            {t("usageScript.timeoutSeconds")}
          </Label>
          <Input
            id="usage-timeout"
            type="number"
            min={0}
            value={script.timeout ?? 10}
            onChange={(e) =>
              setScript({
                ...script,
                timeout:
                  e.target.value === ""
                    ? ("" as unknown as number)
                    : Number(e.target.value),
              })
            }
            onBlur={(e) =>
              setScript({
                ...script,
                timeout: validateTimeout(e.target.value),
              })
            }
            className="border-white/10"
          />
        </div>

        {/* 自动查询间隔 */}
        <div className="space-y-2">
          <Label htmlFor="usage-interval">
            {t("usageScript.autoIntervalMinutes")}
          </Label>
          <Input
            id="usage-interval"
            type="number"
            min={0}
            max={1440}
            value={script.autoQueryInterval ?? script.autoIntervalMinutes ?? 5}
            onChange={(e) =>
              setScript({
                ...script,
                autoQueryInterval:
                  e.target.value === ""
                    ? ("" as unknown as number)
                    : Number(e.target.value),
              })
            }
            onBlur={(e) =>
              setScript({
                ...script,
                autoQueryInterval: validateAndClampInterval(e.target.value),
              })
            }
            className="border-white/10"
          />
        </div>
      </div>
    </>
  );
}
