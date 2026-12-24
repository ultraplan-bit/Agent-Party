import { useTranslation } from "react-i18next";
import { Check, ClipboardPaste, FileUp } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { mcpPresets } from "@/config/mcpPresets";
import { readClipboardText } from "@/lib/clipboard";
import { isMac } from "@/lib/platform";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { FieldError, LABEL_CLASS, MONO_FIELD_CLASS } from "../formBits";
import type { McpEditor } from "./useMcpEditor";
export function McpTemplatePicker({
  editor,
}: {
  editor: Pick<
    McpEditor,
    | "isEdit"
    | "template"
    | "pasteText"
    | "paste"
    | "formatLabel"
    | "pickTemplate"
    | "handlePaste"
    | "handleLoadFromFile"
  >;
}) {
  const { t } = useTranslation();
  const {
    isEdit,
    template,
    pasteText,
    paste,
    formatLabel,
    pickTemplate,
    handlePaste,
    handleLoadFromFile,
  } = editor;
  return (
    <>
      {!isEdit && (
        <div className="flex flex-col gap-2">
          <span id="mcp-tpl-label" className={LABEL_CLASS}>
            {t("mcpPage.drawer.templates")}
          </span>
          <div
            role="group"
            aria-labelledby="mcp-tpl-label"
            className="flex flex-wrap gap-2"
          >
            {mcpPresets.map((preset) => (
              <HoverTip
                key={preset.id}
                content={t(`mcp.presets.${preset.id}.description`)}
              >
                <button
                  type="button"
                  aria-pressed={template === preset.id}
                  onClick={() => pickTemplate(preset.id)}
                  className="h-7 whitespace-nowrap rounded-full border border-border-strong bg-surface px-3 text-body transition-colors hover:bg-subtle aria-pressed:bg-selected aria-pressed:font-medium"
                >
                  {t(`mcpPage.templateLabels.${preset.id}`, {
                    defaultValue: preset.id,
                  })}
                </button>
              </HoverTip>
            ))}
          </div>
        </div>
      )}
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <label htmlFor="mcp-paste" className={LABEL_CLASS}>
            {isEdit
              ? t("mcpPage.drawer.pasteOverride")
              : t("mcpPage.drawer.paste")}
          </label>
          <div className="flex items-center gap-1">
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={() => {
                void (async () => {
                  const clip = await readClipboardText();
                  if (clip === null) {
                    const shortcut = isMac() ? "⌘V" : "Ctrl+V";
                    document.getElementById("mcp-paste")?.focus();
                    toast.info(
                      t("smartPaste.manualPasteHint", { shortcut }),
                      { closeButton: true },
                    );
                    return;
                  }
                  if (!clip.trim()) {
                    toast.info(t("smartPaste.clipboardEmpty"), {
                      closeButton: true,
                    });
                    return;
                  }
                  handlePaste(clip);
                })();
              }}
            >
              <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("smartPaste.readClipboard")}
            </Button>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              onClick={() => void handleLoadFromFile()}
            >
              <FileUp className="h-3.5 w-3.5" strokeWidth={1.75} />
              {t("mcpPage.drawer.loadFromFile")}
            </Button>
          </div>
        </div>
        <textarea
          id="mcp-paste"
          value={pasteText}
          onChange={(event) => handlePaste(event.target.value)}
          placeholder={
            isEdit
              ? t("mcpPage.drawer.pasteOverridePlaceholder")
              : t("mcpPage.drawer.pastePlaceholder")
          }
          aria-invalid={paste?.ok === false}
          aria-describedby={paste ? "mcp-paste-hint" : undefined}
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          rows={isEdit ? 2 : 3}
          className={cn(
            MONO_FIELD_CLASS,
            isEdit ? "h-12" : "h-16",
            "resize-none py-2 leading-[18px] placeholder:font-sans placeholder:text-body",
          )}
        />
        {paste?.ok === true && (
          <span
            id="mcp-paste-hint"
            className="flex items-start gap-1 text-caption text-success-text"
          >
            <Check
              aria-hidden="true"
              className="mt-0.5 h-3.5 w-3.5 shrink-0"
              strokeWidth={1.5}
            />
            <span>
              {isEdit
                ? t("mcpPage.drawer.pasteOverrideOk", {
                    format: formatLabel(paste.format),
                  })
                : paste.count > 1
                  ? t("mcpPage.drawer.pasteManyOk")
                  : paste.name
                    ? t("mcpPage.drawer.pasteOneOk", {
                        format: formatLabel(paste.format),
                        name: paste.name,
                      })
                    : t("mcpPage.drawer.pasteOneNoName", {
                        format: formatLabel(paste.format),
                      })}
            </span>
          </span>
        )}
        {paste?.ok === false && (
          <FieldError id="mcp-paste-hint">
            {t("mcpPage.drawer.pasteHelp")}
          </FieldError>
        )}
      </div>
      <div aria-hidden="true" className="h-px shrink-0 bg-border" />
    </>
  );
}
