import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { ChevronDown } from "lucide-react";
import { PI_THINKING_LEVELS } from "@/config/piThinkingProfiles";
/**
 * DeepSeek Harness 的思考档位：列出的档位才提供，值是发给上游的档位名（null 表示不带）。
 * 新打开的档位按同名透传；只管理 Pi 档位表中的键，不静默写回未知非法键。
 */
export function ReasoningEffortsField({
  modelKey,
  efforts,
  onChange,
}: {
  modelKey: string;
  efforts: Record<string, string | null>;
  onChange: (efforts: Record<string, string | null>) => void;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const offeredCount = PI_THINKING_LEVELS.filter(
    (level) => level in efforts,
  ).length;

  const toggle = (level: string, offered: boolean) => {
    const next: Record<string, string | null> = {};
    for (const known of PI_THINKING_LEVELS) {
      if (known === level) {
        if (offered)
          next[known] =
            known in efforts ? efforts[known] : known === "off" ? null : known;
      } else if (known in efforts) {
        next[known] = efforts[known];
      }
    }
    onChange(next);
  };

  return (
    <div className="w-full space-y-2 sm:col-span-2">
      <div className="flex min-h-9 items-center">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => setExpanded((current) => !current)}
          aria-expanded={expanded}
          className="-ml-2 h-8 gap-1.5 px-2 text-fg-1"
        >
          <span>{t("pi.form.thinkingLevelsLabel")}</span>
          <ChevronDown
            className={`h-4 w-4 transition-transform motion-reduce:transition-none ${
              expanded ? "rotate-180" : ""
            }`}
          />
        </Button>
      </div>
      {expanded && (
        <div className="overflow-hidden rounded-lg border border-border/70 bg-surface">
          {PI_THINKING_LEVELS.map((level) => {
            const offered = level in efforts;
            const value = efforts[level];
            const id = `opencode-${modelKey}-effort-${level}`;
            return (
              <div
                key={level}
                className="flex h-[42px] items-center gap-3 border-b border-border/40 px-4 text-sm last:border-b-0"
              >
                <Label htmlFor={id} className="flex-1 cursor-pointer">
                  {t(`pi.form.thinkingLevels.${level}`)}
                </Label>
                <span
                  className={
                    offered
                      ? "max-w-[18rem] truncate font-mono text-xs text-fg-1"
                      : "text-xs text-fg-2"
                  }
                >
                  {offered
                    ? (value ?? "")
                    : t("pi.form.thinkingLevelUnsupported")}
                </span>
                <Switch
                  id={id}
                  checked={offered}
                  // 至少留一个档位，全关请用上面的「支持扩展思考」
                  disabled={offered && offeredCount === 1}
                  onCheckedChange={(checked) => toggle(level, checked)}
                />
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
