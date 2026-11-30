import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import {
  FieldError,
  LABEL_CLASS,
  MONO_FIELD_CLASS,
  RequiredMark,
} from "../formBits";
import type { McpEditor } from "./useMcpEditor";
export function McpNameField({
  editor,
}: {
  editor: Pick<
    McpEditor,
    "isEdit" | "name" | "setName" | "visibleErrors" | "fieldErrorText"
  >;
}) {
  const { t } = useTranslation();
  const { isEdit, name, setName, visibleErrors, fieldErrorText } = editor;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-0.5">
        <label htmlFor="mcp-name" className={LABEL_CLASS}>
          {t("mcpPage.drawer.name")}
          <RequiredMark srText={t("mcpPage.drawer.required")} />
        </label>
        <HelpTip
          title={
            isEdit
              ? t("mcpPage.drawer.nameHelpEditTitle")
              : t("mcpPage.drawer.nameHelpTitle")
          }
        >
          {isEdit
            ? t("mcpPage.drawer.nameHelpEdit")
            : t("mcpPage.drawer.nameHelp")}
        </HelpTip>
      </div>
      <input
        id="mcp-name"
        type="text"
        className={MONO_FIELD_CLASS}
        value={name}
        readOnly={isEdit}
        placeholder={t("mcpPage.drawer.namePlaceholder")}
        aria-required={!isEdit}
        aria-invalid={Boolean(visibleErrors.name)}
        aria-describedby={visibleErrors.name ? "mcp-name-hint" : undefined}
        autoComplete="off"
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        onChange={(event) => setName(event.target.value)}
      />
      {visibleErrors.name && (
        <FieldError id="mcp-name-hint">
          {fieldErrorText(visibleErrors.name)}
        </FieldError>
      )}
    </div>
  );
}
