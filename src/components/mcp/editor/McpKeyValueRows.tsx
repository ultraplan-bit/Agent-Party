import { useTranslation } from "react-i18next";
import { Eye, EyeOff, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import { LABEL_CLASS, MONO_FIELD_CLASS } from "../formBits";
import type { McpEditor } from "./useMcpEditor";
import { AddRowButton } from "./AddRowButton";
export function McpKeyValueRows({
  editor,
  field,
  label,
}: {
  editor: Pick<McpEditor, "conn" | "revealed" | "setRevealed" | "updateRows">;
  field: "env" | "headers";
  label: string;
}) {
  const { t } = useTranslation();
  const { conn, revealed, setRevealed, updateRows } = editor;
  const rows = conn[field];
  return (
    <div
      role="group"
      aria-labelledby={`mcp-${field}-label`}
      className="flex flex-col gap-1.5"
    >
      <span id={`mcp-${field}-label`} className={LABEL_CLASS}>
        {label}
      </span>
      {rows.map((row, index) => {
        const revealKey = `${field}:${index}`;
        const shown = Boolean(revealed[revealKey]);
        const rowName = row.key.trim() || String(index + 1);
        return (
          <div key={index} className="flex items-center gap-1">
            <input
              type="text"
              className={cn(MONO_FIELD_CLASS, "w-[188px] shrink-0")}
              aria-label={t("mcpPage.drawer.kvKeyAria", {
                label,
                index: index + 1,
              })}
              placeholder={t("mcpPage.drawer.kvKeyPlaceholder")}
              value={row.key}
              autoComplete="off"
              spellCheck={false}
              autoCorrect="off"
              autoCapitalize="off"
              onChange={(event) =>
                updateRows(field, (list) =>
                  list.map((item, i) =>
                    i === index ? { ...item, key: event.target.value } : item,
                  ),
                )
              }
            />
            <input
              type={shown ? "text" : "password"}
              className={cn(MONO_FIELD_CLASS, "flex-1")}
              aria-label={t("mcpPage.drawer.kvValueAria", {
                label,
                index: index + 1,
              })}
              placeholder={t("mcpPage.drawer.kvValuePlaceholder")}
              value={row.value}
              autoComplete="off"
              spellCheck={false}
              autoCorrect="off"
              autoCapitalize="off"
              onChange={(event) =>
                updateRows(field, (list) =>
                  list.map((item, i) =>
                    i === index ? { ...item, value: event.target.value } : item,
                  ),
                )
              }
            />
            <HoverTip
              content={
                shown
                  ? t("mcpPage.drawer.hideValueTip")
                  : t("mcpPage.drawer.showValueTip")
              }
            >
              <Button
                type="button"
                variant="quiet"
                size="icon-compact"
                data-unsaved-ignore
                aria-pressed={shown}
                aria-label={t("mcpPage.drawer.revealValue", {
                  name: rowName,
                })}
                onClick={() =>
                  setRevealed((prev) => ({ ...prev, [revealKey]: !shown }))
                }
              >
                {shown ? (
                  <EyeOff className="h-4 w-4" strokeWidth={1.5} />
                ) : (
                  <Eye className="h-4 w-4" strokeWidth={1.5} />
                )}
              </Button>
            </HoverTip>
            <HoverTip content={t("common.delete")}>
              <Button
                type="button"
                variant="quiet"
                size="icon-compact"
                aria-label={t("mcpPage.drawer.removeRow", {
                  label,
                  name: rowName,
                })}
                onClick={() => {
                  updateRows(field, (list) =>
                    list.filter((_, i) => i !== index),
                  );
                  setRevealed({});
                }}
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.5} />
              </Button>
            </HoverTip>
          </div>
        );
      })}
      <AddRowButton
        onClick={() =>
          updateRows(field, (list) => [...list, { key: "", value: "" }])
        }
      >
        {field === "env"
          ? t("mcpPage.drawer.addEnv")
          : t("mcpPage.drawer.addHeader")}
      </AddRowButton>
    </div>
  );
}
