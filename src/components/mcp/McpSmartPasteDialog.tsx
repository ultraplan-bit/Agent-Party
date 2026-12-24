import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  CheckCircle2,
  ClipboardPaste,
  Code2,
  Globe,
  Sparkles,
  Terminal,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { readClipboardText } from "@/lib/clipboard";
import { isMac } from "@/lib/platform";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { NeutralBadge } from "./AppMatrix";
import { FieldError, MONO_FIELD_CLASS, V7Dialog } from "./formBits";
import { recognizePaste, summaryOf, transportOf } from "./mcpDraft";

interface McpSmartPasteDialogProps {
  open: boolean;
  initialText?: string;
  onApply: (rawText: string) => void;
  onClose: () => void;
}

const EXAMPLE_CHIPS = [
  {
    key: "json",
    icon: Code2,
    sample: `{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path"]
    }
  }
}`,
  },
  {
    key: "command",
    icon: Terminal,
    sample: "npx -y @modelcontextprotocol/server-memory",
  },
  {
    key: "url",
    icon: Globe,
    sample: "https://mcp.example.com/sse",
  },
] as const;

/**
 * 小白友好的可视化「粘贴 MCP 配置」弹窗：
 * 清晰展示支持的格式芯片、一键读取剪贴板按钮，以及实时结构化预览卡片。
 */
export function McpSmartPasteDialog({
  open,
  initialText = "",
  onApply,
  onClose,
}: McpSmartPasteDialogProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(initialText);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (!open) return;
    setText(initialText);
    const frame = requestAnimationFrame(() => textareaRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [open, initialText]);

  const parsed = useMemo(() => recognizePaste(text), [text]);
  const shortcut = isMac() ? "⌘V" : "Ctrl+V";

  const handleReadClipboard = async () => {
    const clip = await readClipboardText();
    if (clip === null) {
      textareaRef.current?.focus();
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
  };

  const handleConfirm = () => {
    if (!parsed?.ok) return;
    onApply(text);
  };

  return (
    <V7Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
      width={560}
    >
      <div className="flex shrink-0 flex-col gap-1.5">
        <DialogTitle className="flex items-center gap-2 text-section">
          <Sparkles className="h-4 w-4 text-action-text" aria-hidden="true" />
          {t("mcpPage.smartPaste.title")}
        </DialogTitle>
        <DialogDescription className="m-0 text-body text-fg-2">
          {t("mcpPage.smartPaste.description")}
        </DialogDescription>
      </div>

      {/* 支持的格式说明芯片：点击可填入示例看看效果 */}
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="text-caption text-fg-3">
          {t("mcpPage.smartPaste.supportedLabel")}
        </span>
        {EXAMPLE_CHIPS.map(({ key, icon: Icon, sample }) => (
          <button
            key={key}
            type="button"
            onClick={() => setText(sample)}
            title={t("mcpPage.smartPaste.tryExample")}
            className="inline-flex h-6 items-center gap-1 rounded-full border border-border bg-subtle px-2.5 text-caption text-fg-2 transition-colors hover:border-border-strong hover:text-fg-1"
          >
            <Icon className="h-3 w-3 shrink-0" aria-hidden="true" />
            {t(`mcpPage.smartPaste.formats.${key}`)}
          </button>
        ))}
      </div>

      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <label
            htmlFor="mcp-smart-paste-input"
            className="text-caption font-medium text-fg-1"
          >
            {t("mcpPage.smartPaste.inputLabel")}
          </label>
          <div className="flex items-center gap-1.5">
            {text.trim() && (
              <Button
                type="button"
                variant="quiet"
                size="compact"
                onClick={() => setText("")}
              >
                {t("common.clear")}
              </Button>
            )}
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
        </div>
        <textarea
          ref={textareaRef}
          id="mcp-smart-paste-input"
          value={text}
          onChange={(event) => setText(event.target.value)}
          placeholder={t("mcpPage.smartPaste.placeholder", { shortcut })}
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          rows={5}
          className={cn(
            MONO_FIELD_CLASS,
            "h-32 resize-y py-2 leading-[18px] placeholder:font-sans placeholder:text-body",
          )}
        />
      </div>

      {/* 实时识别结果预览 */}
      {parsed?.ok === true && (
        <div className="flex max-h-44 flex-col gap-2 overflow-y-auto rounded-panel border border-success/35 bg-success-soft p-3">
          <div className="flex items-center gap-1.5 text-caption font-medium text-success-text">
            <CheckCircle2 className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span>
              {t("mcpPage.smartPaste.detectedSummary", {
                count: parsed.items.length,
                format: t(`mcpPage.drawer.pasteFormats.${parsed.format}`),
              })}
            </span>
          </div>
          <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
            {parsed.items.map((item, idx) => (
              <li
                key={`${item.name || idx}`}
                className="flex min-w-0 items-center justify-between gap-2 rounded-[7px] bg-surface px-2.5 py-1.5"
              >
                <div className="min-w-0 flex-1">
                  <div className="truncate text-body font-medium text-fg-1">
                    {item.name || t("mcpPage.smartPaste.unnamedServer")}
                  </div>
                  <div className="truncate font-mono text-caption text-fg-2">
                    {summaryOf(item.spec)}
                  </div>
                </div>
                <NeutralBadge mono>{transportOf(item.spec)}</NeutralBadge>
              </li>
            ))}
          </ul>
        </div>
      )}

      {parsed?.ok === false && (
        <FieldError>{t("mcpPage.drawer.pasteHelp")}</FieldError>
      )}

      <div className="flex shrink-0 items-center justify-end gap-2 pt-1">
        <Button type="button" variant="neutral" size="regular" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          variant="solid"
          size="regular"
          disabled={!parsed?.ok}
          onClick={handleConfirm}
        >
          {parsed?.ok && parsed.items.length > 1
            ? t("mcpPage.smartPaste.continueMany", {
                count: parsed.items.length,
              })
            : t("mcpPage.smartPaste.continueOne")}
        </Button>
      </div>
    </V7Dialog>
  );
}
