import { useTranslation } from "react-i18next";
import { Eye, EyeOff, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import {
  FieldError,
  LABEL_CLASS,
  MONO_FIELD_CLASS,
  RequiredMark,
} from "../formBits";
import { type McpTransport } from "../mcpDraft";
import type { McpEditor } from "./useMcpEditor";
import { McpKeyValueRows } from "./McpKeyValueRows";
import { AddRowButton } from "./AddRowButton";
export function McpConnectionFields({
  editor,
}: {
  editor: Pick<
    McpEditor,
    | "conn"
    | "revealed"
    | "setRevealed"
    | "updateRows"
    | "tab"
    | "jsonText"
    | "jsonError"
    | "revealJson"
    | "attempted"
    | "errors"
    | "visibleErrors"
    | "fieldErrorText"
    | "switchTab"
    | "handleJsonChange"
    | "toggleRevealJson"
    | "jsonErrorText"
    | "patchConn"
    | "extraKeys"
    | "hasSecrets"
  >;
}) {
  const { t } = useTranslation();
  const {
    conn,
    tab,
    jsonText,
    jsonError,
    revealJson,
    attempted,
    errors,
    visibleErrors,
    fieldErrorText,
    switchTab,
    handleJsonChange,
    toggleRevealJson,
    jsonErrorText,
    patchConn,
    extraKeys,
    hasSecrets,
  } = editor;
  return (
    <section aria-labelledby="mcp-conn-title" className="flex flex-col gap-4">
      <div data-unsaved-ignore className="flex items-center gap-3">
        <h3
          id="mcp-conn-title"
          className="m-0 flex-1 text-body font-semibold text-fg-1"
        >
          {t("mcpPage.drawer.connection")}
        </h3>
        <SegmentedControl
          aria-label={t("mcpPage.drawer.editMode")}
          className="h-8 rounded-[8px]"
          value={tab}
          onValueChange={switchTab}
          items={[
            {
              value: "form",
              label: t("mcpPage.drawer.tabForm"),
              disabled: tab === "json" && jsonError !== null,
              className: "min-w-[60px] rounded-[5px]",
            },
            {
              value: "json",
              label: "JSON",
              className: "min-w-[60px] rounded-[5px]",
            },
          ]}
        />
      </div>

      {tab === "form" ? (
        <>
          <div className="flex flex-col gap-1.5">
            <span id="mcp-tr-label" className={LABEL_CLASS}>
              {t("mcpPage.drawer.transport")}
            </span>
            <SegmentedControl<McpTransport>
              aria-label={t("mcpPage.drawer.transport")}
              className="h-8 self-start rounded-[8px]"
              value={conn.transport}
              onValueChange={(value) => patchConn({ transport: value })}
              items={[
                {
                  value: "stdio",
                  label: t("mcpPage.drawer.transportStdio"),
                  className: "rounded-[5px] px-3",
                },
                {
                  value: "http",
                  label: "HTTP",
                  className: "rounded-[5px] px-3",
                },
                {
                  value: "sse",
                  label: "SSE",
                  className: "rounded-[5px] px-3",
                },
              ]}
            />
          </div>

          {conn.transport === "stdio" ? (
            <>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-cmd" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.command")}
                  <RequiredMark srText={t("mcpPage.drawer.required")} />
                </label>
                <input
                  id="mcp-cmd"
                  type="text"
                  className={cn(
                    MONO_FIELD_CLASS,
                    "placeholder:font-sans placeholder:text-body",
                  )}
                  value={conn.command}
                  placeholder={t("mcpPage.drawer.commandPlaceholder")}
                  aria-required="true"
                  aria-invalid={Boolean(visibleErrors.command)}
                  aria-describedby={
                    visibleErrors.command ? "mcp-cmd-hint" : undefined
                  }
                  autoComplete="off"
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) =>
                    patchConn({ command: event.target.value })
                  }
                />
                {visibleErrors.command && (
                  <FieldError id="mcp-cmd-hint">
                    {fieldErrorText(visibleErrors.command)}
                  </FieldError>
                )}
              </div>

              <div
                role="group"
                aria-labelledby="mcp-args-label"
                className="flex flex-col gap-1.5"
              >
                <span id="mcp-args-label" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.args")}
                </span>
                {conn.args.map((arg, index) => (
                  <div key={index} className="flex items-center gap-1">
                    <input
                      type="text"
                      className={cn(MONO_FIELD_CLASS, "flex-1")}
                      aria-label={t("mcpPage.drawer.argAria", {
                        index: index + 1,
                      })}
                      value={arg}
                      autoComplete="off"
                      spellCheck={false}
                      autoCorrect="off"
                      autoCapitalize="off"
                      onChange={(event) =>
                        patchConn({
                          args: conn.args.map((item, i) =>
                            i === index ? event.target.value : item,
                          ),
                        })
                      }
                    />
                    <HoverTip content={t("common.delete")}>
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        aria-label={t("mcpPage.drawer.removeArg", {
                          index: index + 1,
                        })}
                        onClick={() =>
                          patchConn({
                            args: conn.args.filter((_, i) => i !== index),
                          })
                        }
                      >
                        <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                      </Button>
                    </HoverTip>
                  </div>
                ))}
                <AddRowButton
                  onClick={() => patchConn({ args: [...conn.args, ""] })}
                >
                  {t("mcpPage.drawer.addArg")}
                </AddRowButton>
              </div>

              <McpKeyValueRows
                editor={editor}
                field="env"
                label={t("mcpPage.drawer.env")}
              />

              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-cwd" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.cwd")}
                  <span className="ms-1.5 text-caption font-normal text-fg-2">
                    {t("mcpPage.drawer.optional")}
                  </span>
                </label>
                <input
                  id="mcp-cwd"
                  type="text"
                  className={cn(
                    MONO_FIELD_CLASS,
                    "placeholder:font-sans placeholder:text-body",
                  )}
                  value={conn.cwd}
                  placeholder={t("mcpPage.drawer.cwdPlaceholder")}
                  autoComplete="off"
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) => patchConn({ cwd: event.target.value })}
                />
              </div>
            </>
          ) : (
            <>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-url" className={LABEL_CLASS}>
                  URL
                  <RequiredMark srText={t("mcpPage.drawer.required")} />
                </label>
                <input
                  id="mcp-url"
                  type="text"
                  inputMode="url"
                  className={MONO_FIELD_CLASS}
                  value={conn.url}
                  placeholder="https://mcp.example.com/mcp"
                  aria-required="true"
                  aria-invalid={Boolean(visibleErrors.url)}
                  aria-describedby={
                    visibleErrors.url ? "mcp-url-hint" : undefined
                  }
                  autoComplete="off"
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) => patchConn({ url: event.target.value })}
                />
                {visibleErrors.url && (
                  <FieldError id="mcp-url-hint">
                    {fieldErrorText(visibleErrors.url)}
                  </FieldError>
                )}
              </div>
              <McpKeyValueRows
                editor={editor}
                field="headers"
                label={t("mcpPage.drawer.headers")}
              />
            </>
          )}

          {extraKeys.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <span className={LABEL_CLASS}>
                {t("mcpPage.drawer.extraFields", {
                  count: extraKeys.length,
                })}
              </span>
              {extraKeys.map((key) => (
                <code
                  key={key}
                  className="h-[22px] whitespace-nowrap rounded-control bg-subtle px-2 font-mono text-caption leading-[22px]"
                >
                  {key}
                </code>
              ))}
              <button
                type="button"
                onClick={() => switchTab("json")}
                className="text-body font-medium text-fg-1 underline underline-offset-[3px] hover:text-fg-2"
              >
                {t("mcpPage.drawer.editInJson")}
              </button>
            </div>
          )}
        </>
      ) : (
        <div className="flex flex-col gap-1.5">
          <div className="flex min-h-7 items-center gap-3">
            <div className="flex flex-1 items-center gap-0.5">
              <label htmlFor="mcp-json" className={LABEL_CLASS}>
                {t("mcpPage.drawer.jsonLabel")}
              </label>
              <HelpTip title={t("mcpPage.drawer.jsonHelpTitle")}>
                {t("mcpPage.drawer.jsonHelp")}
              </HelpTip>
            </div>
            {hasSecrets && (
              <button
                type="button"
                data-unsaved-ignore
                aria-pressed={revealJson}
                onClick={toggleRevealJson}
                className="inline-flex h-7 items-center gap-1 rounded-control pe-2 ps-1.5 text-body font-medium text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
              >
                {revealJson ? (
                  <EyeOff className="h-3.5 w-3.5" strokeWidth={2} />
                ) : (
                  <Eye className="h-3.5 w-3.5" strokeWidth={2} />
                )}
                {t("mcpPage.drawer.showValues")}
              </button>
            )}
          </div>
          <textarea
            id="mcp-json"
            value={jsonText}
            onChange={(event) => handleJsonChange(event.target.value)}
            aria-invalid={jsonError !== null}
            aria-describedby={jsonError ? "mcp-json-hint" : undefined}
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            wrap="off"
            className={cn(
              MONO_FIELD_CLASS,
              "h-[300px] resize-y overflow-auto whitespace-pre px-3 py-2.5 leading-[18px]",
            )}
          />
          {jsonError && (
            <FieldError id="mcp-json-hint">
              {jsonErrorText(jsonError)}
              {jsonError.kind === "syntax" &&
                ` ${t("mcpPage.drawer.jsonBlocksForm")}`}
            </FieldError>
          )}
          {!jsonError && attempted && (errors.command || errors.url) && (
            <FieldError>
              {fieldErrorText(errors.command ?? errors.url)}
            </FieldError>
          )}
        </div>
      )}
    </section>
  );
}
