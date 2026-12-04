import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import type { UsageScriptDraft } from "./useUsageScriptDraft";

const TIMEOUT_PRESETS = [5, 10, 20, 30] as const;
const INTERVAL_PRESETS = [0, 5, 15, 30, 60] as const;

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
  const currentTimeout = script.timeout ?? 10;
  const currentInterval =
    script.autoQueryInterval ?? script.autoIntervalMinutes ?? 5;

  return (
    <div className="grid gap-4 md:grid-cols-2 pt-4 border-t border-white/10">
      {/* 超时时间 */}
      <div className="space-y-2">
        <Label htmlFor="usage-timeout">{t("usageScript.timeoutSeconds")}</Label>
        <div className="flex flex-wrap gap-1.5">
          {TIMEOUT_PRESETS.map((seconds) => {
            const active = Number(currentTimeout) === seconds;
            return (
              <button
                key={seconds}
                type="button"
                onClick={() => setScript({ ...script, timeout: seconds })}
                className={cn(
                  "rounded-control border px-2.5 py-0.5 text-caption transition-colors",
                  active
                    ? "border-fg-1 bg-fg-1 text-app font-medium"
                    : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                )}
              >
                {seconds}s
              </button>
            );
          })}
        </div>
        <Input
          id="usage-timeout"
          type="number"
          min={0}
          value={currentTimeout}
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
        <div className="flex flex-wrap gap-1.5">
          {INTERVAL_PRESETS.map((minutes) => {
            const active = Number(currentInterval) === minutes;
            return (
              <button
                key={minutes}
                type="button"
                onClick={() =>
                  setScript({ ...script, autoQueryInterval: minutes })
                }
                className={cn(
                  "rounded-control border px-2.5 py-0.5 text-caption transition-colors",
                  active
                    ? "border-fg-1 bg-fg-1 text-app font-medium"
                    : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                )}
              >
                {minutes === 0
                  ? t("usageScript.intervalManual")
                  : t("usageScript.intervalMinutesChip", { count: minutes })}
              </button>
            );
          })}
        </div>
        <Input
          id="usage-interval"
          type="number"
          min={0}
          max={1440}
          value={currentInterval}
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
  );
}
