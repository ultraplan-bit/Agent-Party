import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

const isObject = (value: unknown): value is Record<string, unknown> =>
  Boolean(value) && typeof value === "object" && !Array.isArray(value);

export function KimiJsonObjectField<T extends object>({
  id,
  label,
  hint,
  value,
  onChange,
  onValidationChange,
  validate,
}: {
  id: string;
  label: string;
  hint: string;
  value?: T | null;
  onChange: (value: T | undefined) => void;
  onValidationChange: (invalid: boolean) => void;
  validate: (value: Record<string, unknown>) => boolean;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState(() =>
    value ? JSON.stringify(value, null, 2) : "",
  );
  const [invalid, setInvalid] = useState(false);
  const previousValue = useRef(value);

  useEffect(() => {
    if (previousValue.current === value) return;
    previousValue.current = value;
    let matchesValue = !text.trim() && !value;
    if (!matchesValue && text.trim()) {
      try {
        matchesValue =
          JSON.stringify(JSON.parse(text)) === JSON.stringify(value);
      } catch {
        matchesValue = false;
      }
    }
    if (!matchesValue) {
      setText(value ? JSON.stringify(value, null, 2) : "");
      setInvalid(false);
      onValidationChange(false);
    }
  }, [onValidationChange, text, value]);

  const handleChange = (nextText: string) => {
    setText(nextText);
    if (!nextText.trim()) {
      setInvalid(false);
      onValidationChange(false);
      onChange(undefined);
      return;
    }
    try {
      const parsed: unknown = JSON.parse(nextText);
      const valid = isObject(parsed) && validate(parsed);
      setInvalid(!valid);
      onValidationChange(!valid);
      if (valid) onChange(parsed as T);
    } catch {
      setInvalid(true);
      onValidationChange(true);
    }
  };

  return (
    <div className="space-y-2">
      <div className="flex items-center gap-1">
        <Label htmlFor={id}>{label}</Label>
        <HelpTip title={label}>{hint}</HelpTip>
      </div>
      <Textarea
        id={id}
        value={text}
        rows={4}
        aria-invalid={invalid || undefined}
        onChange={(event) => handleChange(event.target.value)}
        className="font-mono text-xs"
      />
      {invalid && (
        <p role="alert" className="text-xs text-destructive">
          {t("kimi.invalidJsonObject")}
        </p>
      )}
    </div>
  );
}
