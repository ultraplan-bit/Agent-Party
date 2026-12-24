import { useCallback, useEffect, useRef, useState } from "react";
import { copyText } from "@/lib/clipboard";

/**
 * 原地复制微反馈：点击后将 `copied` 置为 true 并保持一小段时间（默认 1600ms），
 * 让图标/文案原地平滑切为绿色 ✓，视线无需跳向屏幕角落。
 */
export function useCopyFeedback(durationMs = 1600) {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  useEffect(() => clearTimer, [clearTimer]);

  const markCopied = useCallback(() => {
    clearTimer();
    setCopied(true);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      setCopied(false);
    }, durationMs);
  }, [clearTimer, durationMs]);

  const copy = useCallback(
    async (text: string): Promise<boolean> => {
      try {
        await copyText(text);
        markCopied();
        return true;
      } catch {
        return false;
      }
    },
    [markCopied],
  );

  return { copied, copy, markCopied };
}
