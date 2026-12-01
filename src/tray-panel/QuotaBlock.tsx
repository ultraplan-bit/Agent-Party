import { cn } from "@/lib/utils";
import type { PanelQuota, PanelTexts } from "./api";

// ─── 额度 ────────────────────────────────────────────────────────────────────

/**
 * 还有多久重置，写短：最多两级（天+小时、小时+分、分），零的那级不写；
 * 不足一分钟按一分钟算，已经过了的不写。
 */
export function formatResetIn(
  iso: string,
  now: Date,
  texts: PanelTexts,
): string | null {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime()) || at <= now) return null;
  const totalMinutes = Math.max(
    1,
    Math.floor((at.getTime() - now.getTime()) / 60_000),
  );
  const days = Math.floor(totalMinutes / 1440);
  const hours = Math.floor((totalMinutes % 1440) / 60);
  const minutes = totalMinutes % 60;
  const unit = (template: string, n: number) =>
    template.replace("{n}", String(n));
  const parts =
    days > 0
      ? [
          unit(texts.durationDays, days),
          hours > 0 && unit(texts.durationHours, hours),
        ]
      : hours > 0
        ? [
            unit(texts.durationHours, hours),
            minutes > 0 && unit(texts.durationMinutes, minutes),
          ]
        : [unit(texts.durationMinutes, minutes)];
  return texts.resetsIn.replace(
    "{when}",
    parts.filter(Boolean).join(texts.durationSep),
  );
}

/** 只给数值上绿色（「余额 82.10 CNY」里的金额），和主界面 `TONE_TEXT.normal` 同色。 */
function EmphasizedText({
  text,
  emphasis,
}: {
  text: string;
  emphasis: string | null;
}) {
  const at = emphasis ? text.lastIndexOf(emphasis) : -1;
  if (!emphasis || at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <span className="text-green-600 dark:text-green-400">{emphasis}</span>
      {text.slice(at + emphasis.length)}
    </>
  );
}

export function QuotaBlock({
  quota,
  texts,
  compact = false,
}: {
  quota: PanelQuota;
  texts: PanelTexts;
  /** 子面板里：最多两档 */
  compact?: boolean;
}) {
  if (quota.lines.length === 0 && !quota.note && quota.resetCredits == null) {
    return null;
  }
  const now = new Date();
  const lines = quota.lines.slice(0, compact ? 2 : 3).map((line) => ({
    ...line,
    when: line.resetsAt ? formatResetIn(line.resetsAt, now, texts) : null,
  }));
  // 各档共用一张网格（文字 | 进度条 | 多久重置），进度条的起止才对得齐；
  // 整块都没有重置时间时不留第三列，免得右边空出一截间距。
  const hasWhen = lines.some((line) => line.when);
  return (
    <div
      className={cn(
        "grid items-center gap-x-2 gap-y-1",
        hasWhen
          ? "grid-cols-[auto_minmax(1.5rem,1fr)_auto]"
          : "grid-cols-[auto_minmax(1.5rem,1fr)]",
        compact ? "mt-1" : "mt-1.5",
      )}
    >
      {lines.map((line, index) => {
        return (
          <div key={index} className="contents">
            <span
              className={cn(
                "whitespace-nowrap text-[11px] tabular-nums",
                line.warn ? "text-amber-500" : "text-muted-foreground",
              )}
            >
              <EmphasizedText text={line.text} emphasis={line.emphasis} />
            </span>
            {line.left == null ? (
              <span />
            ) : (
              <span className="h-1 overflow-hidden rounded-full bg-black/10 dark:bg-white/10">
                <span
                  className={cn(
                    "block h-full rounded-full",
                    line.left <= 0
                      ? "bg-red-500"
                      : line.warn
                        ? "bg-amber-500"
                        : "bg-blue-500",
                  )}
                  style={{ width: `${Math.max(line.left, 2)}%` }}
                />
              </span>
            )}
            {hasWhen && (
              <span className="justify-self-end whitespace-nowrap text-[10.5px] tabular-nums text-muted-foreground">
                {line.when}
              </span>
            )}
          </div>
        );
      })}
      {quota.resetCredits != null && quota.resetCredits > 0 && (
        <span className="col-span-full text-[11px] text-muted-foreground">
          {texts.resetCredits.replace("{count}", String(quota.resetCredits))}
        </span>
      )}
      {quota.note && (
        <span className="col-span-full text-[11px] text-amber-500">
          {quota.note}
        </span>
      )}
    </div>
  );
}
