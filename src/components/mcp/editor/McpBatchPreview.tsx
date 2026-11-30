import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { NeutralBadge } from "../AppMatrix";
import { CHECKBOX_CLASS, FieldError, MiniSegmented } from "../formBits";
import { BatchItem } from "./mcpEditorTypes";
import type { McpEditor } from "./useMcpEditor";
export function McpBatchPreview({
  editor,
}: {
  editor: Pick<
    McpEditor,
    | "setPaste"
    | "batch"
    | "setBatch"
    | "batchError"
    | "setBatchError"
    | "formatLabel"
  >;
}) {
  const { t } = useTranslation();
  const { setPaste, batch, setBatch, batchError, setBatchError, formatLabel } =
    editor;
  if (!batch) return null;
  return (
    <section aria-labelledby="mcp-batch-title" className="flex flex-col gap-2">
      <div className="flex items-center gap-3">
        <h3
          id="mcp-batch-title"
          className="m-0 flex-1 text-body font-semibold text-fg-1"
        >
          {t("mcpPage.drawer.batchTitle", {
            count: batch.items.length,
            format: formatLabel(batch.format),
          })}
        </h3>
        <button
          type="button"
          onClick={() => {
            setBatch(null);
            setPaste(null);
            setBatchError(false);
          }}
          className="text-caption font-medium text-fg-2 underline underline-offset-[3px] hover:text-fg-1"
        >
          {t("mcpPage.drawer.batchClear")}
        </button>
      </div>
      <ul className="m-0 list-none rounded-panel border border-border p-0">
        {batch.items.map((item, index) => {
          const inputId = `mcp-batch-${index}`;
          const statusId = `${inputId}-status`;
          const setItem = (patch: Partial<BatchItem>) =>
            setBatch((prev) =>
              prev
                ? {
                    ...prev,
                    items: prev.items.map((it, i) =>
                      i === index ? { ...it, ...patch } : it,
                    ),
                  }
                : prev,
            );
          return (
            <li
              key={`${item.name}-${index}`}
              className={cn(
                "flex min-h-12 items-center gap-2.5 py-1.5 pe-2.5 ps-3.5",
                index > 0 && "border-t border-border",
              )}
            >
              <input
                id={inputId}
                type="checkbox"
                className={CHECKBOX_CLASS}
                checked={item.include}
                aria-describedby={statusId}
                onChange={(event) => {
                  setItem({ include: event.target.checked });
                  setBatchError(false);
                }}
              />
              <label
                htmlFor={inputId}
                className="min-w-0 truncate text-body font-medium"
              >
                {item.name}
              </label>
              <NeutralBadge mono>{item.spec.type ?? "stdio"}</NeutralBadge>
              <span className="flex-1" />
              <span
                id={statusId}
                className="shrink-0 whitespace-nowrap text-caption text-fg-2"
              >
                {item.exists
                  ? t("mcpPage.drawer.batchExists")
                  : t("mcpPage.drawer.batchNew")}
              </span>
              {item.exists && (
                <MiniSegmented
                  label={t("mcpPage.drawer.batchExistsGroup", {
                    name: item.name,
                  })}
                  items={[
                    {
                      value: "skip",
                      label: t("mcpPage.drawer.batchSkip"),
                    },
                    {
                      value: "over",
                      label: t("mcpPage.drawer.batchOverwrite"),
                    },
                  ]}
                  value={item.include ? "over" : "skip"}
                  onValueChange={(value) => {
                    setItem({ include: value === "over" });
                    setBatchError(false);
                  }}
                />
              )}
            </li>
          );
        })}
      </ul>
      {batchError && <FieldError>{t("mcpPage.drawer.batchNone")}</FieldError>}
    </section>
  );
}
