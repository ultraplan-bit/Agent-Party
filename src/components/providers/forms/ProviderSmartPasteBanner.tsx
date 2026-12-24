import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ClipboardPaste, Sparkles } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { readClipboardText } from "@/lib/clipboard";
import { isMac } from "@/lib/platform";
import { toast } from "@/lib/toast";
import {
  matchPresetByCredentials,
  parseProviderPaste,
} from "./helpers/smartPaste";
import type { PresetEntry } from "./providerFormTypes";
import type { SmartFillPayload } from "./presetStep";

interface ProviderSmartPasteBannerProps {
  presetEntries: PresetEntry[];
  onSmartFill: (payload: SmartFillPayload) => void;
}

/**
 * 新增供应商表单顶部的可视化「智能粘贴填充条」：
 * 让小白一眼看到「把平台给的配置粘这里或点读取剪贴板，就能自动填表」，并实时展示识别出的字段徽标。
 */
export function ProviderSmartPasteBanner({
  presetEntries,
  onSmartFill,
}: ProviderSmartPasteBannerProps) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  const parsed = useMemo(() => parseProviderPaste(text), [text]);
  const hasDetected = parsed.detectedFields.length > 0;
  const shortcut = isMac() ? "⌘V" : "Ctrl+V";

  const applyRaw = (raw: string) => {
    const result = parseProviderPaste(raw);
    if (result.detectedFields.length === 0) {
      toast.warning(t("providerForm.smartPasteNoMatch"));
      return;
    }
    const matched = matchPresetByCredentials(presetEntries as never, {
      baseUrl: result.baseUrl,
      apiKey: result.apiKey,
    });
    onSmartFill({
      presetId: matched?.id,
      name: result.name,
      baseUrl: result.baseUrl,
      apiKey: result.apiKey,
      model: result.model,
    });
    setText("");
  };

  const handleReadClipboard = async () => {
    const clip = await readClipboardText();
    if (clip === null) {
      inputRef.current?.focus();
      toast.info(t("smartPaste.manualPasteHint", { shortcut }), {
        closeButton: true,
      });
      return;
    }
    if (!clip.trim()) {
      toast.info(t("smartPaste.clipboardEmpty"), { closeButton: true });
      return;
    }
    setText(clip);
    const result = parseProviderPaste(clip);
    if (result.detectedFields.length > 0) {
      applyRaw(clip);
    } else {
      toast.warning(t("providerForm.smartPasteNoMatch"));
    }
  };

  return (
    <div className="space-y-2 rounded-panel border border-action-border bg-action-soft px-3.5 py-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-1.5">
          <Sparkles
            className="h-3.5 w-3.5 shrink-0 text-action-text"
            aria-hidden="true"
          />
          <span className="text-caption font-medium text-fg-1">
            {t("providerForm.smartPasteBannerTitle")}
          </span>
          <span className="hidden truncate text-caption text-fg-2 sm:inline">
            {t("providerForm.smartPasteBannerHint")}
          </span>
        </div>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          onClick={() => void handleReadClipboard()}
        >
          <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={1.75} />
          {t("smartPaste.readClipboard")}
        </Button>
      </div>
      <div className="flex items-center gap-2">
        <Input
          ref={inputRef}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onPaste={(event) => {
            const pasted = event.clipboardData.getData("text");
            if (pasted && parseProviderPaste(pasted).detectedFields.length > 0) {
              event.preventDefault();
              setText(pasted);
            }
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" && text.trim()) {
              event.preventDefault();
              applyRaw(text);
            }
          }}
          placeholder={t("providerForm.smartPasteQuickBarPlaceholder")}
          className="h-8 bg-surface text-caption"
        />
        {text.trim() && (
          <Button
            type="button"
            variant="solid"
            size="compact"
            disabled={!hasDetected}
            onClick={() => applyRaw(text)}
          >
            {t("providerForm.smartPasteApply")}
          </Button>
        )}
      </div>
      {hasDetected && (
        <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
          <span className="text-caption text-success-text">
            {t("providerForm.smartPasteDetectedLabel")}
          </span>
          {parsed.detectedFields.map((field) => (
            <span
              key={field}
              className="inline-flex h-5 items-center gap-1 rounded-full bg-surface px-2 text-badge font-medium text-success-text"
            >
              <Check className="h-3 w-3" strokeWidth={2.25} aria-hidden="true" />
              {t(`providerForm.smartPasteFields.${field}`)}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
